use super::*;
use crate::fixture::Asked;
use crate::fixture::{run, session_json};
use crate::servers::Remote;

const AT: &str = "2026-01-01T00:00:00Z";

fn row(id: &str, more: Value) -> Value {
    session_json(id, id, AT, more)
}

fn on(server: &str, id: &str, more: Value) -> Value {
    let mut item = row(id, json!({ "cwd": format!("dray://{server}/repo") }));
    if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
        item.extend(more);
    }
    item
}

fn child(id: &str, parent: &str) -> Value {
    row(id, json!({ "hidden": true, "parentSessionId": parent }))
}

fn store(rows: &[Value]) -> Store {
    let mut store = Store::default();
    store.land_settled(json!([]));
    // One at a time, since a list is one machine's.
    for row in rows {
        store.event("session_created", row);
    }
    store.take_effects();
    store
}

/// What an action is followed under.
fn done() -> Then {
    Store::followed(1)
}

fn machine(store: &mut Store, id: &str, up: bool, cloud: bool) {
    let remote = Remote {
        name: id.to_uppercase(),
        connected: up,
        cloud,
        ..Remote::default()
    };
    store.servers.remotes.insert(id.into(), remote);
}

fn ids(items: &[SessionIndexItem]) -> Vec<&str> {
    items.iter().map(|i| i.session_id.as_str()).collect()
}

fn args<'a>(args: &'a Value, key: &str) -> &'a str {
    args[key].as_str().unwrap_or_default()
}

