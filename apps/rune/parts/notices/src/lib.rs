//! What the app says without being asked: the cards at the window's top left,
//! desktop banners, sounds, and the warning before a sandbox stops.
//!
//! Other parts ask with [`Action::Raise`], [`Action::Retire`], [`Action::Play`]
//! and [`Action::Banner`]. A session's own events are announced from here.

mod announce;
mod banner;
pub mod boat;
mod card;
mod clock;
mod gate;
mod pr_ready;
mod sound;
mod stack;
#[cfg(test)]
mod tests;
mod worktree;

use std::time::{Duration, Instant};

use rune::{AppHandle, El, KeyEvent, Tx};
use serde_json::{Value, json};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::{Action, App, Notice, NoticeKind, Page, PanelTab, Part, Place, Shortcut, pressed};

use stack::{ANSWERED_BY_OPENING, Key, Stack, key};

pub struct Notices;

#[derive(Default)]
struct State {
    stack: Stack,
}

/// What tests heard and saw posted, in order.
#[cfg(test)]
#[derive(Default)]
struct Said(Vec<String>);

impl Part for Notices {
    fn id(&self) -> &'static str {
        "notices"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Overlay => {
                if boat::STOP_WARNINGS
                    && let Some(cards) = boat::cards(app)
                {
                    app.float(|layer| layer.push(cards));
                }
                card::stack(app, &app.part::<State>()?.stack)
            }
            Place::RailFoot if boat::STOP_WARNINGS => boat::rail(app),
            _ => None,
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        match name {
            "agent_event" => asked(app, id, &payload["payload"], tx),
            "session_status" if payload["status"] == "completed" => {
                if announce::announce(app, id, NoticeKind::Completed, "Done", tx) {
                    read(app, id);
                }
            }
            "session_deleted" => dismiss(app, id, None),
            // It may have been answered elsewhere while the link was down.
            "live_state" => {
                let stack = std::mem::take(&mut app.part_mut::<State>().stack);
                let stack = keep(stack, |n| n.kind != NoticeKind::Asking || app.store.asking(&n.about));
                app.part_mut::<State>().stack = stack;
            }
            "servers_changed" => boat::servers_changed(app, payload),
            _ => {}
        }
        boat::auto_extend(app);
    }

    /// Coming back to a window that finished a turn while it was behind reads it.
    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        let shown = app.on_screen().map(str::to_string);
        if let Some(id) = shown.filter(|id| focused && app.store.status_of(id) == SessionStatus::Completed) {
            read(app, &id);
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // React suspends the app's own chords while Settings is up.
        if app.nav.page == Page::Settings {
            return false;
        }
        // Read once, so one press answers one card.
        let Some(next) = app.part::<State>().and_then(|s| s.stack.next()).cloned() else {
            return false;
        };
        if pressed(app, Shortcut::NoticeTake, key, tx) {
            take(app, &next, tx);
        } else if next.kind == NoticeKind::Worktree && pressed(app, Shortcut::NoticeDelete, key, tx) {
            delete(app, &next.about);
        } else {
            return false;
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // Opening a session answers its cards, and is still the app's to do.
            Action::Open(id) => {
                dismiss(app, id, Some(ANSWERED_BY_OPENING));
                return false;
            }
            // One failure, wherever it came from: the refused issue write's card.
            Action::Notice(why) => push(app, Notice::new(why, NoticeKind::IssueFailed, why).detail(""), tx),
            Action::Raise(notice) => push(app, notice.clone(), tx),
            Action::Retire(about, kind) => {
                dismiss(app, about, kind.as_ref().map(std::slice::from_ref));
            }
            Action::Play(sound) => sound::play(app, *sound),
            Action::Banner {
                session,
                kind,
                title,
                body,
            } => banner::post(app, session, *kind, title, body),
            Action::Settle(id) => worktree::settle(app, id.clone()),
            Action::RemoveWorktree(id) => worktree::remove(app, id, true),
            Action::PrsRead(observed) => pr_ready::read(app, observed, tx),
            Action::SpaceChanged => drop_other_spaces(app),
            _ => return false,
        }
        true
    }
}

/// A session's own events that stop it until the reader answers, or say they did.
fn asked(app: &mut App, session: &str, event: &Value, tx: &mut Tx) {
    let label = match event["type"].as_str().unwrap_or_default() {
        "permission_requested" => "Needs permission",
        "questions_asked" => "Needs an answer",
        "vault_unlock_requested" => "Vault locked",
        // A bot's request is drawn in its own chat, and waits there.
        "secret_requested" if event["bot"].as_str().is_none_or(str::is_empty) => "Needs a secret",
        "permission_decided" => return dismiss(app, session, Some(&[NoticeKind::Asking])),
        "secret_answered" => {
            if app.store.asks_of(session).next().is_none() {
                dismiss(app, session, Some(&[NoticeKind::Asking]));
            }
            return;
        }
        _ => return,
    };
    announce::announce(app, session, NoticeKind::Asking, label, tx);
}

/// The reader has it in front of them: its mark and its cards go.
fn read(app: &mut App, session: &str) {
    app.mark_read(session);
    dismiss(app, session, Some(ANSWERED_BY_OPENING));
}

