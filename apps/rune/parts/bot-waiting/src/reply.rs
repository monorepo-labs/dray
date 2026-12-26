//! What the bot told the reader about one of its tasks, under that task's open
//! row (`components/chat/BotReply.tsx`): its reply to the task's newest report,
//! which the bot's server reads back off the end of its chat. Read only while
//! the row is open and dropped when it closes.

use std::time::Duration;

use rune::{El, Tx, col, el, text};
use ui_base::theme::motion::pulse;
use ui_base::{Action, App, Value, fade, json, type_};

use crate::card::{self, drawn, offline, said};
use crate::stalled::Stall;
use crate::watch::{state, state_mut};

/// How long an open row waits on the bot's server. A stopped or asleep machine
/// may never answer, and the row must not hold its skeleton for it.
const TIMEOUT: Duration = Duration::from_secs(8);

pub struct Read {
    /// The stall it is under: one that comes back is read again.
    stall: String,
    /// Tells this read's answer from an earlier one's.
    turn: u64,
    /// `None` until it lands, then what the bot said, if anything.
    said: Option<Option<String>>,
}

/// Starts the read for a row just opened, and drops it once that row is not drawn.
pub fn sync(app: &mut App, _: &mut Tx) {
    let Some(chat) = card::chat(app) else {
        state_mut(app).card.read = None;
        return;
    };
    let card = &state(app).card;
    let open = drawn(app, &chat)
        .into_iter()
        .find(|s| card.open.as_deref() == Some(s.id()))
        .map(|s| (s.key.clone(), s.id().to_string()));
    let held = card.read.as_ref().map(|r| &r.stall);
    if held == open.as_ref().map(|(stall, _)| stall) {
        return;
    }
    let state = state_mut(app);
    state.card.read = None;
    let Some((stall, task)) = open else { return };
    state.reads += 1;
    let turn = state.reads;
    state.card.read = Some(Read {
        stall,
        turn,
        said: None,
    });
    app.after(TIMEOUT, move |app, tx| land(app, turn, None, tx));
    let args = json!({ "sessionId": chat, "taskId": task });
    app.call("bot_task_reply", args, move |app, reply, tx| {
        let words = match reply {
            Ok(Value::String(words)) if !words.is_empty() => Some(words),
            _ => None,
        };
        land(app, turn, words, tx);
    });
}

/// The first of the answer and the clock. With nothing to show the row shuts
/// and its task opens instead, unless its machine is down and it cannot.
pub fn land(app: &mut App, turn: u64, words: Option<String>, tx: &mut Tx) {
    let read = state_mut(app).card.read.as_mut();
    let Some(read) = read.filter(|r| r.turn == turn && r.said.is_none()) else {
        return;
    };
    let (none, stall) = (words.is_none(), read.stall.clone());
    read.said = Some(words);
    if !none {
        return;
    }
    let chat = app.nav.session.clone().unwrap_or_default();
    let row = drawn(app, &chat).into_iter().find(|s| s.key == stall);
    let Some(row) = row.filter(|s| offline(app, s).is_none()) else {
        return;
    };
    let id = row.id().to_string();
    let card = &mut state_mut(app).card;
    (card.open, card.read) = (None, None);
    app.act(Action::OpenTask { id, alone: false }, tx);
}

pub fn draw(app: &App, chat: &str, stall: &Stall) -> El {
    let look = app.look();
    let read = state(app).card.read.as_ref().filter(|r| r.stall == stall.key);
    match read.and_then(|r| r.said.as_ref()) {
        None => {
            let bar = |share: f32| {
                pulse(
                    el().w_frac(share)
                        .h(12.0)
                        .radius(4.0)
                        .fill(fade(look.c.muted_foreground, 0.2)),
                )
            };
            let bars = [bar(0.75).key("wide"), bar(0.5).key("half")];
            col().w_full().gap(8.0).py(4.0).children(bars)
        }
        Some(None) => text("Nothing from the bot about this task yet.")
            .font(type_::UI)
            .color(look.c.muted_foreground)
            .selectable(true),
        Some(Some(words)) => said(chat, format!("waiting/{}/reply-text", stall.id()), words, app).render(app),
    }
}
