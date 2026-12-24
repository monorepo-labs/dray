//! `SecretAsked` and `SecretAnswer` in `EventRow.tsx`: the one line a closed
//! card leaves, in the words and size of "Started a new task". What happened
//! and who to, never the value or where it went.

use rune::{Cursor, El, Icon, Tx, icon, oklch, row, text};
use ui_base::App;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P, SecretOutcome};
use ui_base::icons::hero;
use ui_base::type_;

use crate::bits::{Party, bot_of, machine_mark, open_party};
use crate::machines;

/// `drawsSecretAnswer`: a card a newer one replaced closes silently.
fn draws(outcome: &SecretOutcome) -> bool {
    use SecretOutcome as O;
    matches!(outcome, O::Saved | O::Declined | O::Used | O::SignedIn)
}

/// The line `event` leaves, an empty element where it leaves none, `None`
/// where it is no secret's.
pub fn draw(app: &App, event: &AgentEvent) -> Option<El> {
    match &event.payload {
        P::SecretRequested {
            bot: true,
            name,
            sign_in,
            ..
        } => Some(asked(app, event, name, sign_in.as_ref().map(|s| s.service.as_str()))),
        P::SecretAnswered { outcome, .. } if draws(outcome) => Some(answered(app, event)),
        P::SecretRequested { .. } | P::SecretAnswered { .. } => Some(rune::el()),
        _ => None,
    }
}

fn line(app: &App, sign_in: bool) -> El {
    let mark: &Icon = if sign_in {
        &hero::ARROW_RIGHT_END_ON_RECTANGLE
    } else {
        &hero::KEY
    };
    row()
        .max_w_full()
        .self_start()
        .items_center()
        .gap(2.0)
        .child(icon(mark, 14.0).color(app.look().c.muted_foreground).mr(4.0))
}

fn say(app: &App, said: impl Into<String>) -> El {
    text(said.into()).font(type_::UI).color(app.look().c.muted_foreground)
}

/// A bot's task on another machine asked its bot: the line in the task's chat.
fn asked(app: &App, event: &AgentEvent, name: &str, service: Option<&str>) -> El {
    let who = match bot_of(app, &event.session_id) {
        Some(bot) => chip(app, event, &bot),
        None => say(app, "its bot").ml(4.0).mr(4.0),
    };
    let what = service.map_or_else(|| format!("for {name}"), |s| format!("to sign in to {s}"));
    line(app, service.is_some())
        .child(say(app, "Asked"))
        .child(who)
        .child(say(app, what))
}

fn answered(app: &App, event: &AgentEvent) -> El {
    let P::SecretAnswered {
        name,
        outcome,
        kept,
        auto,
        task,
        machine,
        sign_in,
        ..
    } = &event.payload
    else {
        return rune::el();
    };
    let party = task.as_ref().map(Party::task);
    let chip = party.as_ref().map(|p| chip(app, event, p));
    let declined = *outcome == SecretOutcome::Declined;
    if let Some(service) = sign_in {
        let to = |word: &'static str| if chip.is_some() { word } else { "" };
        let said = match outcome {
            SecretOutcome::Declined => format!("Declined to sign in to {service}{}", to(" for")),
            SecretOutcome::SignedIn => format!("Signed in to {service}{}", to(" for")),
            _ => format!("Sent the {service} sign-in code{}", to(" to")),
        };
        return line(app, true).child(say(app, said)).children(chip);
    }
    // Declined and Use from read as the reader's own act, so they name no task.
    if declined {
        return line(app, false).child(say(app, format!("Declined {name}")));
    }
    let used = *outcome == SecretOutcome::Used;
    if let (true, Some(machine)) = (used, machine.as_ref().filter(|m| !m.is_empty())) {
        let mark = machines::mark_named(app, machine);
        return line(app, false).child(
            row()
                .items_center()
                .gap(4.0)
                .child(say(app, format!("Used {name} from")))
                .child(icon(mark, 14.0).color(app.look().c.muted_foreground))
                .child(say(app, machine.clone())),
        );
    }
    let said = match (chip.is_some(), used) {
        (true, _) => format!("Sent {name} to"),
        (_, true) => format!("Used saved {name}{}", if *auto { " without asking" } else { "" }),
        _ => format!(
            "Saved {name}{}",
            if *kept { " on this machine" } else { " for 24 hours" }
        ),
    };
    line(app, false).child(say(app, said)).children(chip)
}

/// `PartyChip` for one party: its face and name, in a pill of the face's own
/// colour on hover. The job "bot-chat" draws the same one for its rows.
fn chip(app: &App, event: &AgentEvent, party: &Party) -> El {
    let look = app.look();
    let hue = party.avatar.hue;
    let ink = oklch(0.78, 0.12, hue);
    let id = party.id.clone();
    row()
        .key(format!("secret-line/{}/{}", event.id, party.id))
        .role("button")
        .label(party.title.clone())
        .focusable(true)
        .press_on_return()
        .shrink()
        .items_center()
        .gap(6.0)
        .py(2.0)
        .pl(4.0)
        .pr(6.0)
        .radius(12.0)
        .hover_group()
        .hover_fill(oklch(0.7, 0.12, hue).alpha(0.16))
        .cursor(Cursor::Pointer)
        .child(party.face(look, 20.0))
        .child(
            text(party.title.clone())
                .font(type_::UI)
                .color(look.c.muted_foreground)
                .group_color(ink)
                .truncate()
                .shrink(),
        )
        .children(party.machine.as_deref().map(|m| machine_mark(look, m)))
        .on_press(move |app: &mut App, tx: &mut Tx| open_party(app, &id, tx))
}
