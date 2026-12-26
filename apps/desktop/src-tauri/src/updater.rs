//! In-app updates over the Tauri updater plugin.
//!
//! Two channels, one manifest each, both served from the repo's GitHub Pages
//! branch and pointing at bytes on R2. The channel is chosen per check rather
//! than in `tauri.conf.json`, so switching it needs no rebuild — every check
//! names one, so the config's endpoint is overridden each time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::utils::{config::BundleType, platform::bundle_type};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};
use ts_rs::TS;

use crate::analytics;

const STABLE_MANIFEST: &str = "https://monorepo-labs.github.io/dray/stable.json";
const BETA_MANIFEST: &str = "https://monorepo-labs.github.io/dray/beta.json";

/// The app menu's "Check for Updates…" item.
pub const CHECK_UPDATE_ID: &str = "check_update";

/// What that item emits. It asks the frontend to check rather than checking
/// here, because the channel is the frontend's — it lives in local storage, and
/// this side is handed one per call. Emitting also means the manual check runs
/// the same path as the scheduled one, in-flight guard included.
pub const CHECK_UPDATE_REQUESTED: &str = "check_update_requested";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    Stable,
    Beta,
}

impl UpdateChannel {
    fn manifest(self) -> &'static str {
        match self {
            Self::Stable => STABLE_MANIFEST,
            Self::Beta => BETA_MANIFEST,
        }
    }

    /// Where to look once this channel's manifest has no entry for this
    /// install. A beta builds no MSI, so without this an MSI install on Beta
    /// would never be offered anything again.
    fn without_entry(self, bundle: Option<BundleType>) -> Option<Self> {
        match (self, bundle) {
            (Self::Beta, Some(BundleType::Msi)) => Some(Self::Stable),
            _ => None,
        }
    }
}

/// What the sidebar row draws. There is no idle variant: nothing is emitted
/// until an update exists, so the frontend's own `null` is the resting state
/// and a failed check leaves the UI exactly as it was.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateStatus {
    Downloading {
        version: String,
        /// `None` until the server sends a content length, which not every
        /// CDN does — the row shows an indeterminate state rather than 0%.
        percent: Option<u8>,
    },
    Ready {
        version: String,
        notes: Option<String>,
    },
}

/// The downloaded bundle, held between the background download and the user
/// pressing install. Kept in memory rather than spooled to a temp file: it is
/// ~15MB once, and a file would need its own cleanup on the paths where the
/// user never installs.
#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<(Update, Vec<u8>)>>);

/// Which half of the install failed, and it is tagged because the two have
/// opposite cures: a swap that did not complete leaves nothing to open, so
/// pressing the button again is the answer, where a failed *relaunch* left the
/// new bundle on disk and only opening it finishes the job. Telling the reader
/// to quit and reopen for a swap that never landed sends them to do nothing.
///
/// "Did not complete" is deliberately weaker than "changed nothing": the
/// plugin moves the old bundle to a temp backup before unpacking, and a final
/// rename that fails returns `Err` without putting it back. Narrow, upstream,
/// and not something to claim the opposite of in a comment.
///
/// A tag rather than a sentence the frontend matches on, so rewording a message
/// cannot silently swap one cure for the other.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum InstallError {
    Install { message: String },
    Relaunch { message: String },
}

impl InstallError {
    fn install(message: impl Into<String>) -> Self {
        Self::Install {
            message: message.into(),
        }
    }

    /// The tag, as the frontend reads it. Written out rather than derived from
    /// the `Serialize` above, since serializing to find out would carry the
    /// message along with it — and the message is the one thing that must not
    /// reach a report.
    fn stage(&self) -> &'static str {
        match self {
            Self::Install { .. } => "install",
            Self::Relaunch { .. } => "relaunch",
        }
    }
}

