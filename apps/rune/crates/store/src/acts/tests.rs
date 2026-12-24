use super::*;
use crate::fixture::{run, session_json};
use crate::index::Server;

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
    let mut store = Store {
        settled: Some(Vec::new()),
        ..Store::default()
    };
    store.land_sessions(json!(rows));
    store
}

fn machine(id: &str, up: bool, cloud: bool) -> Server {
    Server {
        id: id.into(),
        name: id.to_uppercase(),
        up,
        on: true,
        cloud,
        kept: None,
    }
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
    let effects = store.set_flags("a", Flags::settled(true));
    assert_eq!(ids(&store.sessions), ["a"], "nothing moves on the press");
    let (calls, said) = run(&mut store, effects, |_, _, _| Ok(row("a", json!({ "archived": true }))));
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
    let effects = store.set_flags("a", Flags::pinned(true));
    let (_, said) = run(&mut store, effects, |_, _, _| Err("disk full".into()));
    assert_eq!(said, ["fail here: disk full", "done false"]);
    let effects = store.set_flags("a", Flags::aside(true));
    let (_, said) = run(&mut store, effects, |_, _, _| Ok(Value::Null));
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
    let effects = store.set_flags("a", Flags::settled(true));
    let (calls, _) = run(&mut store, effects, |_, cmd, a| {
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
    store.servers = vec![machine("vps", false, false)];
    let effects = store.set_flags("a", Flags::settled(true));
    let (calls, said) = run(&mut store, effects, |_, _, _| unreachable!());
    assert!(calls.is_empty());
    assert_eq!(
        said,
        [
            "fail here: VPS isn't connected, so this task can't be settled there. To clear its tasks from here, remove VPS in Settings → Servers.",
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
        store.servers = vec![machine("vps", true, false)];
        let effects = store.set_flags("a", Flags::settled(true));
        let (calls, _) = run(&mut store, effects, |server, cmd, a| match cmd {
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
    let effects = store.delete("a");
    // Its child dies ahead of the answer.
    store.event("session_status", &json!({ "sessionId": "a", "status": "completed" }));
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
    let (calls, said) = run(&mut store, effects, |_, cmd, a| match (cmd, args(a, "sessionId")) {
        ("session_index_item", "kept") => Ok(row("kept", json!({ "hidden": true, "adoptedBy": "b" }))),
        ("session_index_item", _) => Ok(Value::Null),
        _ => Ok(json!(true)),
    });
    assert_eq!(calls.iter().filter(|c| c.starts_with("delete_session")).count(), 2);
    assert_eq!(said, ["leave a", "leave kid", "done true"], "done once they all are");
    assert_eq!(ids(&store.sessions), ["kept", "b"]);
}

#[test]
fn a_delete_heard_of_before_its_answer_still_asks_about_the_children() {
    let mut store = store(&[on("vps", "a", json!({}))]);
    let mut kid = on("vps", "kid", json!({ "hidden": true, "parentSessionId": "a" }));
    kid["hidden"] = true.into();
    store.land_rows("vps", false, json!([on("vps", "a", json!({})), kid]), store.asked());
    store.servers = vec![machine("vps", true, false)];
    let effects = store.delete("a");
    store.event("session_deleted", &json!({ "sessionId": "a" }));
    let (calls, _) = run(&mut store, effects, |_, cmd, _| match cmd {
        "session_index_item" => Ok(Value::Null),
        _ => Ok(json!(true)),
    });
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("vps: session_index_item") && c.contains("kid")),
        "{calls:?}"
    );
}

#[test]
fn a_settle_has_landed_once_its_children_have_moved_too() {
    let mut store = store(&[row("a", json!({})), child("kid", "a")]);
    let settle = store.set_flags("a", Flags::settled(true));
    let mut asks = settle.into_iter().filter_map(|e| match e {
        Effect::Ask(ask) => Some(ask),
        _ => None,
    });
    let after = asks
        .next()
        .unwrap()
        .answer(&mut store, Ok(row("a", json!({ "archived": true }))));
    assert!(!after.iter().any(|e| matches!(e, Effect::Done(_))));
    let (_, said) = run(&mut store, after, |_, _, _| {
        Ok(row("kid", json!({ "archived": true, "hidden": true })))
    });
    assert_eq!(said, ["done true"]);
    assert!(ids(&store.sessions).is_empty());
}

#[test]
fn a_refused_delete_falls_back_on_the_row_as_the_server_has_it() {
    let mut store = store(&[row("a", json!({ "status": "in_progress" }))]);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    let effects = store.delete("a");
    let (_, said) = run(&mut store, effects, |_, cmd, _| match cmd {
        "delete_session" => Err("busy".into()),
        _ => Ok(row("a", json!({}))),
    });
    assert_eq!(said, ["fail here: busy", "done false"]);
    assert_eq!(store.status_of("a"), SessionStatus::Idle);
    store.event("session_status", &json!({ "sessionId": "a", "status": "in_progress" }));
    assert_eq!(store.status_of("a"), SessionStatus::InProgress, "it speaks again");
}

#[test]
fn a_fork_lands_open_and_listed_once() {
    let mut store = store(&[row("a", json!({}))]);
    let effects = store.fork("a", true);
    let mut id = String::new();
    let (calls, said) = run(&mut store, effects, |_, _, a| {
        id = args(a, "forkId").into();
        let mut fork = row(&id, json!({ "worktreeName": "x" }));
        fork["events"] = json!([]);
        fork["olderBefore"] = Value::Null;
        Ok(fork)
    });
    assert!(calls[0].contains(r#""worktree":true"#));
    assert_eq!(said, [format!("open {id}")]);
    // `session_created` can land on either side of the answer.
    store.event("session_created", &row(&id, json!({})));
    assert_eq!(ids(&store.sessions), ["a", &id]);
    assert_eq!(store.chats[&id].load, crate::Load::Ready);
}

#[test]
fn a_row_is_replaced_by_what_detach_and_attach_answer() {
    let mut store = store(&[row("a", json!({})), row("kid", json!({ "parentSessionId": "a" }))]);
    let effects = store.detach("kid");
    run(&mut store, effects, |_, _, _| Ok(row("kid", json!({}))));
    assert!(store.session("kid").unwrap().parent_session_id.is_none());

    let bot = json!({ "id": "b", "name": "Bot", "path": "dray://vps/bots/b", "created": AT });
    store.servers = vec![machine("vps", true, false)];
    store.land_bots_of("vps", json!([bot]));
    let bot = store.bots[0].clone();
    let effects = store.attach("kid", &bot);
    let (calls, said) = run(&mut store, effects, |_, _, _| Ok(Value::Null));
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
    ] {
        let effects = store.remove_worktree("a", origin);
        assert!(store.remove_worktree("a", Origin::Asked).is_empty(), "one at a time");
        let (_, said) = run(&mut store, effects, |_, _, _| Err("locked".into()));
        assert_eq!(said, want);
    }
    let effects = store.remove_worktree("a", Origin::Asked);
    let moved = json!({ "worktreeRemoved": true, "branch": "worktree-x" });
    run(&mut store, effects, |_, _, _| Ok(row("a", moved.clone())));
    assert_eq!(store.session("a").unwrap().cwd, "/repo");
    assert_eq!(store.status_of("a"), SessionStatus::Idle, "its child was killed");
    assert!(store.remove_worktree("a", Origin::Asked).is_empty(), "gone for good");
}

#[test]
fn a_bot_moves_at_once_and_a_refusal_puts_it_back() {
    let bot = |id: &str, order: Option<i64>| json!({ "id": id, "name": id, "path": format!("/bots/{id}"), "created": AT, "order": order });
    let mut store = Store::default();
    store.land_bots(json!([bot("a", Some(0)), bot("b", Some(1))]));
    let order = |store: &Store| store.bots.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
    let effects = store.move_bot("b", 0);
    assert_eq!(order(&store), ["b", "a"]);
    let (calls, _) = run(&mut store, effects, |_, cmd, _| match cmd {
        "set_bot_order" => Err("no".into()),
        _ => Ok(json!([bot("a", Some(0)), bot("b", Some(1))])),
    });
    assert_eq!(calls.len(), 2);
    assert_eq!(order(&store), ["a", "b"]);
}

#[test]
fn reachable_sessions_are_asked_of_another_machine_alone_and_a_refusal_keeps_them() {
    let mut store = store(&[]);
    assert!(store.refresh_reachable(LOCAL).is_empty());
    let effects = store.refresh_reachable("vps");
    run(&mut store, effects, |_, _, _| Ok(json!(["x"])));
    let effects = store.refresh_reachable("vps");
    let (_, said) = run(&mut store, effects, |_, _, _| Err("unknown command".into()));
    assert!(said.is_empty());
    assert!(store.reachable["vps"].contains("x"));
}

#[test]
fn a_cloud_machine_goes_with_its_last_task_once_the_settle_has_answered() {
    let mut store = store(&[on("c", "a", json!({}))]);
    store.servers = vec![machine("c", true, true)];
    let effects = store.set_flags("a", Flags::settled(true));
    // The machine says so before it answers, and is not deleted yet.
    store.event("session_changed", &on("c", "a", json!({ "archived": true })));
    assert!(store.outbox().is_empty());
    let (calls, said) = run(&mut store, effects, |_, cmd, _| match cmd {
        "set_session_flags" => Ok(on("c", "a", json!({ "archived": true }))),
        "list_session_index_items" => Ok(json!([])),
        _ => Err("offline".into()),
    });
    assert!(
        calls.contains(&r#"drop_cloud_machine {"id":"c"}"#.to_string()),
        "{calls:?}"
    );
    assert!(said.contains(&"fail: Couldn't delete its cloud machine: offline".to_string()));
}

#[test]
fn a_shared_cloud_machine_stays_and_a_stopped_one_is_not_woken() {
    let mut store = store(&[on("c", "a", json!({})), on("c", "b", json!({}))]);
    store.servers = vec![machine("c", true, true)];
    let effects = store.set_flags("a", Flags::settled(true));
    let (calls, _) = run(&mut store, effects, |_, cmd, _| match cmd {
        "set_session_flags" => Ok(on("c", "a", json!({ "archived": true }))),
        _ => Ok(json!([on("c", "b", json!({}))])),
    });
    assert!(!calls.iter().any(|c| c.starts_with("drop_cloud_machine")));

    let last: SessionIndexItem = serde_json::from_value(on("c", "b", json!({}))).unwrap();
    store.servers[0].up = false;
    store.servers[0].kept = Some(vec![last]);
    let effects = store.set_flags("b", Flags::settled(true));
    let (calls, said) = run(&mut store, effects, |_, _, _| Ok(Value::Null));
    assert_eq!(calls, [r#"drop_cloud_machine {"id":"c"}"#]);
    assert_eq!(said, ["done true"]);
}
