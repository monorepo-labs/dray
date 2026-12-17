//! The plugin marketplace (#2257): the listing monorepo-labs/dray-plugins
//! publishes, one entry per plugin naming its author's repo and the commit
//! Dray installs. Read on the server, so Settings, `dray plugin add <name>`
//! and a remote client all see the same list and install the same bytes.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Built from the registry's `plugins/` on every merge (its publish.yml).
const INDEX: &str = "https://monorepo-labs.github.io/dray-plugins/index.json";
/// GitHub Pages caches for ten minutes, so asking more often gains nothing.
const FRESH: Duration = Duration::from_secs(5 * 60);
const ICON_MAX: usize = 100 * 1024;

/// One plugin in the marketplace, as Settings draws it on its kind's page.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PluginListing {
    /// What `dray plugin add` takes, and the manifest's id.
    pub name: String,
    pub kind: String,
    /// The manifest's own name.
    pub title: String,
    pub description: String,
    /// A GitHub login.
    pub author: String,
    /// `owner/name` on GitHub.
    pub repo: String,
    /// The full sha installed, never a branch.
    pub commit: String,
    /// The folder holding the manifest, where it isn't the repo's root.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// A URL in the index; a `data:` URL once read here, so the webview
    /// needs no new host in its CSP and a remote client none at all.
    #[serde(default)]
    pub icon: Option<String>,
}

static CACHE: Mutex<Option<(Instant, Vec<PluginListing>)>> = Mutex::new(None);

/// `DRAY_PLUGINS_INDEX` points a server at another index: a URL, or a file
/// path for a test.
fn index() -> String {
    std::env::var("DRAY_PLUGINS_INDEX").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| INDEX.into())
}

/// The marketplace, from cache when read in the last five minutes unless
/// `fresh`. A failed read answers the last good one where there is one.
pub async fn listings(fresh: bool) -> Result<Vec<PluginListing>, String> {
    let cached = CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((at, list)) = &cached {
        if !fresh && at.elapsed() < FRESH {
            return Ok(list.clone());
        }
    }
    match read_index().await {
        Ok(list) => {
            let list = with_icons(list).await;
            *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), list.clone()));
            Ok(list)
        }
        Err(e) => cached.map(|(_, list)| list).ok_or(e),
    }
}

/// The listing named `name`, read fresh so a new pin is what installs.
pub async fn listing(name: &str) -> Result<PluginListing, String> {
    let name = name.trim().to_ascii_lowercase();
    listings(true)
        .await
        .map_err(|e| format!("couldn't read the plugin marketplace: {e}"))?
        .into_iter()
        .find(|l| l.name == name)
        .ok_or_else(|| format!("no plugin named {name} in the marketplace"))
}

async fn read_index() -> Result<Vec<PluginListing>, String> {
    let at = index();
    let text = if at.starts_with("https://") || at.starts_with("http://") {
        let res = crate::http().get(&at).timeout(Duration::from_secs(15)).send().await.map_err(|e| e.to_string())?;
        if !res.status().is_success() {
            return Err(format!("{at} answered {}", res.status()));
        }
        res.text().await.map_err(|e| e.to_string())?
    } else {
        tokio::fs::read_to_string(&at).await.map_err(|e| format!("{at}: {e}"))?
    };
    parse(&text)
}

/// Each entry read on its own: one this build can't read, or that names a
/// repo or commit that won't make a safe git URL, is left out, never the list.
fn parse(text: &str) -> Result<Vec<PluginListing>, String> {
    let index: Value = serde_json::from_str(text).map_err(|e| format!("the index doesn't read: {e}"))?;
    let entries = index["plugins"].as_array().ok_or("the index lists no plugins")?;
    let mut out: Vec<PluginListing> = entries
        .iter()
        .filter_map(|e| serde_json::from_value::<PluginListing>(e.clone()).ok())
        .filter(sound)
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.dedup_by(|a, b| a.name == b.name);
    Ok(out)
}

fn sound(l: &PluginListing) -> bool {
    let repo_part = |s: &str| !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let repo_ok = l.repo.split_once('/').is_some_and(|(o, n)| repo_part(o) && repo_part(n) && !n.contains('/'));
    let commit_ok = l.commit.len() == 40 && l.commit.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    let path_ok = l.path.as_deref().is_none_or(|p| !p.is_empty() && !p.starts_with('/') && !p.split('/').any(|s| s == ".." || s.is_empty()));
    super::plugin::valid_id(&l.name) && repo_ok && commit_ok && path_ok
}

/// Reads each icon once into a `data:` URL; one that fails is dropped.
async fn with_icons(list: Vec<PluginListing>) -> Vec<PluginListing> {
    let known: Vec<(String, String, Option<String>)> = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(_, l)| l.iter().map(|p| (p.name.clone(), p.commit.clone(), p.icon.clone())).collect())
        .unwrap_or_default();
    let reads = list.into_iter().map(|mut l| {
        let had = known.iter().find(|(n, c, _)| *n == l.name && *c == l.commit).and_then(|(_, _, i)| i.clone());
        async move {
            l.icon = match (had, l.icon.take()) {
                (Some(data), _) => Some(data),
                (None, Some(url)) if url.starts_with("https://") => icon(&url).await,
                _ => None,
            };
            l
        }
    });
    futures_util::future::join_all(reads).await
}

