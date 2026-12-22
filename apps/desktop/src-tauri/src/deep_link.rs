//! `dray://` links, such as drayhq.com's Open Dray button. Every link opens
//! and focuses the app, and nothing reads its path yet.
//!
//! The phones own `dray://connect` (a pairing QR) and `dray://auth/callback`
//! (their sign-in, #1743). The desktop signs in through a loopback callback
//! instead, so neither should reach it, and here they focus the app like any
//! other link. Never log a link: a phone's callback carries a one-time code.

use tauri::{AppHandle, Manager, Runtime};

/// Adds the two plugins a link needs. A link to a running app is a second
/// launch on Linux and Windows, so single-instance hands its arguments over
/// and exits; on a Mac, LaunchServices sends the running app an `Opened`
/// event instead.
///
/// A dev build skips both: worktree builds run side by side and beside the
/// release, which share one identifier, and the scheme belongs to the release.
pub fn plugins<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    if crate::is_dev() {
        return builder;
    }
    // First, so a second copy exits before any other plugin starts.
    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| focus(app)))
        .plugin(tauri_plugin_deep_link::init())
}

/// Listens for links and, in an AppImage, registers the scheme. A .deb, .rpm
/// and the Windows installers declare it at install, and a Mac bundle in its
/// Info.plist; an AppImage is never installed, so it writes its own handler
/// file pointing at wherever it sits now.
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    let Some(links) = app.try_state::<tauri_plugin_deep_link::DeepLink<R>>() else {
        return;
    };
    let handle = app.clone();
    links.on_open_url(move |_| focus(&handle));
    #[cfg(target_os = "linux")]
    if app.env().appimage.is_some() {
        if let Err(e) = links.register_all() {
            eprintln!("[deep link register err] {e}");
        }
    }
}

fn focus<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
