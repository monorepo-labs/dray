//! Catching a transcript up with its log, and taking live events onto it.
//!
//! Pure folds over a session's events. The store holds the transcripts.

use std::collections::HashSet;
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::SessionStatus;

type Events = Vec<Arc<AgentEvent>>;

/// A real prompt that retired the provisional row drawn for it at send. The
/// store carries the row's key and pictures over from it.
#[derive(Clone, Debug)]
pub struct TookOver {
    pub provisional: Arc<AgentEvent>,
    pub real: Arc<AgentEvent>,
}

/// What a provisional prompt's id opens with: a row drawn at send, before the
/// server has said the prompt back.
pub const PROVISIONAL_PREFIX: &str = "provisional:";

/// Whether this is a prompt's row drawn ahead of the server's word.
pub fn is_provisional(event: &AgentEvent) -> bool {
    event.id.starts_with(PROVISIONAL_PREFIX)
}

/// Whether `p` is the provisional row of the real prompt `real`. By its text,
/// which a logged prompt can carry its attachments' mentions beside.
pub fn provisional_of(p: &AgentEvent, real: &AgentEvent) -> bool {
    match (&p.payload, &real.payload) {
        (P::UserMessage { text: typed, .. }, P::UserMessage { text, .. }) => {
            is_provisional(p) && !typed.is_empty() && text.contains(typed)
        }
        _ => false,
    }
}

/// The real prompt retires its own provisional, else the *oldest*, and never
/// every one: prompts are delivered in the order they were sent, so the head
/// of the line is the one this event is the answer to. Taking them all would
/// blank a prompt still waiting on a send of its own. Its own first, since a
/// dropped connection can lose the head's real prompt while the next one
/// arrives live, and that one's row then never went.
pub fn retire_provisional(events: &mut Events, by: &Arc<AgentEvent>) -> Option<TookOver> {
    let own = events.iter().position(|e| provisional_of(e, by));
    let at = own.or_else(|| events.iter().position(|e| is_provisional(e)))?;
    Some(TookOver {
        provisional: events.remove(at),
        real: by.clone(),
    })
}

fn is_prompt(event: &AgentEvent) -> bool {
    matches!(event.payload, P::UserMessage { .. })
}

/// The logged events a client missed: everything in `fetched` (a log tail, in
/// log order) after the newest event it already `held`. `None` where the tail
/// shares no event with what is held, so an older page is needed first.
///
/// Matched on event id, never `seq`: a Claude Code subagent numbers its own
/// events from 0 inside the same log, so no seq is a cursor.
pub fn missed_events<'a>(held: &[Arc<AgentEvent>], fetched: &'a [Arc<AgentEvent>]) -> Option<&'a [Arc<AgentEvent>]> {
    let ids: HashSet<&str> = held.iter().map(|e| e.id.as_str()).collect();
    match fetched.iter().rposition(|e| ids.contains(e.id.as_str())) {
        Some(at) => Some(&fetched[at + 1..]),
        None => held.is_empty().then_some(fetched),
    }
}

/// Puts `fresh`, what a log read returned, into `current`, the session's
/// events now. Answers `None` where nothing was missed and `current` is as it
/// was, else the prompts that took over a provisional row.
///
/// The read was awaited and live events kept landing meanwhile: whatever
/// `current` holds that `held` (the ids taken before the read) lacked and the
/// read did not return arrived after it, so it goes after every event the read
/// did. Appended instead, older events sat behind newer ones and a backward
/// walk read the wrong one as the newest.
///
/// Arrived means *after* the newest held event: one before it is an older page
/// prepended during the read, and stays where it is.
pub fn merge_missed(current: &mut Events, held: &HashSet<String>, fresh: &[Arc<AgentEvent>]) -> Option<Vec<TookOver>> {
    let have: HashSet<String> = current.iter().map(|e| e.id.clone()).collect();
    if fresh.iter().all(|e| have.contains(&e.id)) {
        return None;
    }
    let read: HashSet<&str> = fresh.iter().map(|e| e.id.as_str()).collect();
    let split = current
        .iter()
        .rposition(|e| held.contains(&e.id))
        .map_or(0, |last| last + 1);
    let mut arrived = current.split_off(split);
    arrived.retain(|e| !read.contains(e.id.as_str()));
    current.retain(|e| !read.contains(e.id.as_str()));

    let mut taken = Vec::new();
    for event in fresh {
        // One that arrived live already retired its own provisional prompt.
        if is_prompt(event) && !have.contains(&event.id) {
            // Sent during the read, its provisional prompt sits past `held`,
            // and the live event finds this one here and retires nothing.
            let has = |events: &Events| events.iter().any(|p| provisional_of(p, event));
            let late = !has(current) && has(&arrived);
            taken.extend(retire_provisional(if late { &mut arrived } else { current }, event));
        }
        current.push(event.clone());
    }
    current.append(&mut arrived);
    Some(taken)
}

