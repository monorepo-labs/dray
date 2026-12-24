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
/// A block of code's padding and border, and the tallest it is drawn (`ui-markdown`).
const FENCE_PAD: f32 = 34.0;
const FENCE_MOST: f32 = 402.0;

fn lines(said: &str, width: f32) -> impl Iterator<Item = f32> {
    let room = (width / LETTER).max(1.0);
    said.lines()
        .map(move |line| (line.chars().count() as f32 / room).ceil())
}

fn reply(said: &str, width: f32) -> f32 {
    let tall = |n: f32| if n == 0.0 { BLANK } else { n * type_::CHAT.line_height };
    let (mut sum, mut code) = (0.0, None::<f32>);
    for (line, n) in said.lines().zip(lines(said, width)) {
        let fence = line.trim_start().starts_with("```");
        code = match code {
            None if fence => Some(FENCE_PAD),
            None => {
                sum += tall(n);
                None
            }
            Some(high) if fence => {
                sum += high.min(FENCE_MOST);
                None
            }
            // It scrolls sideways and does not wrap.
            Some(high) => Some(high + type_::CODE.line_height),
        };
    }
    sum + code.map_or(0.0, |high| high.min(FENCE_MOST))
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

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 680.0;

    #[test]
    fn letters_are_counted_and_not_bytes() {
        assert_eq!(reply(&"д".repeat(90), WIDE), reply(&"d".repeat(90), WIDE));
    }

    #[test]
    fn code_neither_wraps_nor_stands_past_its_box() {
        let fence = |code: &str| reply(&format!("```\n{code}\n```"), WIDE);
        assert_eq!(fence(&"x".repeat(900)), fence("x"));
        assert_eq!(fence(&"x\n".repeat(500)), FENCE_MOST);
        let open = format!("```\n{}", "x\n".repeat(500));
        assert_eq!(reply(&open, WIDE), FENCE_MOST, "still streaming");
    }
}
