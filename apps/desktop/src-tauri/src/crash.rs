//! The app's unclean-exit marker: how a crash nothing could report from is
//! counted on the next launch.
//!
//! A native crash (WebKit, CEF, a segfault, an OOM kill, `kill -9`) runs no
//! Rust at all, and a panic on the main thread takes the process before its
//! report's POST lands. So the app writes `app-running.json` into its home
//! once it is up ([`arm`]), and removes it on a clean quit ([`clean_exit`]). A
//! launch that finds one left by a process no longer alive reports
//! `error{kind: unclean_exit}`, and any panic that run recorded but never got
//! out.
//!
//! The app alone: its background server runs on launchd or systemd, which
//! restart it, and reports its own way.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;

const FILE: &str = "app-running.json";

/// Panics kept for the next launch at most. A run panicking in a loop on one
/// line keeps one; this caps a run panicking all over.
const MAX_OWED: usize = 8;

/// How often the marker says this run is still alive, which is what dates a
/// crash that wrote nothing. A minute matches the smallest uptime bucket.
const BEAT: Duration = Duration::from_secs(60);

/// A panic as reported: closed tags, never its message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Panic {
    pub location: Option<String>,
    pub thread: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Marker {
    pid: u32,
    version: String,
    /// Unix seconds.
    started: u64,
    /// Unix seconds: the last beat or panic.
    alive: u64,
    #[serde(default)]
    panicked: bool,
    /// Panics whose live report has not landed yet.
    #[serde(default)]
    owed: Vec<Panic>,
}

/// This run's marker, `None` until [`arm`] and again after [`clean_exit`], so a
/// panic during shutdown cannot write it back.
static MARKER: Mutex<Option<(PathBuf, Marker)>> = Mutex::new(None);

thread_local! {
    /// Set while this thread holds [`MARKER`]: a panic inside the write would
    /// otherwise re-enter the hook and wait on its own lock forever.
    static HOLDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `edit` on this run's marker and writes it out, where one is armed.
fn with_marker(edit: impl FnOnce(&mut Marker)) {
    if HOLDING.with(|h| h.get()) {
        return;
    }
    let mut guard = MARKER.lock().unwrap_or_else(|e| e.into_inner());
    let Some((path, marker)) = guard.as_mut() else {
        return;
    };
    HOLDING.with(|h| h.set(true));
    edit(marker);
    write(path, marker);
    HOLDING.with(|h| h.set(false));
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Write-temp and rename, so a crash mid-write leaves the old marker whole.
fn write(path: &Path, marker: &Marker) {
    let tmp = path.with_extension("json.tmp");
    let Ok(bytes) = serde_json::to_vec(marker) else {
        return;
    };
    if let Err(e) = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)) {
        eprintln!("[crash marker err] {e}");
    }
}

/// Takes a marker a dead run left behind, removing it so only one launch
/// reports it. `None` where there is none, it is unreadable, or the process
/// that wrote it is still running — a second instance, not a crash.
fn take_left(path: &Path, alive: impl Fn(u32) -> bool) -> Result<Option<Marker>, ()> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(None);
    };
    let left = serde_json::from_slice::<Marker>(&bytes).ok();
    if let Some(left) = &left {
        if left.pid != std::process::id() && alive(left.pid) {
            return Err(());
        }
    }
    // The remove is the claim: two launches racing over one marker, one wins.
    if std::fs::remove_file(path).is_err() {
        return Ok(None);
    }
    Ok(left)
}

/// Starts this run's marker and reports the one a crashed run left. Called
/// once the app is up, after single-instance has sent any second launch away,
/// so a second instance never claims the first one's marker.
pub async fn arm() {
    let path = match crate::store::get_home_app_dir().await {
        Ok(home) => home.join(FILE),
        Err(e) => return eprintln!("[crash marker err] {e:#}"),
    };
    let left = match take_left(&path, crate::platform::pid_alive) {
        Ok(left) => left,
        // Another app on this home is running and owns the marker.
        Err(()) => return,
    };

    let started = now();
    let marker = Marker {
        pid: std::process::id(),
        version: env!("CARGO_PKG_VERSION").into(),
        started,
        alive: started,
        panicked: false,
        owed: Vec::new(),
    };
    write(&path, &marker);
    *MARKER.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, marker));

    #[cfg(unix)]
    clear_on_stop_signals();

    if let Some(left) = left {
        report(&left);
    }

    let mut beat = tokio::time::interval(BEAT);
    beat.tick().await;
    loop {
        beat.tick().await;
        let mut armed = false;
        with_marker(|m| {
            m.alive = now();
            armed = true;
        });
        if !armed {
            return;
        }
    }
}

