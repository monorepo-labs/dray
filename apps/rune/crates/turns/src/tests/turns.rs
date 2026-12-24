//! `lib/transcript.test.ts`: turns, folds, groups and what draws again.

use dray_core::events::AgentEventPayload as P;
use serde_json::json;

use super::*;
use crate::{Turn, draws_row};

fn texts(turn: &Turn) -> usize {
    kinds(&turn.work).iter().filter(|k| *k == "assistant_text").count()
}

#[test]
fn a_call_started_twice_is_one_row_on_the_newest_input_where_the_first_stood() {
    let search = |seq, query: &str| {
        event(
            seq,
            json!({"type": "tool_call_started", "callId": "s1", "name": "web_search", "toolType": "web",
                "input": {"query": query}, "rawInput": null, "title": null}),
        )
    };
    let log = [
        prompt(0, "look it up"),
        search(1, ""),
        call(2, "b1"),
        search(3, "codex rpc"),
    ];
    let t = build(&log, true);
    assert_eq!(t.turns[0].tool_calls, 2);
    let P::ToolCallStarted { call_id, input, .. } = &t.turns[0].work[0].events()[0].payload else {
        panic!("a call");
    };
    assert_eq!((call_id.as_str(), &input["query"]), ("s1", &json!("codex rpc")));
    assert_eq!(t.turns[0].work[0].key(), "e-1");
    let before = build(&log[..3], true);
    assert_ne!(
        before.item_stamp(&before.turns[0].work[0]),
        t.item_stamp(&t.turns[0].work[0])
    );
}

#[test]
fn a_queued_prompt_leaves_the_calls_in_front_of_it_running() {
    let t = build(&[prompt(0, "go"), call(1, "c1"), queued(2, "and also")], true);
    assert!(t.result("c1").is_none());
}

#[test]
fn an_ordinary_prompt_abandons_them() {
    let t = build(&[prompt(0, "go"), call(1, "c1"), prompt(2, "never mind")], true);
    assert!(abandoned(&t, "c1"));
}

#[test]
fn a_queued_prompt_draws_inside_the_running_turn() {
    let t = build(
        &[prompt(0, "go"), call(1, "c1"), queued(2, "and also"), completed(3)],
        false,
    );
    assert_eq!(t.turns.len(), 1);
    assert!(t.turns[0].completed.is_some());
    assert!(t.turns[0].work.iter().any(Item::is_prompt));
}

#[test]
fn a_queued_prompt_is_no_row_a_fold_would_hide() {
    let with = build(
        &[prompt(0, "go"), call(1, "c1"), queued(2, "and also"), completed(3)],
        false,
    );
    let without = build(&[prompt(0, "go"), call(1, "c1"), completed(2)], false);
    assert_eq!(with.turns[0].rows, without.turns[0].rows);
}

#[test]
fn a_queued_prompt_splits_a_run_of_calls() {
    let log = [
        prompt(0, "go"),
        call(1, "c1"),
        call(2, "c2"),
        queued(3, "and also"),
        call(4, "c3"),
        call(5, "c4"),
        completed(6),
    ];
    assert_eq!(
        kinds(&build(&log, false).turns[0].work),
        ["group", "user_message", "group"]
    );
}

#[test]
fn a_queued_prompt_opens_a_turn_where_there_is_none() {
    let t = build(&[queued(0, "orphan")], false);
    assert_eq!(t.turns.len(), 1);
    assert!(t.turns[0].prompt.is_some());
}

#[test]
fn an_agent_switch_draws_no_row_and_opens_no_turn() {
    let log = [
        prompt(0, "go"),
        said(1, "done"),
        closed(2, "success", Some("done"), None),
        event(
            3,
            json!({"type": "agent_switched", "from": "claude_code", "to": "codex", "resumed": false}),
        ),
        prompt(4, "carry on"),
    ];
    let t = build(&log, false);
    let opened: Vec<_> = t.turns.iter().map(|t| t.prompt.as_ref().unwrap().seq).collect();
    assert_eq!(opened, [0, 4]);
    assert!(
        !t.turns
            .iter()
            .any(|t| kinds(&t.work).contains(&"agent_switched".into()))
    );
}

