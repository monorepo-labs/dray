//! About how tall a line will be before it is drawn, off its words alone, so
//! the scroll bar shows a long chat as long on the way in and not once read.

use ui_base::dray_core::events::AgentEventPayload as P;
use ui_base::type_;
use ui_turns::{Item, Transcript, relay};

use crate::rows::{GAP, LIVE_ROWS, Line, Row};

/// A letter of prose, on average and a little under: a guess that is too tall
/// leaves the end of the view undrawn, and the list goes round again.
const LETTER: f32 = 6.8;
/// What a blank line in markdown leaves.
const BLANK: f32 = 12.0;

fn lines(said: &str, width: f32) -> impl Iterator<Item = f32> {
    let room = (width / LETTER).max(1.0);
    said.lines().map(move |line| (line.len() as f32 / room).ceil())
}

fn reply(said: &str, width: f32) -> f32 {
    let tall = |n: f32| if n == 0.0 { BLANK } else { n * type_::CHAT.line_height };
    lines(said, width).map(tall).sum()
}

fn item(item: &Item, width: f32) -> f32 {
    match item {
        Item::Event(e) => match &e.payload {
            P::AssistantText { text, .. } => reply(text, width),
            _ => type_::CHAT.line_height,
        },
        Item::Group(_) => type_::CHAT.line_height,
    }
}

/// `line` in a column `width` wide, the space over it included. `None` for a
/// card, which its words say little of.
pub fn height(turns: &Transcript, line: &Line, width: f32) -> Option<f32> {
    let one = type_::CHAT.line_height;
    let tall = match &line.row {
        Row::Prompt(t) => {
            let P::UserMessage { text, from, .. } = &turns.turns[*t].prompt.as_ref()?.payload else {
                return None;
            };
            let most = relay::clamp_lines(from.as_ref()) as f32;
            let lines: f32 = lines(text, width * 0.85 - 24.0).map(|n| n.max(1.0)).sum();
            16.0 + lines.min(most) * one
        }
        Row::Work(t, i) => item(&turns.turns[*t].work[*i], width),
        Row::Live { turn, items, .. } => {
            let rows = turns.turns[*turn].work[items.clone()].iter().filter(|i| i.draws());
            let tall: f32 = rows.rev().take(LIVE_ROWS).map(|i| item(i, width) + GAP).sum();
            (tall - GAP).max(0.0)
        }
        Row::Final(t) => reply(turns.turns[*t].final_text.as_deref()?, width),
        Row::Fold { .. } | Row::Failed(_) => one,
        Row::Card(..) => return None,
        Row::Empty(_) => 0.0,
    };
    Some(line.gap + tall)
}
