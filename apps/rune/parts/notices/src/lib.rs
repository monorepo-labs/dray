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

use std::collections::HashSet;
use std::time::{Duration, Instant};

use rune::{AppHandle, El, KeyEvent, Tx};
use serde_json::{Value, json};
use ui_base::dray_core::store::{SessionIndexItem, SessionStatus};
use ui_base::servers::flags::WORKTREE_KEPT;
use ui_base::{Action, App, Notice, NoticeKind, Page, PanelTab, Part, Place, Shortcut, pressed};

use stack::{ANSWERED_BY_OPENING, Key, Stack, key};

pub struct Notices;

#[derive(Default)]
struct State {
    stack: Stack,
    /// Who was waiting on the reader as of the last event.
    asking: HashSet<String>,
    deleted: HashSet<String>,
    /// The space the cards up belong to.
    space: Option<String>,
}

/// What tests heard and saw posted, in order.
#[cfg(test)]
#[derive(Default)]
struct Said(Vec<String>);

impl Part for Notices {
    fn id(&self) -> &'static str {
        "notices"
    }

    /// Entering a space takes down the cards of every other.
    fn frame(&self, _: f64, app: &mut App, _: &mut Tx) -> bool {
        let space = gate::active_space(app);
        if app.part::<State>().is_none_or(|s| s.space.as_deref() == space) {
            return false;
        }
        let space = space.map(str::to_string);
        app.part_mut::<State>().space = space;
        drop_other_spaces(app);
        true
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
            // Its child dying is the last thing a deleted session says.
            "session_status" if app.part_mut::<State>().deleted.contains(id) => {}
            "session_status" if payload["status"] == "completed" => {
                if announce::announce(app, id, NoticeKind::Completed, "Done", tx) {
                    read(app, id);
                }
            }
            "session_deleted" => {
                app.part_mut::<State>().deleted.insert(id.into());
                dismiss(app, id, None);
            }
            // It may have been answered elsewhere while the link was down.
            "live_state" => {
                for id in std::mem::take(&mut app.part_mut::<State>().asking) {
                    if !app.store.asking(&id) {
                        dismiss(app, &id, Some(&[NoticeKind::Asking]));
                    }
                }
            }
            WORKTREE_KEPT => {
                let text = |key: &str| payload[key].as_str().unwrap_or_default().to_string();
                worktree::failed(app, id.into(), text("title"), text("error"), tx);
            }
            "servers_changed" => boat::servers_changed(app, payload),
            // A banner's click, which has already brought the window forward.
            "notification_activated" => {
                if let Some(session) = payload.as_str() {
                    app.act(Action::OpenNotice(session.into()), tx);
                }
            }
            _ => {}
        }
        boat::auto_extend(app);
        // Only those with a card up matter, and a card of a turn that ended runs out on its own.
        let Some(state) = app.part::<State>() else { return };
        let cards = state.stack.cards().iter().map(|c| &c.notice);
        let asking = cards.filter(|n| n.kind == NoticeKind::Asking && app.store.asking(&n.about));
        let asking = asking.map(|n| n.about.clone()).collect();
        app.part_mut::<State>().asking = asking;
    }

    fn pulls_read(&self, app: &mut App, tx: &mut Tx) {
        pr_ready::read(app, tx);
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
        if app.nav.settings_open() {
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
            Action::IssueFailed { identifier, why } => {
                let card = Notice::new(identifier, NoticeKind::IssueFailed, "Could not update");
                push(app, card.subject(identifier).detail(why), tx);
            }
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
    worktree::remove(app, session);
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
        NoticeKind::Pr => app.open_following(&about, Some(PanelTab::Pull), tx),
        NoticeKind::DraftSaved => {
            app.prefs.set("ade.sidebarCollapsed", false);
            app.act(Action::OpenDrafts, tx);
        }
        NoticeKind::Completed | NoticeKind::Asking | NoticeKind::WorktreeFailed => {
            app.act(Action::OpenNotice(about), tx)
        }
        NoticeKind::Worktree | NoticeKind::IssueFailed => {}
    }
}
