//! A bot's Library (#1741): every file in its `docs/` folder, read off disk on
//! each ask, plus the links it or the user filed, and which of either are
//! pinned. `library.json` under the home holds the links and pins, keyed by
//! bot id. Not in the bot's folder: that is committed after every turn, and a
//! pin would land as a "Learned" row.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::{bots, sink::Sink, store, Fail};

pub const LIBRARY_CHANGED: &str = "library_changed";

const MAX_LINKS: usize = 200;
/// A docs folder past this many files lists the newest this many.
const MAX_DOCS: usize = 500;
/// Category folders go one or two deep; past this is something else's tree.
const MAX_DEPTH: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct LibraryLink {
    pub id: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Filed by the reader in the app rather than by the bot.
    #[serde(default)]
    pub by_you: bool,
    /// RFC3339.
    pub added: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct LibraryDoc {
    /// Absolute, on the server holding the bot.
    pub path: String,
    /// Under `docs/`, `/`-separated: `marketing/weekly-review.md`.
    pub rel: String,
    /// A markdown doc's first `# ` heading: the bot names files by date or
    /// slug, and the heading is what it called the doc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// RFC3339.
    pub modified: String,
}

/// What the More tab draws. `pinned` holds `doc:<rel>` and `link:<id>` keys,
/// oldest pin first.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct Library {
    pub docs: Vec<LibraryDoc>,
    pub links: Vec<LibraryLink>,
    pub pinned: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    links: Vec<LibraryLink>,
    #[serde(default)]
    pinned: Vec<String>,
}

static LOCK: Mutex<()> = Mutex::const_new(());

async fn path() -> Result<std::path::PathBuf> {
    Ok(store::get_home_app_dir().await?.join("library.json"))
}

async fn edit<T>(bot_id: &str, f: impl FnOnce(&mut Saved) -> Result<T>) -> Result<T> {
    let _guard = LOCK.lock().await;
    let path = path().await?;
    let mut all: HashMap<String, Saved> = store::read_json(&path).await?;
    let out = f(all.entry(bot_id.to_string()).or_default())?;
    all.retain(|_, s| !s.links.is_empty() || !s.pinned.is_empty());
    store::write_atomic(&path, serde_json::to_string_pretty(&all)?).await?;
    Ok(out)
}

async fn saved(bot_id: &str) -> Result<Saved> {
    let _guard = LOCK.lock().await;
    let mut all: HashMap<String, Saved> = store::read_json(&path().await?).await?;
    Ok(all.remove(bot_id).unwrap_or_default())
}

/// Takes what a person or a bot types for a link. A bare host gets a scheme:
/// `http` for an address or a port, which is a dev server or a box on the
/// tailnet far more often than a site with a certificate.
fn normalize_url(raw: &str) -> Result<String> {
    let url = raw.trim();
    anyhow::ensure!(!url.is_empty() && !url.contains(char::is_whitespace), "that isn't a link: {raw:?}");
    if let Some((scheme, rest)) = url.split_once("://") {
        anyhow::ensure!(
            matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") && !rest.is_empty(),
            "only http and https links go in the library"
        );
        return Ok(url.to_string());
    }
    let host = url.split(['/', '?', '#']).next().unwrap_or_default();
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    // `javascript:` and `mailto:` have no `//` either: past a colon only a port passes.
    anyhow::ensure!(
        port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            && (name.contains('.') || name == "localhost"),
        "that isn't a link: {raw:?}"
    );
    let plain = port.is_some() || name == "localhost" || name.split('.').all(|p| p.parse::<u8>().is_ok());
    Ok(format!("{}://{url}", if plain { "http" } else { "https" }))
}

/// Files a link, or retitles one already filed at that URL.
pub async fn add_link(bot: &bots::Bot, url: &str, title: Option<&str>, by_you: bool) -> Result<LibraryLink> {
    let url = normalize_url(url)?;
    let title = title.map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    edit(&bot.id, |lib| {
        if let Some(link) = lib.links.iter_mut().find(|l| l.url == url) {
            if title.is_some() {
                link.title = title;
            }
            return Ok(link.clone());
        }
        anyhow::ensure!(lib.links.len() < MAX_LINKS, "a bot holds at most {MAX_LINKS} links — remove one first");
        let link = LibraryLink {
            id: format!("l{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
            url,
            title,
            by_you,
            added: Utc::now().to_rfc3339(),
        };
        lib.links.push(link.clone());
        Ok(link)
    })
    .await
}

/// Drops a link by id or by its URL, and its pin with it.
pub async fn remove_link(bot: &bots::Bot, key: &str) -> Result<LibraryLink> {
    let key = key.trim();
    let url = normalize_url(key).ok();
    edit(&bot.id, |lib| {
        let at = lib
            .links
            .iter()
            .position(|l| l.id == key || Some(&l.url) == url.as_ref())
            .with_context(|| format!("no link {key:?} — `dray bot link ls` lists them"))?;
        let link = lib.links.remove(at);
        lib.pinned.retain(|p| p != &format!("link:{}", link.id));
        Ok(link)
    })
    .await
}

pub async fn links(bot: &bots::Bot) -> Result<Vec<LibraryLink>> {
    Ok(saved(&bot.id).await?.links)
}

pub async fn set_pinned(bot: &bots::Bot, key: &str, pinned: bool) -> Result<()> {
    anyhow::ensure!(key.starts_with("doc:") || key.starts_with("link:"), "no library item {key:?}");
    edit(&bot.id, |lib| {
        lib.pinned.retain(|p| p != key);
        if pinned {
            lib.pinned.push(key.to_string());
        }
        Ok(())
    })
    .await
}

/// Drops a deleted bot's links and pins.
pub async fn remove_bot(bot_id: &str) -> Result<()> {
    edit(bot_id, |lib| {
        *lib = Saved::default();
        Ok(())
    })
    .await
}

/// Every file under `docs/`, newest first. Hidden entries are skipped, which
/// takes `.DS_Store` and an editor's swap files with them.
async fn list_docs(dir: &Path) -> Vec<LibraryDoc> {
    let mut found: Vec<(std::time::SystemTime, LibraryDoc)> = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((at, depth)) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&at).await else { continue };
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // Not followed through a link: one pointing at `~` would list the home.
            let Ok(kind) = entry.file_type().await else { continue };
            let path = entry.path();
            if kind.is_dir() {
                if depth + 1 < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata().await else { continue };
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            let Ok(rel) = path.strip_prefix(dir) else { continue };
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            found.push((
                modified,
                LibraryDoc {
                    path: path.to_string_lossy().into_owned(),
                    rel,
                    title: None,
                    modified: DateTime::<Utc>::from(modified).to_rfc3339(),
                },
            ));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.rel.cmp(&b.1.rel)));
    found.truncate(MAX_DOCS);
    let mut docs: Vec<LibraryDoc> = found.into_iter().map(|(_, doc)| doc).collect();
    for doc in &mut docs {
        if doc.rel.to_ascii_lowercase().ends_with(".md") {
            doc.title = heading(Path::new(&doc.path)).await;
        }
    }
    docs
}

