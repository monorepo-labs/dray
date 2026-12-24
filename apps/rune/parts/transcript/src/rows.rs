//! Which lines the transcript draws, and what each fold hides (`TurnBlock.tsx`).
//!
//! React folds inside a turn's own block. Here every line is a row of one long
//! list, so an opened turn of five hundred steps builds only what is on screen.

use std::collections::HashMap;
use std::ops::Range;

use ui_base::dray_core::events::AgentEventPayload as P;
use ui_turns::{Event, Item, Segment, Transcript, Turn, draws_failure};

/// Rows a finished turn needs before it folds: under this, a click would show
/// less than the line it stood behind.
const COLLAPSE_MIN: usize = 3;

/// The newest rows of a running turn that stay in view.
pub const LIVE_ROWS: usize = 5;

/// Within a turn, and between two.
pub const GAP: f32 = 12.0;
pub const TURN_GAP: f32 = 16.0;

/// One line, by its place in the transcript.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Prompt(usize),
    /// The summary a stretch folds behind.
    Fold {
        turn: usize,
        stretch: usize,
        label: String,
        open: bool,
        /// What it hides stays hidden while the turn runs. After, its pictures
        /// are lifted out from behind it.
        live: bool,
    },
    /// One item of the turn's work.
    Work(usize, usize),
    /// The newest rows of a running stretch, in a window of their own.
    Live {
        turn: usize,
        stretch: usize,
        items: Range<usize>,
    },
    Card(usize, usize),
    /// What a folded turn ends on.
    Final(usize),
    Failed(usize),
    /// A turn that draws nothing, which keeps its place between its neighbours.
    Empty(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub row: Row,
    /// The space above it.
    pub gap: f32,
}

/// Names a fold: the same one while the turn runs and once it is over.
pub fn fold_key(turn: &Turn, stretch: usize) -> String {
    format!("{}/{stretch}", turn.key)
}

fn plural(n: usize, of: &str) -> String {
    format!("{n} {of}{}", if n == 1 { "" } else { "s" })
}

fn fold_label(tool_calls: usize, messages: usize, rows: usize) -> String {
    let mut parts = Vec::new();
    if tool_calls > 0 {
        parts.push(plural(tool_calls, "tool call"));
    }
    if messages > 0 {
        parts.push(plural(messages, "message"));
    }
    if parts.is_empty() {
        plural(rows, "step")
    } else {
        parts.join(" · ")
    }
}

/// The summary over a live window, of the rows above it alone.
fn hidden_label(hidden: &[&Item]) -> String {
    let (mut calls, mut messages) = (0, 0);
    for item in hidden {
        match item {
            Item::Group(g) => calls += g.calls.len(),
            Item::Event(e) => match e.payload {
                P::ToolCallStarted { .. } => calls += 1,
                P::AssistantText { .. } => messages += 1,
                _ => {}
            },
        }
    }
    fold_label(calls, messages, hidden.len())
}

/// Every line, top to bottom. `open` holds the folds the reader opened.
pub fn lines(transcript: &Transcript, open: &HashMap<String, bool>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for (t, turn) in transcript.turns.iter().enumerate() {
        let from = lines.len();
        let mut rows = TurnRows {
            t,
            turn,
            out: Vec::new(),
            next_card: 0,
        };
        rows.build(transcript, open);
        if rows.out.is_empty() {
            rows.out.push(Row::Empty(t));
        }
        lines.extend(rows.out.into_iter().map(|row| Line { row, gap: GAP }));
        if let Some(first) = lines.get_mut(from) {
            first.gap = if from == 0 { 0.0 } else { TURN_GAP };
        }
    }
    lines
}

/// Dray's own prompt, which draws nothing.
fn kickoff(event: &Event) -> bool {
    matches!(event.payload, P::UserMessage { kickoff: true, .. })
}

struct TurnRows<'a> {
    t: usize,
    turn: &'a Turn,
    out: Vec<Row>,
    next_card: usize,
}

