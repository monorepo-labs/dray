//! Fitting what a log read returned into a transcript that kept moving.
//!
//! Matched on event id, never `seq`: a Claude Code subagent numbers its own
//! events from 0 inside the same log, so no `seq` is a cursor.

use std::collections::HashSet;
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P};

use crate::provisional::{Events, Handover, is_provisional, provisional_of, retire};

/// What of `fetched`, a log tail, came after the newest event `held`. `None`
/// where the two share no event, so an older page is needed first.
pub fn missed_events(held: &HashSet<String>, fetched: &[Arc<AgentEvent>]) -> Option<Events> {
    match fetched.iter().rposition(|e| held.contains(&e.id)) {
        Some(at) => Some(fetched[at + 1..].to_vec()),
        None => held.is_empty().then(|| fetched.to_vec()),
    }
}

/// Puts `fresh`, what a read returned, into `current`. What came live during
/// the read, after everything in `held`, goes after what the read brought, or a
/// walk back would take the wrong event for the newest. An older page prepended
/// meanwhile stays where it is. Whether anything moved.
pub fn merge_missed(
    current: &mut Events,
    held: &HashSet<String>,
    fresh: &[Arc<AgentEvent>],
    rows: &mut Handover,
) -> bool {
    let have: HashSet<String> = current.iter().map(|e| e.id.clone()).collect();
    if fresh.iter().all(|e| have.contains(&e.id)) {
        return false;
    }
    let fresh_ids: HashSet<&str> = fresh.iter().map(|e| e.id.as_str()).collect();
    let split = current
        .iter()
        .rposition(|e| held.contains(&e.id))
        .map_or(0, |at| at + 1);
    let mut arrived = current.split_off(split);
    for side in [&mut *current, &mut arrived] {
        side.retain(|e| !fresh_ids.contains(e.id.as_str()));
    }
    for event in fresh {
        // One that arrived live has already retired its own.
        if matches!(event.payload, P::UserMessage { .. }) && !have.contains(&event.id) {
            let mine = |p: &Arc<AgentEvent>| provisional_of(p, event);
            // Sent during the read, its row sits past `held`, and the live
            // event will find this one here and retire nothing.
            let sent_since = !current.iter().any(mine) && arrived.iter().any(mine);
            let side = if sent_since { &mut arrived } else { &mut *current };
            if let Some(row) = retire(side, event) {
                rows.take_over(&row, event);
            }
        }
        current.push(event.clone());
    }
    current.append(&mut arrived);
    true
}

