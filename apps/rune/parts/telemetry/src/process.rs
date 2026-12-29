//! What only this process can say of itself: that it launched, and how it died.
//!
//! In React a throw reached the window and was sent as minified frames. Here
//! one is a panic, which the core already reports for the Tauri app by the
//! `file:line` it came from and never by its message, so this is that code.

use std::collections::HashSet;
use std::panic::PanicHookInfo;
use std::sync::{Mutex, Once, OnceLock, PoisonError};

use dray_core::analytics::{FeedCount, FeedKept};
use dray_core::{analytics, crash};
use serde_json::json;
use tokio::runtime::{Builder, Runtime};

/// Kept for the life of the process: the crash marker beats on it.
static RUNTIME: OnceLock<Runtime> = OnceLock::new();

type Hook = Box<dyn Fn(&PanicHookInfo) + Send + Sync>;

/// Reports panics from here on. Parts start again when the window reloads, and
/// a second hook on the first would report everything twice.
pub(crate) fn watch_panics() {
    static WATCHING: Once = Once::new();
    WATCHING.call_once(|| {
        if let Some(report) = reporter() {
            chain(report);
        }
    });
}

/// Sets a hook that hands `report` each place that panics once a run, and the
/// hook already there every panic. The window survives one, so a handler that
/// fails on every click is one failure, as in `scriptErrors.ts`. This is the one
/// place a panic is counted: whoever is told of a caught one hears it after this.
fn chain(report: Hook) {
    let seen = Mutex::new(HashSet::new());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(|at| (at.file(), at.line()));
        let first = seen.lock().unwrap_or_else(PoisonError::into_inner).insert(place);
        if first {
            report(info);
        }
        previous(info);
    }));
}

/// The core's own hook, taken back out. It sends on whatever runtime the
/// panicking thread is in, and the UI thread is in none.
fn reporter() -> Option<Hook> {
    let built = Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("telemetry")
        .enable_all()
        .build();
    let runtime = match built {
        Ok(runtime) => RUNTIME.get_or_init(|| runtime),
        Err(e) => {
            log::warn!("no runtime to report on: {e}");
            return None;
        }
    };
    dray_core::install_tls();
    let previous = std::panic::take_hook();
    // It calls the hook it finds, which `chain` calls too.
    std::panic::set_hook(Box::new(|_| {}));
    analytics::install_panic_hook();
    let core = std::panic::take_hook();
    std::panic::set_hook(previous);
    Some(Box::new(move |info| {
        let _inside = runtime.enter();
        core(info);
    }))
}

/// Counts the launch, and reports the crash an earlier run left behind. Once
/// the window is up: a launch that never opened one is not a crash.
pub(crate) fn launched(feed: bool) {
    let Some(runtime) = RUNTIME.get() else { return };
    runtime.spawn(async {
        analytics::track("app_started", json!({}));
        crash::arm("rune").await;
    });
    runtime.spawn(async move {
        // The day says whether the Feed is on.
        analytics::feed_is(feed).await;
        // A window that opens frontmost may never report gaining focus.
        analytics::track_active_day();
        match feed {
            true => analytics::feed_day().await,
            false => analytics::flush_feed().await,
        }
    });
}

/// Counts the Feed's switch moving, and keeps where it stands for the days to come.
pub(crate) fn feed_turned(off: Option<FeedKept>) {
    let Some(runtime) = RUNTIME.get() else { return };
    runtime.spawn(async move {
        analytics::feed_turned(off);
        analytics::feed_is(off.is_none()).await;
        if off.is_none() {
            analytics::feed_day().await;
        }
    });
}

/// Counts something in the Feed's day.
pub(crate) fn feed_count(what: FeedCount) {
    if let Some(runtime) = RUNTIME.get() {
        runtime.spawn(analytics::feed_count(what));
    }
}

/// Notes that the app was used today with the Feed on.
pub(crate) fn feed_day() {
    if let Some(runtime) = RUNTIME.get() {
        runtime.spawn(analytics::feed_day());
    }
}

/// Marks this run as ended on purpose, or the next would report a crash.
pub(crate) fn quit() {
    crash::clean_exit();
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static REPORTED: AtomicUsize = AtomicUsize::new(0);
    static HEARD: AtomicUsize = AtomicUsize::new(0);

    /// Counts in `to` what this test panics with, and no other test's.
    fn counting(to: &'static AtomicUsize) -> Hook {
        let here = std::thread::current().id();
        Box::new(move |_| {
            if std::thread::current().id() == here {
                to.fetch_add(1, Ordering::SeqCst);
            }
        })
    }

    #[test]
    fn a_place_that_panics_again_is_reported_once_and_still_heard() {
        let printing = std::panic::take_hook();
        std::panic::set_hook(counting(&HEARD));
        chain(counting(&REPORTED));
        for _ in 0..3 {
            assert!(std::panic::catch_unwind(|| panic!("on every click")).is_err());
        }
        assert!(std::panic::catch_unwind(|| panic!("somewhere else")).is_err());
        let counts = (REPORTED.load(Ordering::SeqCst), HEARD.load(Ordering::SeqCst));
        std::panic::set_hook(printing);
        assert_eq!(counts, (2, 4));
    }
}
