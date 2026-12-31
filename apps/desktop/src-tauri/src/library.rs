//! A bot's Library (#1741): every document, image and video in its `docs/`
//! folder, read off disk on each ask, plus the links and files it filed with `dray bot library add`,
//! and which of them are pinned. `library.json` under the home holds the filed
//! items and pins, keyed by bot id. Not in the bot's folder: that is committed
//! after every turn, and a pin would land as a "Learned" row.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::{bots, sink::Sink, store, Fail};

pub const LIBRARY_CHANGED: &str = "library_changed";

const MAX_ITEMS: usize = 200;
/// A docs folder past this many files lists the newest this many.
const MAX_DOCS: usize = 500;
/// Category folders go one or two deep; past this is something else's tree.
const MAX_DEPTH: usize = 4;

/// A link or a file outside `docs/`, filed by the bot. `kind` is `link` or
/// `file`, a string so a kind a later build adds cannot fail this one's read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct LibraryItem {
    pub id: String,
    pub kind: String,
    /// The URL, or the file's absolute path on the server holding the bot.
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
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

/// What the More tab draws. `pinned` holds `doc:<rel>` and `item:<id>` keys,
/// oldest pin first.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct Library {
    pub docs: Vec<LibraryDoc>,
    pub items: Vec<LibraryItem>,
    pub pinned: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    items: Vec<LibraryItem>,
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
    all.retain(|_, s| !s.items.is_empty() || !s.pinned.is_empty());
    store::write_atomic(&path, serde_json::to_string_pretty(&all)?).await?;
    Ok(out)
}

async fn saved(bot_id: &str) -> Result<Saved> {
    let _guard = LOCK.lock().await;
    let mut all: HashMap<String, Saved> = store::read_json(&path().await?).await?;
    Ok(all.remove(bot_id).unwrap_or_default())
}

/// Takes what a bot types for a link. A bare host gets a scheme: `http` for
/// an address or a port, which is a dev server or a box on the tailnet far
/// more often than a site with a certificate.
fn normalize_url(raw: &str) -> Result<String> {
    let url = raw.trim();
    anyhow::ensure!(!url.is_empty() && !url.contains(char::is_whitespace), "that isn't a link or a file: {raw:?}");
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
        "that isn't a link or a file: {raw:?}"
    );
    let plain = port.is_some() || name == "localhost" || name.split('.').all(|p| p.parse::<u8>().is_ok());
    Ok(format!("{}://{url}", if plain { "http" } else { "https" }))
}

/// What `target` files as: an absolute path is a file, which must exist and
/// not be a `docs/` file listed already; anything else a link.
async fn classify(bot: &bots::Bot, target: &str) -> Result<(&'static str, String)> {
    let target = target.trim();
    if !Path::new(target).is_absolute() {
        return Ok(("link", normalize_url(target)?));
    }
    let meta = tokio::fs::metadata(target).await.with_context(|| format!("no file at {target}"))?;
    anyhow::ensure!(meta.is_file(), "{target} is a folder — file the files in it one by one");
    let docs = Path::new(&bot.path).join(bots::DOCS);
    let real = tokio::fs::canonicalize(target).await.unwrap_or_else(|_| target.into());
    let docs_real = tokio::fs::canonicalize(&docs).await.unwrap_or(docs);
    anyhow::ensure!(
        !(real.starts_with(&docs_real) && shown(&real)),
        "{target} is in docs/, so it is in the Library already"
    );
    Ok(("file", target.to_string()))
}

