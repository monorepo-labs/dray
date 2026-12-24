//! Sandbox plugins (#2247): a provider the reader plugs in themselves rather
//! than one Dray builds. A plugin is a folder in this server's config dir,
//! `plugins/<id>/`, holding `plugin.json` and an executable that
//! reads one JSON command on stdin and writes one JSON answer on stdout. Each
//! call is one process, so a plugin keeps no state Dray has to know about.
//! The protocol is in docs/sandbox-plugins.md; this file is Dray's side of
//! it, answering [`super::sandbox::Conn`]'s calls as the provider modules do.

use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use ts_rs::TS;

use super::sandbox::{self, Provider, Ran, Refusal, Sandbox, Size, Snap, Source, State};
use crate::analytics::ConnectFailure;

/// The envelope's version. A manifest naming another is refused, so a newer
/// plugin never runs against a Dray that would misread it.
pub const PROTOCOL: u32 = 1;
pub const MANIFEST: &str = "plugin.json";
const DIR: &str = "plugins";
/// The kind an issue tracker's manifest names.
pub const ISSUES: &str = "issues";

/// Every optional command a plugin may declare. A name outside this list
/// is ignored, so a plugin written for a newer Dray still loads here.
pub const OPTIONAL: [&str; 8] = ["sizes", "write_file", "port", "fork", "snapshot", "resize", "keep_awake", "exec_detached"];

/// Ids a plugin can't take: the built-in providers, and the words a
/// machine pick or a `byo` mark already means.
const RESERVED: [&str; 7] = ["cloud", "here", "local", "plugin", "sandbox", "this", "none"];
/// The trackers Dray builds in, which a tracker plugin can't be named for.
const TRACKERS: [&str; 3] = ["linear", "github", "gitlab"];

/// How long a call that changes a box may take before Dray gives up on it.
const CHANGE: Duration = Duration::from_secs(10 * 60);
/// A read: whoami, get, a snapshot's state.
const READ: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub protocol: u32,
    /// `sandbox`, or `issues` for a tracker ([`crate::issues::plugin`]).
    #[serde(default = "sandbox_kind")]
    pub kind: String,
    pub id: String,
    pub name: String,
    /// The command line, run in the plugin's folder: `["node", "plugin.mjs"]`.
    pub run: Vec<String>,
    /// The provider's stock image Dray installs itself on. A sandbox's alone,
    /// as the sizes are.
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub sizes: Vec<ManifestSize>,
    #[serde(default)]
    pub default_size: Option<String>,
    /// Where the reader makes an API key.
    #[serde(default)]
    pub key_url: Option<String>,
    /// The optional commands it answers, from [`OPTIONAL`].
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// Who made it, for one added from a folder: a listing and a git address
    /// name somebody themselves.
    #[serde(default)]
    pub author: Option<String>,
    /// What a tracker asks for to sign in, in the order the form asks.
    #[serde(default)]
    pub fields: Vec<Field>,
    /// Whose issues a tracker can list: `assigned`, `created`, `all`.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// A tracker's mark, an `.svg` or `.png` in the folder.
    #[serde(default)]
    pub icon: Option<String>,
}

/// One thing the reader fills in to connect a tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts", rename = "TrackerField")]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub id: String,
    pub label: String,
    /// Drawn masked and never shown again.
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub optional: bool,
    /// The page where the reader finds it. `{id}` stands for another field's
    /// answer, so a page on the reader's own site can be named.
    #[serde(default)]
    pub url: Option<String>,
}

fn sandbox_kind() -> String {
    "sandbox".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestSize {
    pub id: String,
    pub vcpu: u32,
    pub memory_gb: u32,
}

/// Who made a plugin, and the page its code is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts", rename = "PluginMaker")]
pub struct Maker {
    pub author: String,
    #[serde(default)]
    pub source: Option<String>,
}

/// One installed plugin. Leaked once loaded, since [`Provider`] is `Copy`
/// and hands out `&'static` names; a reload leaks a few hundred bytes.
#[derive(Debug)]
pub struct Plugin {
    pub id: &'static str,
    pub label: &'static str,
    pub sizes: &'static [Size],
    pub default_size: &'static str,
    pub manifest: Manifest,
    pub dir: PathBuf,
    /// The marketplace commit it was installed from; none for a folder or
    /// a git URL.
    pub listed: Option<String>,
    pub maker: Option<Maker>,
}

impl Plugin {
    pub fn has(&self, command: &str) -> bool {
        self.manifest.commands.iter().any(|c| c == command)
    }

    pub fn tracker(&self) -> bool {
        self.manifest.kind == ISSUES
    }
}

/// What Settings and `dray plugin ls` show of one.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SandboxPlugin {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub key_url: Option<String>,
    pub version: Option<String>,
    pub commands: Vec<String>,
    /// The marketplace commit it was installed from, which Settings › Sandboxes
    /// compares with the listing's to offer an update.
    pub listed: Option<String>,
}

impl From<&Plugin> for SandboxPlugin {
    fn from(a: &Plugin) -> Self {
        SandboxPlugin {
            id: a.id.into(),
            name: a.label.into(),
            kind: a.manifest.kind.clone(),
            key_url: a.manifest.key_url.clone(),
            version: a.manifest.version.clone(),
            commands: a.manifest.commands.clone(),
            listed: a.listed.clone(),
        }
    }
}

static REGISTRY: RwLock<Vec<&'static Plugin>> = RwLock::new(Vec::new());
static LOADED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
/// A test's plugins, kept apart from [`REGISTRY`], which a reload replaces.
#[cfg(test)]
static PINNED: RwLock<Vec<&'static Plugin>> = RwLock::new(Vec::new());

/// The sandbox plugin installed under `id`, once [`ensure_loaded`] has run.
pub fn find(id: &str) -> Option<&'static Plugin> {
    find_any(id).filter(|a| !a.tracker())
}

/// The issue tracker installed under `id`.
pub fn find_tracker(id: &str) -> Option<&'static Plugin> {
    find_any(id).filter(|a| a.tracker())
}

fn find_any(id: &str) -> Option<&'static Plugin> {
    #[cfg(test)]
    if let Some(a) = PINNED.read().unwrap_or_else(|e| e.into_inner()).iter().find(|a| a.id == id) {
        return Some(a);
    }
    REGISTRY.read().unwrap_or_else(|e| e.into_inner()).iter().find(|a| a.id == id).copied()
}

/// Loads the plugin in `dir` for a test alone, whatever a reload does.
#[cfg(test)]
pub fn pin(manifest: Manifest, dir: PathBuf) -> Provider {
    check(&manifest).unwrap();
    let a = leak(manifest, dir, Origin::default());
    PINNED.write().unwrap_or_else(|e| e.into_inner()).push(a);
    Provider::Plugin(a.id)
}

/// Every installed sandbox plugin, by id.
pub fn installed() -> Vec<&'static Plugin> {
    every().into_iter().filter(|a| !a.tracker()).collect()
}

