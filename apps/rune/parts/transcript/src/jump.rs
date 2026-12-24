//! From a sent reply's quote to the message it answers (`Chat.tsx`'s `jump`).

use rune::Tx;
use ui_base::App;
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_turns::{Event, Item, Transcript, Turn};

use crate::rows::{LIVE_ROWS, Line, Row};
use crate::{State, key, lines, scroll};

/// Turns a page while it hunts: a long way back is taken in few of them.
const PAGE: u32 = 64;

/// A hunt for a message further back than what is drawn.
pub struct Jump {
    session: String,
    event: String,
    /// Where it last read back from.
    asked: Option<u64>,
}

/// Brings `event` into view and borders it, reading back to it where it has to.
pub fn start(app: &mut App, session: &str, event: &str, tx: &mut Tx) {
    app.part_mut::<State>().jump = Some(Jump {
        session: session.into(),
        event: event.into(),
        asked: None,
    });
    go_on(app, session, tx);
}

/// The message a folded turn's last words repeat, whose id they carry.
pub fn last_said(turn: &Turn) -> Option<&Event> {
    turn.work.iter().rev().find_map(|item| match item {
        Item::Event(e) if e.subagent.is_none() && matches!(e.payload, P::AssistantText { .. }) => Some(e),
        _ => None,
    })
}

/// The same, where nothing was asked after it. Another's row is its own then,
/// beside the one at the turn's foot.
pub fn ends_on(turn: &Turn) -> Option<&Event> {
    let last = last_said(turn)?;
    let since = turn.work.iter().rev().take_while(|i| !i.is_prompt());
    let mut since = since.flat_map(|i| i.events());
    since.any(|e| e.id == last.id).then_some(last)
}

/// The row that draws the message `event`. `None` where a fold hides it.
fn drawn<'a>(turns: &Transcript, lines: &'a [Line], event: &str) -> Option<&'a Row> {
    let is = |item: &Item| match item {
        Item::Event(e) => {
            let message = matches!(e.payload, P::UserMessage { .. } | P::AssistantText { .. });
            message && e.subagent.is_none() && e.id == event
        }
        Item::Group(_) => false,
    };
    let holds = |row: &Row| match row {
        Row::Prompt(t) => turns.turns[*t].prompt.as_ref().is_some_and(|e| e.id == event),
        Row::Work(t, i) => is(&turns.turns[*t].work[*i]),
        Row::Live { turn, items, .. } => {
            let items = turns.turns[*turn].work[items.clone()].iter().rev();
            items.filter(|i| i.draws()).take(LIVE_ROWS).any(is)
        }
        Row::Final(t) => last_said(&turns.turns[*t]).is_some_and(|e| e.id == event),
        Row::Fold { .. } | Row::Card(..) | Row::Failed(_) => false,
    };
    lines.iter().map(|l| &l.row).find(|row| holds(row))
}

/// Takes the hunt a step on, if `session`, the chat on screen, has one. True
/// where the screen changed.
pub fn go_on(app: &mut App, session: &str, tx: &mut Tx) -> bool {
    let Some(Jump {
        session: of,
        event,
        asked,
    }) = app.part_mut::<State>().jump.take()
    else {
        return false;
    };
    let (Some(turns), Some(chat)) = (app.transcript(session), app.store.chats.get(session)) else {
        return false;
    };
    // Left for another chat, it would move a reader no longer looking.
    if of != session {
        return false;
    }
    if let Some(row) = drawn(&turns, &lines(app, &turns), &event) {
        let row = key(app.part_mut::<State>(), &turns, row);
        scroll::leave_end(app, session, tx);
        tx.scroll_center_in(scroll::key(session), row);
        ui_talk::light(app, &event);
        return true;
    }
    // Loaded, but behind a fold: reading further back would not draw it.
    if chat.events.iter().any(|e| e.id == event) {
        return false;
    }
    let before = chat.older_before;
    if before.is_none() {
        return false;
    }
    app.part_mut::<State>().jump = Some(Jump {
        session: of,
        event,
        asked: before,
    });
    // Asked for already: it is on its way, or the store asks again itself.
    if before != asked {
        app.chats(|store| store.load_older(session, Some(PAGE)));
    }
    false
}