#[test]
fn a_turn_closed_without_final_text_falls_back_to_its_last_message() {
    let t = build(
        &[prompt(0, "go"), said(1, "partial answer"), call(2, "c1"), completed(3)],
        false,
    );
    assert_eq!(t.turns[0].final_text.as_deref(), Some("partial answer"));
}

#[test]
fn an_unclosed_turn_does_not_fall_back() {
    let t = build(&[prompt(0, "go"), said(1, "partial answer")], true);
    assert_eq!(t.turns[0].final_text, None);
}

const OAUTH: &str = "Failed to authenticate: OAuth session expired and could not be refreshed";

fn failing(rest: &[Event], reason: Option<&str>) -> Transcript {
    let mut log = vec![prompt(0, "go")];
    log.extend_from_slice(rest);
    log.push(closed(9, "error", Some(OAUTH), reason));
    build(&log, false)
}

#[test]
fn a_failed_turn_drops_the_trailing_block_its_red_row_repeats() {
    let t = failing(&[said(1, OAUTH)], None);
    let turn = &t.turns[0];
    assert_eq!((texts(turn), turn.messages, turn.rows), (0, 0, 0));
    assert_eq!(turn.final_text, None);
}

#[test]
fn a_failed_turn_leaves_the_sentence_on_its_closing_event() {
    let t = failing(&[said(1, OAUTH)], None);
    let P::TurnCompleted { final_text, .. } = &t.turns[0].completed.as_ref().unwrap().payload else {
        panic!("closed");
    };
    assert_eq!(final_text.as_deref(), Some(OAUTH));
}

#[test]
fn a_failed_turn_keeps_a_message_that_only_contains_the_sentence() {
    let t = failing(&[said(1, &format!("I tried, but: {OAUTH}. Retrying."))], None);
    assert_eq!(texts(&t.turns[0]), 1);
}

#[test]
fn a_failed_turn_keeps_a_matching_message_that_is_not_its_last_row() {
    assert_eq!(texts(&failing(&[said(1, OAUTH), call(2, "c1")], None).turns[0]), 1);
}

#[test]
fn an_aborted_turn_keeps_the_block() {
    assert_eq!(
        texts(&failing(&[said(1, OAUTH)], Some("aborted_streaming")).turns[0]),
        1
    );
}

#[test]
fn a_successful_turn_keeps_its_own_repeat() {
    let t = build(
        &[
            prompt(0, "go"),
            said(1, "all done"),
            closed(2, "success", Some("all done"), None),
        ],
        false,
    );
    assert_eq!(texts(&t.turns[0]), 1);
    assert_eq!(t.turns[0].final_text.as_deref(), Some("all done"));
}

#[test]
fn segments_cut_the_work_at_each_queued_prompt() {
    let log = [
        prompt(0, "go"),
        call(1, "c1"),
        call(2, "c2"),
        queued(3, "and also"),
        call(4, "c3"),
        completed(5),
    ];
    let t = build(&log, false);
    let cut: Vec<_> = t.turns[0]
        .segments(&t)
        .iter()
        .map(|s| (s.tool_calls, s.prompt.is_some()))
        .collect();
    assert_eq!(cut, [(2, true), (1, false)]);
}

#[test]
fn only_a_running_turn_holds_a_stretch_open() {
    let mut log = vec![prompt(0, "go"), call(1, "c1"), queued(2, "and also")];
    let held = |log: &[Event]| {
        let t = build(log, true);
        t.turns[0].segments(&t)[0].running
    };
    assert!(held(&log));
    log.push(completed(3));
    assert!(!held(&log));
}

#[test]
fn segments_discount_the_final_text_on_the_last() {
    let log = [
        prompt(0, "go"),
        call(1, "c1"),
        queued(2, "and also"),
        call(3, "c2"),
        said(4, "done"),
        closed(5, "success", Some("done"), None),
    ];
    let t = build(&log, false);
    let segments = t.turns[0].segments(&t);
    assert_eq!(segments.last().unwrap().messages, 0);
    assert_eq!(segments.iter().map(|s| s.messages).sum::<usize>(), t.turns[0].messages);
}

