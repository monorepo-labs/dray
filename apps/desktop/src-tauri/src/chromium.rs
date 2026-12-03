//! Getting Chromium onto disk after install, and knowing when it is there.
//!
//! The in-app browser is CEF, and the framework it loads is ~330MB unpacked.
//! Shipped in the bundle it would ride every download and every update, so the
//! bundle carries only the five helper apps (on Linux and Windows, nothing:
//! the app's own binary is the subprocess) and this fetches the framework a
//! few seconds after the window first opens, pinned to the crate's CEF
//! version. Same shape as the transcription models: `.part` + rename, size and
//! hash checked before anything is unpacked, progress as an event every few
//! megabytes.
//!
//! The framework is our own build, from `monorepo-labs/dray-cef`'s releases:
//! the official builds on `cef-builds.spotifycdn.com` (which the `cef` crate
//! builds against) leave H.264 and AAC out, so most video on the web, X's
//! included, would not play. Same version, same file names, same API; only
//! the codecs differ, so the crate's bindings load it as they would the
//! official one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::{fs, sync::Notify};
use ts_rs::TS;

/// The CEF version the `cef` crate in Cargo.toml binds. Framework and
/// bindings have to agree, so bumping the crate means building that version
/// in `dray-cef` and re-pinning [`ARM64`] and [`X64`] below from its release.
pub const VERSION: &str = "158.0.6";
const BUILD: &str = "158.0.6+g23f1736+chromium-158.0.8127.89";
/// `dray-cef`'s release of [`BUILD`], tagged with it.
const RELEASE: &str =
    "https://github.com/monorepo-labs/dray-cef/releases/download/158.0.6%2Bg23f1736%2Bchromium-158.0.8127.89";
/// The official builds, for the one platform `dray-cef` does not build yet:
/// Windows arm64 plays no H.264 or AAC.
#[cfg(windows)]
const CDN: &str = "https://cef-builds.spotifycdn.com";
#[cfg(target_os = "macos")]
pub const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
#[cfg(target_os = "macos")]
const LIBRARY: &str = "Chromium Embedded Framework";
/// Linux and Windows have no framework bundle: libcef wants its `.pak`s,
/// `icudtl.dat` and `locales/` in one directory, so the archive's `Release`
/// and `Resources` are unpacked together into this one.
#[cfg(not(target_os = "macos"))]
pub const FRAMEWORK: &str = "lib";
#[cfg(target_os = "linux")]
const LIBRARY: &str = "libcef.so";
#[cfg(windows)]
const LIBRARY: &str = "libcef.dll";

/// One minimal tarball per architecture. Size and hash are of the file as
/// downloaded and checked by hand against the `.sha256` beside it.
struct Tarball {
    /// [`RELEASE`], or the official CDN where `dray-cef` has no build.
    host: &'static str,
    platform: &'static str,
    size: u64,
    sha256: &'static str,
}

#[cfg(target_os = "macos")]
const ARM64: Tarball = Tarball {
    host: RELEASE,
    platform: "macosarm64",
    size: 141_563_023,
    sha256: "accd1571b5b1596dd31b2226fa68acf01a56f3a1e76b3edb27c654b579ab224e",
};

#[cfg(target_os = "macos")]
const X64: Tarball = Tarball {
    host: RELEASE,
    platform: "macosx64",
    size: 150_199_428,
    sha256: "13236d91219e60cbacaf58d1d4ec114c71da7fee2e15f177d9280b4a44146d21",
};

#[cfg(target_os = "linux")]
const ARM64: Tarball = Tarball {
    host: RELEASE,
    platform: "linuxarm64",
    size: 178_387_306,
    sha256: "5b791d7a6f715a404e89054a8515d31e197a00d94900bfc70077a93c494e29d3",
};

#[cfg(target_os = "linux")]
const X64: Tarball = Tarball {
    host: RELEASE,
    platform: "linux64",
    size: 171_727_702,
    sha256: "9ff3e1efb020fab2c9ad2e23dc1f8b3e09b2a8ec58070d770dc0dfbc480092cd",
};

#[cfg(windows)]
const ARM64: Tarball = Tarball {
    host: CDN,
    platform: "windowsarm64",
    size: 174_232_721,
    sha256: "d4d72a2e7a49f1937769c363e81f44fd9a5794bd1ad05fee778311198c0768b7",
};

