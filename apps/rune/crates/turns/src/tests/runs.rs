//! `lib/transcript.test.ts`: subagents, background tasks and open cards.

use serde_json::json;

use super::*;
use crate::{draws_row, draws_secret_answer, listed_runs, secret_card};
use dray_core::events::SecretOutcome;

fn started(seq: u64, call: &str, task: &str) -> Event {
    inside(
        call,
        seq,
        json!({"type": "subagent_started", "agentId": task, "label": "Explore",
            "description": format!("run {task}"), "prompt": null}),
    )
}

fn ended(seq: u64, call: &str, task: &str) -> Event {
    inside(
        call,
        seq,
        json!({"type": "subagent_completed", "agentId": task, "status": "completed", "summary": null, "usage": null}),
    )
}

#[test]
fn a_run_carries_the_task_id_stop_needs_not_the_calls() {
    let t = build(&[call(0, "toolu_1"), started(1, "toolu_1", "a34397eb")], true);
    let runs: Vec<_> = t.runs().map(|r| (r.id.as_str(), r.task_id.as_deref())).collect();
    assert_eq!(runs, [("toolu_1", Some("a34397eb"))]);
}

#[test]
fn runs_list_newest_first() {
    let log = [
        call(0, "c1"),
        started(1, "c1", "task-a"),
        call(2, "c2"),
        started(3, "c2", "task-b"),
    ];
    let t = build(&log, true);
    let tasks: Vec<_> = t.runs().filter_map(|r| r.task_id.as_deref()).collect();
    assert_eq!(tasks, ["task-b", "task-a"]);
    assert_eq!(t.run("c1").unwrap().task_id.as_deref(), Some("task-a"));
}

#[test]
fn a_run_has_no_task_id_until_an_event_names_it() {
    let working = inside(
        "c1",
        1,
        json!({"type": "assistant_text", "block": null, "text": "working"}),
    );
    let t = build(&[call(0, "c1"), working], true);
    assert_eq!(t.run("c1").unwrap().task_id, None);
    assert_eq!(t.run("c1").unwrap().events.len(), 1);
}

