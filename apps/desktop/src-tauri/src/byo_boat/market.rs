//! The plugin marketplace (#2257): the listing monorepo-labs/dray-plugins
//! publishes, one entry per plugin naming its author's repo and the commit
//! Dray installs. Read on the server, so Settings, `dray plugin add <name>`
//! and a remote client all see the same list and install the same bytes.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use sha2::Digest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Built from the registry's `plugins/` on every merge (its publish.yml).
const INDEX: &str = "https://monorepo-labs.github.io/dray-plugins/index.json";
/// GitHub Pages caches for ten minutes, so asking more often gains nothing.
const FRESH: Duration = Duration::from_secs(5 * 60);
const ICON_MAX: usize = 100 * 1024;
const ARCHIVE_MAX: usize = 20 * 1024 * 1024;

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
    /// Downloads of its release files across versions, GitHub's own count,
    /// which the registry writes in once a day.
    #[serde(default, deserialize_with = "count")]
    pub installs: Option<u64>,
    /// The `.tar.gz` of the plugin's folder at `commit`, on a dray-plugins
    /// release: what installs, and what GitHub counts downloads of.
    #[serde(default)]
    pub archive: Option<String>,
    /// That file's SHA-256, lowercase hex.
    #[serde(default)]
    pub sha256: Option<String>,
}

impl PluginListing {
    /// The page its code is on, at the commit Dray installs.
    pub fn source(&self) -> String {
        let at = format!("https://github.com/{}/tree/{}", self.repo, self.commit);
        self.path.as_ref().map_or(at.clone(), |p| format!("{at}/{p}"))
    }
}

/// A count the index carries, where anything but a whole number reads as
/// none rather than costing the entry.
fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(Value::deserialize(d)?.as_u64())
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
    let text = if !is_local(&at) {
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
    let sum_ok = l.sha256.as_deref().is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    let archive_ok = l.archive.as_deref().is_some_and(|u| u.starts_with("https://") || u.starts_with("file://"));
    super::plugin::valid_id(&l.name) && repo_ok && commit_ok && path_ok && sum_ok && archive_ok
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

/// Puts listing `l`'s folder into `to`, which must not exist yet, from the
/// file the registry built of its pinned commit and put on a dray-plugins
/// release. The hash is the index's, so the bytes are the ones it named.
pub async fn fetch(l: &PluginListing, to: &Path) -> Result<(), String> {
    let (Some(url), Some(sum)) = (&l.archive, &l.sha256) else {
        return Err(format!("{} has no release file yet", l.title));
    };
    let bytes = download(url).await.map_err(|e| format!("couldn't download {}: {e}", l.title))?;
    let (sum, title, to) = (sum.clone(), l.title.clone(), to.to_path_buf());
    tokio::task::spawn_blocking(move || install_bytes(&bytes, &sum, &title, &to)).await.map_err(|e| e.to_string())?
}

fn install_bytes(bytes: &[u8], sum: &str, title: &str, to: &Path) -> Result<(), String> {
    let got: String = sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != sum {
        return Err(format!("{title}'s download doesn't match the listing's hash"));
    }
    unpack(bytes, to)
}

async fn download(url: &str) -> Result<Vec<u8>, String> {
    // A local index names local files: a test's, never the live one's.
    if let Some(path) = url.strip_prefix("file://") {
        if is_local(&index()) {
            return tokio::fs::read(path).await.map_err(|e| e.to_string());
        }
        return Err("a file URL from a remote index".into());
    }
    let mut res = crate::http().get(url).timeout(Duration::from_secs(60)).send().await.map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("{url} answered {}", res.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > ARCHIVE_MAX {
            return Err("it's larger than a plugin may be".into());
        }
    }
    Ok(bytes)
}

fn is_local(at: &str) -> bool {
    !at.starts_with("https://") && !at.starts_with("http://")
}

/// Unpacks a `.tar.gz` into `to`: plain files and folders alone, each kept
/// inside `to`, so an archive can't plant a link or write outside it.
fn unpack(bytes: &[u8], to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries().map_err(|e| format!("the download doesn't unpack: {e}"))? {
        let mut entry = entry.map_err(|e| format!("the download doesn't unpack: {e}"))?;
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            continue;
        }
        if !entry.unpack_in(to).map_err(|e| format!("the download doesn't unpack: {e}"))? {
            return Err("the download names a path outside its folder".into());
        }
    }
    Ok(())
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
            "archive": format!("https://github.com/monorepo-labs/dray-plugins/releases/download/{name}/{name}-{commit}.tar.gz"),
            "sha256": "b".repeat(64),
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
            { "name": "unbuilt", "kind": "sandbox", "title": "T", "description": "d", "author": "a", "repo": "x/y", "commit": sha },
        ]})
        .to_string();
        let names: Vec<String> = parse(&text).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["cubicle"]);
    }

    #[test]
    fn an_install_count_that_is_not_a_whole_number_reads_as_none() {
        let sha = "a".repeat(40);
        let with = |installs: serde_json::Value| {
            let mut e = entry("cubicle", "x/y", &sha);
            e["installs"] = installs;
            parse(&serde_json::json!({ "version": 1, "plugins": [e] }).to_string()).unwrap()[0].installs
        };
        assert_eq!(with(serde_json::json!(12)), Some(12));
        assert_eq!(with(serde_json::json!("12")), None);
        assert_eq!(with(serde_json::json!(-1)), None);
        assert_eq!(with(serde_json::Value::Null), None);
    }

    #[test]
    fn a_name_or_a_name_at_a_sha_is_a_marketplace_source() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(split_source("cubicle"), Some(("cubicle", None)));
        assert_eq!(split_source(&format!("cubicle@{sha}")), Some(("cubicle", Some(sha))));
        assert_eq!(split_source("cubicle@main"), None);
        assert_eq!(split_source("./cubicle"), None);
    }

    fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
        for (path, body) in entries {
            let mut header = tar::Header::new_gnu();
            header.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append(&header, *body).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn sha(bytes: &[u8]) -> String {
        sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn a_release_file_installs_only_with_the_listings_hash() {
        let root = std::env::temp_dir().join(format!("dray-market-{}", uuid::Uuid::new_v4().simple()));
        let file = tar_gz(&[("plugin.json", b"pinned"), ("bin/run.mjs", b"x")]);
        let to = root.join("out");
        assert!(install_bytes(&file, &"0".repeat(64), "Demo", &to).unwrap_err().contains("hash"));
        install_bytes(&file, &sha(&file), "Demo", &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("plugin.json")).unwrap(), "pinned");
        assert!(to.join("bin/run.mjs").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_release_file_cannot_write_outside_its_folder() {
        let root = std::env::temp_dir().join(format!("dray-market-{}", uuid::Uuid::new_v4().simple()));
        let file = tar_gz(&[("plugin.json", b"{}"), ("../escaped", b"x")]);
        let to = root.join("out");
        assert!(install_bytes(&file, &sha(&file), "Demo", &to).is_err());
        assert!(!root.join("escaped").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