#[test]
fn an_empty_segment_has_no_rows() {
    let log = [
        prompt(0, "go"),
        call(1, "c1"),
        queued(2, "first"),
        queued(3, "second"),
        call(4, "c2"),
        completed(5),
    ];
    let t = build(&log, false);
    let rows: Vec<_> = t.turns[0].segments(&t).iter().map(|s| s.rows).collect();
    assert_eq!(rows, [1, 0, 1]);
}

#[test]
fn a_closed_segment_stays_open_while_a_call_in_it_runs() {
    let mut log = vec![prompt(0, "go"), call(1, "c1"), queued(3, "and also"), call(4, "c2")];
    let running = |log: &[Event]| {
        let t = build(log, true);
        t.turns[0].segments(&t).iter().map(|s| s.running).collect::<Vec<_>>()
    };
    assert_eq!(running(&log), [true, false]);
    log.push(result(5, "c1"));
    assert!(!running(&log)[0]);
}

fn read(seq: u64, id: &str) -> Event {
    read_of(seq, id, id)
}

fn read_of(seq: u64, id: &str, file: &str) -> Event {
    let input = json!({ "file_path": format!("/src/{file}.ts") });
    event(seq, call_json("Read", id, input))
}

#[test]
fn a_call_that_came_back_with_pictures_stays_its_own_row() {
    let log = [
        prompt(0, "look"),
        read(1, "c1"),
        event(2, result_json("c1", "", 1)),
        read(3, "c2"),
        result(4, "c2"),
        read(5, "c3"),
        result(6, "c3"),
        completed(7),
    ];
    let work = &build(&log, false).turns[0].work;
    assert_eq!(kinds(work).iter().filter(|k| *k == "group").count(), 1);
    assert!(matches!(&work[0], Item::Event(e) if e.id == "e-1"));
}

#[test]
fn an_ordinary_run_groups_and_counts_its_targets() {
    let log = [
        prompt(0, "look"),
        read(1, "a"),
        result(2, "a"),
        read(3, "b"),
        read_of(4, "c", "a"),
        completed(5),
    ];
    let t = build(&log, false);
    let Item::Group(group) = &t.turns[0].work[0] else {
        panic!("a group");
    };
    assert_eq!(
        (group.calls.len(), group.targets, group.target.as_deref()),
        (3, 2, None)
    );

    let t = build(&[prompt(0, "look"), read(1, "a"), read_of(2, "b", "a")], true);
    let Item::Group(group) = &t.turns[0].work[0] else {
        panic!("a group");
    };
    assert_eq!((group.targets, group.target.as_deref()), (1, Some("/src/a.ts")));
}

#[test]
fn a_run_stays_grouped_across_reasoning_that_draws_nothing() {
    let thought =
        |seq, text: &str, encrypted| event(seq, json!({"type": "reasoning", "text": text, "encrypted": encrypted}));
    let log = [
        prompt(0, "look"),
        read(1, "c1"),
        thought(2, "", false),
        read(3, "c2"),
        thought(4, "opaque", true),
        read(5, "c3"),
        completed(6),
    ];
    let t = build(&log, false);
    let groups: Vec<_> = t.turns[0].work.iter().filter(|i| matches!(i, Item::Group(_))).collect();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].events().len(), 3);
}

/// Which of the first turn's old rows a new event would redraw.
fn redrawn(before: &[Event], next: Event) -> Vec<usize> {
    let mut log = before.to_vec();
    let a = build(&log, true);
    log.push(next);
    let b = build(&log, true);
    let (old, new) = (&a.turns[0].work, &b.turns[0].work);
    (0..new.len())
        .filter(|&i| old.get(i).map(|item| a.item_stamp(item)) != Some(b.item_stamp(&new[i])))
        .collect()
}

fn log() -> Vec<Event> {
    vec![prompt(1, "one"), call(2, "a"), said(3, "between"), call(4, "b")]
}

#[test]
fn an_old_turn_is_the_same_when_a_later_one_moves() {
    let mut log = vec![prompt(1, "one"), call(2, "a"), result(3, "a"), completed(4)];
    let a = build(&log, false);
    log.extend([prompt(5, "two"), call(6, "b")]);
    let b = build(&log, false);
    assert_eq!(a.turn_stamp(&a.turns[0]), b.turn_stamp(&b.turns[0]));
}

