//! The `dray` command the bundle carries as `dray-cli` beside the app's binary,
//! put where agents and shells find it.
//!
//! The Tauri app's `cli.rs`, and what it takes from `serve.rs`, copied: both are
//! behind the core's `desktop` feature, which this app builds without.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ui_base::{App, dray_core};

/// Copies the bundled command to `~/.local/bin/dray` (`dray.exe` on Windows)
/// where the bytes there differ, then has it write its skill. Every launch of a
/// release build, off this thread; a debug one skips it, since the command on
/// disk belongs to the release app.
///
/// A copy, never a symlink into the bundle: App Translocation runs a first
/// launch from a path gone once the app quits, and a moved or deleted app breaks
/// a link too, where the command must keep working with the app closed.
pub fn install(app: &mut App) {
    if cfg!(debug_assertions) || app.handle().is_none() {
        return;
    }
    let work = async {
        let shell = dray_core::binpath::shell_dray().await;
        std::thread::spawn(move || {
            if let Err(e) = install_bundled(shell) {
                log::warn!("cli install: {e}");
            }
        });
    };
    app.wait(work, |_, (), _| ());
}

fn install_bundled(shell: Option<PathBuf>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("no exe path: {e}"))?;
    // Absent from a build nobody bundled.
    let suffix = std::env::consts::EXE_SUFFIX;
    let Ok(bundled) = std::fs::read(exe.with_file_name(format!("dray-cli{suffix}"))) else {
        return Ok(());
    };
    let home = std::env::home_dir().ok_or("no home directory")?;
    let bin = home.join(".local").join("bin");
    let dest = bin.join(format!("dray{suffix}"));
    // Every launch, not only on a copy: a `dray` an agent was running when the
    // last one replaced it is free by now.
    #[cfg(windows)]
    dray_core::platform::sweep_aside(&bin);
    copy_if_changed(&bundled, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    #[cfg(any(target_os = "linux", windows))]
    if let Err(e) = record_app(&home, &exe) {
        log::warn!("cli install: {APP_RECORD}: {e}");
    }
    // A Mac or Linux shell has ~/.local/bin on PATH already, or the reader put it
    // there for Claude Code; a Windows one has it only where Claude Code's own
    // installer ran.
    #[cfg(windows)]
    if let Err(e) = dray_core::platform::user_path::ensure(&bin) {
        log::warn!("cli install: user PATH: {e}");
    }

    // One installed elsewhere with `DRAY_INSTALL_DIR` sits ahead of this copy on
    // the reader's PATH, and would keep answering stale. A symlink is left alone:
    // somebody pointed it at a build of their own on purpose. On Windows only an
    // `.exe`: PATH can resolve npm's `dray.cmd`, a script the binary's bytes would
    // overwrite.
    let runnable = |p: &Path| cfg!(not(windows)) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if let Some(shell) = shell.filter(|p| *p != dest && runnable(p) && is_plain_dray(p))
        && let Err(e) = copy_if_changed(&bundled, &shell)
    {
        log::warn!("cli install: {}: {e}", shell.display());
    }

    // Every launch, not only after a copy: a failed write would otherwise never
    // be retried, the bytes matching from then on.
    let status = command(&dest)
        .args(["skill", "install"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("could not run {}: {e}", dest.display()))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("dray skill install failed ({status})"))
}

/// A regular file answering `--version` the way Dray's command does: the name is
/// generic enough for something else on PATH to carry it.
fn is_plain_dray(path: &Path) -> bool {
    let version = || {
        command(path)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
    };
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && version().is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"dray "))
}

/// A command for one of these binaries, without what an AppImage's AppRun added
/// to this process's environment for its own libraries.
fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(path);
    #[cfg(target_os = "linux")]
    for (key, value) in appimage::env_undo() {
        match value {
            Some(value) => cmd.env(key, value),
            None => cmd.env_remove(key),
        };
    }
    // The app has no console, so Windows would open one for the command.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, dray_core::platform::CREATE_NO_WINDOW);
    cmd
}

/// Where the Linux app writes down the AppImage it runs from, or its binary where
/// a package installed it, under home; the Windows app, its own `.exe`.
/// `app_ships_this_cli` in apps/cli/src/setup.rs and install.sh read it.
#[cfg(any(target_os = "linux", windows))]
const APP_RECORD: &str = ".local/share/dray/appimage";

/// Records which app installed the command, so `dray update` and install.sh leave
/// alone one the app would put back on its next launch: a Mac's app is found at
/// fixed paths, an AppImage can live anywhere. The path, not a flag: one deleted
/// or uninstalled since frees the command to update itself, and one moved is
/// written again by its next launch.
#[cfg(any(target_os = "linux", windows))]
fn record_app(home: &Path, exe: &Path) -> std::io::Result<()> {
    // Tauri stamps its bundles with their kind; here a package is known by where
    // it installs to.
    #[cfg(target_os = "linux")]
    let installed = appimage::image().or_else(|| exe.starts_with("/usr").then(|| exe.to_path_buf()));
    // Read back as UTF-8 by the command, the one form both sides can spell.
    #[cfg(windows)]
    let installed = Some(exe.to_path_buf()).filter(|p| p.to_str().is_some());
    let Some(app) = installed else {
        return Ok(());
    };
    let record = home.join(APP_RECORD);
    let bytes = app.as_os_str().as_encoded_bytes();
    if std::fs::read(&record).is_ok_and(|on_disk| on_disk == bytes) {
        return Ok(());
    }
    std::fs::create_dir_all(record.parent().expect("record names a file in a directory"))?;
    std::fs::write(&record, bytes)
}