/// Held while an install runs, so a second click finds it taken.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// One turn at [`INSTALLING`], given back on drop so a failed or panicked
/// install can be tried again.
struct InstallTurn(&'static AtomicBool);

impl InstallTurn {
    fn take(flag: &'static AtomicBool) -> Option<Self> {
        // `then`, never `then_some`: that builds a turn even when refusing one,
        // and dropping it would free the flag under the running install.
        (!flag.swap(true, Ordering::AcqRel)).then(|| Self(flag))
    }

    /// Never gives the turn back: the app is quitting onto the new version.
    fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for InstallTurn {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Checks the channel's manifest and, when something newer is there, downloads
/// it in the background. Progress and readiness arrive as `update_status`
/// events; the returned `Ok(())` only means the run finished.
///
/// A failed check is not an error the user should see — no network is the
/// common case — so the caller logs and moves on.
#[tauri::command]
pub async fn check_update(
    channel: UpdateChannel,
    app: AppHandle,
) -> Result<(), String> {
    // A bundle already downloaded is the version to beat, not the one running:
    // judged against the running one, a newer release than the bundle could
    // never be found until the reader restarted onto the stale one.
    let pending = app
        .state::<PendingUpdate>()
        .0
        .lock()
        .map_err(|_| "pending update lock poisoned".to_string())?
        .as_ref()
        .map(|(update, _)| update.version.clone());
    // A newer bundle downloads under the one already ready, so its row keeps
    // its button rather than turning into a bar that a failed download strands.
    let quiet = pending.is_some();

    // On Windows, a manifest without this install's entry has nothing for it,
    // which is no update rather than a failed check: NSIS on a release whose
    // Windows job failed. An MSI on beta, which ships none, reads stable first.
    // Elsewhere a missing entry is a release gone wrong, and stays an error.
    let mut reading = channel;
    let update = loop {
        match updater_for(&app, reading, pending.clone())?.check().await {
            Ok(Some(update)) => break update,
            Ok(None) => return Ok(()),
            Err(tauri_plugin_updater::Error::TargetsNotFound(targets)) if cfg!(windows) => {
                eprintln!("[update] no entry for {targets:?} on {reading:?}");
                match reading.without_entry(bundle_type()) {
                    Some(next) => reading = next,
                    None => return Ok(()),
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    };

    let version = update.version.clone();
    let notes = update.body.clone();

    if !quiet {
        emit_status(
            &app,
            UpdateStatus::Downloading {
                version: version.clone(),
                percent: None,
            },
        );
    }

    // Chunks land every few KB, which is thousands of events over one bundle.
    // Only a change in whole percent is worth a render.
    let mut downloaded: u64 = 0;
    let mut last_percent: Option<u8> = None;
    let progress_app = app.clone();
    let progress_version = version.clone();

    let bytes = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                if quiet {
                    return;
                }
                let Some(total) = total.filter(|t| *t > 0) else {
                    return;
                };
                let percent = ((downloaded * 100) / total).min(100) as u8;
                if last_percent == Some(percent) {
                    return;
                }
                last_percent = Some(percent);
                emit_status(
                    &progress_app,
                    UpdateStatus::Downloading {
                        version: progress_version.clone(),
                        percent: Some(percent),
                    },
                );
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;

    app.state::<PendingUpdate>()
        .0
        .lock()
        .map_err(|_| "pending update lock poisoned".to_string())?
        .replace((update, bytes));

    emit_status(&app, UpdateStatus::Ready { version, notes });
    Ok(())
}

/// The plugin's updater, reading `channel`'s manifest for anything newer than
/// the running version and the bundle already downloaded.
fn updater_for(app: &AppHandle, channel: UpdateChannel, pending: Option<String>) -> Result<Updater, String> {
    app.updater_builder()
        .endpoints(vec![channel.manifest().parse().map_err(|e| format!("{e}"))?])
        .map_err(|e| e.to_string())?
        .version_comparator(move |running, release| {
            release.version > version_to_beat(running, pending.as_deref())
        })
        // Windows only: the plugin runs the installer and exits inside
        // `install`, so the save in `install` below is never reached there.
        // The installer relaunches the app itself.
        .on_before_exit({
            let app = app.clone();
            move || {
                crate::crash::clean_exit();
                if let Err(e) = app.save_window_state(StateFlags::all()) {
                    eprintln!("[window state save err] {e}");
                }
            }
        })
        .build()
        .map_err(|e| e.to_string())
}

/// Swaps the bundle for the one already downloaded, launches it, and quits.
///
/// Whether any session is mid-turn is the frontend's call: this is the point of
/// no return, and the check belongs where the button is.
///
/// The relaunch is set up *before* quitting, so a failure to start it is still
/// reportable (on a Mac the launch itself waits for the exit; see [`relaunch`]).
/// That is also the whole of DRA-160: this used to end in `AppHandle::restart`, which off the
/// main thread only asks the event loop to exit and relaunches from inside
/// Tauri's own `RunEvent::Exit` arm — *after* this app's handler has run, and
/// that handler ends in `libc::_exit(0)` (see the run loop in `lib.rs`). So the
/// relaunch was never reached, the app simply quit, and there was nothing left
/// running to say so. Nothing here may call `restart` again for that reason.
///
/// A call while an install runs does nothing. Two at once broke the AppImage:
/// the plugin writes the new file 0644 and then restores the mode it read off
/// the old one, so a second install reading in between restored 0644 for good.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), InstallError> {
    let Some(turn) = InstallTurn::take(&INSTALLING) else {
        return Ok(());
    };
    let outcome = install(app).await;
    if outcome.is_ok() {
        turn.keep();
    }

    // One report for four ways to fail, which is why the body is split out. A
    // broken updater is otherwise entirely invisible: the reader stops getting
    // versions and nothing anywhere says so. Only the tag goes — the message
    // beside it is the plugin's, free to name a path on the reader's disk.
    if let Err(e) = &outcome {
        analytics::error("update_install", json!({ "stage": e.stage() }));
    }

    outcome
}

/// The body of [`install_update`], split out so every failure passes one point.
async fn install(app: AppHandle) -> Result<(), InstallError> {
    // Cloned rather than taken, so a failed install leaves the bundle in place
    // to be retried. Taking it would strand the row on a button that can only
    // ever error until the next check found something newer.
    let pending = app
        .state::<PendingUpdate>()
        .0
        .lock()
        .map_err(|_| InstallError::install("pending update lock poisoned"))?
        .clone();

    let Some((update, bytes)) = pending else {
        return Err(InstallError::install("no update has been downloaded"));
    };

    // Windows: the plugin runs the installer and exits inside `install`. NSIS
    // stops a running `dray-app.exe` by name and msiexec does not, so the
    // server child would hold the exe open: a reboot prompt, or the old binary
    // back at relaunch. Stopped first, and started again if nothing ran.
    #[cfg(windows)]
    if let Err(e) = crate::launchd::stop().await {
        eprintln!("[update] could not stop the server: {e:#}");
    }
    let installed = update.install(bytes);
    #[cfg(windows)]
    if installed.is_err() {
        crate::launchd::resume();
    }
    installed.map_err(|e| InstallError::install(e.to_string()))?;
    // The plugin's own save runs on exit, after the new instance has already
    // read the file, so the relaunch would open at the previous quit's size.
    if let Err(e) = app.save_window_state(StateFlags::all()) {
        eprintln!("[window state save err] {e}");
    }
    relaunch(&app).map_err(|message| InstallError::Relaunch { message })?;
    app.exit(0);
    Ok(())
}

/// Launches the bundle that was just installed. Off a Mac it starts now and
/// overlaps this instance's quit, as `restart` did.
///
/// On a Mac it waits for this process to exit (#1772). `open` goes through
/// Launch Services, so the new instance is registered, but while this one still
/// runs it takes `-n`, and a second instance gets a Dock tile of its own that
/// never folds back into the pinned one. Launched after the exit, it is the only
/// instance and lands on the pinned tile. A detached `sh` waits, capped at 30s:
/// past that `open` would at worst activate a hung old instance. The cost is
/// that an `open` refusal now has nobody left to report to; only a failure to
/// start the waiter is returned.
///
/// Environment carries across regardless: `open(1)` states that opened
/// applications inherit it "just as if you had launched the application
/// directly through its full path". `argv` does not, absent `--args`, and
/// nothing here reads any.
///
/// Falling through to the executable covers a dev build, which is a bare Mach-O
/// with no bundle around it, and Linux, where `current_binary` answers the
/// AppImage the update was just written over rather than the binary inside the
/// old one's mount.
fn relaunch(app: &AppHandle) -> Result<(), String> {
    // A `.deb` update renames the new binary over this one, and where Tauri
    // first reads its path after that it fails on the deleted inode.
    let exe = tauri::process::current_binary(&app.env())
        .or_else(|_| std::env::current_exe())
        .map(live_path)
        .map_err(|e| format!("could not resolve this binary: {e}"))?;

    #[cfg(target_os = "macos")]
    if let Some(bundle) = bundle_of(&exe) {
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        return std::process::Command::new("/bin/sh")
            .args(["-c", RELAUNCH_AFTER_EXIT, "sh"])
            .arg(std::process::id().to_string())
            .arg(bundle)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not start the relaunch: {e}"));
    }

    let mut command = std::process::Command::new(&exe);
    // The new AppImage's AppRun adds its own; inheriting this one's too would
    // pin the old mount under the new instance.
    #[cfg(target_os = "linux")]
    {
        if let Some(dir) = crate::serve::appimage_safe_cwd() {
            command.current_dir(dir);
        }
        for (key, value) in crate::serve::appimage_env_undo() {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not launch {}: {e}", exe.display()))
}

/// `$1` is the pid to outlive, `$2` the bundle to open once it is gone.
#[cfg(target_os = "macos")]
const RELAUNCH_AFTER_EXIT: &str =
    r#"for _ in $(seq 300); do kill -0 "$1" 2>/dev/null || break; sleep 0.1; done; exec /usr/bin/open "$2""#;

/// The path an executable was started from, once a package update has renamed
/// a new file over it: Linux then reports the old inode as `<path> (deleted)`.
fn live_path(exe: std::path::PathBuf) -> std::path::PathBuf {
    match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(path) => path.into(),
        None => exe,
    }
}

/// The `.app` an executable sits in, or `None` for a bare binary.
///
/// `…/Dray.app/Contents/MacOS/dray` — the fourth ancestor. Counting it wrong
/// costs no error, it just falls through to spawning the executable, so this is
/// pinned rather than left to be read off the call site.
#[cfg(target_os = "macos")]
fn bundle_of(exe: &std::path::Path) -> Option<&std::path::Path> {
    exe.ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
}

/// The running version, or the downloaded bundle's where one is newer. A pending
/// version that will not parse is ignored, which costs a repeat download and
/// never a missed release.
fn version_to_beat(running: semver::Version, pending: Option<&str>) -> semver::Version {
    pending
        .and_then(|v| semver::Version::parse(v).ok())
        .map_or(running.clone(), |p| p.max(running))
}

fn emit_status(app: &AppHandle, status: UpdateStatus) {
    if let Err(e) = app.emit("update_status", &status) {
        eprintln!("[update status emit err] {e}");
    }
}

#[cfg(test)]
mod install_turn_tests {
    use super::InstallTurn;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_second_install_waits_for_a_failed_first_and_never_follows_a_good_one() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let refused_twice = || InstallTurn::take(&FLAG).is_none() && InstallTurn::take(&FLAG).is_none();
        let first = InstallTurn::take(&FLAG).expect("free");
        assert!(refused_twice(), "a refused click must not free the turn");
        drop(first);
        InstallTurn::take(&FLAG).expect("a failed install can be tried again").keep();
        assert!(refused_twice());
    }
}

#[cfg(test)]
mod live_path_tests {
    use super::live_path;
    use std::path::PathBuf;

    #[test]
    fn names_the_path_a_package_update_replaced() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(live_path(p("/usr/bin/dray-app (deleted)")), p("/usr/bin/dray-app"));
        assert_eq!(live_path(p("/usr/bin/dray-app")), p("/usr/bin/dray-app"));
    }
}

#[cfg(test)]
mod channel_tests {
    use super::{BundleType, UpdateChannel};

    #[test]
    fn only_an_msi_on_beta_falls_back_to_the_stable_manifest() {
        let next = |channel: UpdateChannel, bundle| channel.without_entry(bundle).map(UpdateChannel::manifest);
        assert_eq!(next(UpdateChannel::Beta, Some(BundleType::Msi)), Some(super::STABLE_MANIFEST));
        // Stable is the end of the line, so a missing entry there can't loop.
        assert_eq!(next(UpdateChannel::Stable, Some(BundleType::Msi)), None);
        for bundle in [
            None,
            Some(BundleType::Nsis),
            Some(BundleType::App),
            Some(BundleType::AppImage),
            Some(BundleType::Deb),
        ] {
            assert_eq!(next(UpdateChannel::Beta, bundle.clone()), None, "{bundle:?}");
            assert_eq!(next(UpdateChannel::Stable, bundle.clone()), None, "{bundle:?}");
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::bundle_of;
    use std::path::Path;

    /// A ready bundle must not be fetched again, nor replaced by anything but a
    /// newer release — a stable one older than a beta already downloaded
    /// included.
    #[test]
    fn a_ready_bundle_is_replaced_only_by_a_newer_release() {
        let v = |s: &str| semver::Version::parse(s).unwrap();
        let newer = |release: &str, pending: Option<&str>| {
            v(release) > super::version_to_beat(v("0.29.12"), pending)
        };
        assert!(newer("0.29.13", None));
        assert!(!newer("0.29.12", None));
        assert!(!newer("0.29.13", Some("0.29.13")));
        assert!(newer("0.29.14", Some("0.29.13")));
        assert!(!newer("0.29.13", Some("0.30.0-beta.1")));
        assert!(newer("0.30.0", Some("0.30.0-beta.1")));
        assert!(newer("0.29.13", Some("not a version")));
    }

    #[test]
    fn finds_the_bundle_an_executable_sits_in() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Dray.app/Contents/MacOS/dray")),
            Some(Path::new("/Applications/Dray.app"))
        );
    }

    /// The stage is stated twice — once for the frontend to match a cure on,
    /// once for a report that must not carry the message beside it — so the two
    /// spellings are pinned together rather than left free to drift.
    #[test]
    fn a_reported_stage_is_the_one_the_frontend_reads() {
        for error in [
            super::InstallError::install("swap failed"),
            super::InstallError::Relaunch {
                message: "open refused".into(),
            },
        ] {
            let wire = serde_json::to_value(&error).expect("serializes");
            assert_eq!(wire["stage"], error.stage());
        }
    }

    /// The relaunch must not reach `open` while the old instance lives, or the
    /// new one is a second instance with its own Dock tile (#1772). A missing
    /// bundle makes `open` fail, so nothing is launched.
    #[test]
    fn the_relaunch_waits_for_the_old_instance_to_exit() {
        use std::time::{Duration, Instant};
        let mut old = std::process::Command::new("sleep").arg("1").spawn().unwrap();
        let pid = old.id().to_string();
        // Reaped as it exits, as launchd reaps the app; a zombie still answers `kill -0`.
        std::thread::spawn(move || old.wait());
        let started = Instant::now();
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", super::RELAUNCH_AFTER_EXIT, "sh", &pid, "/nonexistent/Dray.app"])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let waited = started.elapsed();
        assert!(!status.success(), "`open` ran on a missing bundle and succeeded");
        assert!(waited >= Duration::from_millis(900), "opened after {waited:?}");
        assert!(waited < Duration::from_secs(5), "kept waiting after the exit: {waited:?}");
    }

    #[test]
    fn a_bare_binary_has_no_bundle() {
        // What `pnpm tauri dev` runs, and what the `open` branch must not take.
        assert_eq!(bundle_of(Path::new("/x/target/debug/dray")), None);
        // Deep enough to have a fourth ancestor, but it is not a bundle.
        assert_eq!(bundle_of(Path::new("/a/b/c/d/dray")), None);
    }
}