#[test]
fn a_turn_draws_again_when_its_prompt_is_another_event() {
    let t = build(&log(), true);
    let mut turn = t.turns[0].clone();
    turn.prompt = Some(prompt(9, "one"));
    assert_ne!(t.turn_stamp(&t.turns[0]), t.turn_stamp(&turn));
}

#[test]
fn a_turn_draws_again_when_a_result_lands_in_it() {
    let mut log = vec![prompt(1, "one"), call(2, "a")];
    let a = build(&log, false);
    log.push(result(3, "a"));
    let b = build(&log, false);
    assert_ne!(a.turn_stamp(&a.turns[0]), b.turn_stamp(&b.turns[0]));
}

#[test]
fn a_new_row_draws_alone() {
    assert_eq!(redrawn(&log(), said(5, "next")), [3]);
}

#[test]
fn an_old_row_draws_again_when_its_result_or_edits_land() {
    let moved = redrawn(&log(), result(5, "a"));
    assert!(moved.contains(&0) && !moved.contains(&2));
    let edits = event(5, json!({"type": "file_edits", "callId": "a", "edits": []}));
    assert!(redrawn(&log(), edits).contains(&0));
}

#[test]
fn edits_are_a_row_only_where_no_call_draws_them() {
    let edits = |id: Option<&str>| event(5, json!({"type": "file_edits", "callId": id, "edits": []}));
    assert_eq!([draws_row(&edits(None)), draws_row(&edits(Some("a")))], [true, false]);
    let rows = |id| {
        let mut log = log();
        log.push(edits(id));
        build(&log, true).turns[0].rows
    };
    assert_eq!(rows(None), rows(Some("a")) + 1);
}

#[test]
fn a_subagents_row_draws_again_as_it_moves() {
    let mut started = log();
    started.push(inside(
        "a",
        5,
        json!({"type": "subagent_started", "agentId": "t", "label": "Explore", "description": null, "prompt": null}),
    ));
    let moved = json!({"type": "subagent_progress", "agentId": "t", "description": "reading", "lastTool": null,
        "usage": null});
    assert_eq!(redrawn(&started, inside("a", 6, moved)), [0]);
}

#[test]
fn a_group_draws_again_when_a_call_joins_it() {
    let mut before = vec![prompt(1, "one")];
    before.extend((2..6).map(|seq| call(seq, &format!("g{seq}"))));
    assert_eq!(kinds(&build(&before, true).turns[0].work), ["group"]);
    assert_eq!(redrawn(&before, call(6, "g6")), [0]);
}

#[test]
fn a_compaction_draws_a_row_only_when_it_landed() {
    let compacted = |aborted| {
        event(
            0,
            json!({"type": "context_compacted", "trigger": "manual", "preTokens": null, "postTokens": null,
            "durationMs": null, "aborted": aborted}),
        )
    };
    assert_eq!(
        [draws_row(&compacted(false)), draws_row(&compacted(true))],
        [true, false]
    );
}

#[test]
fn ends_on_the_reply_rather_than_on_the_failures_sentence() {
    let log = [
        prompt(0, "go"),
        said(1, "Looking."),
        call(2, "c1"),
        said(3, "Found it, now"),
        said(4, "Half a sentence"),
        closed(5, "error", Some("Cut off: Dray stopped."), Some("server_stopped")),
    ];
    let t = build(&log, false);
    assert_eq!(t.turns[0].final_text.as_deref(), Some("Half a sentence"));
}

#[test]
fn a_run_of_question_calls_counts_the_questions_not_the_calls() {
    let ask = |seq: u64, count: usize| {
        let questions: Vec<_> = (0..count).map(|i| json!({ "question": format!("{i}?") })).collect();
        event(
            seq,
            call_json("AskUserQuestion", &format!("q{seq}"), json!({ "questions": questions })),
        )
    };
    let t = build(&[prompt(0, "go"), ask(1, 3), ask(2, 2)], true);
    let Item::Group(group) = &t.turns[0].work[0] else {
        panic!("a group");
    };
    assert_eq!((group.targets, group.target.as_deref()), (5, None));
}