/// Writes `bytes` to `dest` unless it holds them already, answering whether it
/// wrote.
///
/// Bytes rather than `--version`: the command's version moves only with a `cli-v*`
/// tag, so two app releases can carry different ones under one number. Written out
/// rather than `fs::copy`, which on macOS carries xattrs, quarantine included.
/// Renamed into place, never rewritten in place: the kernel caches a binary's
/// signature by vnode and kills one whose pages no longer match it.
fn copy_if_changed(bytes: &[u8], dest: &Path) -> std::io::Result<bool> {
    if std::fs::read(dest).is_ok_and(|on_disk| on_disk == bytes) {
        return Ok(false);
    }
    let dir = dest.parent().expect("dest names a file in a directory");
    std::fs::create_dir_all(dir)?;
    // Per process, since an `open -n` relaunch can run two of these at once.
    let tmp = dir.join(format!(".dray.{}", std::process::id()));
    let written = std::fs::write(&tmp, bytes)
        .and_then(|()| make_executable(&tmp))
        .and_then(|()| replace(&tmp, dest));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.map(|()| true)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(windows)]
fn make_executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

#[cfg(windows)]
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    dray_core::platform::replace_running(from, to)
}

#[cfg(target_os = "linux")]
mod appimage {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;

    fn mount() -> PathBuf {
        std::env::temp_dir().join(".mount_")
    }

    /// `$APPIMAGE`, only while this binary really runs from an AppImage's mount: a
    /// terminal started from some other AppImage hands the variable down to
    /// anything run in it.
    pub fn image() -> Option<PathBuf> {
        let image = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty())?;
        let exe = std::env::current_exe().ok()?;
        let mounted = exe.as_os_str().as_bytes().starts_with(mount().as_os_str().as_bytes());
        mounted.then(|| PathBuf::from(image))
    }

    /// The environment changes that take back what an AppImage's AppRun added:
    /// every entry pointing into an AppImage mount, dropped from every variable,
    /// and a variable left with nothing removed. `None` means remove.
    ///
    /// Inherited as is, what runs in it loads the bundle's libraries, and keeps
    /// the mount, and the replaced AppImage under it, for as long as it runs.
    pub fn env_undo() -> Vec<(OsString, Option<OsString>)> {
        undo(std::env::vars_os(), mount().as_os_str())
    }

    pub fn undo(vars: impl Iterator<Item = (OsString, OsString)>, mount: &OsStr) -> Vec<(OsString, Option<OsString>)> {
        let mount = mount.as_bytes();
        let mut undo = Vec::new();
        for (key, value) in vars.filter(|(key, _)| key != "APPIMAGE") {
            let bytes = value.as_bytes();
            if !bytes.windows(mount.len()).any(|w| w == mount) {
                continue;
            }
            let kept: Vec<&[u8]> = bytes
                .split(|b| *b == b':')
                .filter(|entry| !entry.is_empty() && !entry.starts_with(mount))
                .collect();
            let value = (!kept.is_empty()).then(|| OsString::from_vec(kept.join(&b':')));
            undo.push((key, value));
        }
        undo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_what_differs() {
        let dir = std::env::temp_dir().join(format!("dray-cli-test-{}", std::process::id()));
        let dest = dir.join("bin").join("dray");

        assert!(copy_if_changed(b"one", &dest).unwrap(), "absent: written");
        assert!(!copy_if_changed(b"one", &dest).unwrap(), "same bytes: left alone");
        assert!(copy_if_changed(b"two", &dest).unwrap(), "different bytes: replaced");

        assert_eq!(std::fs::read(&dest).unwrap(), b"two");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        // Nothing left behind beside it.
        assert_eq!(std::fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimages_own_paths_are_taken_back() {
        let vars = [
            ("PATH", "/tmp/.mount_Dray1/usr/bin:/usr/bin:/bin"),
            ("GTK_PATH", "/tmp/.mount_Dray1/usr/lib/gtk"),
            ("HOME", "/home/maya"),
            ("APPIMAGE", "/tmp/.mount_Dray1/Dray.AppImage"),
        ];
        let vars = vars.into_iter().map(|(k, v)| (k.into(), v.into()));
        assert_eq!(
            appimage::undo(vars, "/tmp/.mount_".as_ref()),
            [("PATH".into(), Some("/usr/bin:/bin".into())), ("GTK_PATH".into(), None)]
        );
    }
}
