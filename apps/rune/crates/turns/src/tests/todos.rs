//! `lib/todos.test.ts`.

use serde_json::{Value, json};

use super::*;
use crate::todos::{Status, Todo, current_todos, is_todo_call, starts_new_list, todo_list};

fn write(input: Value) -> Event {
    event(0, call_json("todo_write", "w", input))
}

fn todo(content: &str, status: Status) -> Todo {
    Todo {
        content: content.into(),
        status,
        id: None,
    }
}

fn known(content: &str, status: Status, id: &str) -> Todo {
    Todo {
        id: Some(id.into()),
        ..todo(content, status)
    }
}

fn words(events: &[Event]) -> Vec<String> {
    let list = current_todos(events).unwrap_or_default();
    list.into_iter().map(|t| t.content).collect()
}

#[test]
fn reads_both_harnesses_spelling_of_the_same_list() {
    let claude = json!({"todos": [{"content": "Fix it", "status": "in_progress"}]});
    let grok = json!({"merge": false, "todos": [{"content": "Fix it", "id": "1", "status": "in_progress"}]});
    assert_eq!(
        todo_list("TodoWrite", &claude, None),
        Some(vec![todo("Fix it", Status::InProgress)])
    );
    assert_eq!(
        todo_list("todo_write", &grok, None),
        Some(vec![known("Fix it", Status::InProgress, "1")])
    );
}

#[test]
fn reads_an_unknown_status_as_pending() {
    let input = json!({"todos": [{"content": "Wait", "status": "deferred"}]});
    assert_eq!(
        todo_list("todo_write", &input, None).unwrap()[0].status,
        Status::Pending
    );
}

#[test]
fn answers_nothing_for_what_is_not_a_task_list() {
    let one = json!({"todos": [{"content": "x", "status": "pending"}]});
    assert_eq!(todo_list("Bash", &one, None), None);
    assert_eq!(todo_list("todo_write", &json!({"todos": []}), None), None);
    assert_eq!(todo_list("todo_write", &json!({"todos": "soon"}), None), None);
}

#[test]
fn takes_the_newest_list_since_a_write_replaces() {
    let events = [
        write(json!({"todos": [{"content": "Old", "status": "pending"}]})),
        call(1, "b"),
        write(json!({"todos": [{"content": "Fix it", "status": "pending"}]})),
    ];
    assert_eq!(words(&events), ["Fix it"]);
}

#[test]
fn keeps_a_finished_list() {
    let events = [write(json!({"todos": [{"content": "Fix it", "status": "completed"}]}))];
    assert_eq!(current_todos(&events), Some(vec![todo("Fix it", Status::Completed)]));
}

#[test]
fn a_session_that_never_wrote_one_has_none() {
    assert_eq!(current_todos(&[call(0, "b")]), None);
}

#[test]
fn folds_a_merge_update_onto_the_list_it_updates() {
    let events = [
        write(json!({"merge": false, "todos": [
            {"id": "1", "content": "Read it", "status": "in_progress"},
            {"id": "2", "content": "Fix it", "status": "pending"},
        ]})),
        write(json!({"merge": true, "todos": [
            {"id": "1", "status": "completed"},
            {"id": "2", "status": "in_progress"},
        ]})),
    ];
    let want = vec![
        known("Read it", Status::Completed, "1"),
        known("Fix it", Status::InProgress, "2"),
    ];
    assert_eq!(current_todos(&events), Some(want));
}

#[test]
fn ignores_a_subagents_own_list() {
    let child = json!({"todos": [{"content": "Child step", "status": "pending"}]});
    let events = [
        write(json!({"todos": [{"content": "Parent step", "status": "in_progress"}]})),
        inside("a1", 1, call_json("todo_write", "c", child)),
    ];
    assert_eq!(words(&events), ["Parent step"]);
}