async fn icon(url: &str) -> Option<String> {
    let mime = if url.ends_with(".svg") {
        "image/svg+xml"
    } else if url.ends_with(".png") {
        "image/png"
    } else {
        return None;
    };
    let res = crate::http().get(url).timeout(Duration::from_secs(10)).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let bytes = res.bytes().await.ok()?;
    (bytes.len() <= ICON_MAX).then(|| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

/// Puts listing `l`'s folder at its pinned commit into `to`, which must not
/// exist yet. Fetches that one commit alone, never the repo's history or
/// its latest.
pub async fn fetch(l: &PluginListing, to: &Path) -> Result<(), String> {
    fetch_from(&format!("https://github.com/{}.git", l.repo), l, to).await
}

async fn fetch_from(url: &str, l: &PluginListing, to: &Path) -> Result<(), String> {
    let scratch = to.with_extension("src");
    let _ = tokio::fs::remove_dir_all(&scratch).await;
    let done = async {
        tokio::fs::create_dir_all(&scratch).await.map_err(|e| e.to_string())?;
        git(&scratch, &["init", "--quiet"]).await?;
        git(&scratch, &["fetch", "--depth", "1", "--quiet", url, &l.commit])
            .await
            .map_err(|e| format!("couldn't fetch {} at {}: {e}", l.repo, &l.commit[..7]))?;
        git(&scratch, &["-c", "advice.detachedHead=false", "checkout", "--quiet", "FETCH_HEAD"]).await?;
        let from = match &l.path {
            Some(p) => scratch.join(p),
            None => scratch.clone(),
        };
        if !from.is_dir() {
            return Err(format!("{} has no folder {}", l.repo, l.path.as_deref().unwrap_or("")));
        }
        let to = to.to_path_buf();
        tokio::task::spawn_blocking(move || super::plugin::copy_dir(&from, &to)).await.map_err(|e| e.to_string())?
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&scratch).await;
    done
}

async fn git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let out = tokio::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        // No prompt for a login: a listing is a public repo, and a gone one
        // should fail now rather than wait on a terminal nobody reads.
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .await
        .map_err(|e| format!("git didn't run: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// A marketplace source as `add` takes it: `cubicle`, or `cubicle@<sha>` from
/// a client that showed the reader that commit and wants no other.
pub fn split_source(source: &str) -> Option<(&str, Option<&str>)> {
    let (name, commit) = match source.split_once('@') {
        Some((n, c)) => (n, Some(c)),
        None => (source, None),
    };
    let name_ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric());
    let commit_ok = commit.is_none_or(|c| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit()));
    (name_ok && commit_ok).then_some((name, commit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, repo: &str, commit: &str) -> Value {
        serde_json::json!({
            "name": name, "kind": "sandbox", "title": "T", "description": "d",
            "author": "a", "repo": repo, "commit": commit,
        })
    }

    #[test]
    fn an_unsafe_or_unreadable_entry_costs_itself_alone() {
        let sha = "a".repeat(40);
        let text = serde_json::json!({ "version": 1, "plugins": [
            entry("cubicle", "monorepo-labs/dray-plugin-cubicle", &sha),
            entry("boat", "x/y", &sha),
            entry("evil", "x/y --upload-pack=sh", &sha),
            entry("short", "x/y", "main"),
            entry("dots", "x/..", &sha),
            { "name": "nokind" },
        ]})
        .to_string();
        let names: Vec<String> = parse(&text).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["cubicle"]);
    }

    #[test]
    fn a_name_or_a_name_at_a_sha_is_a_marketplace_source() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(split_source("cubicle"), Some(("cubicle", None)));
        assert_eq!(split_source(&format!("cubicle@{sha}")), Some(("cubicle", Some(sha))));
        assert_eq!(split_source("cubicle@main"), None);
        assert_eq!(split_source("./cubicle"), None);
    }

    #[tokio::test]
    async fn a_listing_installs_its_pinned_folder() {
        let root = std::env::temp_dir().join(format!("dray-market-{}", uuid::Uuid::new_v4().simple()));
        let repo = root.join("repo");
        std::fs::create_dir_all(repo.join("plugins/demo")).unwrap();
        let run = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap();
            assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
            String::from_utf8_lossy(&ok.stdout).trim().to_string()
        };
        run(&["init", "--quiet"]);
        // github.com serves any commit; a local repo only its tips unless told.
        run(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
        std::fs::write(repo.join("plugins/demo/plugin.json"), "pinned").unwrap();
        run(&["add", "-A"]);
        run(&["commit", "--quiet", "-m", "one"]);
        let pinned = run(&["rev-parse", "HEAD"]);
        std::fs::write(repo.join("plugins/demo/plugin.json"), "latest").unwrap();
        run(&["commit", "--quiet", "-am", "two"]);
        // A local path stands in for github.com: same fetch, no network.
        let local = PluginListing {
            name: "demo".into(),
            kind: "sandbox".into(),
            title: "Demo".into(),
            description: String::new(),
            author: "a".into(),
            repo: "x/y".into(),
            commit: pinned,
            path: Some("plugins/demo".into()),
            version: None,
            icon: None,
        };
        let to = root.join("out");
        fetch_from(&format!("file://{}", repo.display()), &local, &to).await.unwrap();
        assert_eq!(std::fs::read_to_string(to.join("plugin.json")).unwrap(), "pinned");
        assert!(!to.join(".git").exists());
        assert!(!to.with_extension("src").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
