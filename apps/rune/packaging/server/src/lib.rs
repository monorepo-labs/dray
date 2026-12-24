//! This machine's server, for an installed Dray: the app's own binary run
//! again with `--serve`, as the Tauri app's is (`main.rs`, `launchd.rs`).
//!
//! A release build alone starts one. A debug build attaches to whatever serves
//! its `DRAY_HOME`, as `./scratch app` has it.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use rune::App as Host;
use serde_json::json;
use ui_base::dray_core::{serve, store};
use ui_base::{App, Part, error_text, rune};

#[cfg(not(target_os = "macos"))]
mod child;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod launchd;
mod run;

#[cfg(not(target_os = "macos"))]
use child as job;
#[cfg(target_os = "macos")]
use launchd as job;

pub use run::{asked, run};

/// Between a server going and the next being started, so one that dies at once
/// is not tried in a tight loop.
const HOLD: Duration = Duration::from_secs(1);
/// How long a server has to take its home, before another is tried.
const STARTING: Duration = Duration::from_secs(5);

pub struct Server;

#[derive(Default)]
struct State {
    asked_to_restart: bool,
}

/// The file to start a server from. Read while the app starts: once an update
/// renames over it, Linux's `current_exe` names the file that is gone.
static BINARY: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    #[cfg(target_os = "linux")]
    if let Some(file) = part_desktop::appimage::file() {
        return Some(file);
    }
    std::env::current_exe().ok()
});

/// Set once this launch's job is looked at: until then nobody knows whether the
/// one loaded is another build's.
static LOOKED: OnceLock<()> = OnceLock::new();

impl Part for Server {
    fn id(&self) -> &'static str {
        "server"
    }

    fn window(&self, host: Host<App>, _: &mut App) -> Host<App> {
        if cfg!(debug_assertions) {
            return host;
        }
        LazyLock::force(&BINARY);
        let keeper = std::thread::Builder::new().name("server".into()).spawn(keep);
        if let Err(e) = keeper {
            log::error!("nothing will start a server: {e}");
        }
        host
    }

    /// One that outlived an update still runs the old code. Asked once a
    /// launch: two installs on one home would otherwise take turns restarting
    /// each other's (#495).
    fn connected(&self, app: &mut App) {
        let Some(handle) = app.handle().filter(|_| !cfg!(debug_assertions)) else {
            return;
        };
        if app.part_mut::<State>().asked_to_restart {
            return;
        }
        std::thread::spawn(move || {
            LOOKED.wait();
            if home().is_some_and(|home| job::reload_pending() || outdated(&home)) {
                handle.update(|app, _| restart(app));
            }
        });
    }
}

fn restart(app: &mut App) {
    if std::mem::replace(&mut app.part_mut::<State>().asked_to_restart, true) {
        return;
    }
    log::info!("the server is another build's; it restarts once idle");
    app.call("restart_when_idle", json!({}), |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("could not ask the server to restart: {}", error_text(&e));
        }
    });
}

fn home() -> Option<PathBuf> {
    static HOME: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        let made = rt().block_on(store::get_home_app_dir());
        made.inspect_err(|e| log::error!("no home for a server: {e:#}")).ok()
    });
    HOME.clone()
}

/// For the core's async functions, on threads of this crate's own.
fn rt() -> &'static tokio::runtime::Runtime {
    static RT: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        let mut one = tokio::runtime::Builder::new_multi_thread();
        one.worker_threads(1).enable_all().build().expect("a runtime starts")
    });
    &RT
}

/// Has a server on this home for as long as the app runs.
fn keep() {
    let (Some(home), Some(binary)) = (home(), BINARY.as_deref()) else {
        return;
    };
    let lock = home.join("serve.lock");
    loop {
        // Asked for by Quit completely, a moment before the app ends, or by an
        // update, whose installer can't replace a file that runs.
        while part_desktop::server::stopped() {
            std::thread::sleep(HOLD);
        }
        if let Err(e) = job::reload_if_pending() {
            log::warn!("could not load the server's new job: {e}");
        }
        if let Err(e) = job::ensure(binary, &home, held(&lock)) {
            log::warn!("could not start the server: {e}");
        }
        LOOKED.get_or_init(|| ());
        let mut waited = Duration::ZERO;
        while !held(&lock) && waited < STARTING {
            std::thread::sleep(Duration::from_millis(100));
            waited += Duration::from_millis(100);
        }
        wait_until_free(&lock);
        std::thread::sleep(HOLD);
    }
}

/// Whether a server is alive on this home. It holds `serve.lock` for its life,
/// where `serve-port` outlives it.
fn held(lock: &Path) -> bool {
    std::fs::File::open(lock).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// Blocks while a server is alive, asking nothing meanwhile.
fn wait_until_free(lock: &Path) {
    let Ok(file) = std::fs::File::open(lock) else { return };
    // Dropped at once: a server starting now must be able to take it.
    if file.lock().is_err() {
        // A disk that has no locks, where servers find each other by socket.
        std::thread::sleep(Duration::from_secs(30));
    }
}

/// Whether the server up now was started from another build of this app. A
/// `dray-serve` on this home answers for itself, on a release channel of its own.
fn outdated(home: &Path) -> bool {
    let Ok(written) = std::fs::read_to_string(home.join(serve::PORT_FILE)) else {
        return false;
    };
    let Some((stamp, pid)) = started(&written) else {
        return false;
    };
    serve::exe_stamp().is_some_and(|ours| ours != stamp) && job::is_app(pid)
}

/// The stamp and the pid in `serve-port`, under the port.
fn started(written: &str) -> Option<(&str, u32)> {
    let mut lines = written.lines().skip(1).map(str::trim);
    Some((lines.next()?, lines.next()?.parse().ok()?))
}

/// What the app was started with that its server must share, for one started
/// by the system rather than by the app: without `DRAY_HOME` it would serve
/// another home.
#[cfg(any(not(target_os = "linux"), test))]
fn shared_env() -> Vec<(&'static str, String)> {
    ["DRAY_HOME", "DRAY_NO_ANALYTICS"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()).map(|v| (k, v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_says_what_it_started_from() {
        assert_eq!(started("7341\n1766570000.5\n4242\n"), Some(("1766570000.5", 4242)));
        assert_eq!(started("7341\n"), None, "one from before it said");
    }

    #[test]
    fn waits_for_a_server_to_let_go() {
        let path = std::env::temp_dir().join(format!("{}.serve.lock", ui_base::new_id()));
        let server = std::fs::File::create(&path).unwrap();
        server.lock().unwrap();
        assert!(held(&path));
        let waiting = std::thread::spawn({
            let path = path.clone();
            move || wait_until_free(&path)
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());
        drop(server);
        waiting.join().unwrap();
        assert!(!held(&path), "and holds nothing itself");
        std::fs::remove_file(path).unwrap();
    }
}