#[cfg(windows)]
const X64: Tarball = Tarball {
    host: RELEASE,
    platform: "windows64",
    size: 181_926_203,
    sha256: "110edfa0558860cf15c1cd0eab6353c170a7cc9adac34b13a2662993d728dce8",
};

fn tarball() -> Option<&'static Tarball> {
    match std::env::consts::ARCH {
        "aarch64" => Some(&ARM64),
        "x86_64" => Some(&X64),
        _ => None,
    }
}

impl Tarball {
    /// The archive's top-level directory, which is also its file stem.
    fn root(&self) -> String {
        format!("cef_binary_{BUILD}_{}_minimal", self.platform)
    }

    fn name(&self) -> String {
        format!("{}.tar.bz2", self.root())
    }

    /// `+` is a space to an S3 front, so it goes over the wire encoded.
    fn url(&self) -> String {
        format!("{}/{}", self.host, self.name().replace('+', "%2B"))
    }
}

/// Where the download stands, for the settings row and the browser pane.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum ChromiumStatus {
    /// Not on disk and nothing fetching it: before the first attempt, or
    /// after Remove.
    Absent,
    Downloading { received: u64, total: u64 },
    /// The tarball is verified and being unpacked, ~10s.
    Extracting,
    #[serde(rename_all = "camelCase")]
    Ready { version: String, size_bytes: u64 },
    Failed { message: String },
}

static STATUS: Mutex<Option<ChromiumStatus>> = Mutex::new(None);
/// One download loop at a time; a second request wakes the one in backoff.
static RUNNING: AtomicBool = AtomicBool::new(false);
static WAKE: Notify = Notify::const_new();

pub fn status() -> ChromiumStatus {
    STATUS.lock().unwrap().clone().unwrap_or(ChromiumStatus::Absent)
}

fn set(app: &AppHandle, status: ChromiumStatus) {
    *STATUS.lock().unwrap() = Some(status.clone());
    let _ = app.emit("chromium_status", status);
}

/// `~/.dray/cef/` (`cef-dev/` under `tauri dev`, `~/.dray-dev/cef` on
/// Linux and Windows), one version directory at a time. `DRAY_HOME` does not move it, on
/// purpose: one release's framework is the same bytes in every home, and
/// sharing it is ~330MB downloaded once a machine. The profiles it writes do
/// move (`headless::browser_dir`).
fn cef_dir() -> PathBuf {
    // Split like the profile root: the sweep deletes every version but its
    // own, so a dev build on a newer CEF would take the release app's
    // framework out from under its running helpers.
    #[cfg(target_os = "macos")]
    let dir = if tauri::is_dev() { ".dray/cef-dev" } else { ".dray/cef" };
    // Linux dev builds keep out of `~/.dray` altogether: that home is the
    // release server's, the only one a Linux box may be running — sharing
    // `~/.dray-dev` the way every dev build shares projects and settings.
    #[cfg(not(target_os = "macos"))]
    let dir = if tauri::is_dev() { ".dray-dev/cef" } else { ".dray/cef" };
    std::env::home_dir().unwrap_or_default().join(dir)
}

fn version_dir() -> PathBuf {
    cef_dir().join(install_name())
}

/// The version directory's name: the version and the tarball's hash. The
/// version alone named the official build too, so a machine holding that
/// one would never have fetched ours; with the hash, any re-pin moves it.
fn install_name() -> String {
    match tarball() {
        Some(t) => format!("{VERSION}-{}", &t.sha256[..12]),
        None => VERSION.into(),
    }
}

/// The downloaded framework, if its library is there. The directory only
/// ever holds one that unpacked whole, since it lands by rename.
pub fn installed_framework() -> Option<PathBuf> {
    let framework = version_dir().join(FRAMEWORK);
    framework.join(LIBRARY).is_file().then_some(framework)
}