#[test]
fn appends_an_id_the_list_has_not_met() {
    let events = [
        write(json!({"todos": [{"id": "1", "content": "Read it", "status": "pending"}]})),
        write(json!({"merge": true, "todos": [{"id": "2", "content": "Ship it", "status": "pending"}]})),
    ];
    assert_eq!(words(&events), ["Read it", "Ship it"]);
}

#[test]
fn a_merge_update_is_a_todo_call_with_no_list_to_draw() {
    let merge = json!({"merge": true, "todos": [{"id": "1", "status": "completed"}]});
    assert!(is_todo_call("todo_write"));
    assert_eq!(todo_list("todo_write", &merge, None), None);
}

#[test]
fn a_new_list_is_one_with_no_line_in_common() {
    use Status::*;
    let read = [todo("Read it", Pending), todo("Fix it", Pending)];
    let ticked = [todo("Read it", Completed), todo("Fix it", InProgress)];
    assert!(!starts_new_list(Some(&read), &ticked), "a tick");
    assert!(!starts_new_list(Some(&read[..1]), &read), "a step added");
    assert!(starts_new_list(None, &read[..1]), "the first");
    let done = [todo("Read it", Completed), todo("Fix it", Completed)];
    let next = [todo("Ship it", Pending), todo("Write it up", Pending)];
    assert!(starts_new_list(Some(&done), &next), "different work");
}

fn omp(seq: u64, id: &str) -> Event {
    event(seq, call_json("todo", id, json!({"op": "done", "task": "x"})))
}

fn answered(seq: u64, id: &str, structured: Value) -> Event {
    let mut payload = result_json(id, "", 0);
    payload["result"]["structured"] = structured;
    event(seq, payload)
}

fn phases(tasks: Value) -> Value {
    json!({"details": {"phases": [{"name": "Tasks", "tasks": tasks}]}})
}

#[test]
fn omps_list_comes_off_each_calls_result() {
    let first = phases(json!([
        {"content": "read notes", "status": "in_progress"},
        {"content": "write summary", "status": "pending"},
    ]));
    let second = phases(json!([
        {"content": "read notes", "status": "completed"},
        {"content": "write summary", "status": "in_progress"},
        {"content": "dropped", "status": "abandoned"},
    ]));
    let events = [
        omp(0, "a"),
        answered(1, "a", first),
        omp(2, "b"),
        answered(3, "b", second),
    ];
    let want = vec![
        todo("read notes", Status::Completed),
        todo("write summary", Status::InProgress),
    ];
    assert_eq!(current_todos(&events), Some(want));
}

#[test]
fn omps_list_clears_when_its_last_task_goes() {
    let only = |status: &str| phases(json!([{"content": "only", "status": status}]));
    let mut events = vec![
        omp(0, "a"),
        answered(1, "a", only("in_progress")),
        omp(2, "b"),
        answered(3, "b", only("abandoned")),
    ];
    assert_eq!(current_todos(&events), None);

    let none = json!({"details": {"phases": []}});
    events.truncate(2);
    events.extend([omp(4, "c"), answered(5, "c", none.clone())]);
    assert_eq!(current_todos(&events), None);
    assert_eq!(todo_list("todo", &json!({"op": "remove"}), Some(&none)), None);
}

#[test]
fn omps_list_stands_through_a_result_that_says_nothing_of_it() {
    let one = phases(json!([{"content": "x", "status": "pending"}]));
    let events = [
        omp(0, "a"),
        answered(1, "a", one),
        omp(2, "b"),
        answered(3, "b", Value::Null),
    ];
    assert_eq!(current_todos(&events), Some(vec![todo("x", Status::Pending)]));
}

#[test]
fn omps_row_draws_its_result_and_nothing_before_one() {
    let input = json!({"op": "done", "task": "x"});
    assert!(is_todo_call("todo"));
    assert_eq!(todo_list("todo", &input, None), None);
    let one = phases(json!([{"content": "x", "status": "pending"}]));
    assert_eq!(
        todo_list("todo", &input, Some(&one)),
        Some(vec![todo("x", Status::Pending)])
    );
}
