//! The app's unclean-exit marker: how a crash nothing could report from is
//! counted on the next launch.
//!
//! A native crash (WebKit, CEF, a segfault, an OOM kill, `kill -9`) runs no
//! Rust at all, and a panic on the main thread takes the process before its
//! report's POST lands. So the app writes `app-running.json` into its home
//! once it is up ([`arm`]), and removes it on a clean quit ([`clean_exit`]). A
//! launch that finds one reports `error{kind: unclean_exit}`, and any panic
//! that run recorded but never got out.
//!
//! `app.lock` beside it is held for the app's life, and is what says a marker
//! belongs to a run that is over: a pid check reads a crashed run's pid, reused
//! by anything since, as the app still running.
//!
//! The app alone: its background server runs on launchd or systemd, which
//! restart it, and reports its own way.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;

/// The file names of the app called `name`: its marker, then its lock.
fn names(name: &str) -> (String, String) {
    (format!("{name}-running.json"), format!("{name}.lock"))
}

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
    /// The run quit cleanly with panics still owed, kept here for the next
    /// launch to send; it reports no crash.
    #[serde(default)]
    clean: bool,
}

/// This run's marker, `None` until [`arm`]. Kept past [`clean_exit`], marked
/// clean, so a report landing during shutdown can still settle its panic.
static MARKER: Mutex<Option<(PathBuf, Marker)>> = Mutex::new(None);

/// A clean quit has begun. Set before [`MARKER`] is locked, so an [`arm`] still
/// running sees it under that lock and writes nothing, or has published a
/// marker [`clean_exit`] then finds.
static QUIT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Set while this thread holds [`MARKER`]: a panic inside the write would
    /// otherwise re-enter the hook and wait on its own lock forever.
    static HOLDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `edit` on this run's marker and saves it, where one is armed. After a
/// clean quit only `after_quit` edits run — a report landing then must still
/// settle its panic — and a clean marker owing nothing is removed.
fn with_marker(after_quit: bool, edit: impl FnOnce(&mut Marker)) {
    if HOLDING.with(|h| h.get()) {
        return;
    }
    let mut guard = MARKER.lock().unwrap_or_else(|e| e.into_inner());
    let Some((path, marker)) = guard.as_mut() else {
        return;
    };
    if marker.clean && !after_quit {
        return;
    }
    HOLDING.with(|h| h.set(true));
    edit(marker);
    if marker.clean && marker.owed.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        write(path, marker);
    }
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

