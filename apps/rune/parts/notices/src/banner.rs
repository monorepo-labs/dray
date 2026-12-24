//! Desktop banners (`lib/notify.ts` and the Tauri side's `notifications.rs`).

use std::path::PathBuf;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rune_notify::{Identity, Notification};
use ui_base::{App, NoticeKind, Sound};

/// How long a banner stays, and so how long its click is waited on.
const UP: Duration = Duration::from_secs(60);
const SESSION: &str = "session";

/// Posts a banner whose click brings the window forward on `session`. A failure
/// is silent: the sidebar's mark survives it either way.
pub fn post(app: &mut App, session: &str, kind: NoticeKind, title: &str, body: &str) {
    #[cfg(test)]
    app.part_mut::<crate::Said>()
        .0
        .push(format!("banner: {title} / {body}"));
    // A server's own sound there is whatever that desktop chose, often none.
    if cfg!(target_os = "linux") {
        crate::sound::play(app, Sound::Notification);
    }
    let Some(handle) = app.handle() else { return };
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut dray = Identity::new("com.yogesh.dray", "Dray");
        if let Some(icon) = icon() {
            dray = dray.icon(icon);
        }
        if let Err(e) = rune_notify::register(&dray) {
            log::warn!("no banners: {e}");
        }
        // A click on a toast does nothing in the React app either.
        if cfg!(windows) {
            return;
        }
        rune_notify::on_click(move |click| {
            // Only the body asks to look, never a dismissal.
            let Some(session) = click.get(SESSION).map(str::to_string) else {
                return;
            };
            match click.activation_token() {
                Some(token) => handle.activate(token),
                None => {
                    handle.show();
                    handle.focus();
                }
            }
            handle.update(move |app, tx| crate::open_notice(app, session, tx));
        });
    });
    // Each event is a banner of its own, never one in place of the last.
    static POSTED: AtomicU64 = AtomicU64::new(0);
    let id = format!("{session}:{kind:?}:{}", POSTED.fetch_add(1, Ordering::Relaxed));
    let note = Notification::new(id.clone(), title)
        .body(body)
        .info(SESSION, session)
        .sound(!cfg!(target_os = "linux"))
        .expires_after(UP);
    if !cfg!(target_os = "linux") {
        rune_notify::post(&note);
        return;
    }
    // Rune drops one posted before it has found the desktop's server, which
    // would be the first of every run.
    rune_notify::permission(move |_| {
        rune_notify::post(&note);
    });
    // GNOME keeps an expired banner in its tray, where a late click would open nothing.
    std::thread::spawn(move || {
        std::thread::sleep(UP);
        rune_notify::remove(&[&id]);
    });
}

/// The app's icon as a file, which Linux wants: nothing installs Dray into an icon theme.
fn icon() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let (name, bytes): (_, &[u8]) = if cfg!(debug_assertions) {
        (
            "icon-dev.png",
            include_bytes!("../../../../desktop/src-tauri/icons/dev/128x128.png"),
        )
    } else {
        (
            "icon.png",
            include_bytes!("../../../../desktop/src-tauri/icons/128x128.png"),
        )
    };
    let cache = std::env::var_os("XDG_CACHE_HOME").filter(|d| !d.is_empty());
    let cache = cache
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".cache")))?;
    let path = cache.join("dray").join(name);
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}