/// Why a tab cannot open right now, worded for the pane and `dray browser`.
pub fn not_ready_reason() -> String {
    match status() {
        ChromiumStatus::Downloading { received, total } => {
            format!("Chromium is still downloading ({}%)", (received * 100).checked_div(total).unwrap_or(0))
        }
        ChromiumStatus::Extracting => "Chromium is still downloading (unpacking)".into(),
        ChromiumStatus::Failed { message } => {
            format!("Chromium could not be downloaded: {message}. Retry it from Settings.")
        }
        ChromiumStatus::Absent => {
            "Chromium isn't downloaded. Download it from Settings › Integrations.".into()
        }
        ChromiumStatus::Ready { .. } => "Chromium could not start".into(),
    }
}

/// Call once from setup. `present` is a framework the build already has
/// beside its helpers — the dev layout — which makes the download moot.
/// Otherwise the fetch starts a few seconds later, so the window is up
/// first, and the reader is never asked.
pub fn start(app: AppHandle, present: Option<PathBuf>) {
    tauri::async_runtime::spawn(async move {
        if let Some(framework) = present.or_else(installed_framework) {
            set(&app, ready(&framework).await);
            return;
        }
        // Said before the wait, or a tab asked for in these seconds is told
        // to go and press Download in Settings for a download about to start.
        if let Some(tarball) = tarball() {
            set(&app, ChromiumStatus::Downloading { received: 0, total: tarball.size });
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        run(app).await;
    });
}

/// Download with backoff. Each failure is reported as it happens, so the
/// settings row reads "failed" with Retry through the wait, and Retry cuts
/// the wait short rather than starting a second loop.
async fn run(app: AppHandle) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        // `notify_one`, not `notify_waiters`: Failed is published before the
        // loop reaches `notified()`, and a Retry pressed in that gap would
        // otherwise wake nobody and leave the reader sitting out the backoff.
        // With no waiter the permit is stored and taken by the next wait.
        WAKE.notify_one();
        return;
    }
    let backoff = [10, 30, 120, 600];
    let mut attempt = 0;
    loop {
        match download(&app).await {
            Ok(()) => break,
            Err(e) => {
                eprintln!("[chromium download err] {e:#}");
                set(&app, ChromiumStatus::Failed { message: format!("{e:#}") });
                let Some(secs) = backoff.get(attempt) else { break };
                attempt += 1;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(*secs)) => {}
                    _ = WAKE.notified() => {}
                }
            }
        }
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// Tarball to `.part`, verified, unpacked into a `.part` directory, renamed
/// into place. The real path only ever holds a framework that passed every
/// check, so a killed process leaves nothing [`installed_framework`] believes.
async fn download(app: &AppHandle) -> Result<()> {
    let tarball = tarball().context("no Chromium build for this architecture")?;
    let dir = cef_dir();
    fs::create_dir_all(&dir).await.context("could not create ~/.dray/cef")?;
    let part = dir.join(format!("{}.part", tarball.name()));

    let total = tarball.size;
    set(app, ChromiumStatus::Downloading { received: 0, total });
    let fetched = crate::download::download_verified(
        &tarball.url(),
        &part,
        total,
        tarball.sha256,
        // Nothing cancels this one: no prompt, no opt-out.
        || false,
        |received| set(app, ChromiumStatus::Downloading { received, total }),
    )
    .await;
    if let Err(e) = fetched {
        let _ = fs::remove_file(&part).await;
        return Err(e);
    }

    set(app, ChromiumStatus::Extracting);
    let stage = dir.join(format!("{}.part", install_name()));
    let _ = fs::remove_dir_all(&stage).await;
    fs::create_dir_all(&stage).await?;
    let unpacked = unpack(tarball, &part, &stage).await;
    let _ = fs::remove_file(&part).await;
    unpacked?;
    let framework = stage.join(FRAMEWORK);
    if !framework.join(LIBRARY).is_file() {
        bail!("the archive did not contain the framework");
    }

    let _ = fs::remove_dir_all(version_dir()).await;
    fs::rename(&stage, version_dir())
        .await
        .context("could not move Chromium into place")?;
    sweep(&dir).await;

    set(app, ready(&version_dir().join(FRAMEWORK)).await);
    Ok(())
}