#[test]
fn a_settle_moves_the_row_only_once_the_server_has_it() {
    let mut store = store(&[row("a", json!({}))]);
    store.set_flags("a", Flags::settled(true), done());
    assert_eq!(ids(&store.sessions), ["a"], "nothing moves on the press");
    let (calls, said) = run(&mut store, |_, _, _| Ok(row("a", json!({ "archived": true }))));
    assert_eq!(
        calls,
        [r#"set_session_flags {"archived":true,"aside":null,"hidden":null,"pinned":null,"sessionId":"a"}"#]
    );
    assert_eq!(said, ["done true"]);
    assert!(store.sessions.is_empty());
    assert_eq!(ids(store.settled.as_ref().unwrap()), ["a"]);
}

#[test]
fn a_refused_or_unknown_write_moves_nothing_and_says_it_did_not_land() {
    let mut store = store(&[row("a", json!({}))]);
    store.set_flags("a", Flags::pinned(true), done());
    let (_, said) = run(&mut store, |_, _, _| Err("disk full".into()));
    assert_eq!(said, ["error: disk full", "done false"]);
    store.set_flags("a", Flags::aside(true), done());
    let (_, said) = run(&mut store, |_, _, _| Ok(Value::Null));
    assert_eq!(said, ["done false"]);
    assert!(!store.session("a").unwrap().pinned);
}

#[test]
fn a_settle_reads_back_every_hidden_session_under_it() {
    let mut store = store(&[
        row("a", json!({})),
        child("kid", "a"),
        child("grandkid", "kid"),
        row("shown", json!({ "parentSessionId": "a" })),
    ]);
    store.set_flags("a", Flags::settled(true), done());
    let (calls, _) = run(&mut store, |_, cmd, a| {
        Ok(match (cmd, args(a, "sessionId")) {
            ("set_session_flags", id) => row(id, json!({ "archived": true })),
            // The server left this one running.
            (_, "grandkid") => child("grandkid", "kid"),
            (_, id) => row(id, json!({ "hidden": true, "parentSessionId": "a", "archived": true })),
        })
    });
    assert_eq!(calls.len(), 3);
    assert_eq!(ids(&store.sessions), ["grandkid", "shown"]);
}

#[test]
fn a_settle_on_a_machine_that_is_down_is_refused_by_name() {
    let mut store = store(&[on("vps", "a", json!({}))]);
    machine(&mut store, "vps", false, false);
    store.set_flags("a", Flags::settled(true), done());
    let (calls, said) = run(&mut store, |_, _, _| unreachable!());
    assert!(calls.is_empty());
    assert_eq!(
        said,
        [
            "error: VPS isn't connected, so this task can't be settled there. To clear its tasks from here, remove VPS in Settings → Servers.",
            "done false"
        ]
    );
}

#[test]
fn a_settle_carries_on_to_hidden_children_elsewhere_unless_they_are_kept() {
    for (keeps, settled) in [
        (Ok(json!(false)), true),
        (Ok(json!(true)), false),
        (Err("unknown command".to_string()), true),
    ] {
        let mut store = store(&[
            row("a", json!({})),
            on("vps", "kid", json!({ "hidden": true, "parentSessionId": "a" })),
        ]);
        machine(&mut store, "vps", true, false);
        store.set_flags("a", Flags::settled(true), done());
        let (calls, _) = run(&mut store, |server, cmd, a| match cmd {
            "session_keeps_children" => keeps.clone(),
            "set_session_flags" if server == "vps" => Ok(on("vps", "kid", json!({ "hidden": true, "archived": true }))),
            "set_session_flags" => Ok(row("a", json!({ "archived": true }))),
            _ => Ok(on(
                "vps",
                args(a, "sessionId"),
                json!({ "hidden": true, "parentSessionId": "a" }),
            )),
        });
        assert_eq!(calls[0], r#"session_keeps_children {"sessionId":"a"}"#);
        let carried = calls.iter().any(|c| c.starts_with("vps: set_session_flags"));
        assert_eq!(carried, settled, "{calls:?}");
    }
}

#[test]
fn a_deleted_session_goes_with_its_hidden_children_and_leaves_the_screen() {
    let mut store = store(&[
        row("a", json!({})),
        child("kid", "a"),
        child("kept", "a"),
        row("b", json!({})),
    ]);
    store.select("a");
    store.take_effects();
    store.delete("a", done());
    // Its child dies ahead of the answer.
    store.event("session_status", &json!({ "sessionId": "a", "status": "completed" }));
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
    let (calls, said) = run(&mut store, |_, cmd, a| match (cmd, args(a, "sessionId")) {
        ("session_index_item", "kept") => Ok(row("kept", json!({ "hidden": true, "adoptedBy": "b" }))),
        ("session_index_item", _) => Ok(Value::Null),
        _ => Ok(json!(true)),
    });
    assert_eq!(calls.iter().filter(|c| c.starts_with("delete_session")).count(), 2);
    assert_eq!(said, ["select nothing", "done true"], "done once they all are");
    assert_eq!(ids(&store.sessions), ["kept", "b"]);
}

#[test]
fn a_delete_heard_of_before_its_answer_still_asks_about_the_children() {
    let mut store = store(&[on("vps", "a", json!({}))]);
    machine(&mut store, "vps", true, false);
    let kid = on("vps", "kid", json!({ "hidden": true, "parentSessionId": "a" }));
    store.event("session_created", &kid);
    store.delete("a", done());
    store.event("session_deleted", &json!({ "sessionId": "a" }));
    let (calls, _) = run(&mut store, |_, cmd, _| match cmd {
        "session_index_item" => Ok(Value::Null),
        _ => Ok(json!(true)),
    });
    let asked = |c: &String| c.starts_with("vps: session_index_item") && c.contains("kid");
    assert!(calls.iter().any(asked), "{calls:?}");
}

#[test]
fn a_settle_has_landed_once_its_children_have_moved_too() {
    let mut store = store(&[row("a", json!({})), child("kid", "a")]);
    store.set_flags("a", Flags::settled(true), done());
    Asked::next(&mut store).answers(&mut store, row("a", json!({ "archived": true })));
    let after = store.take_effects();
    assert!(!after.iter().any(|e| matches!(e, Effect::Done(..))));
    store.effects = after;
    let (_, said) = run(&mut store, |_, _, _| {
        Ok(row("kid", json!({ "archived": true, "hidden": true })))
    });
    assert_eq!(said, ["done true"]);
    assert!(ids(&store.sessions).is_empty());
}

#[test]
fn a_refused_delete_falls_back_on_the_row_as_the_server_has_it() {
    let mut store = store(&[row("a", json!({ "status": "in_progress" }))]);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    store.delete("a", done());
    let (_, said) = run(&mut store, |_, cmd, _| match cmd {
        "delete_session" => Err("busy".into()),
        _ => Ok(row("a", json!({}))),
    });
    assert_eq!(said, ["error: busy", "done false"]);
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    assert_eq!(store.status_of("a"), SessionStatus::InProgress, "it speaks again");
}

#[test]
fn a_row_is_replaced_by_what_detach_and_attach_answer() {
    let mut store = store(&[row("a", json!({})), row("kid", json!({ "parentSessionId": "a" }))]);
    store.detach("kid");
    run(&mut store, |_, _, _| Ok(row("kid", json!({}))));
    assert!(store.session("kid").unwrap().parent_session_id.is_none());

    let bot = json!({ "id": "b", "name": "Bot", "path": "dray://vps/bots/b", "created": AT });
    machine(&mut store, "vps", true, false);
    store.land_bots_of("vps", json!([bot]));
    let bot = store.bots[0].clone();
    store.attach("kid", &bot);
    let (calls, said) = run(&mut store, |_, _, _| Ok(Value::Null));
    assert_eq!(calls, [r#"vps: attach_session {"bot":"b","sessionId":"kid"}"#]);
    assert!(said.is_empty(), "a task elsewhere follows on its own event");
}

#[test]
fn a_worktree_goes_once_and_only_an_asked_for_failure_is_said() {
    let tree = json!({ "worktreeName": "x", "cwd": "/repo/x", "branch": "worktree-x" });
    let mut store = store(&[row("a", tree)]);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    for (origin, want) in [
        (Origin::Tidy, vec![]),
        (Origin::Asked, vec!["cleanup of a: locked".to_string()]),
        (Origin::Card, vec!["cleanup of a: locked".to_string()]),
    ] {
        store.remove_worktree("a", origin);
        store.remove_worktree("a", Origin::Asked);
        assert_eq!(store.effects.len(), 1, "one at a time");
        let (_, said) = run(&mut store, |_, _, _| Err("locked".into()));
        assert_eq!(said, want);
    }
    store.remove_worktree("a", Origin::Asked);
    let moved = json!({ "worktreeRemoved": true, "branch": "worktree-x" });
    let (_, said) = run(&mut store, |_, _, _| Ok(row("a", moved.clone())));
    assert_eq!(said, ["a has no tree"]);
    assert_eq!(store.session("a").unwrap().cwd, "/repo");
    assert_eq!(store.status_of("a"), SessionStatus::Idle, "its child was killed");
    store.remove_worktree("a", Origin::Asked);
    assert!(store.effects.is_empty(), "gone for good");
}

#[test]
fn a_bot_moves_at_once_and_a_refusal_puts_it_back() {
    let bot = |id: &str, order: Option<i64>| json!({ "id": id, "name": id, "path": format!("/bots/{id}"), "created": AT, "order": order });
    let mut store = Store::default();
    store.land_bots(json!([bot("a", Some(0)), bot("b", Some(1))]));
    let order = |store: &Store| store.bots.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
    store.move_bot("b", 0);
    assert_eq!(order(&store), ["b", "a"]);
    let (calls, _) = run(&mut store, |_, cmd, _| match cmd {
        "set_bot_order" => Err("no".into()),
        _ => Ok(json!([bot("a", Some(0)), bot("b", Some(1))])),
    });
    assert_eq!(calls.len(), 2);
    assert_eq!(order(&store), ["a", "b"]);
}

#[test]
fn reachable_sessions_are_asked_of_another_machine_alone_and_a_refusal_keeps_them() {
    let mut store = store(&[]);
    store.refresh_reachable(LOCAL);
    assert!(store.effects.is_empty());
    store.refresh_reachable("vps");
    run(&mut store, |_, _, _| Ok(json!(["x"])));
    store.refresh_reachable("vps");
    let (_, said) = run(&mut store, |_, _, _| Err("unknown command".into()));
    assert!(said.is_empty());
    assert!(store.reachable["vps"].contains("x"));
}

#[test]
fn a_cloud_machine_goes_with_its_last_task_once_the_settle_has_answered() {
    let mut store = store(&[on("c", "a", json!({}))]);
    machine(&mut store, "c", true, true);
    store.set_flags("a", Flags::settled(true), done());
    // The machine says so before it answers, and is not deleted yet.
    store.event("session_changed", &on("c", "a", json!({ "archived": true })));
    let (calls, said) = run(&mut store, |_, cmd, _| match cmd {
        "set_session_flags" => Ok(on("c", "a", json!({ "archived": true }))),
        "list_session_index_items" => Ok(json!([])),
        _ => Err("offline".into()),
    });
    assert!(
        calls.contains(&r#"drop_cloud_machine {"id":"c"}"#.to_string()),
        "{calls:?}"
    );
    assert!(said.contains(&"error: Couldn't delete its cloud machine: offline".to_string()));
}

#[test]
fn a_shared_cloud_machine_stays_and_a_stopped_one_is_not_woken() {
    let mut store = store(&[on("c", "a", json!({})), on("c", "b", json!({}))]);
    machine(&mut store, "c", true, true);
    store.set_flags("a", Flags::settled(true), done());
    let (calls, _) = run(&mut store, |_, cmd, _| match cmd {
        "set_session_flags" => Ok(on("c", "a", json!({ "archived": true }))),
        _ => Ok(json!([on("c", "b", json!({}))])),
    });
    assert!(!calls.iter().any(|c| c.starts_with("drop_cloud_machine")));

    let last: SessionIndexItem = serde_json::from_value(on("c", "b", json!({}))).unwrap();
    let remote = store.servers.remotes.get_mut("c").unwrap();
    (remote.connected, remote.kept) = (false, Some(vec![last]));
    store.set_flags("b", Flags::settled(true), done());
    let (calls, said) = run(&mut store, |_, _, _| Ok(Value::Null));
    assert_eq!(calls, [r#"drop_cloud_machine {"id":"c"}"#]);
    assert_eq!(said, ["done true"]);
}

#[test]
fn a_task_settled_while_the_settled_list_is_read_is_in_it() {
    let mut store = Store::default();
    store.land_sessions(json!([row("a", json!({})), row("b", json!({}))]));
    store.read(Read::Settled);
    let read = Asked::next(&mut store);
    for id in ["a", "b"] {
        store.event("session_changed", &row(id, json!({ "archived": true })));
    }
    // Answered before either was settled, and with a copy older than the event's.
    let old = json!([
        row("b", json!({ "archived": true, "title": "Old" })),
        row("c", json!({ "archived": true }))
    ]);
    read.answers(&mut store, old);
    let mut settled: Vec<_> = store.settled.iter().flatten().map(|i| i.title.as_str()).collect();
    settled.sort();
    assert_eq!(settled, ["a", "b", "c"]);
}

#[test]
fn a_late_read_never_brings_a_deleted_chat_back() {
    let snapshot = || row("a", json!({ "events": [], "olderBefore": null }));
    let opened = || {
        let mut store = store(&[row("a", json!({}))]);
        store.read(Read::Transcript("a".into()));
        let read = Asked::next(&mut store);
        (store, read)
    };
    let (mut store, read) = opened();
    store.event("session_deleted", &json!({ "sessionId": "a" }));
    read.answers(&mut store, snapshot());
    assert!(store.chats.is_empty() && store.session("a").is_none());

    // One only asked for may be refused, so its chat is still there to go back to.
    let (mut store, read) = opened();
    store.delete("a", done());
    let delete = Asked::next(&mut store);
    read.answers(&mut store, snapshot());
    delete.fails(&mut store, "busy");
    store.read(Read::Transcript("a".into()));
    run(&mut store, |_, cmd, _| match cmd {
        "session_index_item" => Ok(row("a", json!({}))),
        _ => Ok(snapshot()),
    });
    assert_eq!(store.chats["a"].load, crate::Load::Ready);
}

#[test]
fn an_error_follows_the_reader_nowhere() {
    let mut store = store(&[row("a", json!({})), row("b", json!({}))]);
    for (moves, want) in [(false, Some("busy")), (true, None)] {
        store.select("a");
        store.take_effects();
        store.set_flags("a", Flags::pinned(true), done());
        let write = Asked::next(&mut store);
        if moves {
            store.select("b");
            store.select("a");
        }
        write.fails(&mut store, "busy");
        assert_eq!(store.error.as_deref(), want);
    }
}

#[test]
fn a_delivered_prompt_brings_a_set_aside_task_back() {
    let put = json!({ "aside": true, "continueAt": AT, "continueOff": true });
    let mut store = store(&[row("a", put)]);
    let prompt = json!({ "type": "user_message", "text": "go on" });
    store.event("agent_event", &crate::fixture::event_json("a", "1", 0, prompt));
    let item = store.session("a").unwrap();
    assert!(!item.aside && item.continue_at.is_none() && !item.continue_off);
}

#[test]
fn a_bots_preview_is_read_again_whenever_its_chat_moves() {
    let mut store = store(&[row("chat", json!({ "cwd": "/bots/b" })), row("a", json!({}))]);
    store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT }]));
    let mut reads = |id: &str, status: &str| {
        store.event("session_status", &json!({ "sessionId": id, "status": status }));
        Asked::all(&mut store).iter().any(|a| a.cmd == "bot_previews")
    };
    assert!(reads("chat", "in_progress"));
    assert!(!reads("chat", "in_progress"));
    assert!(!reads("a", "in_progress"));
    assert!(reads("chat", "completed"));
}

#[test]
fn another_clients_read_mark_is_followed_and_a_running_turn_is_not() {
    let mut store = store(&[row("a", json!({}))]);
    store.event("session_changed", &row("a", json!({ "status": "completed" })));
    assert_eq!(store.status_of("a"), SessionStatus::Completed);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    store.event("session_changed", &row("a", json!({ "status": "idle" })));
    assert_eq!(store.status_of("a"), SessionStatus::InProgress);
}

#[test]
fn a_row_sent_again_unchanged_does_not_outlast_the_next() {
    let mut store = store(&[row("a", json!({}))]);
    store.event("session_changed", &row("a", json!({})));
    store.event("session_changed", &row("a", json!({ "status": "in_progress" })));
    assert_eq!(
        store.status_of("a"),
        SessionStatus::InProgress,
        "its turn began unheard"
    );
}

#[test]
fn a_settled_task_whose_tree_would_not_go_is_still_named() {
    let tree = json!({ "worktreeName": "x", "cwd": "/repo/x", "branch": "worktree-x" });
    let mut store = store(&[row("a", tree.clone())]);
    store.settled = None;
    let mut settled = row("a", tree);
    settled["archived"] = true.into();
    store.event("session_changed", &settled);
    assert!(store.session("a").is_none(), "nobody has opened the settled list");
    store.remove_worktree("a", Origin::Asked);
    let (_, said) = run(&mut store, |_, _, _| Err("locked".into()));
    assert_eq!(said, ["cleanup of a: locked"]);
}
