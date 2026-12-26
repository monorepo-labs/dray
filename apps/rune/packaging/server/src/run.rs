//! The other half: this same binary run with `--serve`, with no window.
//!
//! It is the core's `run_beside_app`, not the `run_mac` the Tauri app's server
//! uses, which is built only with Tauri. What it still can't do is under "The
//! server" in packaging/README.md.

use std::path::Path;
#[cfg(unix)]
use std::time::Duration;

use ui_base::dray_core::{analytics, heap, install_tls, platform, serve, store};
#[cfg(unix)]
use ui_base::dray_core::{remote_access, session};

/// Past this the log starts over: whoever opened it only ever appends.
const LOG_LIMIT: u64 = 10 << 20;

/// Whether this process was started to be the server.
pub fn asked() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == "--serve")
}

/// Serves until told to stop. First thing in `main`: it moves the environment
/// and marks what it inherited, both before any thread or child.
pub fn run() -> ! {
    heap::tune();
    #[cfg(target_os = "linux")]
    leave_the_mount();
    // What a Windows login command names as flags, having no environment.
    platform::apply_launch_args(std::env::args().skip(2).collect());
    install_tls();
    #[cfg(windows)]
    platform::hidden_console();
    // One of its own, a worker for each core: `rt` is the app's, with one.
    let rt = tokio::runtime::Runtime::new().expect("a runtime starts");
    let failed = rt.block_on(async {
        analytics::install_panic_hook();
        if let Ok(home) = store::get_home_app_dir().await {
            trim(&home.join(serve::SERVER_LOG));
        }
        #[cfg(unix)]
        tokio::spawn(stop_when_told());
        serve::run_beside_app().await
    });
    if let Err(e) = failed {
        eprintln!("dray --serve: {e:#}");
        std::process::exit(1);
    }
    std::process::exit(0)
}

/// The server has an AppImage mount of its own, which no agent may hold open or
/// find named in its environment.
#[cfg(target_os = "linux")]
fn leave_the_mount() {
    part_desktop::appimage::cloexec();
    if !part_desktop::appimage::running() {
        return;
    }
    for (key, value) in part_desktop::appimage::env_undo() {
        // SAFETY: before any thread.
        unsafe {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

fn trim(log: &Path) {
    if std::fs::metadata(log).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let emptied = std::fs::OpenOptions::new()
            .write(true)
            .open(log)
            .and_then(|f| f.set_len(0));
        if let Err(e) = emptied {
            eprintln!("could not empty {}: {e}", log.display());
        }
    }
}

/// Quit completely, launchd and a shutdown all send SIGTERM. Its agents end
/// with it, as a settle ends them, and what outlasts that is killed: a dev
/// server, or an agent the next launch would resume a second copy of. Walked
/// before the agents go too, or what they started no longer says whose it was
/// (`serve.rs`'s `shut_down`). Remote access's address goes too.
#[cfg(unix)]
async fn stop_when_told() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
        return;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
    session::hold_sends();
    remote_access::stop_on_exit();
    let walk = || tokio::task::spawn_blocking(|| under(std::process::id(), &processes()));
    let mut tree = walk().await.unwrap_or_default();
    let _ = tokio::time::timeout(Duration::from_secs(3), session::manager().stop_all()).await;
    tree.extend(walk().await.unwrap_or_default());
    tree.into_iter().for_each(platform::kill);
    // `_exit`, since dictation's engine aborts in its own exit handler on a Mac.
    // SAFETY: ends the process, whatever its state.
    unsafe { libc::_exit(0) }
}

/// Every process and the one that started it.
#[cfg(unix)]
fn processes() -> Vec<(u32, u32)> {
    let listed = std::process::Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .output();
    let text = listed
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let pair = |line: &str| {
        let mut ids = line.split_whitespace().map(str::parse);
        Some((ids.next()?.ok()?, ids.next()?.ok()?))
    };
    text.lines().filter_map(pair).collect()
}

/// Every process below `root`, and not `root`.
#[cfg(unix)]
fn under(root: u32, processes: &[(u32, u32)]) -> Vec<u32> {
    let mut found = vec![root];
    let mut at = 0;
    while let Some(&parent) = found.get(at) {
        let children = processes
            .iter()
            .filter(|(pid, of)| *of == parent && !found.contains(pid));
        let children: Vec<u32> = children.map(|(pid, _)| *pid).collect();
        found.extend(children);
        at += 1;
    }
    found.split_off(1)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_server_started_and_not_itself() {
        let list = [(1, 0), (10, 1), (11, 10), (12, 11), (20, 1), (0, 0)];
        assert_eq!(under(10, &list), [11, 12]);
        assert!(under(20, &list).is_empty());
        let me = std::process::id();
        assert!(processes().iter().any(|(pid, _)| *pid == me));
    }
}