/// Files a link or a file, or retitles one already filed.
pub async fn add(bot: &bots::Bot, target: &str, title: Option<&str>) -> Result<LibraryItem> {
    let (kind, target) = classify(bot, target).await?;
    let title = title.map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    edit(&bot.id, |lib| {
        if let Some(item) = lib.items.iter_mut().find(|i| i.target == target) {
            if title.is_some() {
                item.title = title;
            }
            return Ok(item.clone());
        }
        anyhow::ensure!(lib.items.len() < MAX_ITEMS, "a bot holds at most {MAX_ITEMS} items — remove one first");
        let item = LibraryItem {
            id: format!("l{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
            kind: kind.into(),
            target,
            title,
            added: Utc::now().to_rfc3339(),
        };
        lib.items.push(item.clone());
        Ok(item)
    })
    .await
}

/// Drops a filed item by id, URL or path, and its pin with it.
pub async fn remove(bot: &bots::Bot, key: &str) -> Result<LibraryItem> {
    let key = key.trim();
    let url = normalize_url(key).ok();
    edit(&bot.id, |lib| {
        let at = lib
            .items
            .iter()
            .position(|i| i.id == key || i.target == key || Some(&i.target) == url.as_ref())
            .with_context(|| format!("no library item {key:?} — `dray bot library ls` lists them"))?;
        let item = lib.items.remove(at);
        lib.pinned.retain(|p| p != &format!("item:{}", item.id));
        Ok(item)
    })
    .await
}

pub async fn set_pinned(bot: &bots::Bot, key: &str, pinned: bool) -> Result<()> {
    anyhow::ensure!(key.starts_with("doc:") || key.starts_with("item:"), "no library item {key:?}");
    edit(&bot.id, |lib| {
        lib.pinned.retain(|p| p != key);
        if pinned {
            lib.pinned.push(key.to_string());
        }
        Ok(())
    })
    .await
}

/// Drops a deleted bot's items and pins.
/// A bot's filed items and pins, to move it to another server.
pub(crate) async fn export(bot_id: &str) -> Result<serde_json::Value> {
    Ok(serde_json::to_value(saved(bot_id).await?)?)
}

/// A moved bot's filed items and pins, under its new id here. A file filed
/// from inside its folder is pointed at the folder's new place.
pub(crate) async fn adopt(bot_id: &str, value: serde_json::Value, from: &str, to: &str) -> Result<()> {
    let mut moved: Saved = serde_json::from_value(value).unwrap_or_default();
    for item in &mut moved.items {
        if let Ok(rest) = Path::new(&item.target).strip_prefix(from) {
            item.target = Path::new(to).join(rest).to_string_lossy().into_owned();
        }
    }
    edit(bot_id, |lib| {
        *lib = moved;
        Ok(())
    })
    .await
}

pub async fn remove_bot(bot_id: &str) -> Result<()> {
    edit(bot_id, |lib| {
        *lib = Saved::default();
        Ok(())
    })
    .await
}

/// What `docs/` shows: documents, plain text, images and videos. A bot hosting
/// a page out of `docs/` leaves its code, data, fonts and licences there too,
/// and none of that is something the reader came to open (#1767). Each is a
/// kind the clients name (`library.ts`, `Library.kt`, `BotLibrary.swift`), so
/// no listed doc draws as a bare file.
const SHOWN: &[&str] = &[
    "md", "markdown", "mdx", "txt", "pdf", "doc", "docx", "rtf", "odt", "pages", // documents
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "bmp", "ico", // images
    "mp4", "mov", "webm", "mkv", "m4v", "avi", "m4a", // videos
];

fn shown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| SHOWN.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

/// Every document, image and video under `docs/`, newest first. Hidden
/// entries are skipped, which takes `.DS_Store` and an editor's swap files
/// with them.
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
            if !kind.is_file() || !shown(&path) {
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

/// The Library as it stands. A filed file that has since gone is left out
/// rather than drawn as a row that opens nothing.
pub async fn read(bot: &bots::Bot) -> Result<Library> {
    let saved = saved(&bot.id).await?;
    let mut items = Vec::with_capacity(saved.items.len());
    for item in saved.items {
        if item.kind != "file" || tokio::fs::metadata(&item.target).await.is_ok() {
            items.push(item);
        }
    }
    Ok(Library { docs: list_docs(&Path::new(&bot.path).join(bots::DOCS)).await, items, pinned: saved.pinned })
}

async fn bot(bot_id: &str) -> Result<bots::Bot> {
    bots::bots_here().await.into_iter().find(|b| b.id == bot_id).context("that bot is gone")
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_library(bot_id: String) -> Result<Library, Fail> {
    Ok(read(&bot(&bot_id).await?).await?)
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn remove_library_item(bot_id: String, id: String, sink: Sink) -> Result<(), Fail> {
    remove(&bot(&bot_id).await?, &id).await?;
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

    fn scratch() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("dray-library-{}", uuid::Uuid::now_v7()))
    }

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
    async fn files_a_path_as_a_file_and_refuses_one_in_docs() {
        let dir = scratch();
        std::fs::create_dir_all(dir.join(bots::DOCS)).unwrap();
        std::fs::write(dir.join("chart.png"), "x").unwrap();
        std::fs::write(dir.join(bots::DOCS).join("plan.md"), "x").unwrap();
        let bot = bots::Bot { path: dir.to_string_lossy().into_owned(), ..test_bot() };
        let chart = dir.join("chart.png").to_string_lossy().into_owned();
        assert_eq!(classify(&bot, &chart).await.unwrap(), ("file", chart.clone()));
        assert_eq!(classify(&bot, "localhost:4401").await.unwrap().0, "link");
        let in_docs = dir.join(bots::DOCS).join("plan.md").to_string_lossy().into_owned();
        assert!(classify(&bot, &in_docs).await.unwrap_err().to_string().contains("already"));
        std::fs::write(dir.join(bots::DOCS).join("report.html"), "x").unwrap();
        let unlisted = dir.join(bots::DOCS).join("report.html").to_string_lossy().into_owned();
        assert_eq!(classify(&bot, &unlisted).await.unwrap().0, "file");
        assert!(classify(&bot, &dir.join("gone.png").to_string_lossy()).await.is_err());
        assert!(classify(&bot, &dir.to_string_lossy()).await.unwrap_err().to_string().contains("folder"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn test_bot() -> bots::Bot {
        serde_json::from_value(serde_json::json!({ "id": "b", "name": "B", "path": "/", "created": "" })).unwrap()
    }

    #[tokio::test]
    async fn lists_docs_newest_first_and_skips_hidden() {
        let dir = scratch();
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

    #[test]
    fn shows_documents_images_and_videos_alone() {
        for keep in ["plan.md", "notes.TXT", "deck.pdf", "brief.docx", "listing-icon@2x.png", "demo.mp4", "a/b.mov"] {
            assert!(shown(Path::new(keep)), "{keep}");
        }
        for drop in [
            "posts.json", "index.html", "server.py", "check.py", "LICENSE-inter", "geist.woff2", "inter.ttf",
            "data.csv", "app.log", "style.css", "md",
        ] {
            assert!(!shown(Path::new(drop)), "{drop}");
        }
    }

    #[tokio::test]
    async fn lists_only_shown_kinds_from_a_hosted_page() {
        let dir = scratch();
        std::fs::create_dir_all(dir.join("dash/fonts")).unwrap();
        for f in ["dash/index.html", "dash/posts.json", "dash/server.py", "dash/fonts/LICENSE-geist", "dash/fonts/geist.woff2"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        std::fs::write(dir.join("dash/listing-icon@2x.png"), "x").unwrap();
        std::fs::write(dir.join("plan.md"), "# Plan").unwrap();
        let mut rels: Vec<_> = list_docs(&dir).await.into_iter().map(|d| d.rel).collect();
        rels.sort();
        assert_eq!(rels, ["dash/listing-icon@2x.png", "plan.md"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn missing_docs_folder_lists_nothing() {
        assert!(list_docs(&scratch().join("docs")).await.is_empty());
    }
}
