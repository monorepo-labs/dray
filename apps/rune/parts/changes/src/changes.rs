//! Which two trees the panel diffs (`lib/changes.ts`).

use std::borrow::Borrow;

use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
pub use ui_base::store::older::{WritingRange as Range, writing_turns};

/// The newest turn that changed something, and the one before it, which stands
/// in while this one's diff is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangeRange {
    pub shown: Option<Range>,
    pub previous: Option<Range>,
}

/// The newest finished turn that wrote, or the one still running.
///
/// A turn whose head equals its baseline changed nothing and is passed over, so
/// a question about the code keeps the diff it was about on screen. `older` is
/// what was found above the held events, whose own [`writing_turns`] come first,
/// two of them.
pub fn change_range((ranges, newest): &(Vec<Range>, Option<Range>), older: &[Range]) -> ChangeRange {
    let mut all = ranges.iter().chain(older).cloned();
    let shown = all.next();
    ChangeRange {
        previous: all.next(),
        shown: shown.or_else(|| newest.clone()),
    }
}

/// The newest finished tool call's id, or "". Only a tool writes, so this is
/// what asks for another read of the working tree in the middle of a turn.
pub fn last_tool_result<E: Borrow<AgentEvent>>(events: &[E]) -> &str {
    let done = |e: &&E| matches!((*e).borrow().payload, P::ToolCallCompleted { .. });
    events.iter().rev().find(done).map_or("", |e| e.borrow().id.as_str())
}