/// Signals that ask the app to end — a logout or shutdown's `SIGTERM`, a
/// closed terminal's `SIGHUP`, Ctrl-C — are an ordinary exit, not a crash, but
/// run no `RunEvent::Exit`. Each clears the marker, then puts the default back
/// and raises itself again, so the process ends exactly as it did unhandled.
/// Windows needs none: tao turns `WM_ENDSESSION` into `RunEvent::Exit`.
/// Chromium resets all three when its first tab opens; `cef::keeping_signals`
/// puts these handlers back.
#[cfg(unix)]
pub const STOP_SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT];

#[cfg(unix)]
fn clear_on_stop_signals() {
    use tokio::signal::unix::{signal, SignalKind};
    for signum in STOP_SIGNALS {
        let Ok(mut stream) = signal(SignalKind::from_raw(signum)) else {
            continue;
        };
        crate::spawn(async move {
            if stream.recv().await.is_some() {
                clean_exit();
                unsafe {
                    libc::signal(signum, libc::SIG_DFL);
                    libc::raise(signum);
                }
            }
        });
    }
}

/// What a crashed run's marker reports: the crash, then each panic it owed.
/// Carries that run's version, which may not be this one's.
fn report(left: &Marker) {
    for (kind, props) in reports(left) {
        crate::analytics::error(kind, props);
    }
}

fn reports(left: &Marker) -> Vec<(&'static str, serde_json::Value)> {
    let version = &left.version;
    let mut out = vec![(
        "unclean_exit",
        json!({
            "app_version": version,
            "panicked": left.panicked,
            "uptime": uptime_bucket(left.alive.saturating_sub(left.started)),
        }),
    )];
    for panic in &left.owed {
        out.push((
            "panic",
            json!({
                "app_version": version,
                "location": panic.location,
                "thread": panic.thread,
                "late": true,
            }),
        ));
    }
    out
}

/// How long a run lasted, as a closed word. Its start to its last beat, so a
/// crash is dated to the minute before it.
fn uptime_bucket(secs: u64) -> &'static str {
    match secs {
        s if s < 60 => "under_1m",
        s if s < 10 * 60 => "1m_10m",
        s if s < 60 * 60 => "10m_1h",
        s if s < 6 * 60 * 60 => "1h_6h",
        s if s < 24 * 60 * 60 => "6h_1d",
        _ => "over_1d",
    }
}

/// Puts a panic on disk before anything tries to send it. Synchronous, from
/// the panic hook: a panicking main thread has no time for anything else.
/// Answers whether it is owed, so the live send knows to settle it.
pub fn record_panic(panic: &Panic) -> bool {
    let mut owed = false;
    with_marker(|m| {
        m.panicked = true;
        m.alive = now();
        if !m.owed.contains(panic) && m.owed.len() < MAX_OWED {
            m.owed.push(panic.clone());
        }
        owed = m.owed.contains(panic);
    });
    owed
}

/// The live report of `panic` landed, so the next launch must not send it.
pub fn panic_sent(panic: &Panic) {
    with_marker(|m| m.owed.retain(|p| p != panic));
}

/// A clean quit: the marker goes, and nothing writes it back this run.
pub fn clean_exit() {
    if HOLDING.with(|h| h.get()) {
        return;
    }
    let taken = MARKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((path, _)) = taken {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(pid: u32) -> Marker {
        Marker { pid, version: "1.2.3".into(), started: 1000, alive: 1000 + 125, panicked: true, owed: Vec::new() }
    }

    /// A dead run's marker is taken once; a live one's is left alone.
    #[test]
    fn a_left_marker_is_claimed_once_and_only_from_a_dead_run() {
        let dir = std::env::temp_dir().join(format!("dray-crash-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);

        write(&path, &marker(424242));
        assert!(matches!(take_left(&path, |_| true), Err(())));
        assert!(path.exists());

        let left = take_left(&path, |_| false).unwrap().unwrap();
        assert_eq!(left.pid, 424242);
        assert!(!path.exists());
        assert!(take_left(&path, |_| false).unwrap().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A crash says its version, whether it panicked and how long it ran,
    /// and each owed panic goes once, marked late.
    #[test]
    fn a_crash_reports_closed_tags_and_its_owed_panics() {
        let mut left = marker(1);
        left.owed.push(Panic { location: Some("src/lib.rs:12".into()), thread: Some("main".into()) });
        let sent = reports(&left);
        assert_eq!(
            sent[0],
            ("unclean_exit", json!({ "app_version": "1.2.3", "panicked": true, "uptime": "1m_10m" }))
        );
        assert_eq!(
            sent[1],
            (
                "panic",
                json!({ "app_version": "1.2.3", "location": "src/lib.rs:12", "thread": "main", "late": true })
            )
        );
        assert_eq!(sent.len(), 2);
    }

    #[test]
    fn uptime_reads_as_a_bucket() {
        assert_eq!(uptime_bucket(0), "under_1m");
        assert_eq!(uptime_bucket(59), "under_1m");
        assert_eq!(uptime_bucket(60), "1m_10m");
        assert_eq!(uptime_bucket(3600), "1h_6h");
        assert_eq!(uptime_bucket(90_000), "over_1d");
    }
}
