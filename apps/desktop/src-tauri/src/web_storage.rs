//! Keeps a launch right after a kill from opening as a brand new app.
//!
//! WebKit's network process outlives a killed app by up to a few seconds and
//! closes localStorage under an exclusive lock: a slow disk holds it there, and
//! in an AppImage, whose mount went with the app, so does its own crash. The
//! next launch opens that database once, never retries a "busy", and runs on an
//! empty store: onboarding or the sign-in page, with every setting still on
//! disk.

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use tauri::{plugin::TauriPlugin, Manager, Runtime};

/// Past this the app opens anyway: a network process that never exits must not
/// keep Dray shut.
const MAX_WAIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);

/// SQLite's lock bytes (`PENDING_BYTE` and the 511 after it), the same in every
/// database. Any open WAL connection holds one of them.
const LOCK_START: libc::off_t = 0x4000_0000;
const LOCK_LEN: libc::off_t = 512;

/// Added after single-instance, whose second launch has to be sent away rather
/// than wait on the running app. Plugins start before any window exists.
///
/// A dev build skips it: worktree builds share one identifier, so another one
/// running would hold every launch for the whole wait.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("web-storage")
        .setup(|app, _| {
            if !crate::is_dev() {
                if let Ok(dir) = app.path().app_local_data_dir() {
                    wait_until_free(&dir.join("localstorage"), MAX_WAIT);
                }
            }
            Ok(())
        })
        .build()
}

/// Waits for every localStorage database in `dir` to be let go, or for `max`.
fn wait_until_free(dir: &Path, max: Duration) {
    let started = Instant::now();
    while in_use(dir) {
        if started.elapsed() >= max {
            eprintln!("[web storage] still held after {max:?}, opening anyway");
            return;
        }
        std::thread::sleep(POLL);
    }
}

fn in_use(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "localstorage"))
        .any(|p| File::open(p).is_ok_and(|f| locked(&f)))
}

/// Whether another process holds any of SQLite's locks on `db`. Only asks, so
/// it can never be the lock WebKit finds in its way.
fn locked(db: &File) -> bool {
    // SAFETY: `flock` is plain integers, for which zero is valid, and the fd
    // outlives the call.
    unsafe {
        let mut lock: libc::flock = std::mem::zeroed();
        lock.l_type = libc::F_WRLCK as _;
        lock.l_whence = libc::SEEK_SET as _;
        lock.l_start = LOCK_START;
        lock.l_len = LOCK_LEN;
        libc::fcntl(db.as_raw_fd(), libc::F_GETLK, &mut lock) == 0 && lock.l_type != libc::F_UNLCK as libc::c_short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another process holding the database, as WebKit's does, for `ms`. Forked,
    /// since a process never sees its own locks.
    fn hold(db: &Path, start: libc::off_t, ms: u32) -> libc::pid_t {
        let file = File::options().read(true).write(true).open(db).unwrap();
        // SAFETY: the child makes only async-signal-safe calls and `_exit`s.
        let pid = unsafe {
            let mut lock: libc::flock = std::mem::zeroed();
            lock.l_type = libc::F_RDLCK as _;
            lock.l_whence = libc::SEEK_SET as _;
            lock.l_start = start;
            lock.l_len = 1;
            let pid = libc::fork();
            if pid == 0 {
                libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock);
                libc::usleep(ms * 1000);
                libc::_exit(0);
            }
            pid
        };
        assert!(pid > 0);
        pid
    }

    #[test]
    fn waits_for_the_last_run_to_let_go_and_never_past_the_cap() {
        let dir = std::env::temp_dir().join(format!("dray-web-storage-{}", uuid::Uuid::new_v4().simple()));
        assert!(!in_use(&dir), "a first launch has no folder yet");
        std::fs::create_dir_all(&dir).unwrap();
        let waited = |max| {
            let t = Instant::now();
            wait_until_free(&dir, max);
            t.elapsed()
        };
        let db = dir.join("tauri_localhost_0.localstorage");
        std::fs::write(&db, "").unwrap();
        assert!(waited(Duration::from_secs(5)) < Duration::from_secs(1), "waited on a free one");

        // A byte of the shared range: what an open, idle connection holds.
        let pid = hold(&db, LOCK_START + 2, 1500);
        while !in_use(&dir) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(waited(Duration::from_millis(100)) < Duration::from_secs(1), "waited past the cap");
        assert!(waited(Duration::from_secs(20)) < Duration::from_secs(10));
        assert!(!in_use(&dir));
        // SAFETY: our own child, with no status wanted.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
