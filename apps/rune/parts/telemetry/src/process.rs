//! What only this process can say of itself: that it launched, and how it died.
//!
//! In React a throw reached the window and was sent as minified frames. Here
//! one is a panic, which the core already reports for the Tauri app by the
//! `file:line` it came from and never by its message, so this is that code.

use std::sync::OnceLock;

use dray_core::{analytics, crash};
use serde_json::json;
use tokio::runtime::{Builder, Runtime};

/// Kept for the life of the process: the crash marker beats on it.
static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// Reports panics from here on. The core's hook sends on whatever runtime the
/// panicking thread is in, and the UI thread is in none.
pub(crate) fn watch_panics() {
    let built = Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("telemetry")
        .enable_all()
        .build();
    let runtime = match built {
        Ok(runtime) => RUNTIME.get_or_init(|| runtime),
        Err(e) => return log::warn!("no runtime to report on: {e}"),
    };
    dray_core::install_tls();
    analytics::install_panic_hook();
    let core = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _inside = runtime.enter();
        core(info);
    }));
}

/// Counts the launch, and reports the crash an earlier run left behind. Once
/// the window is up: a launch that never opened one is not a crash.
pub(crate) fn launched() {
    let Some(runtime) = RUNTIME.get() else { return };
    runtime.spawn(async {
        analytics::track("app_started", json!({}));
        // A window that opens frontmost may never report gaining focus.
        analytics::track_active_day();
        dray_core::spawn(analytics::flush_remote_turns());
        crash::arm().await;
    });
}

/// Marks this run as ended on purpose, or the next would report a crash.
pub(crate) fn quit() {
    crash::clean_exit();
}
