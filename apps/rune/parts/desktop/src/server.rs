//! Stopping the server, for Quit completely or an update. `part-server` starts
//! one, and must leave it stopped after that.

use std::sync::atomic::{AtomicBool, Ordering};

use ui_base::dray_core::{serve::PORT_FILE, store};

use crate::rt;

static STOPPED: AtomicBool = AtomicBool::new(false);

/// Whether the reader or an update had the server stopped, so none is to be
/// started.
pub fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Lets one start again, for a stop whose reason fell through: an update that
/// never ran.
pub fn resume() {
    STOPPED.store(false, Ordering::Relaxed);
}

/// Stops this home's server, by the pid it wrote beside its port. That file
/// outlives a server that died, when its pid can be some other program's, so
/// only one still holding `serve.lock` is stopped.
///
/// It stays stopped until [`resume`] or the next launch.
pub fn stop() -> Result<(), String> {
    let home = rt().block_on(store::get_home_app_dir()).map_err(|e| format!("{e:#}"))?;
    let written = std::fs::read_to_string(home.join(PORT_FILE)).map_err(|e| e.to_string())?;
    let pid = pid_in(&written).ok_or("no pid in serve-port")?;
    if !held(&home.join("serve.lock")) {
        return Ok(());
    }
    STOPPED.store(true, Ordering::Relaxed);
    // launchd starts a job again when its process dies, so that one is unloaded.
    #[cfg(target_os = "macos")]
    if let Some(job) = launchd::job_running(pid) {
        return launchd::unload(&job);
    }
    #[cfg(unix)]
    // SAFETY: no pointers; a pid that is gone answers an error.
    if unsafe { libc::kill(pid as i32, libc::SIGTERM) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // No SIGTERM to send there, so its agents go with it.
    #[cfg(windows)]
    ui_base::dray_core::platform::kill_tree(pid);
    Ok(())
}

/// Whether a server is alive to hold its lock.
fn held(lock: &std::path::Path) -> bool {
    std::fs::File::open(lock).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// `serve-port` holds the port, the binary's stamp and the pid, a line each.
fn pid_in(written: &str) -> Option<u32> {
    written.lines().nth(2)?.trim().parse().ok().filter(|pid| *pid > 1)
}

#[cfg(target_os = "macos")]
mod launchd {
    use std::process::{Command, Output};

    fn launchctl(args: &[&str]) -> Result<Output, String> {
        Command::new("/bin/launchctl")
            .args(args)
            .output()
            .map_err(|e| format!("could not run launchctl: {e}"))
    }

    /// The release app's own server, and one `dray server start` set up.
    const LABELS: [&str; 2] = ["com.yogesh.dray.server", "com.yogesh.dray-serve"];

    /// The job whose process `pid` is, rather than a server of some other home.
    pub fn job_running(pid: u32) -> Option<String> {
        // SAFETY: no arguments, no failure mode.
        let user = unsafe { libc::getuid() };
        LABELS.iter().map(|label| format!("gui/{user}/{label}")).find(|job| {
            launchctl(&["print", job]).is_ok_and(|out| {
                out.status.success() && super::pid_of_job(&String::from_utf8_lossy(&out.stdout)) == Some(pid)
            })
        })
    }

    pub fn unload(job: &str) -> Result<(), String> {
        launchctl(&["bootout", job]).map(drop)
    }
}

/// The pid in what `launchctl print` says of a job.
#[cfg(any(target_os = "macos", test))]
fn pid_of_job(printed: &str) -> Option<u32> {
    printed
        .lines()
        .find_map(|line| line.trim().strip_prefix("pid = ")?.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pid_is_the_third_line() {
        assert_eq!(pid_in("7341\n1766570000\n4242\n"), Some(4242));
        assert_eq!(pid_in("7341\n"), None);
        assert_eq!(pid_in("7341\n\n0\n"), None, "0 is every process of ours");
    }

    #[test]
    fn a_server_that_died_holds_no_lock() {
        let path = std::env::temp_dir().join(format!("{}.serve.lock", ui_base::new_id()));
        assert!(!held(&path), "no server ever ran");
        let server = std::fs::File::create(&path).unwrap();
        server.lock().unwrap();
        assert!(held(&path));
        drop(server);
        assert!(!held(&path));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_job_says_its_pid_while_it_runs() {
        let up = "gui/501/com.yogesh.dray.server = {\n\tactive count = 1\n\tstate = running\n\n\tpid = 812\n}";
        assert_eq!(pid_of_job(up), Some(812));
        assert_eq!(pid_of_job("gui/501/x = {\n\tstate = not running\n}"), None);
    }
}
