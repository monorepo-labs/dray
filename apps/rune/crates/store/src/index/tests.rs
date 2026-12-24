use super::*;
use crate::Read;
use crate::fixture::{event_json, project, run, session_json};

const AT: &str = "2026-01-01T00:00:00Z";

fn row(id: &str, more: Value) -> Value {
    session_json(id, id, AT, more)
}

fn store(rows: &[Value]) -> Store {
    let mut store = Store::default();
    store.land_sessions(json!(rows));
    store
}

fn ids(store: &Store) -> Vec<&str> {
    store.sessions.iter().map(|i| i.session_id.as_str()).collect()
}

fn status(id: &str, status: &str) -> Value {
    json!({ "sessionId": id, "status": status, "modified": null })
}

#[test]
fn a_late_list_never_undoes_what_moved_since_it_was_asked() {
    let mut store = store(&[row("a", json!({})), row("b", json!({})), row("gone", json!({}))]);
    store.settled = Some(Vec::new());
    let asked = store.asked();
    let old = json!([row("a", json!({})), row("b", json!({})), row("gone", json!({}))]);
    store.event("session_created", &row("new", json!({})));
    store.event("session_changed", &row("a", json!({ "archived": true })));
    store.event("session_changed", &row("b", json!({ "pinned": true })));
    store.event("session_deleted", &json!({ "sessionId": "gone" }));
    store.land_rows(LOCAL, false, old, asked);
    assert_eq!(ids(&store), ["b", "new"]);
    assert!(store.session("b").unwrap().pinned);
    assert!(store.session("a").unwrap().archived);

    let fresh = json!([row("b", json!({}))]);
    store.land_rows(LOCAL, false, fresh, store.asked());
    assert_eq!(ids(&store), ["b"], "one asked for since is the whole answer");
}

#[test]
fn a_title_heard_during_a_read_outlives_it_but_never_a_rename() {
    let mut store = store(&[row("a", json!({})), row("b", json!({}))]);
    let asked = store.asked();
    for id in ["a", "b"] {
        store.event(
            "session_title",
            &json!({ "sessionId": id, "title": "Heard", "titleLocked": false }),
        );
    }
    let read = json!([
        row("a", json!({})),
        row("b", json!({ "title": "Mine", "titleLocked": true }))
    ]);
    store.land_rows(LOCAL, false, read.clone(), asked);
    assert_eq!(store.session("a").unwrap().title, "Heard");
    assert_eq!(store.session("b").unwrap().title, "Mine");
    store.land_rows(LOCAL, false, read, store.asked());
    assert_eq!(
        store.session("a").unwrap().title,
        "a",
        "heard before the read was asked for"
    );
}

#[test]
fn a_task_said_to_run_is_not_idle_for_having_been_read_here() {
    let mut store = store(&[row("a", json!({ "status": "completed" }))]);
    assert!(store.seen("a"));
    store.land_sessions(json!([row("a", json!({ "status": "in_progress" }))]));
    assert_eq!(store.status_of("a"), SessionStatus::InProgress);

    // A live word since outranks the row.
    store.event("session_status", &status("a", "idle"));
    store.land_sessions(json!([row("a", json!({ "status": "in_progress" }))]));
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
}

#[test]
fn a_deleted_sessions_last_status_says_nothing() {
    let mut store = store(&[row("a", json!({}))]);
    store.event("session_deleted", &json!({ "sessionId": "a" }));
    assert!(matches!(&store.outbox()[..], [Effect::Leave(id)] if id == "a"));
    store.event("session_status", &status("a", "completed"));
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
}

#[test]
fn a_mark_set_by_hand_stays_until_the_session_is_picked() {
    let mut store = store(&[row("a", json!({}))]);
    let (calls, _) = {
        let marked = store.mark_unread("a");
        run(&mut store, marked, |_, _, _| Ok(Value::Null))
    };
    assert_eq!(calls, [r#"mark_session_read {"read":false,"sessionId":"a"}"#]);
    assert_eq!(store.status_of("a"), SessionStatus::Completed);
    assert!(!store.seen("a"), "the window coming back is not reading it");
    store.opened("a");
    assert!(store.seen("a"));

    store.mark_unread("a");
    store.event("session_status", &status("a", "in_progress"));
    store.event("session_status", &status("a", "completed"));
    assert!(
        !store.seen("a"),
        "still theirs once another turn ends behind their back"
    );
    assert_eq!(
        store.finished_in_view("a").len(),
        1,
        "one ending in front of them is read"
    );
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
}

#[test]
fn a_delivered_prompt_brings_a_set_aside_task_back() {
    let mut store = store(&[row(
        "a",
        json!({ "aside": true, "continueAt": AT, "continueOff": true }),
    )]);
    let prompt = json!({ "type": "user_message", "text": "go on" });
    store.event("agent_event", &event_json("a", "1", 0, prompt));
    let item = store.session("a").unwrap();
    assert!(!item.aside && item.continue_at.is_none() && !item.continue_off);
    assert!(item.modified.as_str() > AT);
}

#[test]
fn a_bots_preview_is_read_again_whenever_its_chat_moves() {
    let mut store = store(&[row("chat", json!({ "cwd": "/bots/b" })), row("a", json!({}))]);
    store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT }]));
    let mut reads = |name: &str, payload: Value| store.event(name, &payload);
    assert_eq!(reads("session_status", status("chat", "in_progress")), [Read::Previews]);
    assert_eq!(reads("session_status", status("chat", "in_progress")), []);
    assert_eq!(reads("session_status", status("a", "in_progress")), []);
    let prompt = |id: &str| event_json(id, "1", 0, json!({ "type": "user_message", "text": "hi" }));
    assert_eq!(reads("agent_event", prompt("chat")), [Read::Previews]);
    assert_eq!(reads("agent_event", prompt("a")), []);
    assert_eq!(reads("session_status", status("chat", "completed")), [Read::Previews]);
}