/// Lays `from` over `into`, a transcript just read, by id. A log carries no
/// open card, so replacing one that had been taking live events would drop it.
/// A provisional prompt gives way to the first real one numbered at or past it.
pub fn merge_events(into: &mut Events, from: &[Arc<AgentEvent>], rows: &mut Handover) {
    for pending in from.iter().filter(|e| is_provisional(e)) {
        let real = into
            .iter()
            .find(|e| matches!(e.payload, P::UserMessage { .. }) && e.subagent.is_none() && e.seq >= pending.seq);
        if let Some(real) = real {
            rows.take_over(pending, real);
        }
    }
    let seen: HashSet<&str> = into.iter().map(|e| e.id.as_str()).collect();
    let missing: Events = from
        .iter()
        .filter(|e| !seen.contains(e.id.as_str()) && !is_provisional(e))
        .cloned()
        .collect();
    if !missing.is_empty() {
        into.extend(missing);
        into.sort_by_key(|e| e.seq);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::event;
    use serde_json::json;

    fn ev(id: &str, seq: u64) -> Arc<AgentEvent> {
        Arc::new(event(id, seq, json!({ "type": "assistant_text", "text": "x" })))
    }

    fn said(id: &str, seq: u64, text: &str) -> Arc<AgentEvent> {
        Arc::new(event(id, seq, json!({ "type": "user_message", "text": text })))
    }

    fn card(id: &str) -> Arc<AgentEvent> {
        let ask = json!({ "type": "questions_asked", "requestId": id, "toolUseId": "u", "questions": [] });
        Arc::new(event(id, 9, ask))
    }

    fn names(events: &[Arc<AgentEvent>]) -> Vec<&str> {
        events.iter().map(|e| e.id.as_str()).collect()
    }

    fn merged(current: &[Arc<AgentEvent>], held: &[Arc<AgentEvent>], fresh: &[Arc<AgentEvent>]) -> Events {
        let mut current = current.to_vec();
        let held = held.iter().map(|e| e.id.clone()).collect();
        merge_missed(&mut current, &held, fresh, &mut Handover::default());
        current
    }

    #[test]
    fn what_was_read_goes_ahead_of_what_came_live_during_it() {
        let now = merged(&[ev("a", 1), ev("live", 4)], &[ev("a", 1)], &[ev("b", 2), ev("c", 3)]);
        assert_eq!(names(&now), ["a", "b", "c", "live"]);
        let both = merged(&[ev("a", 1), ev("c", 3)], &[ev("a", 1)], &[ev("b", 2), ev("c", 3)]);
        assert_eq!(
            names(&both),
            ["a", "b", "c"],
            "one that came both ways keeps the read's place"
        );
    }

    #[test]
    fn a_prompt_that_already_arrived_live_retires_no_row() {
        let pending = said("provisional:2", 9, "");
        let now = merged(
            &[ev("a", 1), pending.clone(), said("u1", 2, "")],
            &[ev("a", 1), pending],
            &[said("u1", 2, ""), ev("b", 3)],
        );
        assert_eq!(names(&now), ["a", "provisional:2", "u1", "b"]);
    }

    #[test]
    fn the_row_of_a_prompt_sent_during_the_read_is_retired() {
        let now = merged(
            &[ev("a", 1), said("provisional:1", 2, "hi")],
            &[ev("a", 1)],
            &[ev("b", 2), said("u1", 3, "hi")],
        );
        assert_eq!(names(&now), ["a", "b", "u1"]);
    }

    #[test]
    fn a_kept_copy_fills_back_in_log_order() {
        let kept = [ev("a", 1), ev("b", 2)];
        let current = [&kept[..], &[ev("c", 3), ev("e", 5)]].concat();
        let now = merged(&current, &kept, &[ev("c", 3), ev("d", 4)]);
        assert_eq!(names(&now), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn an_older_page_prepended_during_the_read_stays_above() {
        let kept = [ev("c", 3), ev("d", 4)];
        let current = [&[ev("a", 1), ev("b", 2)], &kept[..]].concat();
        assert_eq!(
            names(&merged(&current, &kept, &[ev("e", 5)])),
            ["a", "b", "c", "d", "e"]
        );
    }

    #[test]
    fn nothing_moves_where_nothing_was_missed() {
        let mut current = vec![ev("a", 1)];
        let held = HashSet::from(["a".to_string()]);
        assert!(!merge_missed(
            &mut current,
            &held,
            &[ev("a", 1)],
            &mut Handover::default()
        ));
    }

    #[test]
    fn an_open_card_which_no_read_returns_is_kept() {
        let held = [ev("a", 1), card("card")];
        assert_eq!(names(&merged(&held, &held, &[ev("b", 2)])), ["a", "card", "b"]);
        let raised = merged(&[ev("a", 1), card("card")], &[ev("a", 1)], &[ev("b", 2)]);
        assert_eq!(
            names(&raised),
            ["a", "b", "card"],
            "one raised during the read goes after it"
        );
    }

    #[test]
    fn missed_events_follow_log_position_not_seq() {
        let missed = |held: &[Arc<AgentEvent>], tail: &[_]| {
            let held = held.iter().map(|e| e.id.clone()).collect();
            missed_events(&held, tail).map(|m| names(&m).join(" "))
        };
        let tail = [ev("a", 1), ev("b", 2), ev("c", 3), ev("d", 4)];
        assert_eq!(missed(&tail[..2], &tail).as_deref(), Some("c d"));
        let tail = [ev("main", 40), ev("sub", 0), ev("sub2", 1), ev("main2", 41)];
        assert_eq!(missed(&tail[..2], &tail).as_deref(), Some("sub2 main2"));
        assert_eq!(missed(&[ev("a", 1)], &[ev("x", 9)]), None, "an older page is needed");
        assert_eq!(missed(&[ev("a", 1)], &[ev("a", 1)]).as_deref(), Some(""));
    }
}