/// Every installed issue tracker, by id.
pub fn trackers() -> Vec<&'static Plugin> {
    every().into_iter().filter(|a| a.tracker()).collect()
}

/// Every installed plugin of any kind, by id.
pub fn every() -> Vec<&'static Plugin> {
    REGISTRY.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `id` as a `&'static str`, one allocation per distinct id however often
/// it is asked for: a `byo` mark naming a plugin is parsed on every tend.
pub fn intern(id: &str) -> &'static str {
    static SEEN: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = seen.iter().find(|s| **s == id) {
        return s;
    }
    let s: &'static str = Box::leak(id.to_string().into_boxed_str());
    seen.push(s);
    s
}

/// Lowercase letters and digits, starting with a letter: no `-`, which
/// splits an account's slot off its provider, and no `:`, which ends a mark's.
pub fn valid_id(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.as_bytes()[0].is_ascii_lowercase()
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && !RESERVED.contains(&id)
        && Provider::BUILT_IN.iter().all(|p| p.id() != id)
}

async fn root() -> Result<PathBuf, String> {
    Ok(crate::store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(DIR))
}


/// Reads every plugin in once per process; later calls return at once.
pub async fn ensure_loaded() {
    LOADED
        .get_or_init(|| async {
            clear_replaced().await;
            reload().await
        })
        .await;
}

/// Reads every plugin folder again. One that fails to load is skipped and
/// said in the log, never the whole list.
pub async fn reload() {
    // One at a time: of two installs ending together, the one that read the
    // folder first could write its list last, without the other's plugin.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let Ok(root) = root().await else { return };
    let mut found = Vec::new();
    if let Ok(mut dir) = tokio::fs::read_dir(&root).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            // `add`'s staging folder, mid-copy.
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            match read(&entry.path()).await {
                Ok(manifest) => {
                    let origin = origin(&entry.path()).await;
                    found.push(leak(manifest, entry.path(), origin))
                }
                Err(e) => eprintln!("[plugin] skipping {}: {e}", entry.path().display()),
            }
        }
    }
    found.sort_by_key(|a| a.id);
    *REGISTRY.write().unwrap_or_else(|e| e.into_inner()) = found;
}

/// The plugin in `dir` without installing it, for a check.
pub async fn load(dir: &Path) -> Result<&'static Plugin, String> {
    let manifest = read(dir).await?;
    let dir = std::fs::canonicalize(dir).map_err(|e| e.to_string())?;
    Ok(leak(manifest, dir, Origin::default()))
}

fn leak(manifest: Manifest, dir: PathBuf, origin: Origin) -> &'static Plugin {
    let said = manifest.author.as_deref().map(str::trim).filter(|a| !a.is_empty() && a.len() <= 40);
    let maker = origin.maker.or_else(|| said.map(|a| Maker { author: a.into(), source: None }));
    let sizes: Vec<Size> = manifest.sizes.iter().map(|s| (intern(&s.id), s.vcpu, s.memory_gb)).collect();
    let default_size = manifest.default_size.as_deref().map(intern).unwrap_or(sizes.first().map_or("", |s| s.0));
    Box::leak(Box::new(Plugin {
        id: intern(&manifest.id),
        label: intern(&manifest.name),
        sizes: Box::leak(sizes.into_boxed_slice()),
        default_size,
        manifest,
        dir,
        listed: origin.commit,
        maker,
    }))
}

/// Written beside the manifest on install, saying where it came from: a
/// listing and its commit, or a git address's owner. A folder's has none.
const LISTED: &str = ".listing.json";

#[derive(Debug, Default, Deserialize)]
struct Origin {
    #[serde(default)]
    commit: Option<String>,
    #[serde(default)]
    maker: Option<Maker>,
}

async fn origin(dir: &Path) -> Origin {
    let text = tokio::fs::read_to_string(dir.join(LISTED)).await.unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Who a git address belongs to and the page it opens, read off the address
/// alone. A sign-in written into it is left out.
fn git_maker(source: &str) -> Option<Maker> {
    let (scheme, rest) = source.trim().split_once("://").unwrap_or(("", source.trim()));
    if !["https", "ssh", ""].contains(&scheme) {
        return None;
    }
    let (host, path) = match scheme {
        "" => rest.split_once(':')?,
        _ => rest.split_once('/')?,
    };
    let host = host.rsplit('@').next()?;
    let host = if scheme == "ssh" { host.split(':').next()? } else { host };
    let path = path.split(['?', '#']).next()?.trim_matches('/').trim_end_matches(".git");
    let (author, name) = path.rsplit_once('/')?;
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/:".contains(&b));
    (plain(host) && host.contains('.') && plain(author) && plain(name)).then(|| Maker { author: author.into(), source: Some(format!("https://{host}/{path}")) })
}

/// The manifest in `dir`, checked.
pub async fn read(dir: &Path) -> Result<Manifest, String> {
    let text = tokio::fs::read_to_string(dir.join(MANIFEST)).await.map_err(|e| format!("no {MANIFEST} there ({e})"))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| format!("{MANIFEST} doesn't read: {e}"))?;
    check(&manifest)?;
    Ok(manifest)
}

pub fn check(m: &Manifest) -> Result<(), String> {
    if m.protocol != PROTOCOL {
        return Err(format!("it speaks protocol {}, and this Dray speaks {PROTOCOL}", m.protocol));
    }
    if m.kind != "sandbox" && m.kind != ISSUES {
        return Err(format!("it is a {} plugin, and only sandbox and issues plugins are taken", m.kind));
    }
    if !valid_id(&m.id) {
        return Err(format!(
            "its id {:?} won't do: 2 to 32 lowercase letters and digits, starting with a letter, and not a built-in provider's",
            m.id
        ));
    }
    if m.name.trim().is_empty() || m.name.len() > 40 {
        return Err("its name must be 1 to 40 characters".into());
    }
    if m.run.is_empty() || m.run[0].trim().is_empty() {
        return Err("its run line is empty".into());
    }
    if m.kind == ISSUES {
        return check_tracker(m);
    }
    if m.image.trim().is_empty() {
        return Err("it names no image".into());
    }
    let size_ok = |s: &str| !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if m.sizes.is_empty() || m.sizes.iter().any(|s| !size_ok(&s.id) || s.vcpu == 0 || s.memory_gb == 0) {
        return Err("its sizes must each have an id, vcpu and memoryGb".into());
    }
    if let Some(d) = &m.default_size {
        if !m.sizes.iter().any(|s| &s.id == d) {
            return Err(format!("its default size {d} isn't among its sizes"));
        }
    }
    if m.key_url.as_deref().is_some_and(|u| !u.starts_with("https://")) {
        return Err("its keyUrl must be an https address".into());
    }
    Ok(())
}