/// Takes the marker an earlier run left, removing it so it reports once.
/// Only ever called holding the lock, so that run is over.
fn take_left(path: &Path) -> Option<Marker> {
    let bytes = std::fs::read(path).ok()?;
    std::fs::remove_file(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Takes `lock` for the life of this process, or `false` where another app
/// on this home holds it. The kernel lets go when the process ends, however it
/// ends.
fn hold_lock(lock: &Path) -> bool {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock);
    match file {
        Ok(file) if file.try_lock().is_ok() => {
            std::mem::forget(file);
            true
        }
        Ok(_) => false,
        Err(e) => {
            eprintln!("[crash marker err] {e}");
            false
        }
    }
}

/// Starts this run's marker and reports the one a crashed run left. Called
/// once the app is up, after single-instance has sent any second launch away,
/// so a second instance never claims the first one's marker. `name` starts its
/// file names, so the Rune app beside this one on the same home reads its own.
pub async fn arm(name: &str) {
    let home = match crate::store::get_home_app_dir().await {
        Ok(home) => home,
        Err(e) => return eprintln!("[crash marker err] {e:#}"),
    };
    let (file, lock) = names(name);
    // Another app of this name is running on this home and owns the marker.
    if !hold_lock(&home.join(lock)) {
        return;
    }
    let path = home.join(file);
    let left = {
        let mut armed = MARKER.lock().unwrap_or_else(|e| e.into_inner());
        if QUIT.load(Ordering::SeqCst) {
            return;
        }
        let left = take_left(&path);
        let started = now();
        let marker = Marker {
            version: crate::about::version().into(),
            started,
            alive: started,
            panicked: false,
            owed: Vec::new(),
            clean: false,
        };
        write(&path, &marker);
        *armed = Some((path, marker));
        left
    };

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
        with_marker(false, |m| {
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

/// What an earlier run's marker reports: the crash, unless it quit cleanly,
/// then each panic it owed. Carries that run's version, which may not be this
/// one's.
fn report(left: &Marker) {
    for (kind, props) in reports(left) {
        crate::analytics::error(kind, props);
    }
}

fn reports(left: &Marker) -> Vec<(&'static str, serde_json::Value)> {
    let version = &left.version;
    let channel = crate::about::channel(version);
    let mut out = Vec::new();
    if !left.clean {
        out.push((
            "unclean_exit",
            json!({
                "app_version": version,
                "channel": channel,
                "panicked": left.panicked,
                "uptime": uptime_bucket(left.alive.saturating_sub(left.started)),
            }),
        ));
    }
    for panic in &left.owed {
        out.push((
            "panic",
            json!({
                "app_version": version,
                "channel": channel,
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
    with_marker(false, |m| {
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
    with_marker(true, |m| m.owed.retain(|p| p != panic));
}

/// A clean quit: the marker goes, and no beat or panic writes it back this
/// run. Panics still owed stay in it, marked clean, for the next launch to
/// send, unless their report lands before the process ends.
pub fn clean_exit() {
    QUIT.store(true, Ordering::SeqCst);
    with_marker(true, |m| m.clean = true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker() -> Marker {
        Marker {
            version: "1.2.3".into(),
            started: 1000,
            alive: 1000 + 125,
            panicked: true,
            owed: Vec::new(),
            clean: false,
        }
    }

    /// One app per home holds the lock, and a marker is taken once.
    #[test]
    fn the_lock_admits_one_app_and_a_marker_is_taken_once() {
        let dir = std::env::temp_dir().join(format!("dray-crash-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, lock) = names("app");
        let path = dir.join(file);

        assert!(hold_lock(&dir.join(&lock)));
        assert!(!hold_lock(&dir.join(&lock)));
        // Another app on the same home is neither kept out nor read as this one.
        let (other_file, other_lock) = names("rune");
        assert!(hold_lock(&dir.join(other_lock)));
        write(&dir.join(other_file), &marker());
        assert!(take_left(&path).is_none());

        write(&path, &marker());
        assert_eq!(take_left(&path).unwrap().version, "1.2.3");
        assert!(!path.exists());
        assert!(take_left(&path).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A clean quit that still owed a panic sends the panic and no crash.
    #[test]
    fn a_clean_quit_reports_only_its_owed_panics() {
        let mut left = marker();
        left.clean = true;
        assert!(reports(&left).is_empty());
        left.owed.push(Panic { location: Some("src/a.rs:1".into()), thread: None });
        let sent = reports(&left);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "panic");
    }

    /// A crash says its version, whether it panicked and how long it ran,
    /// and each owed panic goes once, marked late.
    #[test]
    fn a_crash_reports_closed_tags_and_its_owed_panics() {
        let mut left = marker();
        left.owed.push(Panic { location: Some("src/lib.rs:12".into()), thread: Some("main".into()) });
        let sent = reports(&left);
        assert_eq!(
            sent[0],
            ("unclean_exit", json!({ "app_version": "1.2.3", "channel": "stable", "panicked": true, "uptime": "1m_10m" }))
        );
        assert_eq!(
            sent[1],
            (
                "panic",
                json!({ "app_version": "1.2.3", "channel": "stable", "location": "src/lib.rs:12", "thread": "main", "late": true })
            )
        );
        assert_eq!(sent.len(), 2);

        // The run that crashed may be from the other channel.
        left.version = "1.2.3-beta.1".into();
        assert!(reports(&left).iter().all(|(_, props)| props["channel"] == "beta"));
    }

    /// A panic owed at a clean quit stays on disk, marked clean, until its
    /// live report lands, which then takes the file; no beat or panic writes
    /// it back after the quit. The only test touching `MARKER`.
    #[test]
    fn a_report_landing_after_a_clean_quit_settles_its_panic() {
        let dir = std::env::temp_dir().join(format!("dray-crash-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(names("app").0);
        let mut fresh = marker();
        fresh.panicked = false;
        *MARKER.lock().unwrap() = Some((path.clone(), fresh));

        let panic = Panic { location: Some("src/a.rs:1".into()), thread: None };
        assert!(record_panic(&panic));
        clean_exit();
        let saved: Marker = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(saved.clean && saved.owed == vec![panic.clone()]);

        assert!(!record_panic(&Panic { location: None, thread: None }));
        panic_sent(&panic);
        assert!(!path.exists());

        *MARKER.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(dir);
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