impl TurnRows<'_> {
    fn build(&mut self, transcript: &Transcript, open: &HashMap<String, bool>) {
        let (t, turn) = (self.t, self.turn);
        // A bot's chat opens on the reply.
        if turn.prompt.as_ref().is_some_and(|e| !kickoff(e)) {
            self.out.push(Row::Prompt(t));
        }
        let running = turn.completed.is_none();
        let folds = !running && turn.rows >= COLLAPSE_MIN;
        let mut last_open = false;
        if running || folds {
            let segments = turn.segments(transcript);
            let mut at = 0;
            for (s, seg) in segments.iter().enumerate() {
                let is_open = open.get(&fold_key(turn, s)).copied().unwrap_or(false);
                let items = at..at + seg.items.len();
                at = items.end + usize::from(seg.prompt.is_some());
                let last = s + 1 == segments.len();
                last_open = last && is_open;
                if running && last {
                    self.live(s, items, is_open);
                } else {
                    self.stretch(s, seg, items, is_open);
                }
            }
        } else {
            for (i, item) in turn.work.iter().enumerate() {
                if item.is_prompt() {
                    self.cards_before(item.events()[0].seq);
                }
                self.work(i);
            }
        }
        self.cards_before(u64::MAX);
        // With the last stretch open, that message is already drawn in it.
        if folds && !last_open && turn.final_text.is_some() {
            self.out.push(Row::Final(t));
        }
        if turn.completed.as_ref().is_some_and(draws_failure) {
            self.out.push(Row::Failed(t));
        }
    }

    fn work(&mut self, i: usize) {
        let item = &self.turn.work[i];
        if item.draws() && !item.events().iter().any(kickoff) {
            self.out.push(Row::Work(self.t, i));
        }
    }

    /// Cards sit outside every fold, before the queued prompt they came ahead of.
    fn cards_before(&mut self, seq: u64) {
        while self.turn.cards.get(self.next_card).is_some_and(|c| c.seq < seq) {
            self.out.push(Row::Card(self.t, self.next_card));
            self.next_card += 1;
        }
    }

    fn stretch(&mut self, s: usize, seg: &Segment, items: Range<usize>, open: bool) {
        let end = items.end;
        if seg.rows > 0 && !seg.running {
            self.out.push(Row::Fold {
                turn: self.t,
                stretch: s,
                label: fold_label(seg.tool_calls, seg.messages, seg.rows),
                open,
                live: false,
            });
        }
        if open || seg.running {
            items.for_each(|i| self.work(i));
        }
        if let Some(prompt) = seg.prompt {
            self.cards_before(prompt.seq);
            self.work(end);
        }
    }

    fn live(&mut self, s: usize, items: Range<usize>, open: bool) {
        let drawn: Vec<&Item> = self.turn.work[items.clone()].iter().filter(|i| i.draws()).collect();
        let hidden = drawn.len().saturating_sub(LIVE_ROWS);
        if hidden > 0 {
            self.out.push(Row::Fold {
                turn: self.t,
                stretch: s,
                label: hidden_label(&drawn[..hidden]),
                open,
                live: true,
            });
        }
        if open && !drawn.is_empty() {
            items.for_each(|i| self.work(i));
        } else {
            // There before its first row is, as in React, so the gap over it is too.
            self.out.push(Row::Live {
                turn: self.t,
                stretch: s,
                items,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use serde_json::{Value, json};
    use ui_base::store::fixture::event_json;

    use super::*;

    fn built(payloads: Vec<Value>, live: bool) -> Transcript {
        let events: Vec<_> = payloads
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                serde_json::from_value(event_json("s", &format!("e{i}"), i as u64, p))
                    .map(Arc::new)
                    .expect("an event")
            })
            .collect();
        Transcript::build(&events, live, &HashSet::new())
    }

    fn said(text: &str) -> Value {
        json!({ "type": "assistant_text", "text": text })
    }

    fn asked(text: &str) -> Value {
        json!({ "type": "user_message", "text": text })
    }

    /// Told apart by name, so no two fold into a group.
    fn call(n: usize) -> [Value; 2] {
        [
            json!({ "type": "tool_call_started", "callId": format!("c{n}"), "name": format!("Tool{n}"),
                "toolType": "other", "input": {}, "rawInput": null, "title": null }),
            json!({ "type": "tool_call_completed", "callId": format!("c{n}"),
                "result": { "text": "ok", "isError": false, "structured": null, "exitCode": null, "durationMs": 1 } }),
        ]
    }

    fn done() -> Value {
        json!({ "type": "turn_completed", "status": "success", "stopReason": "end_turn",
            "finalText": null, "usage": null, "durationMs": 1 })
    }

    fn shape(t: &Transcript, open: &[&str]) -> Vec<String> {
        let open = open.iter().map(|k| (k.to_string(), true)).collect();
        lines(t, &open)
            .into_iter()
            .map(|l| match l.row {
                Row::Prompt(_) => "prompt".into(),
                Row::Fold { label, open, .. } => format!("{label}{}", if open { " (open)" } else { "" }),
                Row::Work(t_, i) if t.turns[t_].work[i].is_prompt() => "queued prompt".into(),
                Row::Work(..) => "row".into(),
                Row::Live { turn, items, .. } => {
                    let work = &t.turns[turn].work[items];
                    format!("live {}", work.iter().filter(|i| i.draws()).count())
                }
                Row::Card(..) => "card".into(),
                Row::Final(_) => "final".into(),
                Row::Failed(_) => "failed".into(),
                Row::Empty(_) => "empty".into(),
            })
            .collect()
    }

    fn work(calls: usize) -> Vec<Value> {
        (0..calls).flat_map(call).collect()
    }

    #[test]
    fn a_finished_turn_folds_from_three_rows() {
        let turn = |calls| {
            let mut all = vec![asked("go")];
            all.extend(work(calls));
            all.extend([said("Done."), done()]);
            built(all, false)
        };
        assert_eq!(shape(&turn(1), &[]), ["prompt", "row", "row"]);
        assert_eq!(shape(&turn(4), &[]), ["prompt", "4 tool calls", "final"]);
    }

    #[test]
    fn an_opened_fold_draws_its_last_message_once() {
        let mut all = vec![asked("go")];
        all.extend(work(3));
        all.extend([said("Done."), done()]);
        let t = built(all, false);
        let key = fold_key(&t.turns[0], 0);
        assert_eq!(
            shape(&t, &[&key]),
            ["prompt", "3 tool calls (open)", "row", "row", "row", "row"]
        );
    }

    #[test]
    fn a_running_turn_shows_a_window_of_its_newest_rows() {
        let turn = |calls| {
            let mut all = vec![asked("go")];
            all.extend(work(calls));
            built(all, true)
        };
        assert_eq!(shape(&turn(5), &[]), ["prompt", "live 5"]);
        assert_eq!(shape(&turn(7), &[]), ["prompt", "2 tool calls", "live 7"]);
        let t = turn(6);
        let key = fold_key(&t.turns[0], 0);
        assert_eq!(shape(&t, &[&key]).len(), 2 + 6);
    }

    #[test]
    fn a_queued_prompt_cuts_the_work_and_stays_in_view() {
        let mut all = vec![asked("go")];
        all.extend(work(3));
        all.push(json!({ "type": "user_message", "text": "and this", "queued": true }));
        all.extend([said("On it."), said("Done."), done()]);
        assert_eq!(
            shape(&built(all, false), &[]),
            ["prompt", "3 tool calls", "queued prompt", "1 message", "final"]
        );
    }

    #[test]
    fn drays_own_prompt_draws_nothing_wherever_it_lands() {
        let own = json!({ "type": "user_message", "text": "Say hello", "kickoff": true });
        let first = built(vec![own.clone(), said("Hello."), done()], false);
        assert_eq!(shape(&first, &[]), ["row"]);
        let mut late = own;
        late["queued"] = json!(true);
        let mut all = vec![asked("go")];
        all.extend(work(3));
        all.extend([late, said("Hello."), said("Done."), done()]);
        assert_eq!(
            shape(&built(all, false), &[]),
            ["prompt", "3 tool calls", "1 message", "final"]
        );
    }

    #[test]
    fn gaps_are_wider_between_turns() {
        let t = built(
            vec![asked("a"), said("b"), done(), asked("c"), said("d"), done()],
            false,
        );
        let gaps: Vec<f32> = lines(&t, &HashMap::new()).iter().map(|l| l.gap).collect();
        assert_eq!(gaps, [0.0, GAP, TURN_GAP, GAP]);
    }

    #[test]
    fn a_turn_keeps_its_gaps_with_nothing_to_draw() {
        // Stopped before a word, twice: Dray's own prompt draws nothing either.
        let own = json!({ "type": "user_message", "text": "Say hello", "kickoff": true });
        let all = vec![
            asked("a"),
            said("b"),
            done(),
            own.clone(),
            done(),
            own,
            done(),
            asked("c"),
        ];
        let t = built(all, true);
        let rows = lines(&t, &HashMap::new());
        assert_eq!(shape(&t, &[]), ["prompt", "row", "empty", "empty", "prompt", "live 0"]);
        let gaps: Vec<f32> = rows.iter().map(|l| l.gap).collect();
        assert_eq!(gaps, [0.0, GAP, TURN_GAP, TURN_GAP, TURN_GAP, GAP]);
    }

    #[test]
    fn a_card_draws_ahead_of_the_prompts_queued_after_it() {
        let t = built(
            vec![
                asked("go"),
                json!({ "type": "secret_requested", "requestId": "r", "name": "TOKEN", "reason": "to push" }),
                json!({ "type": "secret_answered", "requestId": "r", "name": "TOKEN", "outcome": "saved" }),
                json!({ "type": "user_message", "text": "and this", "queued": true }),
                said("Done."),
            ],
            true,
        );
        assert_eq!(shape(&t, &[]), ["prompt", "card", "queued prompt", "live 1"]);
    }
}