#[test]
fn an_open_task_settled_while_the_link_was_down_keeps_its_row() {
    let mut store = store(&[row("a", json!({}))]);
    store.open("a");
    store.event("live_state", &json!({ "asks": [], "tasks": [] }));
    let effects = store.outbox();
    store.event(
        "session_title",
        &json!({ "sessionId": "a", "title": "Heard", "titleLocked": true }),
    );
    store.land_sessions(json!([]));
    run(&mut store, effects, |_, cmd, _| match cmd {
        "session_index_item" => Ok(row("a", json!({ "archived": true }))),
        _ => Ok(json!([])),
    });
    let item = store.session("a").expect("its transcript is still open");
    assert!(item.archived && ids(&store).is_empty());
    assert_eq!(item.title, "Heard", "heard while the row was being read");
}

#[test]
fn a_new_turn_keeps_the_last_ones_unread_mark() {
    let mut store = store(&[row("a", json!({ "status": "completed" }))]);
    store.event("session_status", &status("a", "in_progress"));
    assert!(store.unread_working.contains("a"));
    store.opened("a");
    assert!(!store.unread_working.contains("a"));
}

#[test]
fn a_hidden_sessions_finish_is_read_at_once() {
    let mut store = store(&[
        row("a", json!({})),
        row("kid", json!({ "hidden": true, "parentSessionId": "a" })),
    ]);
    store.event("session_status", &status("kid", "completed"));
    assert_eq!(store.status_of("kid"), SessionStatus::Idle);
    assert!(matches!(&store.outbox()[..], [Effect::Ask(ask)] if ask.cmd == "mark_session_read"));
    store.event("session_status", &status("a", "completed"));
    assert_eq!(store.status_of("a"), SessionStatus::Completed);
}

#[test]
fn another_clients_read_mark_is_followed_and_a_running_turn_is_not() {
    let mut store = store(&[row("a", json!({}))]);
    store.event("session_changed", &row("a", json!({ "status": "completed" })));
    assert_eq!(store.status_of("a"), SessionStatus::Completed);
    store.event("session_status", &status("a", "in_progress"));
    store.event("session_changed", &row("a", json!({ "status": "idle" })));
    assert_eq!(store.status_of("a"), SessionStatus::InProgress);
}

#[test]
fn an_open_transcript_keeps_its_row_when_no_list_has_it() {
    let mut store = store(&[row("a", json!({}))]);
    let mut snapshot = row("old", json!({ "archived": true }));
    snapshot["events"] = json!([]);
    snapshot["olderBefore"] = Value::Null;
    store.land_transcript("old", Ok(snapshot));
    assert!(store.session("old").is_some_and(|i| i.archived));
    store.open("a");
    store.event("session_changed", &row("a", json!({ "archived": true })));
    assert!(ids(&store).is_empty());
    assert!(
        store.session("a").is_some_and(|i| i.archived),
        "settled while it is on screen"
    );
    store.event(
        "session_title",
        &json!({ "sessionId": "a", "title": "New", "titleLocked": true }),
    );
    assert_eq!(store.session("a").unwrap().title, "New");

    store.event("live_state", &json!({ "asks": [], "tasks": [] }));
    let out = store.outbox();
    let reread = |e: &&Effect| matches!(e, Effect::Ask(ask) if ask.cmd == "session_index_item");
    assert_eq!(out.iter().filter(reread).count(), 2, "no list read covers them");
}

#[test]
fn served_ports_follow_the_server_and_go_when_the_tasks_move() {
    let mut store = store(&[row("a", json!({}))]);
    store.event("session_serving", &json!({ "sessionId": "a", "ports": [3000] }));
    assert_eq!(store.serving["a"], [3000]);
    let tasks = json!({ "type": "background_tasks_changed", "tasks": [] });
    store.event("agent_event", &event_json("a", "1", 0, tasks));
    assert!(store.serving.is_empty());
    let state = json!({ "asks": [], "tasks": [], "serving": [{ "sessionId": "a", "ports": [80] }] });
    store.event("live_state", &state);
    assert_eq!(store.serving["a"], [80]);
}