/// The first `# ` line in a doc's opening few KB.
async fn heading(path: &Path) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut head = Vec::with_capacity(4096);
    tokio::fs::File::open(path).await.ok()?.take(4096).read_to_end(&mut head).await.ok()?;
    let text = String::from_utf8_lossy(&head);
    let title = text.lines().find_map(|l| l.strip_prefix("# "))?.trim();
    (!title.is_empty()).then(|| title.chars().take(120).collect())
}

pub async fn read(bot: &bots::Bot) -> Result<Library> {
    let saved = saved(&bot.id).await?;
    Ok(Library {
        docs: list_docs(&Path::new(&bot.path).join(bots::DOCS)).await,
        links: saved.links,
        pinned: saved.pinned,
    })
}

async fn bot(bot_id: &str) -> Result<bots::Bot> {
    bots::bots_here().await.into_iter().find(|b| b.id == bot_id).context("that bot is gone")
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_library(bot_id: String) -> Result<Library, Fail> {
    Ok(read(&bot(&bot_id).await?).await?)
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn add_library_link(
    bot_id: String,
    url: String,
    title: Option<String>,
    sink: Sink,
) -> Result<LibraryLink, Fail> {
    let link = add_link(&bot(&bot_id).await?, &url, title.as_deref(), true).await?;
    sink.emit(LIBRARY_CHANGED, ()).ok();
    Ok(link)
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn remove_library_link(bot_id: String, id: String, sink: Sink) -> Result<(), Fail> {
    remove_link(&bot(&bot_id).await?, &id).await?;
    sink.emit(LIBRARY_CHANGED, ()).ok();
    Ok(())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_library_pinned(bot_id: String, key: String, pinned: bool, sink: Sink) -> Result<(), Fail> {
    set_pinned(&bot(&bot_id).await?, &key, pinned).await?;
    sink.emit(LIBRARY_CHANGED, ()).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_a_bare_host_a_scheme() {
        assert_eq!(normalize_url("100.66.247.24:4401/").unwrap(), "http://100.66.247.24:4401/");
        assert_eq!(normalize_url("localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(normalize_url("10.0.0.2/dash").unwrap(), "http://10.0.0.2/dash");
        assert_eq!(normalize_url("example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(normalize_url(" https://x.dev ").unwrap(), "https://x.dev");
        assert!(normalize_url("file:///etc/passwd").is_err());
        assert!(normalize_url("javascript:alert(1)").is_err());
        assert!(normalize_url("weekly review").is_err());
        assert!(normalize_url("notes").is_err());
    }

    #[tokio::test]
    async fn lists_docs_newest_first_and_skips_hidden() {
        let dir = std::env::temp_dir().join(format!("dray-library-{}", uuid::Uuid::now_v7()));
        let docs = dir.as_path();
        std::fs::create_dir_all(docs.join("marketing")).unwrap();
        std::fs::create_dir_all(docs.join(".git")).unwrap();
        std::fs::write(docs.join(".DS_Store"), "").unwrap();
        std::fs::write(docs.join(".git/HEAD"), "").unwrap();
        std::fs::write(docs.join("old.md"), "a").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(docs.join("old.md")).unwrap().set_modified(old).unwrap();
        std::fs::write(docs.join("marketing/weekly.md"), "---\nx: 1\n---\n# Weekly review\n\nbody").unwrap();
        let listed = list_docs(docs).await;
        let rels: Vec<_> = listed.iter().map(|d| d.rel.as_str()).collect();
        assert_eq!(rels, ["marketing/weekly.md", "old.md"]);
        assert!(listed[0].path.ends_with("weekly.md"));
        assert_eq!(listed[0].title.as_deref(), Some("Weekly review"));
        assert_eq!(listed[1].title, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn missing_docs_folder_lists_nothing() {
        let dir = std::env::temp_dir().join(format!("dray-library-{}", uuid::Uuid::now_v7()));
        assert!(list_docs(&dir.join("docs")).await.is_empty());
    }
}
