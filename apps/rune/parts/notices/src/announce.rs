//! One channel per event, chosen by where the reader is (`announce` in `useSessions.ts`).

use rune::Tx;
use serde_json::{Value, json};
use ui_base::store::crew;
use ui_base::{App, Notice, NoticeKind, Page, Sound, View};

use crate::{banner, gate, push, sound};

/// Tells the reader about something in a session: a banner while they are
/// elsewhere, a card and a sound while they look at another part of the app.
/// Whether it needs no telling: they are looking at it, or it is its parent's to report.
pub fn announce(app: &mut App, session: &str, kind: NoticeKind, label: &'static str, tx: &mut Tx) -> bool {
    let item = app.store.session(session);
    if !gate::can_announce(app, session, Some(kind)) {
        return gate::left_to_parent(item, Some(kind));
    }
    if !app.window.get().focused {
        let title = item.map(|i| i.title.clone()).unwrap_or_default();
        let id = session.to_string();
        app.viewed_elsewhere(session, move |app, held, _| {
            if !held {
                raise_away(app, id, kind, label, title);
            }
        });
        return false;
    }
    if app.on_screen() == Some(session) || app.store.on_screen(session) {
        return true;
    }
    sound::unless_viewed(app, session, Sound::Notification);
    if kind == NoticeKind::Asking && carded(app, session) {
        return true;
    }
    push(app, Notice::new(session, kind, label), tx);
    false
}

/// Whether `session`'s card is drawn over the open chat's composer. Judged off
/// all its subtasks, since one's mark comes after the very event being told. A
/// split draws none, so there a subtask's card is announced.
fn carded(app: &App, session: &str) -> bool {
    let nav = &app.nav;
    let drawn = nav.group.is_none() && nav.page == Page::Task && nav.view == View::Chat;
    let rows = app.on_screen().map_or_else(Vec::new, |open| app.store.crew_rows(open));
    crew::seen(&rows, drawn).contains(&session)
}

/// Dray Island where it is up and takes this kind, the desktop banner otherwise.
/// A failed ask reads as no island: a banner twice beats none.
fn raise_away(app: &mut App, session: String, kind: NoticeKind, label: &'static str, title: String) {
    let banner = move |app: &mut App, session: &str| banner::post(app, session, kind, label, &title);
    let takes = matches!(kind, NoticeKind::Asking | NoticeKind::Completed);
    if !takes || !island_draws(app, &session) {
        return banner(app, &session);
    }
    app.call("island_running", json!({}), move |app, on, _| {
        if on != Ok(Value::Bool(true)) {
            return banner(app, &session);
        }
        // An ask is the island's own to find. A finished turn is handed to it.
        if kind == NoticeKind::Completed {
            app.call("island_done", json!({ "sessionId": session }), move |app, reply, _| {
                if reply.is_err() {
                    banner(app, &session);
                }
            });
        }
    });
}

/// The Linux and Windows island reads this computer's sessions alone.
fn island_draws(app: &App, session: &str) -> bool {
    let away = || {
        app.store
            .session(session)
            .is_some_and(|i| crate::boat::server_of(&i.cwd).is_some())
    };
    app.prefs.bool("ade.islandEnabled").unwrap_or(true) && (cfg!(target_os = "macos") || !away())
}