/// [`merge_missed`] into a transcript that may have been evicted while the read
/// was out, `open` being it where it is still held. An evicted one loses the
/// copy kept of it (`forget`): that copy has these missing in its middle, and
/// reopening it asks only for what follows its end.
pub fn caught_up(
    open: Option<&mut Events>,
    held: &HashSet<String>,
    fresh: &[Arc<AgentEvent>],
    forget: impl FnOnce(),
) -> Option<Vec<TookOver>> {
    match open {
        Some(events) => merge_missed(events, held, fresh),
        None => {
            forget();
            None
        }
    }
}

/// Whether a session has no turn running, by the latest word `heard` since its
/// server connected. `None` where nothing was heard: the row held here can
/// predate the turn, so ask the server and give [`turn_over_read`] the answer.
pub fn turn_over(heard: Option<SessionStatus>) -> Option<bool> {
    heard.map(|status| status != SessionStatus::InProgress)
}

/// [`turn_over`] once the server's row is in. A word heard during the read wins
/// over it, no answer counts as running, and a session the server has no row
/// for runs nothing.
pub fn turn_over_read<E>(heard: Option<SessionStatus>, row: Result<Option<SessionStatus>, E>) -> bool {
    row.is_ok_and(|row| heard.or(row) != Some(SessionStatus::InProgress))
}

/// What [`append_live`] did.
#[derive(Clone, Debug)]
pub enum Appended {
    /// It was already here.
    Known,
    Added(Option<TookOver>),
}