/// bsdtar, which every Mac has, reads bzip2 itself. Only the framework is
/// taken: the rest of the archive is the SDK the build already used.
#[cfg(target_os = "macos")]
async fn unpack(tarball: &Tarball, part: &Path, stage: &Path) -> Result<()> {
    let out = tokio::process::Command::new("/usr/bin/tar")
        .arg("-xjf")
        .arg(part)
        .arg("-C")
        .arg(stage)
        .arg("--strip-components=2")
        .arg(format!("{}/Release/{FRAMEWORK}", tarball.root()))
        .output()
        .await
        .context("could not run tar")?;
    if !out.status.success() {
        bail!("could not unpack the archive: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// In-process, since nothing promises a Linux desktop has `bzip2`. `Release`
/// and `Resources` both land in [`FRAMEWORK`]. What only a build or a
/// sandbox reads is left out ([`skipped`]): Chromium runs unsandboxed here,
/// as on the Mac.
#[cfg(not(target_os = "macos"))]
async fn unpack(tarball: &Tarball, part: &Path, stage: &Path) -> Result<()> {
    let root = PathBuf::from(tarball.root());
    let (part, lib) = (part.to_path_buf(), stage.join(FRAMEWORK));
    tokio::task::spawn_blocking(move || unpack_runtime(&part, &root, &lib))
        .await
        .context("unpack task failed")?
        .context("could not unpack the archive")
}

/// The archive's `<root>/Release/*` and `<root>/Resources/*` into `lib`, one
/// level up. Paths are taken apart by component, so an entry naming `..`
/// or an absolute path is refused rather than written outside `lib`.
#[cfg(not(target_os = "macos"))]
fn unpack_runtime(part: &Path, root: &Path, lib: &Path) -> Result<()> {
    use std::path::Component;
    std::fs::create_dir_all(lib)?;
    let file = std::fs::File::open(part)?;
    let mut archive = tar::Archive::new(bzip2::read::BzDecoder::new(std::io::BufReader::new(file)));
    archive.set_preserve_permissions(true);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Ok(inside) = path.strip_prefix(root) else { continue };
        let mut parts = inside.components();
        if !matches!(parts.next(), Some(Component::Normal(d)) if d == "Release" || d == "Resources") {
            continue;
        }
        let rel = parts.as_path();
        if rel.as_os_str().is_empty() || skipped(rel) {
            continue;
        }
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            bail!("the archive names a path outside its own: {}", path.display());
        }
        let dest = lib.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        entry.unpack(&dest)?;
    }
    Ok(())
}

/// Files of the runtime nothing at run time opens. `chrome-sandbox` is only
/// of use installed setuid root; Windows' `libcef.lib` is the import library
/// a build links against, and `bootstrap*.exe` the sandbox's launcher.
#[cfg(not(target_os = "macos"))]
fn skipped(rel: &Path) -> bool {
    let name = rel.to_string_lossy();
    rel == Path::new("chrome-sandbox") || name.ends_with(".lib") || name.starts_with("bootstrap")
}

/// Everything in `~/.dray/cef` but the current version: older frameworks
/// (the official 158.0.6 among them), stale `.part`s from a killed run.
async fn sweep(dir: &Path) {
    let keep = install_name();
    let Ok(mut entries) = fs::read_dir(dir).await else { return };
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_name().to_str() == Some(keep.as_str()) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path).await;
        } else {
            let _ = fs::remove_file(&path).await;
        }
    }
}

