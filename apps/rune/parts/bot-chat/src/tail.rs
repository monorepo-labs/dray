//! What follows the bot chat's rows: what it is saying or doing now, what waits
//! on it and what it waits on. A bot chat reads as a messenger, so what the
//! reader sent sits with the conversation, above the cards waiting on them.

use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use chrono::DateTime;
use rune::{Cursor, El, Tx, row};
use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::dray_core::store::SessionStatus;
use ui_base::faces::{Orb, OrbState};
use ui_base::store::{Chat, Preview, Retry};
use ui_base::turns::streaming::arriving;
use ui_base::turns::{Event, Transcript, secret_card, tools};
use ui_base::{Action, App, PanelTab, Place, kit, type_};
use ui_pictures::Root;

use crate::State;
use crate::bubble;
use crate::chat::is_bubble;
use crate::items::{Row, in_review_turn, starts_time_run};
use crate::view::time_label;

/// How long an answered card holds its place. The next one is an event of its
/// own, so taking this one away at once drops the chat a card's height and lifts
/// it straight back.
const CARD_EXIT: Duration = Duration::from_millis(500);

/// The cards last open in the chat on screen, and which exit is under way.
#[derive(Default)]
pub struct Cards {
    of: Option<(String, Rc<Transcript>)>,
    leaving: bool,
    exits: u64,
}

/// Keeps the open cards of the chat on screen, for a beat after the last is answered.
pub fn hold_cards(app: &mut App) {
    let Some(id) = app.nav.session.clone() else { return };
    let Some(turns) = app.transcript(&id) else { return };
    let cards = &mut app.part_mut::<State>().cards;
    if !turns.asks.is_empty() {
        cards.of = Some((id, turns));
        cards.leaving = false;
    } else if cards.of.as_ref().is_some_and(|(of, _)| *of != id) {
        cards.of = None;
    } else if cards.of.is_some() && !cards.leaving {
        cards.leaving = true;
        cards.exits += 1;
        let exit = cards.exits;
        app.after(CARD_EXIT, move |app, _| {
            let cards = &mut app.part_mut::<State>().cards;
            if cards.leaving && cards.exits == exit {
                cards.of = None;
            }
        });
    }
}

/// The transcript whose cards are drawn: this one, or the one just answered.
fn asked(app: &App, id: &str) -> Option<Rc<Transcript>> {
    let turns = app.transcript(id)?;
    let held = app.part::<State>().and_then(|s| s.cards.of.as_ref());
    Some(match held {
        Some((of, held)) if of == id && turns.asks.is_empty() => held.clone(),
        _ => turns,
    })
}

/// One thing under the rows, top to bottom.
#[derive(Clone)]
pub enum Tail {
    /// When the reply being written began, where its row will open with that.
    Time(String),
    /// The reply being written. `tight` under one already said.
    Saying {
        tight: bool,
        name: String,
    },
    /// The one line its tool calls and its waits show as.
    Doing,
    Queued,
    Foot,
    Ask(Rc<Transcript>, usize),
    Tasks,
    Compacting,
    Retry,
}

impl Tail {
    pub fn key(&self) -> Cow<'static, str> {
        match self {
            Tail::Saying { name, .. } => name.clone().into(),
            Tail::Time(_) => "tail time".into(),
            Tail::Doing => "tail doing".into(),
            Tail::Queued => "tail queued".into(),
            Tail::Foot => "tail foot".into(),
            Tail::Ask(asked, i) => format!("tail ask {}", asked.asks[*i].id).into(),
            Tail::Tasks => "tail tasks".into(),
            Tail::Compacting => "tail compacting".into(),
            Tail::Retry => "tail retry".into(),
        }
    }
}

/// What follows the rows of `id`, the last of them being `after`.
pub fn tails(app: &App, id: &str, after: Option<&Row>) -> Vec<Tail> {
    let Some(chat) = app.store.chats.get(id) else {
        return Vec::new();
    };
    let busy = app.store.status_of(id) == SessionStatus::InProgress;
    let saying = chat.preview() == Some(Preview::Text) && !in_review_turn(&chat.events);
    let mut tails = Vec::new();
    let mut add = |shown: bool, tail: Tail| tails.extend(shown.then_some(tail));
    if let Some(block) = chat.streaming.as_ref().filter(|_| busy && saying) {
        let began = app.part::<State>().and_then(|s| s.landing.began(id));
        let at = DateTime::from_timestamp_millis(began.unwrap_or(app.now)).unwrap_or_default();
        let at = at.to_rfc3339();
        let timed = starts_time_run(after.map(Row::time), &at);
        let (tight, name) = (
            !timed && after.is_some_and(is_bubble),
            ui_talk::writing(id, &block.block),
        );
        add(timed, Tail::Time(at));
        add(true, Tail::Saying { tight, name });
    }
    add(busy && !saying, Tail::Doing);
    let queued = app.store.queued.get(id).into_iter().flatten();
    add(queued.into_iter().any(|q| !q.message.hidden), Tail::Queued);
    add(true, Tail::Foot);
    if let Some(asked) = asked(app, id) {
        for (i, ask) in asked.asks.iter().enumerate() {
            // Secrets asked for together share the first one's card.
            add(!secret_card(&asked.asks, ask).is_empty(), Tail::Ask(asked.clone(), i));
        }
    }
    add(app.store.tasks.get(id).is_some_and(|t| !t.is_empty()), Tail::Tasks);
    add(busy && chat.compacting(), Tail::Compacting);
    add(busy && chat.retrying().is_some(), Tail::Retry);
    tails
}