/// A live event onto a session's events. The real prompt retires the
/// provisional one drawn at send. One a log read already delivered is dropped:
/// the server's writer picks between replies and events at random, so a read's
/// reply can overtake an event emitted before it.
///
/// A retry replaces the retry before it: fx restates its countdown every second
/// for as long as a network is down, and only the newest one is ever read.
pub fn append_live(events: &mut Events, event: Arc<AgentEvent>) -> Appended {
    if events.iter().any(|e| e.id == event.id) {
        return Appended::Known;
    }
    let retry = |e: &AgentEvent| matches!(e.payload, P::ApiRetry { .. });
    if retry(&event) && events.last().is_some_and(|last| retry(last)) {
        events.pop();
    }
    let taken = is_prompt(&event).then(|| retire_provisional(events, &event)).flatten();
    events.push(event);
    Appended::Added(taken)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn event(id: &str, seq: u64, payload: Value) -> Arc<AgentEvent> {
        let event = json!({
            "id": id, "sessionId": "s", "harness": "claude_code", "seq": seq,
            "ts": "2026-01-01T00:00:00Z", "turnId": null, "subagent": null, "payload": payload,
        });
        Arc::new(serde_json::from_value(event).expect("an event"))
    }

    fn ev(id: &str, seq: u64) -> Arc<AgentEvent> {
        event(id, seq, json!({ "type": "assistant_text", "text": id }))
    }

    fn said(id: &str, seq: u64, text: &str) -> Arc<AgentEvent> {
        event(id, seq, json!({ "type": "user_message", "text": text }))
    }

    fn card(id: &str) -> Arc<AgentEvent> {
        event(
            id,
            9,
            json!({ "type": "questions_asked", "requestId": id, "toolUseId": "u", "questions": [] }),
        )
    }

    fn held(events: &[Arc<AgentEvent>]) -> HashSet<String> {
        events.iter().map(|e| e.id.clone()).collect()
    }

    fn ids(events: &[Arc<AgentEvent>]) -> Vec<&str> {
        events.iter().map(|e| e.id.as_str()).collect()
    }

    /// `current` after a read that began with `before` held and returned `fresh`.
    fn merged(current: &[Arc<AgentEvent>], before: &[Arc<AgentEvent>], fresh: &[Arc<AgentEvent>]) -> Events {
        let mut current = current.to_vec();
        merge_missed(&mut current, &held(before), fresh);
        current
    }

    mod merging {
        use super::*;

        #[test]
        fn puts_what_the_read_returned_ahead_of_what_arrived_live_during_it() {
            let events = merged(&[ev("a", 1), ev("live", 4)], &[ev("a", 1)], &[ev("b", 2), ev("c", 3)]);
            assert_eq!(ids(&events), ["a", "b", "c", "live"]);
        }

        #[test]
        fn keeps_the_reads_order_for_an_event_that_arrived_live_and_was_also_read() {
            let events = merged(&[ev("a", 1), ev("c", 3)], &[ev("a", 1)], &[ev("b", 2), ev("c", 3)]);
            assert_eq!(ids(&events), ["a", "b", "c"]);
        }

        #[test]
        fn retires_no_prompt_for_a_user_message_that_already_arrived_live() {
            let pending = said("provisional:2", 9, "two");
            let current = [ev("a", 1), pending.clone(), said("u1", 2, "one")];
            let events = merged(&current, &[ev("a", 1), pending], &[said("u1", 2, "one"), ev("b", 3)]);
            assert_eq!(ids(&events), ["a", "provisional:2", "u1", "b"]);
        }

        #[test]
        fn retires_the_pending_row_of_a_prompt_sent_during_the_read() {
            let mut current = vec![ev("a", 1), said("provisional:1", 2, "hi")];
            let taken = merge_missed(&mut current, &held(&[ev("a", 1)]), &[ev("b", 2), said("u1", 3, "hi")]);
            assert_eq!(ids(&current), ["a", "b", "u1"]);
            let taken = taken.unwrap();
            assert_eq!(
                (taken[0].provisional.id.as_str(), taken[0].real.id.as_str()),
                ("provisional:1", "u1")
            );
        }

        #[test]
        fn fills_a_kept_copy_back_in_log_order_around_what_arrived_while_it_was_evicted() {
            // Kept as [a, b]; `c` arrived live while evicted and was merged on
            // return; `e` arrived during the catch-up read, which answered what
            // follows `b`.
            let kept = [ev("a", 1), ev("b", 2)];
            let current = [&kept[..], &[ev("c", 3), ev("e", 5)]].concat();
            let events = merged(&current, &kept, &[ev("c", 3), ev("d", 4)]);
            assert_eq!(ids(&events), ["a", "b", "c", "d", "e"]);
        }

        #[test]
        fn leaves_an_older_page_prepended_during_the_read_above_what_it_held() {
            let kept = [ev("c", 3), ev("d", 4)];
            let current = [&[ev("a", 1), ev("b", 2)], &kept[..]].concat();
            assert_eq!(ids(&merged(&current, &kept, &[ev("e", 5)])), ["a", "b", "c", "d", "e"]);
        }

        #[test]
        fn says_when_nothing_was_missed() {
            let mut current = vec![ev("a", 1)];
            assert!(merge_missed(&mut current, &held(&[ev("a", 1)]), &[ev("a", 1)]).is_none());
            assert_eq!(ids(&current), ["a"]);
        }
    }

    mod mid_turn {
        use super::*;

        #[test]
        fn keeps_an_open_card_which_no_log_read_returns() {
            let current = [ev("a", 1), card("card")];
            assert_eq!(ids(&merged(&current, &current, &[ev("b", 2)])), ["a", "card", "b"]);
        }

        #[test]
        fn keeps_a_card_raised_while_the_read_was_out_after_what_it_returned() {
            let events = merged(&[ev("a", 1), card("card")], &[ev("a", 1)], &[ev("b", 2)]);
            assert_eq!(ids(&events), ["a", "b", "card"]);
        }

        #[test]
        fn drops_a_live_event_the_reads_reply_overtook() {
            let mut events = merged(&[ev("a", 1)], &[ev("a", 1)], &[ev("b", 2)]);
            assert!(matches!(append_live(&mut events, ev("b", 2)), Appended::Known));
            assert_eq!(ids(&events), ["a", "b"]);
            assert!(matches!(append_live(&mut events, ev("c", 3)), Appended::Added(None)));
            assert_eq!(ids(&events), ["a", "b", "c"]);
        }

        #[test]
        fn replaces_a_retry_tick_rather_than_piling_them_up() {
            let retry = |id, seq| {
                event(
                    id,
                    seq,
                    json!({ "type": "api_retry", "attempt": 1, "maxRetries": 10, "status": null, "reason": null }),
                )
            };
            let mut events = vec![ev("a", 1)];
            append_live(&mut events, retry("r1", 2));
            append_live(&mut events, retry("r2", 3));
            assert_eq!(ids(&events), ["a", "r2"]);
            let mut events = vec![retry("r1", 1), ev("b", 2)];
            append_live(&mut events, retry("r2", 3));
            assert_eq!(ids(&events), ["r1", "b", "r2"]);
        }

        #[test]
        fn a_live_prompt_takes_its_own_provisional_row_before_the_oldest() {
            let mut events = vec![said("provisional:1", 1, "one"), said("provisional:2", 2, "two")];
            let Appended::Added(Some(took)) = append_live(&mut events, said("u2", 3, "@a.ts two")) else {
                panic!("it retires a row");
            };
            assert_eq!(took.provisional.id, "provisional:2");
            append_live(&mut events, said("u3", 4, "reworded"));
            assert_eq!(ids(&events), ["u2", "u3"], "with none of its own, the oldest");
        }
    }

    mod catching_up {
        use super::*;

        #[test]
        fn puts_the_read_into_its_session_and_leaves_the_kept_copies_alone() {
            let mut open = vec![ev("a", 1)];
            let before = held(&open);
            caught_up(Some(&mut open), &before, &[ev("b", 2)], || panic!("it is still open"));
            assert_eq!(ids(&open), ["a", "b"]);
        }

        #[test]
        fn forgets_the_kept_copy_of_a_session_evicted_during_the_read() {
            let mut forgot = false;
            caught_up(None, &held(&[ev("a", 1)]), &[ev("b", 2), ev("live", 4)], || {
                forgot = true
            });
            assert!(forgot);
        }
    }

    mod turns {
        use super::*;
        use SessionStatus::{Completed, InProgress};

        const DOWN: Result<Option<SessionStatus>, &str> = Err("down");

        #[test]
        fn takes_the_word_heard_since_the_server_connected() {
            assert_eq!(turn_over(Some(Completed)), Some(true));
            assert_eq!(turn_over(Some(InProgress)), Some(false));
        }

        #[test]
        fn asks_the_server_where_nothing_was_heard_the_row_held_here_being_old() {
            assert_eq!(turn_over(None), None);
            assert!(!turn_over_read(None, Ok::<_, ()>(Some(InProgress))));
            assert!(turn_over_read(None, Ok::<_, ()>(Some(Completed))));
            assert!(turn_over_read(None, Ok::<_, ()>(None)), "a session it has no row for");
            assert!(!turn_over_read(None, DOWN));
        }

        #[test]
        fn lets_a_word_heard_during_the_read_win_over_it() {
            assert!(!turn_over_read(Some(InProgress), Ok::<_, ()>(Some(Completed))));
        }
    }

    mod missing {
        use super::*;

        fn missed(held: &[Arc<AgentEvent>], tail: &[Arc<AgentEvent>]) -> Option<Vec<String>> {
            Some(missed_events(held, tail)?.iter().map(|e| e.id.clone()).collect())
        }

        #[test]
        fn answers_what_follows_the_newest_held_event_in_log_order() {
            let tail = [ev("a", 1), ev("b", 2), ev("c", 3), ev("d", 4)];
            assert_eq!(missed(&tail[..2], &tail).unwrap(), ["c", "d"]);
        }

        #[test]
        fn follows_log_position_not_seq_since_a_subagent_restarts_at_0() {
            let tail = [ev("main", 40), ev("sub", 0), ev("sub2", 1), ev("main2", 41)];
            assert_eq!(missed(&tail[..2], &tail).unwrap(), ["sub2", "main2"]);
        }

        #[test]
        fn asks_for_an_older_page_when_the_tail_shares_nothing() {
            assert_eq!(missed(&[ev("a", 1)], &[ev("x", 9)]), None);
            assert_eq!(missed(&[], &[ev("x", 9)]).unwrap(), ["x"]);
        }

        #[test]
        fn answers_nothing_new_when_the_client_is_current() {
            assert!(missed(&[ev("a", 1)], &[ev("a", 1)]).unwrap().is_empty());
        }
    }
}