/// The rules a tracker's manifest has of its own.
fn check_tracker(m: &Manifest) -> Result<(), String> {
    if TRACKERS.contains(&m.id.as_str()) {
        return Err(format!("its id {:?} is a tracker Dray builds in", m.id));
    }
    if m.fields.is_empty() {
        return Err("it names no fields, so there is nothing to sign in with".into());
    }
    let id_ok = |s: &str| (1..=32).contains(&s.len()) && s.as_bytes()[0].is_ascii_lowercase() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    for (i, f) in m.fields.iter().enumerate() {
        if !id_ok(&f.id) {
            return Err(format!("its field id {:?} must be 1 to 32 letters, digits or _, starting with a lowercase letter", f.id));
        }
        if m.fields[..i].iter().any(|seen| seen.id == f.id) {
            return Err(format!("two of its fields are named {}", f.id));
        }
        if f.label.trim().is_empty() || f.label.len() > 60 {
            return Err(format!("its field {} needs a label of 1 to 60 characters", f.id));
        }
        let Some(url) = &f.url else { continue };
        let mut names = Vec::new();
        let mut rest = url.as_str();
        while let Some((_, after)) = rest.split_once('{') {
            let Some((name, tail)) = after.split_once('}') else { return Err(format!("the url of its field {} has an open {{", f.id)) };
            names.push(name);
            rest = tail;
        }
        if let Some(name) = names.iter().find(|n| !m.fields.iter().any(|o| o.id == **n && o.id != f.id && !o.secret)) {
            return Err(format!("the url of its field {} names {{{name}}}, which isn't another field that is shown", f.id));
        }
        if !url.starts_with("https://") && !names.first().is_some_and(|n| url.starts_with(&format!("{{{n}}}"))) {
            return Err(format!("the url of its field {} must be an https address, or start with a field holding one", f.id));
        }
    }
    if let Some(s) = m.scopes.iter().find(|s| !["assigned", "created", "all"].contains(&s.as_str())) {
        return Err(format!("its scope {s:?} isn't assigned, created or all"));
    }
    if m.icon.as_deref().is_some_and(|i| i.starts_with('/') || i.split('/').any(|p| p == "..") || !(i.ends_with(".svg") || i.ends_with(".png"))) {
        return Err("its icon must be an .svg or .png file in its folder".into());
    }
    Ok(())
}