/// A card names its session out loud, which is what a space asks not to hear.
fn drop_other_spaces(app: &mut App) {
    let stack = std::mem::take(&mut app.part_mut::<State>().stack);
    let space = gate::active_space(app);
    let stack = keep(stack, |n| {
        let path = app.store.session(&n.about).map(|i| i.project_path.as_str());
        gate::allowed_in_space(&app.store.projects, space, path)
    });
    app.part_mut::<State>().stack = stack;
}

fn keep(mut stack: Stack, keep: impl Fn(&Notice) -> bool) -> Stack {
    stack.retain(keep);
    stack
}

fn dismiss(app: &mut App, about: &str, kinds: Option<&[NoticeKind]>) {
    app.part_mut::<State>().stack.dismiss(about, kinds);
}

fn push(app: &mut App, notice: Notice, _: &mut Tx) {
    let of = key(&notice);
    app.part_mut::<State>().stack.push(notice);
    run(app, &of);
}

/// Starts the card's clock, unless the pointer is holding it. An answered card
/// runs on under the pointer: there is no button left there to protect.
fn run(app: &mut App, of: &Key) {
    // A snapshot's cards stand still.
    let Some(handle) = app.handle() else { return };
    let stack = &mut app.part_mut::<State>().stack;
    let acted = stack.acted(of);
    if let Some(card) = stack.card(of).filter(|c| acted || !c.hovered) {
        let of = of.clone();
        card.clock.play(Instant::now(), move || expire(&handle, of));
    }
}

/// Takes a card down once its bar has run out. Nobody saw it run out on a
/// window that is hidden, so there it waits.
fn expire(handle: &AppHandle<App>, of: Key) {
    let again = handle.clone();
    handle.update_if(move |app, tx| {
        let Some(card) = app.part_mut::<State>().stack.card(&of) else {
            return false;
        };
        if !card.clock.left(Instant::now()).is_zero() {
            return false;
        }
        if tx.window_visible() {
            dismiss(app, &of.0, Some(&[of.1]));
            return true;
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            expire(&again, of);
        });
        false
    });
}

fn hover(app: &mut App, of: &Key, over: bool) {
    let stack = &mut app.part_mut::<State>().stack;
    let acted = stack.acted(of);
    let Some(card) = stack.card(of) else { return };
    card.hovered = over;
    if over && !acted {
        card.clock.pause(Instant::now());
    } else {
        run(app, of);
    }
}

fn skip(app: &mut App, of: &Key) {
    dismiss(app, &of.0, Some(&[of.1]));
}

/// The worktree card's Delete. "Deleted" is said at once, ahead of git: one
/// that fails comes back as a card of its own.
pub fn delete(app: &mut App, session: &str) {
    worktree::remove(app, session, true);
    let of = (session.to_string(), NoticeKind::Worktree);
    app.part_mut::<State>().stack.mark_acted(of.clone());
    run(app, &of);
}

/// Where a card leads, for its button and its key alike. A worktree card only
/// leaves, so the key never destroys anything.
fn take(app: &mut App, notice: &Notice, tx: &mut Tx) {
    dismiss(app, &notice.about, Some(&[notice.kind]));
    let about = notice.about.clone();
    match notice.kind {
        // The pane too: the transcript says nothing about the pull request.
        NoticeKind::Pr => {
            app.act(Action::Open(about), tx);
            app.act(Action::Panel(Some(PanelTab::Pull)), tx);
        }
        NoticeKind::DraftSaved => {
            app.prefs.set("ade.sidebarCollapsed", false);
            app.act(Action::OpenDrafts, tx);
        }
        NoticeKind::Completed | NoticeKind::Asking | NoticeKind::WorktreeFailed => open_notice(app, about, tx),
        NoticeKind::Worktree | NoticeKind::IssueFailed => {}
    }
}

/// Opens what a card or a banner is about. A hidden session draws its cards
/// beside its parent, so it opens the parent, where that still exists.
fn open_notice(app: &mut App, session: String, tx: &mut Tx) {
    let was = app.nav.clone();
    // A move made during the lookups wins.
    let go = move |app: &mut App, id: String, tx: &mut Tx| {
        if app.nav == was {
            app.act(Action::Open(id), tx);
        }
    };
    find(app, session.clone(), tx, move |app, item, tx| {
        let up = item
            .filter(|i| i.hidden)
            .and_then(|i| i.adopted_by.or(i.parent_session_id));
        match up {
            None => go(app, session, tx),
            Some(up) => find(app, up, tx, move |app, parent, tx| {
                go(app, parent.map_or(session, |p| p.session_id), tx);
            }),
        }
    });
}

/// A session's entry, from the store or else the server, since a card can name
/// one on the side of the settled split that is not held.
fn find(
    app: &mut App,
    session: String,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Option<SessionIndexItem>, &mut Tx) + Send + 'static,
) {
    if let Some(item) = app.store.session(&session).cloned() {
        return land(app, Some(item), tx);
    }
    app.call(
        "session_index_item",
        json!({ "sessionId": session }),
        move |app, reply, tx| {
            let item = reply.ok().and_then(|r| serde_json::from_value(r).ok());
            land(app, item, tx);
        },
    );
}