/// A path's directory, with its slash, and its name.
pub fn split_path(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |cut| cut + 1))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use ui_base::store::fixture::event_json;

    use super::*;

    fn event(id: &str, payload: Value) -> Arc<AgentEvent> {
        Arc::new(serde_json::from_value(event_json("s", id, 0, payload)).expect("an event"))
    }

    fn prompt(baseline: impl Into<Option<&'static str>>) -> Arc<AgentEvent> {
        let baseline = baseline.into();
        event(
            "p",
            json!({ "type": "user_message", "text": "hi", "baseline": baseline }),
        )
    }

    fn turn_end(head: impl Into<Option<&'static str>>) -> Arc<AgentEvent> {
        let head = head.into();
        event(
            "t",
            json!({
                "type": "turn_completed", "status": "success", "stopReason": null,
                "finalText": null, "usage": null, "durationMs": null, "head": head,
            }),
        )
    }

    fn noise() -> Arc<AgentEvent> {
        event("n", json!({ "type": "assistant_text", "block": null, "text": "ok" }))
    }

    fn range(baseline: &str, head: impl Into<Option<&'static str>>) -> Range {
        Range {
            baseline: baseline.into(),
            head: head.into().map(Into::into),
        }
    }

    fn both(shown: Range, previous: impl Into<Option<Range>>) -> ChangeRange {
        ChangeRange {
            shown: Some(shown),
            previous: previous.into(),
        }
    }

    fn of(events: &[Arc<AgentEvent>]) -> ChangeRange {
        change_range(&writing_turns(events, 2, true), &[])
    }

    #[test]
    fn takes_the_newest_snapshot_so_the_range_is_the_last_turn() {
        let events = [prompt("aaa"), noise(), prompt("bbb"), noise(), prompt("ccc")];
        assert_eq!(of(&events).shown.unwrap().baseline, "ccc");
    }

    #[test]
    fn freezes_the_head_on_the_turns_own_close() {
        let events = [prompt("aaa"), noise(), turn_end("hhh")];
        assert_eq!(of(&events), both(range("aaa", "hhh"), None));
    }

    #[test]
    fn leaves_the_head_open_while_the_turn_is_still_running() {
        let events = [prompt("aaa"), turn_end("old"), prompt("bbb"), noise()];
        assert_eq!(of(&events), both(range("bbb", None), range("aaa", "old")));
    }

    #[test]
    fn skips_a_finished_turn_that_changed_nothing() {
        let events = [prompt("aaa"), turn_end("hhh"), prompt("bbb"), turn_end("bbb")];
        assert_eq!(of(&events), both(range("aaa", "hhh"), None));
    }

    #[test]
    fn looks_past_unchanged_turns_for_the_running_turns_stand_in() {
        let events = [
            prompt("aaa"),
            turn_end("h1"),
            prompt("bbb"),
            turn_end("bbb"),
            prompt("ccc"),
        ];
        assert_eq!(of(&events).previous, Some(range("aaa", "h1")));
    }

    #[test]
    fn keeps_the_previous_turn_beside_a_finished_one() {
        let events = [prompt("aaa"), turn_end("h1"), prompt("bbb"), turn_end("h2")];
        assert_eq!(of(&events), both(range("bbb", "h2"), range("aaa", "h1")));
    }

    #[test]
    fn never_offers_a_turn_left_open_as_the_previous_one() {
        let events = [
            prompt("aaa"),
            turn_end("h1"),
            prompt("bbb"),
            prompt("ccc"),
            turn_end("h3"),
        ];
        assert_eq!(of(&events).previous, Some(range("aaa", "h1")));
    }

    #[test]
    fn keeps_the_newest_turn_when_none_changed_anything() {
        let events = [prompt("aaa"), turn_end("aaa"), prompt("bbb"), turn_end("bbb")];
        assert_eq!(of(&events), both(range("bbb", "bbb"), None));
    }

    #[test]
    fn takes_the_newest_close_so_a_report_back_turn_supersedes_the_prompts_own() {
        let events = [prompt("aaa"), turn_end("first"), turn_end("later")];
        assert_eq!(of(&events).shown.unwrap().head.unwrap(), "later");
    }

    #[test]
    fn skips_a_close_that_carried_no_snapshot() {
        let events = [prompt("aaa"), turn_end("hhh"), turn_end(None)];
        assert_eq!(of(&events).shown.unwrap().head.unwrap(), "hhh");
    }

    #[test]
    fn falls_through_a_prompt_that_took_no_snapshot() {
        assert_eq!(of(&[prompt("aaa"), prompt(None)]).shown.unwrap().baseline, "aaa");
        assert_eq!(of(&[prompt(None), prompt("bbb")]).shown.unwrap().baseline, "bbb");
    }

    #[test]
    fn is_empty_when_nothing_recorded_a_snapshot() {
        assert_eq!(of(&[prompt(None), noise()]), ChangeRange::default());
        assert_eq!(of(&[]), ChangeRange::default());
    }

    #[test]
    fn reaches_above_a_held_tail_for_the_turn_that_wrote() {
        let tail = [prompt("ccc"), turn_end("ccc"), prompt("ddd"), turn_end("ddd")];
        let page = [prompt("aaa"), turn_end("h1"), prompt("bbb"), turn_end("h2")];
        let above = writing_turns(&page, 2, false).0;
        assert_eq!(
            change_range(&writing_turns(&tail, 2, true), &above),
            both(range("bbb", "h2"), range("aaa", "h1"))
        );
    }

    #[test]
    fn takes_the_held_turn_first_and_the_one_above_as_its_previous() {
        let tail = [prompt("ccc"), turn_end("h3")];
        let page = [prompt("aaa"), turn_end("h1"), prompt("bbb"), turn_end("h2")];
        let above = writing_turns(&page, 1, false).0;
        assert_eq!(
            change_range(&writing_turns(&tail, 2, true), &above),
            both(range("ccc", "h3"), range("bbb", "h2"))
        );
    }

    #[test]
    fn never_counts_an_open_turn_read_above_a_tail() {
        let page = [prompt("aaa"), turn_end("h1"), prompt("bbb")];
        assert_eq!(writing_turns(&page, 2, false).0, [range("aaa", "h1")]);
    }

    #[test]
    fn stops_at_the_limit() {
        let page = [prompt("aaa"), turn_end("h1"), prompt("bbb"), turn_end("h2")];
        assert_eq!(writing_turns(&page, 1, false).0, [range("bbb", "h2")]);
    }

    #[test]
    fn keeps_the_name_whole_and_the_slash_on_the_directory() {
        assert_eq!(split_path("src/lib/tools.ts"), ("src/lib/", "tools.ts"));
        assert_eq!(split_path("README.md"), ("", "README.md"));
    }

    #[test]
    fn the_last_tool_moves_on_a_tool_finishing_and_on_nothing_else() {
        let result = |id| {
            let result = json!({ "text": "", "isError": false, "images": [] });
            event(
                id,
                json!({ "type": "tool_call_completed", "callId": id, "result": result }),
            )
        };
        assert_eq!(last_tool_result::<AgentEvent>(&[]), "");
        let events = [prompt(None), result("a"), noise(), turn_end("t")];
        assert_eq!(last_tool_result(&events), "a");
        assert_eq!(last_tool_result(&[result("a"), result("b"), noise()]), "b");
    }
}