async fn ready(framework: &Path) -> ChromiumStatus {
    let path = framework.to_path_buf();
    let size_bytes = tokio::task::spawn_blocking(move || dir_size(&path))
        .await
        .unwrap_or(0);
    ChromiumStatus::Ready { version: VERSION.into(), size_bytes }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|e| {
            let p = e.path();
            if p.is_dir() {
                dir_size(&p)
            } else {
                std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

/// Whether the framework is mapped into this process. `cef::start` holds
/// the lock from finding the framework to loading it and leaves `true`
/// behind, never cleared: CEF cannot be shut down and started again in one
/// process. [`remove`] holds it across its check and delete, so neither can
/// slip between the other's two halves.
static LOADED: Mutex<bool> = Mutex::new(false);

pub fn load_guard() -> std::sync::MutexGuard<'static, bool> {
    LOADED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the framework off disk. Refused once CEF has loaded it: the
/// browser process would carry on, but Chromium spawns fresh renderer and
/// GPU helpers for the life of a tab, and each of those loads the framework
/// from disk anew.
pub async fn remove(app: &AppHandle) -> Result<()> {
    if RUNNING.load(Ordering::SeqCst) {
        bail!("Chromium is still downloading");
    }
    // Blocking, since the guard is a std mutex `cef::start` takes on the
    // main thread and cannot be held across an await.
    tokio::task::spawn_blocking(|| {
        let loaded = load_guard();
        if *loaded {
            bail!("Chromium is in use. Quit and reopen Dray, then remove it.");
        }
        match std::fs::remove_dir_all(version_dir()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).context("could not remove Chromium"),
        }
    })
    .await
    .context("remove task failed")??;
    set(app, ChromiumStatus::Absent);
    Ok(())
}

#[tauri::command]
pub fn chromium_status() -> ChromiumStatus {
    status()
}

/// Fetches now, or wakes a loop already waiting out a failure.
#[tauri::command]
pub fn chromium_download(app: AppHandle) {
    tauri::async_runtime::spawn(run(app));
}

#[tauri::command]
pub async fn chromium_remove(app: AppHandle) -> Result<(), String> {
    remove(&app).await.map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file names are the official ones, which `dray-cef` keeps, spelled
    /// out here so a re-pin cannot drift from the hashes beside them.
    #[cfg(target_os = "macos")]
    #[test]
    fn tarball_names_match_the_release() {
        assert_eq!(
            ARM64.name(),
            "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_macosarm64_minimal.tar.bz2"
        );
        assert_eq!(
            X64.name(),
            "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_macosx64_minimal.tar.bz2"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn tarball_names_match_the_release() {
        assert_eq!(
            ARM64.name(),
            "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_linuxarm64_minimal.tar.bz2"
        );
        assert_eq!(X64.name(), "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_linux64_minimal.tar.bz2");
    }

    #[cfg(windows)]
    #[test]
    fn tarball_names_match_the_release() {
        assert_eq!(
            ARM64.name(),
            "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_windowsarm64_minimal.tar.bz2"
        );
        assert_eq!(X64.name(), "cef_binary_158.0.6+g23f1736+chromium-158.0.8127.89_windows64_minimal.tar.bz2");
        assert!(ARM64.url().starts_with("https://cef-builds.spotifycdn.com/cef_binary_158.0.6%2B"));
    }

    /// The release's tag is the build, and `+` goes over the wire encoded in
    /// the tag and the file name alike.
    #[test]
    fn x64_comes_from_our_release() {
        assert_eq!(RELEASE.replace("%2B", "+").rsplit('/').next(), Some(BUILD));
        let tag = BUILD.replace('+', "%2B");
        assert_eq!(
            X64.url(),
            format!(
                "https://github.com/monorepo-labs/dray-cef/releases/download/{tag}/cef_binary_{tag}_{}_minimal.tar.bz2",
                X64.platform
            )
        );
        assert!(!X64.url().contains('+'));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn only_the_runtime_is_unpacked() {
        assert!(skipped(Path::new("chrome-sandbox")));
        assert!(skipped(Path::new("libcef.lib")));
        assert!(skipped(Path::new("bootstrapc.exe")));
        assert!(!skipped(Path::new("libcef.dll")));
        assert!(!skipped(Path::new("locales/en-US.pak")));
    }

    #[test]
    fn version_is_the_crate_build_prefix() {
        assert!(BUILD.starts_with(VERSION));
        // Tests run as a dev build, so this also pins the split from the
        // release app's `.dray/cef`.
        #[cfg(target_os = "macos")]
        assert!(version_dir().starts_with(std::env::home_dir().unwrap().join(".dray/cef-dev")));
        #[cfg(not(target_os = "macos"))]
        assert!(version_dir().starts_with(std::env::home_dir().unwrap().join(".dray-dev/cef")));
    }

    /// Never the bare version, which is where the official build without
    /// codecs sits on machines that fetched it.
    #[test]
    fn install_dir_names_the_tarball() {
        let name = install_name();
        assert_ne!(name, VERSION);
        assert_eq!(name, format!("{VERSION}-{}", &tarball().unwrap().sha256[..12]));
    }

    #[test]
    fn hashes_are_sha256_hex() {
        for t in [&ARM64, &X64] {
            assert_eq!(t.sha256.len(), 64);
            assert!(t.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }
}