pub fn draw(app: &App, id: &str, tail: &Tail, column: f32, root: &Root) -> Option<El> {
    let chat = app.store.chats.get(id)?;
    let orb = |state, label: &str| orb_line(app, id, state, label);
    match tail {
        Tail::Saying { .. } => {
            let block = chat.streaming.as_ref()?;
            // By block, or a fold opened in one is the next one's too.
            let name = ui_talk::writing(id, &block.block);
            Some(bubble::writing(app, id, &name, &block.text, column))
        }
        Tail::Time(at) => Some(time_label(app, at)),
        Tail::Doing => Some(orb(OrbState::Working, &doing(chat))),
        Tail::Queued => ui_talk::queued(app, id, column, Some(root)),
        Tail::Foot => app.draw(Place::Waiting(id)),
        Tail::Ask(asked, i) => app.draw(Place::Ask(asked.asks.get(*i)?)),
        Tail::Tasks => Some(tasks(app, id, app.store.tasks.get(id)?.len())),
        Tail::Compacting => Some(orb(OrbState::Compacting, "Compacting context")),
        Tail::Retry => Some(orb(OrbState::Retrying, &retry(&chat.retrying()?))),
    }
}

/// The turning mark beside a lit word.
fn orb_line(app: &App, id: &str, state: OrbState, label: &str) -> El {
    let look = app.look();
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(Orb::new(state).el(look))
        .child(kit::shimmer(look, id, label, type_::CHAT))
}

/// What the line says: the call being composed as its preview row would say it,
/// a thought, the call that runs, or that it works.
fn doing(chat: &Chat) -> String {
    match (chat.preview(), &chat.streaming) {
        (Some(Preview::Tool), Some(block)) => {
            let ui_base::dray_core::events::BlockType::ToolUse { name, .. } = &block.kind else {
                return "Thinking".into();
            };
            composing(name, &block.text)
        }
        (Some(_), _) => "Thinking".into(),
        (None, _) => current_tool(&chat.events).unwrap_or_else(|| "Working".into()),
    }
}

fn composing(name: &str, json: &str) -> String {
    let call = arriving(name, json);
    let Some(target) = call.target.filter(|t| !t.is_empty()) else {
        return tools::streaming_label(name);
    };
    let added = call.added.filter(|n| *n > 0);
    let added = added.map(|n| format!(" +{n}")).unwrap_or_default();
    format!("{} {target}{added}", tools::label(name, true))
}

/// What the bot is running now: the newest call of this turn with no result.
fn current_tool(events: &[Event]) -> Option<String> {
    let mut done = HashSet::new();
    for event in events.iter().rev() {
        match &event.payload {
            P::UserMessage { .. } | P::TurnCompleted { .. } => return None,
            _ if event.subagent.is_some() => {}
            P::ToolCallCompleted { call_id, .. } => {
                done.insert(call_id.as_str());
            }
            P::ToolCallStarted {
                call_id, name, input, ..
            } if !done.contains(call_id.as_str()) => {
                let label = tools::label(name, true);
                let of = tools::argument(input).filter(|of| !of.is_empty());
                return Some(of.map_or(label.clone(), |of| format!("{label} {of}")));
            }
            _ => {}
        }
    }
    None
}

/// What a retry says (`ApiRetryIndicator.tsx`).
fn retry(of: &Retry) -> String {
    if let Some(message) = of.message.as_ref().filter(|m| !m.is_empty()) {
        return message.clone();
    }
    let count = match (of.attempt, of.max_retries) {
        (n, max) if max > 0 => format!(" — attempt {n} of {max}"),
        (n, _) if n > 0 => format!(" — attempt {n}"),
        _ => String::new(),
    };
    let status = of.status.filter(|s| *s != 0).map(|s| s.to_string());
    let reason = of.reason.clone().filter(|r| !r.is_empty());
    let cause: Vec<_> = status.into_iter().chain(reason).collect();
    let cause = if cause.is_empty() {
        String::new()
    } else {
        format!(" ({})", cause.join(" "))
    };
    format!("Retrying{count}{cause}")
}

/// What still runs behind the chat. A press shows it in the panel, where a
/// bot's tasks have a tab of their own.
fn tasks(app: &App, id: &str, count: usize) -> El {
    let s = if count == 1 { "" } else { "s" };
    let e = orb_line(app, id, OrbState::Background, &format!("{count} Background Task{s}"))
        .key("tasks")
        .role("button")
        .label(format!("Show {count} background task{s} in the subagent panel"))
        .cursor(Cursor::Pointer)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Panel(Some(PanelTab::Tasks)), tx));
    kit::focus_ring(app.look(), e)
}

#[cfg(test)]
#[path = "tail_tests.rs"]
mod tests;