#[test]
fn only_running_shells_are_listed_plus_the_open_one() {
    let log = [
        call(0, "c1"),
        started(1, "c1", "task-a"),
        ended(2, "c1", "task-a"),
        call(3, "c2"),
        started(4, "c2", "task-b"),
        ended(5, "c2", "task-b"),
        call(6, "c3"),
        started(7, "c3", "task-c"),
    ];
    let t = holding(&log, true, &["task-c"]);
    let listed = |open| {
        listed_runs(t.runs(), open)
            .iter()
            .map(|r| r.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(listed(None), ["c3"]);
    assert_eq!(listed(Some("c1")), ["c3", "c1"]);
}

#[test]
fn finished_subagents_stay_listed_and_finished_shells_do_not() {
    let log = [
        call(0, "c1"),
        started(1, "c1", "task-a"),
        ended(2, "c1", "task-a"),
        event(3, call_json("Agent", "c2", json!({}))),
        started(4, "c2", "task-b"),
        ended(5, "c2", "task-b"),
    ];
    let t = build(&log, false);
    let listed: Vec<_> = listed_runs(t.runs(), None).iter().map(|r| r.id.clone()).collect();
    assert_eq!(listed, ["c2"]);
    let tabs: Vec<_> = t.runs().map(|r| (r.id.as_str(), r.has_tab())).collect();
    assert_eq!(tabs, [("c2", true), ("c1", false)]);
}

#[test]
fn a_held_tasks_call_stays_pending_after_its_turn_and_a_later_prompt() {
    let log = [prompt(0, "go"), call(1, "c1"), started(2, "c1", "t1"), completed(3)];
    assert!(holding(&log, false, &["t1"]).result("c1").is_none());
    let log = [call(0, "c1"), started(1, "c1", "t1"), completed(2), prompt(3, "next")];
    assert!(holding(&log, true, &["t1"]).result("c1").is_none());
}

#[test]
fn a_run_reads_as_background_once_its_call_has_answered() {
    let log = [
        call(0, "c1"),
        started(1, "c1", "t1"),
        result(2, "c1"),
        call(3, "c2"),
        started(4, "c2", "t2"),
    ];
    let t = holding(&log, true, &["t1", "t2"]);
    assert!(t.run("c1").unwrap().background);
    assert!(!t.run("c2").unwrap().background);
}

#[test]
fn a_finished_run_started_again_is_running() {
    let mut log = vec![call(0, "c1"), started(1, "c1", "t1"), ended(2, "c1", "t1")];
    assert!(build(&log, true).run("c1").unwrap().done);
    log.push(started(3, "c1", "t1"));
    assert!(!holding(&log, true, &["t1"]).run("c1").unwrap().done);
}

fn inner(seq: u64) -> Event {
    inside("c1", seq, call_json("Bash", "inner", json!({})))
}

#[test]
fn a_subagents_call_stays_pending_under_a_prompt_its_seq_sorts_ahead_of() {
    let log = [
        prompt(0, "first"),
        completed(10),
        prompt(11, "second"),
        call(12, "c1"),
        started(13, "c1", "t1"),
        inner(5),
    ];
    assert!(holding(&log, true, &["t1"]).result("inner").is_none());
}

#[test]
fn a_subagents_call_is_abandoned_once_its_run_is_over() {
    let log = [
        prompt(0, "first"),
        call(1, "c1"),
        started(2, "c1", "t1"),
        inner(5),
        result(6, "c1"),
        completed(10),
        prompt(11, "second"),
    ];
    let t = build(&log, true);
    assert!(t.run("c1").unwrap().done);
    assert!(abandoned(&t, "inner"));
}

#[test]
fn a_subagents_call_is_abandoned_once_nothing_runs() {
    let t = build(
        &[prompt(0, "go"), call(1, "c1"), started(2, "c1", "t1"), inner(5)],
        false,
    );
    assert!(abandoned(&t, "inner"));
}

#[test]
fn an_abandoned_run_is_not_a_background_one() {
    let t = build(&[call(0, "c1"), started(1, "c1", "t1"), completed(2)], false);
    assert!(abandoned(&t, "c1"));
    assert!(!t.run("c1").unwrap().background);
}

#[test]
fn a_run_is_done_once_its_task_drains_with_or_without_a_notice() {
    let log = [call(0, "c1"), started(1, "c1", "t1"), result(2, "c1")];
    assert!(!holding(&log, true, &["t1"]).run("c1").unwrap().done);
    assert!(build(&log, true).run("c1").unwrap().done);
}

fn fx_call(seq: u64, input: serde_json::Value) -> Event {
    let mut payload = call_json("subagent", "c1", input);
    payload["toolType"] = json!("subagent_spawn");
    of("fx", None, seq, payload)
}

/// fx publishes no handle, so `agentId` is empty.
fn fx_started(seq: u64) -> Event {
    let payload = json!({"type": "subagent_started", "agentId": "", "label": "Subagent",
        "description": "Reply with exactly: hi", "prompt": null});
    of("fx", Some(("c1", "Subagent")), seq, payload)
}

fn delegate(seq: u64) -> Event {
    fx_call(
        seq,
        json!({"request": {"action": "run", "task": "Reply with exactly: hi"}}),
    )
}

#[test]
fn an_fx_run_is_filed_against_its_call_and_drawn_inline() {
    let t = build(&[prompt(0, "go"), delegate(1), fx_started(2), completed(3)], false);
    let run = t.run("c1").unwrap();
    assert_eq!(run.description.as_deref(), Some("Reply with exactly: hi"));
    assert!(run.spawn.is_some() && run.inline);
    assert_eq!(t.turns[0].work.len(), 1);
    // No handle is not one still to come: nothing may offer to stop it.
    assert_eq!(run.task_id, None);

    let claude = build(&[call(0, "c2"), started(1, "c2", "t1")], true);
    assert!(!claude.run("c2").unwrap().inline);
}

#[test]
fn a_named_fx_child_runs_while_its_task_lives_and_opens_once_done() {
    let named = json!({"action": "message", "agent": "worker", "message": "Reply with exactly: hi"});
    let sent = of(
        "fx",
        None,
        2,
        result_json("c1", "Sent to worker, which works on it now.", 0),
    );
    let log = [fx_call(0, named), fx_started(1), sent];
    let t = holding(&log, false, &["c1"]);
    let run = t.run("c1").unwrap();
    assert_eq!(
        [run.done, run.background, run.has_tab(), run.can_open()],
        [false, false, true, false]
    );
    assert_eq!(run.task_id, None);
    let t = build(&log, false);
    let run = t.run("c1").unwrap();
    assert_eq!([run.done, run.can_open()], [true, true]);
}

/// The request ids of the cards still open.
fn pending(log: &[Event], live: bool) -> Vec<String> {
    let t = build(log, live);
    let id = |e: &Event| {
        serde_json::to_value(&e.payload).unwrap()["requestId"]
            .as_str()
            .unwrap()
            .to_string()
    };
    t.asks.iter().map(id).collect()
}

fn ask(seq: u64, id: &str) -> Event {
    event(
        seq,
        json!({"type": "permission_requested", "requestId": id, "toolUseId": "t", "toolName": "shell", "input": {},
            "displayName": null, "title": null, "description": null, "blockedPath": null, "decisionReason": null,
            "decisionReasonType": null, "agentId": null, "options": []}),
    )
}

fn decided(seq: u64, id: &str) -> Event {
    event(
        seq,
        json!({"type": "permission_decided", "requestId": id, "toolUseId": "t", "behavior": "allow", "label": "Allow"}),
    )
}

#[test]
fn an_ask_is_retired_by_its_decision_and_only_by_a_later_one() {
    assert_eq!(pending(&[ask(0, "a"), decided(1, "a"), ask(2, "b")], true), ["b"]);
    // #301: a respawned Codex numbered its requests from 0 again.
    assert_eq!(pending(&[ask(0, "0"), decided(1, "0"), ask(2, "0")], true), ["0"]);
}

fn secret(seq: u64, id: &str, group: Option<&str>) -> Event {
    let mut payload = json!({"type": "secret_requested", "requestId": id, "name": "GH_TOKEN", "reason": "gh login"});
    if let Some(group) = group {
        payload["group"] = json!(group);
    }
    event(seq, payload)
}

fn answered(seq: u64, id: &str, outcome: &str) -> Event {
    event(
        seq,
        json!({"type": "secret_answered", "requestId": id, "name": "GH_TOKEN", "outcome": outcome}),
    )
}

#[test]
fn a_secret_card_outlives_its_turn_and_closes_on_any_answer() {
    assert_eq!(
        pending(&[prompt(0, "log in"), secret(1, "r", None), completed(2)], false),
        ["r"]
    );
    for outcome in ["saved", "declined", "replaced", "used", "withdrawn", "signed_in"] {
        assert!(pending(&[secret(0, "r", None), answered(1, "r", outcome)], true).is_empty());
    }
}

#[test]
fn a_secret_answer_draws_a_row_unless_it_was_replaced_or_withdrawn() {
    let draws = |outcome| draws_row(&answered(0, "r", outcome));
    let rows = ["saved", "declined", "used", "signed_in", "replaced", "withdrawn"].map(draws);
    assert_eq!(rows, [true, true, true, true, false, false]);
    assert!(!draws_row(&secret(0, "r", None)));
}

#[test]
fn names_asked_together_are_one_card_led_by_the_first_still_open() {
    let mut log = vec![
        secret(0, "a", Some("g")),
        secret(1, "b", Some("g")),
        secret(2, "alone", None),
        secret(3, "c", Some("g")),
    ];
    let cards = |log: &[Event]| {
        let t = build(log, true);
        let sizes = t.asks.iter().map(|ask| secret_card(&t.asks, ask));
        sizes
            .filter(|card| !card.is_empty())
            .map(|card| card.iter().map(|e| e.seq).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(cards(&log), [vec![0, 1, 3], vec![2]]);
    log.push(answered(4, "a", "saved"));
    assert_eq!(cards(&log), [vec![1, 3], vec![2]]);
}

#[test]
fn an_unlock_vault_card_closes_silently() {
    let locked = event(
        1,
        json!({"type": "vault_unlock_requested", "requestId": "v", "names": ["GH_TOKEN"]}),
    );
    let mut log = vec![prompt(0, "log in"), locked, completed(2)];
    assert_eq!(pending(&log, false), ["v"]);
    log.push(answered(3, "v", "unlocked"));
    assert!(pending(&log, false).is_empty());
    assert!(!draws_secret_answer(&SecretOutcome::Unlocked));
}