/// Installs the plugin in `source`, a folder on this machine or a git URL,
/// replacing one installed under the same id. Answers what was installed.
pub async fn add(source: &str) -> Result<SandboxPlugin, String> {
    let source = source.trim();
    let root = root().await?;
    tokio::fs::create_dir_all(&root).await.map_err(|e| e.to_string())?;
    let staging = root.join(format!("{ADDING}{}", uuid::Uuid::new_v4().simple()));
    let listing = match market_source(source) {
        Some((name, commit)) => {
            let l = super::market::listing(name).await.map_err(|e| format!("Couldn't add the plugin: {e}."))?;
            if commit.is_some_and(|c| !c.eq_ignore_ascii_case(&l.commit)) {
                return Err(format!("{}'s listing moved to another commit since you looked. Look again before installing it.", l.title));
            }
            Some(l)
        }
        None => None,
    };
    let fetched = match &listing {
        Some(l) => super::market::fetch(l, &staging).await,
        None => fetch(source, &staging).await,
    };
    let installed = async {
        fetched?;
        let _ = tokio::fs::remove_file(staging.join(LISTED)).await;
        let manifest = read(&staging).await?;
        if let Some(l) = &listing {
            if manifest.id != l.name {
                return Err(format!("its manifest's id is {}, not {}", manifest.id, l.name));
            }
            let maker = Maker { author: l.author.clone(), source: Some(l.source()) };
            let pin = json!({ "name": l.name, "repo": l.repo, "commit": l.commit, "maker": maker });
            tokio::fs::write(staging.join(LISTED), pin.to_string()).await.map_err(|e| e.to_string())?;
        } else if let Some(maker) = dray_proto::plugin_source_is_git(source).then(|| git_maker(source)).flatten() {
            tokio::fs::write(staging.join(LISTED), json!({ "maker": maker }).to_string()).await.map_err(|e| e.to_string())?;
        }
        let program = &manifest.run[0];
        if program.contains('/') && !staging.join(program).is_file() {
            return Err(format!("its run line names {program}, which isn't in the folder"));
        }
        if let Some(held) = find_any(&manifest.id).filter(|a| a.manifest.kind != manifest.kind) {
            return Err(format!("{} already names an installed {} plugin. `dray plugin rm {}` first", held.id, held.manifest.kind, held.id));
        }
        let at = root.join(&manifest.id);
        let from = staging.clone();
        let kept = tokio::task::spawn_blocking(move || swap_in(&from, &at)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        Ok((manifest.id, kept))
    }
    .await;
    let kept = matches!(installed, Ok((_, true)));
    tokio::spawn(async move {
        if kept {
            tokio::time::sleep(REPLACED_KEPT).await;
        }
        let _ = tokio::fs::remove_dir_all(&staging).await;
    });
    let (id, _) = installed.map_err(|e| format!("Couldn't add the plugin: {e}."))?;
    reload().await;
    let added = find_any(&id).ok_or_else(|| "The plugin was copied but didn't load.".to_string())?;
    // Its kind alone: `check` takes only known kinds, and the id is the
    // reader's to name, so it never leaves the machine.
    crate::analytics::track("feature_used", json!({ "feature": "plugin_added", "kind": added.manifest.kind }));
    Ok(SandboxPlugin::from(added))
}

/// What a version's folder is named while it is fetched, and again once it is
/// replaced, for as long as it is kept.
const ADDING: &str = ".adding-";
/// Longer than any call: one that began on the old version ends on it.
const REPLACED_KEPT: Duration = Duration::from_secs(15 * 60);

/// Moves `from` to `at`, what was there aside until it has. Deleting that
/// first loses the plugin when a call still running writes to its cache: the
/// folder comes back, and nothing can be renamed onto it.
///
/// Answers whether the old version is now at `from`, kept for the calls that
/// began on it: a program that has only just started still looks for its own
/// files by path, so it needs a folder there throughout.
fn swap_in(from: &Path, at: &Path) -> std::io::Result<bool> {
    // A call already out can still write to the cache folder it was given.
    for kept in std::fs::read_dir(at.join(CACHE)).into_iter().flatten().flatten() {
        if kept.path().is_dir() {
            let _ = std::fs::create_dir_all(from.join(CACHE).join(kept.file_name()));
        }
    }
    if exchange(from, at).is_ok() {
        return Ok(true);
    }
    let aside = at.with_file_name(format!(".old-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&aside)?;
    let mut moved = Ok(());
    // Again, since that call can make the folder between the two renames.
    for n in 0..20 {
        if at.exists() {
            moved = std::fs::rename(at, aside.join(n.to_string()));
            if moved.is_err() {
                break;
            }
        }
        moved = std::fs::rename(from, at);
        if moved.is_ok() {
            break;
        }
    }
    let first = aside.join("0");
    if moved.is_err() && first.exists() {
        let _ = std::fs::rename(at, aside.join("last"));
        // Left where it is rather than deleted, being the only copy.
        std::fs::rename(&first, at)?;
    }
    discard(&aside);
    moved.map(|()| false)
}

/// Trades two folders' places in one step.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let [a, b] = [a, b].map(|p| std::ffi::CString::new(p.as_os_str().as_bytes()));
    let (a, b) = (a?, b?);
    #[cfg(target_os = "linux")]
    let done = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) == 0 };
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) == 0 };
    if done { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn exchange(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Deletes what a server that has since stopped had fetched or replaced, bar
/// one another server may be fetching now.
async fn clear_replaced() {
    let Ok(root) = root().await else { return };
    let Ok(mut dir) = tokio::fs::read_dir(&root).await else { return };
    while let Ok(Some(entry)) = dir.next_entry().await {
        let age = entry.metadata().await.ok().and_then(|m| m.modified().ok()?.elapsed().ok());
        if entry.file_name().to_string_lossy().starts_with(ADDING) && age.is_some_and(|a| a > REPLACED_KEPT) {
            let _ = tokio::fs::remove_dir_all(entry.path()).await;
        }
    }
}

/// Deletes a folder moved aside. Again, since a call's write already on its way
/// as the folder moved can land in it mid-delete.
fn discard(aside: &Path) {
    for _ in 0..3 {
        if std::fs::remove_dir_all(aside).is_ok() {
            return;
        }
    }
}

/// A marketplace listing's name, `name` or `name@<sha>`: the shape left once a
/// git URL and an absolute path are ruled out.
fn market_source(source: &str) -> Option<(&str, Option<&str>)> {
    if dray_proto::plugin_source_is_git(source) || Path::new(source).is_absolute() {
        return None;
    }
    super::market::split_source(source)
}

/// A git URL is cloned shallow and an absolute path copied whole.
async fn fetch(source: &str, to: &Path) -> Result<(), String> {
    if dray_proto::plugin_source_is_git(source) {
        let out = tokio::process::Command::new("git")
            .args(["clone", "--depth", "1", "--quiet", "--", source])
            .arg(to)
            .output()
            .await
            .map_err(|e| format!("git didn't run: {e}"))?;
        if !out.status.success() {
            return Err(format!("git couldn't clone {source}: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let _ = tokio::fs::remove_dir_all(to.join(".git")).await;
        return Ok(());
    }
    let from = PathBuf::from(source);
    if !from.is_absolute() {
        return Err(format!("{source} is neither a folder, a git URL nor a marketplace name"));
    }
    if !from.join(MANIFEST).is_file() {
        return Err(format!("{source} holds no {MANIFEST}"));
    }
    let to = to.to_path_buf();
    tokio::task::spawn_blocking(move || copy_dir(&from, &to)).await.map_err(|e| e.to_string())?
}

/// Where a tracker keeps what it would otherwise read again on every run.
/// Dray makes it, and empties it when the account changes.
pub const CACHE: &str = ".cache";

/// Copies a folder, its executable bits kept and `.git`, `node_modules` and
/// a tracker's cache left.
pub(super) fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == ".git" || name == "node_modules" || name == CACHE {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &to.join(&name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Takes plugin `id` out. A connected account on it is refused, since its
/// machines would be left with nothing that can reach them.
pub async fn remove(id: &str, connected: bool) -> Result<(), String> {
    let a = find_any(id).ok_or_else(|| format!("No plugin {id} is installed."))?;
    if connected && a.tracker() {
        return Err(format!("{} is still connected. `dray issue disconnect {id}` first.", a.label));
    }
    if connected {
        return Err(format!("{} is still connected. `dray sandbox disconnect {id}` first.", a.label));
    }
    // Aside first, as `swap_in` does: a call still running can put its cache
    // back mid-delete, which left half a plugin installed.
    let aside = a.dir.with_file_name(format!(".old-{}", uuid::Uuid::new_v4().simple()));
    tokio::fs::rename(&a.dir, &aside).await.map_err(|e| format!("Couldn't remove {}: {e}", a.dir.display()))?;
    let _ = tokio::task::spawn_blocking(move || discard(&aside)).await;
    reload().await;
    Ok(())
}

fn plugin(id: &'static str) -> Result<&'static Plugin, Refusal> {
    find(id).ok_or_else(|| Refusal::new(id, "isn't installed on this server. `dray plugin add` installs it."))
}

/// Runs one command and reads its answer. The key rides stdin, never argv
/// or the environment, so no process listing shows it.
pub async fn call(id: &'static str, key: &str, command: &str, args: Value, wait: Duration) -> Result<Value, Refusal> {
    let a = plugin(id)?;
    let who = a.label;
    let request = json!({ "protocol": PROTOCOL, "command": command, "key": key, "args": args });
    // Boxed: a base build's own future is deep enough to need the room.
    match Box::pin(run(a, &request, wait, usize::MAX)).await {
        Ok(out) => answer(who, key, &out.stdout, &out.stderr),
        Err(Stopped::Start(e)) => Err(Refusal::new(who, &format!("plugin didn't start: {e}"))),
        Err(Stopped::Failed(e)) => Err(Refusal::new(who, &format!("plugin failed: {e}"))),
        Err(Stopped::Late | Stopped::TooMuch) => {
            Err(Refusal { unreached: true, ..Refusal::new(who, &format!("plugin didn't answer {command} in time.")) })
        }
    }
}

/// What a plugin's process printed.
pub struct Printed {
    pub stdout: String,
    pub stderr: String,
}

/// Why a plugin's process gave no output to read.
#[derive(Debug)]
pub enum Stopped {
    Start(String),
    Failed(String),
    Late,
    /// More on stdout than the caller takes.
    TooMuch,
}

/// Runs plugin `a` once with `request` as its stdin line, reading at most
/// `cap` bytes of stdout. A capped run is a tracker's, and gets a process
/// group of its own, so giving up on one stops what it started too.
pub async fn run(a: &Plugin, request: &Value, wait: Duration, cap: usize) -> Result<Printed, Stopped> {
    use tokio::io::AsyncReadExt;
    let program = &a.manifest.run[0];
    let program = if program.contains('/') { a.dir.join(program) } else { PathBuf::from(program) };
    let mut command = tokio::process::Command::new(&program);
    command
        .args(&a.manifest.run[1..])
        .current_dir(&a.dir)
        .env("PATH", crate::binpath::child_path(crate::binpath::resolved_bin_dirs()))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let grouped = cap != usize::MAX;
    #[cfg(unix)]
    if grouped {
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|e| Stopped::Start(e.to_string()))?;
    let pid = child.id();
    // Written beside the reads and under the same deadline: a plugin that
    // logs before reading a large request, or never reads it, can't hang us.
    let stdin = child.stdin.take();
    let line = format!("{request}\n");
    let write = async move {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(line.as_bytes()).await;
        }
    };
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(Stopped::Failed("it has no output".into()));
    };
    let read = async move {
        let mut out = Vec::new();
        let limit = (cap as u64).saturating_add(1);
        match (&mut stdout).take(limit).read_to_end(&mut out).await {
            // Ends the run at once: a program still printing never exits.
            Ok(_) if out.len() > cap => Err(Stopped::TooMuch),
            Ok(_) => Ok(out),
            Err(e) => Err(Stopped::Failed(e.to_string())),
        }
    };
    // Its last words are all that is kept, so a chatty one costs no memory.
    let log = async move {
        let (mut kept, mut buf) = (Vec::new(), vec![0u8; 8192]);
        while let Ok(n @ 1..) = stderr.read(&mut buf).await {
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > 64 * 1024 {
                kept.drain(..kept.len() - 32 * 1024);
            }
        }
        Ok(kept)
    };
    let run = async {
        let exit = async { child.wait().await.map_err(|e| Stopped::Failed(e.to_string())) };
        tokio::try_join!(async { write.await; Ok(()) }, read, log, exit)
    };
    let ended = match tokio::time::timeout(wait, run).await {
        Err(_) => Err(Stopped::Late),
        Ok(Err(e)) => Err(e),
        Ok(Ok((_, out, log, _))) => {
            Ok(Printed { stdout: String::from_utf8_lossy(&out).into_owned(), stderr: String::from_utf8_lossy(&log).into_owned() })
        }
    };
    if ended.is_err() && grouped {
        stop_group(pid).await;
    }
    ended
}

async fn stop_group(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
    }
    #[cfg(windows)]
    let _ = tokio::task::spawn_blocking(move || crate::platform::kill_tree(pid)).await;
}

/// The last JSON object a plugin printed.
pub fn last_json(stdout: &str) -> Option<Value> {
    let line = stdout.lines().rev().map(str::trim).find(|l| l.starts_with('{'))?;
    serde_json::from_str(line).ok()
}

/// A plugin's last words on stderr, short enough to show.
pub fn last_words(stderr: &str) -> String {
    stderr.trim().chars().rev().take(300).collect::<Vec<_>>().into_iter().rev().collect()
}

/// The last JSON line a plugin printed, as a value or a refusal.
fn answer(who: &'static str, key: &str, stdout: &str, stderr: &str) -> Result<Value, Refusal> {
    let parsed = last_json(stdout);
    if let Some(ok) = parsed.as_ref().and_then(|v| v.get("ok")) {
        return Ok(ok.clone());
    }
    if let Some(error) = parsed.as_ref().and_then(|v| v.get("error")) {
        let code = error.get("code").and_then(Value::as_str).unwrap_or_default().to_string();
        let said = error.get("message").and_then(Value::as_str).unwrap_or("refused.");
        let unreached = code == "unreachable";
        return Err(Refusal { code, unreached, ..Refusal::new(who, &redact(said, key)) });
    }
    // Its own words, short, and never the key even where it echoed it.
    let tail = last_words(stderr);
    let said = if tail.is_empty() { "plugin answered nothing Dray reads.".to_string() } else { format!("plugin answered nothing Dray reads: {tail}") };
    Err(Refusal::new(who, &redact(&said, key)))
}

pub fn redact(text: &str, key: &str) -> String {
    if key.len() < 6 {
        return text.to_string();
    }
    text.replace(key, "[key]")
}

// What [`super::sandbox::Conn`] calls, as each provider module answers it.

pub async fn verify(id: &'static str, key: &str) -> Result<(Option<String>, Option<String>), (ConnectFailure, String)> {
    let who = call(id, key, "whoami", json!({}), READ).await.map_err(|r| {
        let why = match r.code.as_str() {
            _ if r.unreached => ConnectFailure::Unreachable,
            "bad_key" => ConnectFailure::Rejected,
            "no_access" => ConnectFailure::NoAccess,
            _ => ConnectFailure::Other,
        };
        let said = match r.code.as_str() {
            "bad_key" => format!("{} didn't accept that key.", r.who),
            "no_access" => format!("{} {r}", super::CANT_LIST),
            _ => r.to_string(),
        };
        (why, said)
    })?;
    let field = |name: &str| who.get(name).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    Ok((field("login"), field("org")))
}

pub async fn allowed_sizes(id: &'static str, key: &str) -> Vec<&'static str> {
    let Ok(a) = plugin(id) else { return Vec::new() };
    let all: Vec<&'static str> = a.sizes.iter().map(|(s, ..)| *s).collect();
    if !a.has("sizes") {
        return all;
    }
    match call(id, key, "sizes", json!({}), READ).await {
        Ok(Value::Array(named)) => all.into_iter().filter(|s| named.iter().any(|n| n.as_str() == Some(s))).collect(),
        _ => all,
    }
}

fn source(from: Source<'_>) -> Value {
    match from {
        Source::Image(image) => json!({ "image": image }),
        Source::Snapshot(name) => json!({ "snapshot": name }),
    }
}

fn id_of(answer: &Value, who: &'static str) -> Result<String, Refusal> {
    answer.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| Refusal::new(who, "plugin answered no id."))
}

pub async fn create(id: &'static str, key: &str, _once: &str, from: Source<'_>, name: &str, size: &str, _files: &[(&str, &str)]) -> Result<String, Refusal> {
    let made = call(id, key, "create", json!({ "name": name, "size": size, "from": source(from) }), CHANGE).await?;
    id_of(&made, plugin(id)?.label)
}

pub fn state_of(id: &str, answer: &Value) -> Sandbox {
    let state = match answer.get("state").and_then(Value::as_str).unwrap_or_default() {
        "running" => State::Running,
        "starting" => State::Starting,
        "stopped" => State::Stopped,
        "gone" => State::Gone,
        _ => State::Failed,
    };
    Sandbox { id: id.to_string(), state }
}

pub async fn get(id: &'static str, key: &str, box_id: &str) -> Result<Sandbox, Refusal> {
    let got = call(id, key, "get", json!({ "id": box_id }), READ).await?;
    Ok(state_of(box_id, &got))
}

/// Turns Remote access on on the box's own server and reads back its relay
/// address, for a plugin whose provider has no public port. The server is
/// started first where nothing has started it (a stop that dropped memory),
/// and the address waited for, since a first attach orders a certificate.
const TUNNEL_SH: &str = r#"export PATH="$HOME/.local/bin:$PATH"
f="$HOME/.config/dray/claude.env"; [ -f "$f" ] && { set -a; . "$f"; set +a; }
dray server status >/dev/null 2>&1 || "$HOME/.local/bin/dray-cloud" boot >/dev/null 2>&1 </dev/null
for _ in $(seq 60); do dray server status >/dev/null 2>&1 && break; sleep 1; done
dray server tunnel on >/dev/null 2>&1
for _ in $(seq 170); do
  u=$(cat "$HOME/.dray/tunnel-url" 2>/dev/null)
  [ -n "$u" ] && { printf '%s\n' "$u"; exit 0; }
  sleep 1
done
exit 1"#;

pub async fn host(id: &'static str, key: &str, box_id: &str) -> Result<String, Refusal> {
    let a = plugin(id)?;
    if a.has("port") {
        let shared = call(id, key, "port", json!({ "id": box_id, "port": sandbox::PORT }), CHANGE).await?;
        return shared.get("url").and_then(Value::as_str).map(str::to_string).ok_or_else(|| Refusal::new(a.label, "plugin answered no url."));
    }
    let ran = exec(id, key, box_id, TUNNEL_SH, &json!({}), 240).await?;
    let url = ran.stdout.trim().to_string();
    if ran.exit != 0 || !(url.starts_with("http") || url.starts_with("ws")) {
        return Err(Refusal::new(a.label, "box's server didn't come up on Dray's relay."));
    }
    Ok(url)
}

pub async fn stop(id: &'static str, key: &str, box_id: &str) -> Result<(), Refusal> {
    call(id, key, "stop", json!({ "id": box_id }), CHANGE).await.map(drop)
}

pub async fn resume(id: &'static str, key: &str, box_id: &str) -> Result<(), Refusal> {
    call(id, key, "resume", json!({ "id": box_id }), CHANGE).await.map(drop)
}

pub async fn resize(id: &'static str, key: &str, box_id: &str, size: &str) -> Result<(), Refusal> {
    let a = plugin(id)?;
    if !a.has("resize") {
        return Err(Refusal { code: sandbox::NO_RESIZE.into(), ..Refusal::new(a.label, "can't change a box's size.") });
    }
    call(id, key, "resize", json!({ "id": box_id, "size": size }), CHANGE).await.map(drop)
}

pub async fn delete(id: &'static str, key: &str, box_id: &str) -> Result<(), Refusal> {
    call(id, key, "delete", json!({ "id": box_id }), CHANGE).await.map(drop)
}

/// `script` through `bash -l` as the box's user; the plugin is given `wait`
/// seconds for the script and a minute more for itself.
pub async fn exec(id: &'static str, key: &str, box_id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
    let args = json!({ "id": box_id, "script": script, "env": env, "timeout": wait });
    let ran = call(id, key, "exec", args, Duration::from_secs(wait + 60)).await?;
    Ok(Ran {
        exit: ran.get("exit").and_then(Value::as_i64).unwrap_or(-1),
        stdout: ran.get("stdout").and_then(Value::as_str).unwrap_or_default().to_string(),
    })
}

/// Detached, its output nowhere, so a provider whose exec waits on every
/// open stdout returns at once.
const DETACH_SH: &str = r#"if command -v setsid >/dev/null; then (setsid bash -l -c "$DRAY_DETACHED" </dev/null >/dev/null 2>&1 &)
else (nohup bash -l -c "$DRAY_DETACHED" </dev/null >/dev/null 2>&1 &); fi; true"#;

pub async fn exec_detached(id: &'static str, key: &str, box_id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
    if plugin(id)?.has("exec_detached") {
        let args = json!({ "id": box_id, "script": command, "env": env });
        return call(id, key, "exec_detached", args, CHANGE).await.map(drop);
    }
    let mut env = env.as_object().cloned().unwrap_or_default();
    env.insert("DRAY_DETACHED".into(), command.into());
    exec(id, key, box_id, DETACH_SH, &Value::Object(env), 60).await.map(drop)
}

pub async fn put_file(id: &'static str, key: &str, box_id: &str, path: &str, text: &str) -> Result<Ran, Refusal> {
    if plugin(id)?.has("write_file") {
        call(id, key, "write_file", json!({ "id": box_id, "path": path, "text": text }), CHANGE).await?;
        return Ok(Ran { exit: 0, stdout: String::new() });
    }
    exec(id, key, box_id, sandbox::PUT_SH, &json!({ "DRAY_PATH": path, "DRAY_TEXT": text }), 60).await
}

pub async fn fork(id: &'static str, key: &str, _once: &str, source: &str, size: &str) -> Result<String, Refusal> {
    let a = plugin(id)?;
    if !a.has("fork") {
        return Err(Refusal { code: "unsupported".into(), ..Refusal::new(a.label, "can't copy a box.") });
    }
    let made = call(id, key, "fork", json!({ "id": source, "size": size }), CHANGE).await?;
    id_of(&made, a.label)
}

pub async fn save_snapshot(id: &'static str, key: &str, box_id: &str, name: &str) -> Result<bool, Refusal> {
    if !plugin(id)?.has("snapshot") {
        return Ok(false);
    }
    call(id, key, "snapshot_save", json!({ "id": box_id, "name": name }), CHANGE).await.map(|_| true)
}

pub async fn snapshot_state(id: &'static str, key: &str, name: &str) -> Result<Snap, Refusal> {
    if !plugin(id)?.has("snapshot") {
        return Ok(Snap::Missing);
    }
    let got = call(id, key, "snapshot_get", json!({ "name": name }), READ).await?;
    Ok(match got.get("state").and_then(Value::as_str).unwrap_or_default() {
        "ready" => Snap::Ready,
        "saving" => Snap::Saving,
        "missing" => Snap::Missing,
        _ => Snap::Failed(got.get("error").and_then(Value::as_str).unwrap_or("The snapshot failed.").to_string()),
    })
}

pub async fn delete_snapshot(id: &'static str, key: &str, name: &str) -> Result<(), Refusal> {
    if !plugin(id)?.has("snapshot") {
        return Ok(());
    }
    call(id, key, "snapshot_delete", json!({ "name": name }), CHANGE).await.map(drop)
}

pub async fn keeps_snapshots(id: &'static str, _key: &str) -> bool {
    find(id).is_some_and(|a| a.has("snapshot"))
}

pub async fn keep_awake(id: &'static str, key: &str, box_id: &str) -> Result<(), Refusal> {
    if !plugin(id)?.has("keep_awake") {
        return Ok(());
    }
    call(id, key, "keep_awake", json!({ "id": box_id }), READ).await.map(drop)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn a_git_address_names_its_owner_and_page_and_never_a_sign_in() {
        for source in [
            "https://github.com/acme/dray-plugin-jira",
            "https://github.com/acme/dray-plugin-jira.git",
            "https://ada:secret@github.com/acme/dray-plugin-jira.git",
            "git@github.com:acme/dray-plugin-jira.git",
            "ssh://git@github.com:22/acme/dray-plugin-jira.git",
        ] {
            let page = "https://github.com/acme/dray-plugin-jira".to_string();
            assert_eq!(git_maker(source), Some(Maker { author: "acme".into(), source: Some(page) }), "{source}");
        }
        assert_eq!(git_maker("https://gitlab.com/acme/tools/jira").unwrap().author, "acme/tools");
        for source in ["/srv/plugins/jira.git", "file:///srv/acme/jira.git", "https://github.com/jira", "https://a:b/c@github.com/acme/jira"] {
            assert_eq!(git_maker(source), None, "{source}");
        }
    }

    pub fn manifest(id: &str) -> Manifest {
        Manifest {
            protocol: PROTOCOL,
            kind: "sandbox".into(),
            id: id.into(),
            name: "Fake".into(),
            run: vec!["bash".into(), "plugin.sh".into()],
            image: "stock".into(),
            sizes: vec![
                ManifestSize { id: "small".into(), vcpu: 2, memory_gb: 4 },
                ManifestSize { id: "big".into(), vcpu: 8, memory_gb: 16 },
            ],
            default_size: Some("small".into()),
            key_url: None,
            commands: vec![],
            version: None,
            author: None,
            fields: vec![],
            scopes: vec![],
            icon: None,
        }
    }

    /// A folder holding `id`'s plugin, whose program answers `says`.
    fn written(root: &Path, id: &str, says: &str) -> PathBuf {
        let at = root.join(id);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(MANIFEST), json!({ "protocol": PROTOCOL, "id": id, "name": id, "image": "stock", "run": ["bash", "plugin.sh"], "sizes": [{ "id": "small", "vcpu": 2, "memoryGb": 4 }] }).to_string()).unwrap();
        std::fs::write(at.join("plugin.sh"), format!("echo {says}")).unwrap();
        at
    }

    /// A program finds its own files by path a moment after it starts, so the
    /// path has to hold one version or the other throughout.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_plugins_folder_is_there_all_through_an_update() {
        let root = std::env::temp_dir().join(format!("dray-plugins-{}", uuid::Uuid::new_v4().simple()));
        let at = written(&root, "fakesteady", "old");
        std::fs::create_dir_all(at.join(CACHE).join("mine")).unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let looking = std::thread::spawn({
            let (stop, at) = (stop.clone(), at.clone());
            move || {
                let mut gone = 0;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    gone += usize::from(std::fs::metadata(at.join("plugin.sh")).is_err()) + usize::from(std::fs::metadata(at.join(CACHE).join("mine")).is_err());
                }
                gone
            }
        });
        for n in 0..300 {
            let new = written(&root.join(format!("staged{n}")), "fakesteady", "new");
            assert!(swap_in(&new, &at).unwrap());
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let gone = looking.join().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(gone, 0);
    }

    #[test]
    fn ids_never_clash_with_marks_or_built_ins() {
        assert!(valid_id("cubicle"));
        assert!(valid_id("daytona2"));
        for bad in ["boat", "e2b", "cloud", "here", "Cubicle", "cu-bicle", "cu:b", "2cool", "c", &"a".repeat(33)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_manifest_is_checked_before_it_loads() {
        assert!(check(&manifest("fake")).is_ok());
        let mut m = manifest("fake");
        m.protocol = 2;
        assert!(check(&m).unwrap_err().contains("protocol 2"));
        let mut m = manifest("fake");
        m.kind = "calendar".into();
        assert!(check(&m).is_err());
        let mut m = manifest("fake");
        m.default_size = Some("huge".into());
        assert!(check(&m).is_err());
        let mut m = manifest("fake");
        m.key_url = Some("http://x".into());
        assert!(check(&m).is_err());
        let mut m = manifest("fake");
        m.commands = vec!["snapshot".into(), "teleport".into()];
        assert!(check(&m).is_ok(), "a command from a newer Dray is ignored, not refused");
    }

    #[test]
    fn a_trackers_manifest_has_rules_of_its_own() {
        let ok = || serde_json::from_str::<Manifest>(include_str!("../issues/fake_tracker/plugin.json")).unwrap();
        assert!(check(&ok()).is_ok(), "no image or size is asked of a tracker");
        let refused = |edit: &dyn Fn(&mut Manifest), says: &str| {
            let mut m = ok();
            edit(&mut m);
            let e = check(&m).unwrap_err();
            assert!(e.contains(says), "{e}");
        };
        refused(&|m| m.id = "linear".into(), "builds in");
        refused(&|m| m.fields.clear(), "no fields");
        refused(&|m| m.fields[1].id = "token".into(), "two of its fields");
        refused(&|m| m.fields[1].id = "The mode".into(), "must be 1 to 32");
        refused(&|m| m.fields[0].url = Some("http://x.dev".into()), "https");
        refused(&|m| m.fields[0].url = Some("https://x.dev/{nope}".into()), "{nope}");
        refused(&|m| m.fields[1].url = Some("https://x.dev/{token}".into()), "{token}");
        refused(&|m| m.scopes = vec!["mine".into()], "mine");
        refused(&|m| m.icon = Some("../x.svg".into()), "icon");
        let mut m = ok();
        m.fields[0].url = Some("{mode}/keys?a={mode}".into());
        assert!(check(&m).is_ok());
    }

    /// The fake plugin, installed in a temp folder under `id` with `commands`
    /// declared. The folder is the plugin's, its boxes under `state`.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fake(id: &str, commands: &[&str]) -> (Provider, Scratch) {
        let dir = std::env::temp_dir().join(format!("dray-plugin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = manifest(id);
        m.run = vec!["python3".into(), "plugin.py".into()];
        m.commands = commands.iter().map(|c| c.to_string()).collect();
        std::fs::write(dir.join("plugin.py"), include_str!("fake_plugin.py")).unwrap();
        std::fs::write(dir.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        (pin(m, dir.clone()), Scratch(dir))
    }

    fn home(dir: &Scratch, id: &str) -> PathBuf {
        dir.0.join("state/boxes").join(id).join("home")
    }

    /// A plugin answers the seam as a built-in provider does: the calls
    /// `every_provider_answers_the_seam` makes of each, through the process.
    #[tokio::test]
    async fn a_full_plugin_answers_the_seam() {
        use super::super::sandbox::{Account, Conn};
        let (p, dir) = fake("fakefull", &["sizes", "write_file", "port", "fork", "snapshot", "resize", "keep_awake"]);
        let c = Conn { account: Account::first(p), key: "fake-key".into() };
        let bad = Conn { account: Account::first(p), key: "wrong-key-123".into() };
        let refused = bad.verify().await.unwrap_err();
        assert_eq!(refused.0, ConnectFailure::Rejected);
        assert!(!refused.1.contains("wrong-key-123"), "{}", refused.1);
        let who = c.verify().await.unwrap();
        assert_eq!((who.login.as_deref(), who.org.as_deref()), (Some("fake@dray.test"), Some("fake-org")));
        assert_eq!(c.allowed_sizes().await, vec!["small", "big"]);
        assert_eq!((p.default_size(), p.rank("big")), ("small", Some(1)));
        assert_eq!(p.size_by_spec("8cpu-16gb"), Ok("big"));

        let id = c.create("once", Source::Image("stock"), "o/r task", "small", &[]).await.unwrap();
        assert!(p.valid_id(&id), "{id}");
        assert!(c.get(&id).await.unwrap().running());
        assert_eq!(c.host(&id).await.unwrap(), format!("https://{id}-7317.fake.test"));
        let text = "it's \"$HOME\"\nand on";
        c.put_file(&id, "notes/x.txt", text).await.unwrap();
        let read = c.exec(&id, "cat \"$HOME/notes/x.txt\"", &json!({}), 30).await.unwrap();
        assert_eq!((read.exit, read.stdout.as_str()), (0, text));
        let env = c.exec(&id, "printf %s \"$A\"; exit 3", &json!({ "A": "a 'b' $c" }), 30).await.unwrap();
        assert_eq!((env.exit, env.stdout.as_str()), (3, "a 'b' $c"));

        c.keep_awake(&id).await.unwrap();
        c.stop(&id).await.unwrap();
        assert!(c.get(&id).await.unwrap().stopped());
        c.resume(&id).await.unwrap();
        c.wait_running(&id, Duration::from_secs(10)).await.unwrap();
        c.resize(&id, "big").await.unwrap();

        let name = p.snapshot_name("o/r", "1a2b3c4d");
        assert!(name.len() <= 63 && name.starts_with("dray-base-o-r-"), "{name}");
        assert!(c.keeps_snapshots().await);
        assert!(c.save_snapshot(&id, &name).await.unwrap());
        assert_eq!(c.snapshot_state(&name).await.unwrap(), Snap::Ready);
        let copy = c.create("once", Source::Snapshot(&name), "o/r task", "small", &[]).await.unwrap();
        assert_eq!(std::fs::read_to_string(home(&dir, &copy).join("notes/x.txt")).unwrap(), text, "a snapshot carries the disk");
        let forked = c.fork("once", &copy, "small").await.unwrap();
        assert_eq!(std::fs::read_to_string(home(&dir, &forked).join("notes/x.txt")).unwrap(), text, "a fork carries the disk");
        c.delete_snapshot(&name).await.unwrap();
        c.delete_snapshot(&name).await.unwrap();
        assert_eq!(c.snapshot_state(&name).await.unwrap(), Snap::Missing);

        for i in [&id, &copy, &forked] {
            c.delete(i).await.unwrap();
            assert!(c.get(i).await.unwrap_err().not_found());
        }
        c.delete(&id).await.expect("a delete of one already gone is done");
    }

    /// One declaring no optional command still runs a box: files through
    /// exec, a detached command through exec, and it says what it can't do.
    #[tokio::test]
    async fn a_bare_plugin_falls_back_on_exec() {
        use super::super::sandbox::{Account, Conn};
        let (p, dir) = fake("fakebare", &[]);
        let c = Conn { account: Account::first(p), key: "fake-key".into() };
        assert!(!p.snapshots() && !p.forks());
        assert_eq!(c.allowed_sizes().await, vec!["small", "big"], "no sizes command: every size");
        let id = c.create("once", Source::Image("stock"), "o/r task", "small", &[]).await.unwrap();
        let text = "it's \"$HOME\"\nand on";
        c.put_file(&id, ".dray/serve-token", text).await.unwrap();
        let token = home(&dir, &id).join(".dray/serve-token");
        assert_eq!(std::fs::read_to_string(&token).unwrap(), text);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&token).unwrap().permissions().mode() & 0o777, 0o600, "owner-only");
        }
        c.exec_detached(&id, "printf done > \"$HOME/$OUT\"", &json!({ "OUT": "detached" })).await.unwrap();
        let mut landed = false;
        for _ in 0..50 {
            landed = std::fs::read_to_string(home(&dir, &id).join("detached")).is_ok_and(|s| s == "done");
            if landed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(landed, "a detached command runs");
        assert!(!c.keeps_snapshots().await);
        assert!(!c.save_snapshot(&id, "dray-base-o-r-1").await.unwrap(), "no snapshot: the base is kept stopped");
        assert_eq!(c.snapshot_state("dray-base-o-r-1").await.unwrap(), Snap::Missing);
        assert_eq!(c.fork("once", &id, "small").await.unwrap_err().code, "unsupported");
        assert_eq!(c.resize(&id, "big").await.unwrap_err().code, sandbox::NO_RESIZE);
        c.keep_awake(&id).await.expect("no keep_awake is nothing to do");
        c.delete(&id).await.unwrap();
    }

    #[test]
    fn an_plugins_mark_outlives_it() {
        let gone = Provider::named("gonetool").unwrap();
        assert_eq!(gone, Provider::Plugin("gonetool"));
        let (account, id) = super::super::sandbox::Account::of_byo("gonetool:b-1");
        assert_eq!((account.provider, id), (gone, "b-1"), "never read as Boat's");
        assert_eq!(serde_json::to_value(gone).unwrap(), "gonetool");
        assert_eq!(serde_json::from_value::<Provider>(json!("instabox")).unwrap(), Provider::Instabox);
        assert_eq!(gone.metric(), "plugin");
    }

    /// A program that fills both its output pipes before reading a large
    /// request still answers, and one that never answers is cut off on time.
    #[tokio::test]
    async fn a_call_never_waits_on_a_full_pipe() {
        let dir = Scratch(std::env::temp_dir().join(format!("dray-plugin-{}", uuid::Uuid::new_v4().simple())));
        std::fs::create_dir_all(&dir.0).unwrap();
        let mut m = manifest("fakepipe");
        m.run = vec!["bash".into(), "plugin.sh".into()];
        let script = "head -c 300000 /dev/zero | tr '\\0' x >&2\nhead -c 300000 /dev/zero | tr '\\0' y\necho\ncat >/dev/null\n[ \"$1\" = slow ] && sleep 30\necho '{\"ok\":{\"done\":true}}'\n";
        std::fs::write(dir.0.join("plugin.sh"), script).unwrap();
        pin(m, dir.0.clone());
        let big = "z".repeat(1 << 20);
        let calling = call("fakepipe", "k", "write_file", json!({ "text": big }), Duration::from_secs(20));
        let answered = tokio::time::timeout(Duration::from_secs(30), calling).await.expect("hung on a full pipe").unwrap();
        assert_eq!(answered["done"], true);

        let mut m = manifest("fakeslow");
        m.run = vec!["bash".into(), "plugin.sh".into(), "slow".into()];
        pin(m, dir.0.clone());
        let started = std::time::Instant::now();
        let e = call("fakeslow", "k", "get", json!({}), Duration::from_secs(2)).await.unwrap_err();
        assert!(e.unreached && started.elapsed() < Duration::from_secs(10), "{e}");
    }

    #[test]
    fn answers_read_back_and_never_carry_the_key() {
        let key = "cbk_secret_123";
        assert_eq!(answer("Fake", key, "log line\n{\"ok\":{\"id\":\"b1\"}}\n", "").unwrap()["id"], "b1");
        let e = answer("Fake", key, r#"{"error":{"code":"not_found","message":"no box b1"}}"#, "").unwrap_err();
        assert!(e.not_found());
        assert_eq!(e.to_string(), "Fake: no box b1");
        let e = answer("Fake", key, r#"{"error":{"code":"unreachable","message":"down"}}"#, "").unwrap_err();
        assert!(e.unreached);
        let e = answer("Fake", key, "", "boom: key cbk_secret_123 refused").unwrap_err();
        assert!(e.to_string().contains("boom") && !e.to_string().contains(key), "{e}");
    }
}
