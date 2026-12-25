//! Stopping the server, for Quit completely or an update. `part-server` starts
//! one, and must leave it stopped after that.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ui_base::dray_core::{platform, serve::PORT_FILE, store};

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
/// It stays stopped until [`resume`] or the next launch, and that is settled
/// first: between two servers there is none to stop, and one about to start.
pub fn stop() -> Result<(), String> {
    STOPPED.store(true, Ordering::Relaxed);
    let home = rt().block_on(store::get_home_app_dir()).map_err(|e| format!("{e:#}"))?;
    let written = || std::fs::read_to_string(home.join(PORT_FILE)).ok();
    // launchd starts a job again when its process dies, or once it is between
    // two, so it is unloaded whether or not a server is up.
    #[cfg(target_os = "macos")]
    if launchd::unload(&home, written().as_deref().and_then(pid_in))? {
        return Ok(());
    }
    let Some(pid) = running(&home.join("serve.lock"), || pid_in(&written()?))? else {
        return Ok(());
    };
    #[cfg(unix)]
    // SAFETY: no pointers; a pid that is gone answers an error.
    if unsafe { libc::kill(pid as i32, libc::SIGTERM) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // No SIGTERM to send there, so its agents go with it. Waited out, since an
    // update's installer runs next and would find the file still in use.
    #[cfg(windows)]
    {
        platform::kill_tree(pid);
        for _ in 0..TRIES {
            if !platform::pid_alive(pid) {
                break;
            }
            std::thread::sleep(STEP);
        }
    }
    Ok(())
}

const STEP: Duration = Duration::from_millis(100);
const TRIES: u32 = 20;

/// The pid of the server holding `lock`, or `None` where nothing does. One that
/// is starting holds it before `pid` says so, and is waited for.
fn running(lock: &Path, pid: impl Fn() -> Option<u32>) -> Result<Option<u32>, String> {
    for _ in 0..TRIES {
        if !held(lock) {
            return Ok(None);
        }
        if let Some(pid) = pid().filter(|pid| platform::pid_alive(*pid)) {
            return Ok(Some(pid));
        }
        std::thread::sleep(STEP);
    }
    Err("a server runs, and serve-port does not say which".into())
}

/// Whether a server is alive to hold its lock.
fn held(lock: &Path) -> bool {
    std::fs::File::open(lock).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// `serve-port` holds the port, the binary's stamp and the pid, a line each.
fn pid_in(written: &str) -> Option<u32> {
    written.lines().nth(2)?.trim().parse().ok().filter(|pid| *pid > 1)
}

/// The home a launchd job's plist names, resolved: no `DRAY_HOME`, and one that
/// is `~/.dray`, are one home.
pub fn plist_home(plist: &str) -> Option<PathBuf> {
    let named = plist
        .split_once("<key>DRAY_HOME</key><string>")
        .and_then(|(_, rest)| rest.split_once("</string>"));
    let home = match named {
        Some((home, _)) => PathBuf::from(home),
        None => std::env::home_dir()?.join(".dray"),
    };
    Some(std::fs::canonicalize(&home).unwrap_or(home))
}

#[cfg(target_os = "macos")]
mod launchd {
    use std::path::Path;
    use std::process::{Command, Output};

    /// The release app's own server.
    const APP: &str = "com.yogesh.dray.server";
    /// One `dray server start` set up.
    const SERVE: &str = "com.yogesh.dray-serve";

    fn launchctl(args: &[&str]) -> Result<Output, String> {
        Command::new("/bin/launchctl")
            .args(args)
            .output()
            .map_err(|e| format!("could not run launchctl: {e}"))
    }

    fn target(label: &str) -> String {
        // SAFETY: no arguments, no failure mode.
        format!("gui/{}/{label}", unsafe { libc::getuid() })
    }

    /// Unloads the jobs that serve `home`: the app's own by the home its file
    /// names, since it may have no process now, and whichever runs `pid`.
    /// Whether `pid` was one's, so there is nothing left to stop.
    pub fn unload(home: &Path, pid: Option<u32>) -> Result<bool, String> {
        let runs = |label| {
            launchctl(&["print", &target(label)]).is_ok_and(|out| {
                let its = super::pid_of_job(&String::from_utf8_lossy(&out.stdout));
                out.status.success() && its.is_some() && its == pid
            })
        };
        let (app, serve) = (runs(APP), runs(SERVE));
        if app || names(home) {
            launchctl(&["bootout", &target(APP)])?;
        }
        if serve {
            launchctl(&["bootout", &target(SERVE)])?;
        }
        Ok(app || serve)
    }

    fn names(home: &Path) -> bool {
        let file = std::env::home_dir().map(|dir| dir.join(format!("Library/LaunchAgents/{APP}.plist")));
        let plist = file.and_then(|file| std::fs::read_to_string(file).ok());
        let home = std::fs::canonicalize(home).unwrap_or(home.into());
        plist.and_then(|plist| super::plist_home(&plist)) == Some(home)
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
        // A program another test starts holds this file too, until it is running.
        let freed = || {
            std::thread::sleep(std::time::Duration::from_millis(10));
            !held(&path)
        };
        assert!((0..500).any(|_| freed()));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_server_still_starting_is_waited_for() {
        let path = std::env::temp_dir().join(format!("{}.serve.lock", ui_base::new_id()));
        let me = std::process::id();
        assert_eq!(running(&path, || Some(me)), Ok(None), "that pid is no server's");
        let server = std::fs::File::create(&path).unwrap();
        server.lock().unwrap();
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        gone.wait().unwrap();
        let asked = std::cell::Cell::new(0);
        let pid = || {
            asked.set(asked.get() + 1);
            // The last server's, until this one writes its own.
            Some(if asked.get() < 3 { gone.id() } else { me })
        };
        assert_eq!(running(&path, pid), Ok(Some(me)));
        drop(server);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_job_says_its_pid_while_it_runs() {
        let up = "gui/501/com.yogesh.dray.server = {\n\tactive count = 1\n\tstate = running\n\n\tpid = 812\n}";
        assert_eq!(pid_of_job(up), Some(812));
        assert_eq!(pid_of_job("gui/501/x = {\n\tstate = not running\n}"), None);
    }
}
