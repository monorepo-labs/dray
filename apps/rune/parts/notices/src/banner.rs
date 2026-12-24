//! Desktop banners (`lib/notify.ts` and the Tauri side's `notifications.rs`).

use std::sync::Once;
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
        if let Err(e) = rune_notify::register(&Identity::new("com.yogesh.dray", "Dray")) {
            log::warn!("no banners: {e}");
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
    let note = Notification::new(format!("{session}:{kind:?}"), title)
        .body(body)
        .info(SESSION, session)
        .sound(!cfg!(target_os = "linux"))
        .expires_after(UP);
    rune_notify::post(&note);
}