#[test]
fn linked_issues_and_a_switched_agent_land_on_the_row() {
    let mut store = store(&[row("a", json!({}))]);
    let issue = json!({
        "tracker": "github", "id": "1", "identifier": "o/r#1", "title": "Bug", "url": "https://x/1",
        "state": { "name": "Open", "type": "started", "color": "#fff" },
    });
    store.event("issues_changed", &json!({ "sessionId": "a", "issues": [issue] }));
    assert_eq!(store.session("a").unwrap().issues.len(), 1);
    let switched = json!({ "type": "agent_switched", "from": "claude_code", "to": "codex" });
    store.event("agent_event", &event_json("a", "1", 0, switched));
    assert_eq!(json!(store.session("a").unwrap().harness), "codex");
}

#[test]
fn a_session_speaks_only_in_its_own_space_and_a_hidden_one_through_its_parent() {
    let mut store = store(&[
        row("a", json!({ "projectPath": "/work" })),
        row("kid", json!({ "projectPath": "/work", "hidden": true })),
    ]);
    let mut work = serde_json::to_value(project("/work")).unwrap();
    work["space"] = "Work".into();
    store.land_projects(json!([work]));
    assert!(store.may_announce("a", None, Some("Work")));
    assert!(!store.may_announce("a", None, Some("Play")));
    assert!(!store.may_announce("nobody", None, Some("Work")));
    assert!(store.may_announce("nobody", None, None));
    assert!(!store.may_announce("kid", Some(News::Completed), None));
    assert!(store.may_announce("kid", Some(News::Asking), None));
}

#[test]
fn a_settled_bot_chat_stays_in_the_history() {
    let mut store = store(&[row("chat", json!({ "cwd": "/bots/b" }))]);
    store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT }]));
    assert!(store.listed_sessions().is_empty());
    assert!(store.listed_settled().is_none());
    store.land_settled(json!([
        row("old", json!({ "cwd": "/bots/b", "archived": true })),
        row(
            "kid",
            json!({ "archived": true, "hidden": true, "parentSessionId": "old" })
        ),
    ]));
    let settled: Vec<_> = store
        .listed_settled()
        .unwrap()
        .iter()
        .map(|i| i.session_id.as_str())
        .collect();
    assert_eq!(settled, ["old"]);
}

#[test]
fn a_reconnect_reads_the_drafts_too() {
    let mut store = Store::default();
    let reads = store.event("live_state", &json!({ "asks": [], "tasks": [] }));
    assert_eq!(reads, [Read::Sessions, Read::Projects, Read::Bots, Read::Agents]);
    assert!(matches!(&store.outbox()[..], [Effect::Ask(ask)] if ask.cmd == "list_drafts"));
}

#[test]
fn a_task_settled_while_the_settled_list_is_read_is_in_it() {
    let mut store = store(&[row("a", json!({})), row("b", json!({}))]);
    let asked = store.asked();
    for id in ["a", "b"] {
        store.event("session_changed", &row(id, json!({ "archived": true })));
    }
    // Answered before either was settled, and with a copy older than the event's.
    let old = json!([
        row("b", json!({ "archived": true, "title": "Old" })),
        row("c", json!({ "archived": true }))
    ]);
    store.land_rows(LOCAL, true, old, asked);
    let mut settled: Vec<_> = store.settled.iter().flatten().map(|i| i.title.as_str()).collect();
    settled.sort();
    assert_eq!(settled, ["a", "b", "c"]);
}

#[test]
fn a_late_read_never_brings_a_deleted_chat_back() {
    let mut store = store(&[row("a", json!({}))]);
    let snapshot = || row("a", json!({ "events": [], "olderBefore": null }));
    store.open("a");
    store.event("session_deleted", &json!({ "sessionId": "a" }));
    store.land_transcript("a", Ok(snapshot()));
    store.land_older("a", Ok(json!({ "events": [], "olderBefore": null })));
    assert!(store.chats.is_empty() && store.session("a").is_none());

    // One only asked for may be refused, so its chat still loads.
    let mut store = self::store(&[row("a", json!({}))]);
    store.open("a");
    store.delete("a");
    store.land_transcript("a", Ok(snapshot()));
    assert_eq!(store.chats["a"].load, crate::Load::Ready);
}

#[test]
fn a_hidden_finish_never_waits_on_the_reader() {
    let mut store = store(&[row("a", json!({})), row("sub", json!({ "hidden": true }))]);
    for id in ["a", "sub"] {
        store.event("session_status", &status(id, "completed"));
    }
    assert_eq!(store.status_of("a"), SessionStatus::Completed);
    assert_eq!(store.status_of("sub"), SessionStatus::Idle);
    let out = store.outbox();
    let (asked, _) = run(&mut store, out, |_, _, _| Ok(Value::Null));
    assert_eq!(asked, [r#"mark_session_read {"read":true,"sessionId":"sub"}"#]);
}
