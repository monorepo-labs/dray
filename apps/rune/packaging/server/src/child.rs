//! Off a Mac the server is the app's child, in a group of its own, so it
//! outlives the app (`launchd::spawn_dev`). On Windows the user's `Run` key
//! also starts it at sign-in.

use std::path::Path;
use std::process::{Command, Stdio};

use ui_base::dray_core::serve::SERVER_LOG;

/// Starts one where none is alive.
pub fn ensure(binary: &Path, home: &Path, alive: bool) -> Result<(), String> {
    let log = home.join(SERVER_LOG);
    #[cfg(windows)]
    windows::start_at_login(binary, &log);
    if alive { Ok(()) } else { spawn(binary, &log) }
}

fn spawn(binary: &Path, log: &Path) -> Result<(), String> {
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| e.to_string())?;
    let mut command = Command::new(binary);
    command
        .arg("--serve")
        .stdin(Stdio::null())
        .stdout(out.try_clone().map_err(|e| e.to_string())?)
        .stderr(out);
    #[cfg(target_os = "linux")]
    {
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        // Off the app's own mount, which goes when the app quits.
        if let Some(dir) = part_desktop::appimage::safe_cwd() {
            command.current_dir(dir);
        }
        for (key, value) in part_desktop::appimage::env_undo() {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
    }
    #[cfg(windows)]
    windows::apart(&mut command);
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", binary.display()))?;
    // Waited for, or one that ends while the app runs is left a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// No job to load anew: a child is started from the binary there is.
pub fn reload_pending() -> bool {
    false
}

pub fn reload_if_pending() -> Result<(), String> {
    Ok(())
}

/// Whether `pid` runs this app's binary, by its name: an older AppImage runs
/// from another mount.
pub fn is_app(pid: u32) -> bool {
    let name = |path: std::path::PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let ours = std::env::current_exe().ok().and_then(name);
    // One an update has replaced reads `dray-app (deleted)`.
    let theirs = image_of(pid)
        .and_then(name)
        .map(|n| n.trim_end_matches(" (deleted)").to_string());
    ours.is_some_and(|ours| Some(ours.trim_end_matches(" (deleted)")) == theirs.as_deref())
}

#[cfg(not(windows))]
fn image_of(pid: u32) -> Option<std::path::PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

#[cfg(windows)]
use ui_base::dray_core::platform::image_of;

#[cfg(windows)]
mod windows {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    use dray_proto::login;
    use ui_base::dray_core::platform::CREATE_NO_WINDOW;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

    /// A hidden console of its own, which what it starts then shares, so no
    /// agent or git opens a window.
    pub fn apart(command: &mut Command) {
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }

    /// Written at each launch, so it follows where the app is. The uninstaller
    /// takes it away.
    pub fn start_at_login(binary: &Path, log: &Path) {
        let (binary, log) = (binary.to_string_lossy(), log.to_string_lossy());
        let env: Vec<String> = crate::shared_env().iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut args = vec![binary.as_ref(), "--serve", "--log", log.as_ref()];
        for pair in &env {
            args.extend(["--env", pair.as_str()]);
        }
        let wanted = login::command_line(&args);
        if login::read(login::APP_VALUE).as_deref() == Some(wanted.as_str()) {
            return;
        }
        if let Err(e) = login::write(login::APP_VALUE, &wanted) {
            log::warn!("could not start the server at login: {e}");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_known_by_its_binary() {
        assert!(is_app(std::process::id()));
        assert!(!is_app(1), "init, or one that can't be read");
    }
}
