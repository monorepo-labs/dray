use std::sync::{Arc, Mutex};

use serde_json::json;
use ui_machines::Host;
use ui_machines::fixture::server_json;
use ui_store::fixture::session_json;

use super::*;

const AT: &str = "2026-01-01T00:00:00Z";

type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

/// A task on `box`, whose status is `status`.
fn app(status: &str) -> (App, Calls) {
    let mut app = App::bare();
    let calls = Calls::default();
    let log = calls.clone();
    let answer = move |server: &str, cmd: &str, args: &Value| {
        log.lock().unwrap().push((server.into(), cmd.into(), args.clone()));
        match cmd {
            "set_session_flags" if server == "box" => Ok(task(args["aside"] == true)),
            "release_held_flag" => Ok(json!("dropped")),
            _ => Ok(Value::Null),
        }
    };
    let far = answer.clone();
    let here = [
        "hold_session_flags",
        "unhold_session_flags",
        "release_held_flag",
        "held_session_flags",
    ];
    app.answer_with(&here, move |cmd, args| answer(LOCAL, cmd, args));
    app.answer_elsewhere(far);
    app.hear(
        LOCAL,
        "servers_changed",
        json!([server_json("box", json!({ "status": status }))]),
    );
    app.store.event("session_changed", &task(false));
    app.note_session("t", "box");
    calls.lock().unwrap().clear();
    (app, calls)
}

fn task(aside: bool) -> Value {
    session_json(
        "t",
        "t",
        AT,
        json!({ "cwd": "dray://box/r", "projectPath": "dray://box/r", "aside": aside }),
    )
}

fn held(more: Value) -> Value {
    let mut flag = json!({ "machine": "box", "sessionId": "t", "at": "2026-01-02T00:00:00Z" });
    flag.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({ "held": [flag], "landed": [] })
}

fn sent(calls: &Calls) -> Vec<(String, String)> {
    let all = calls.lock().unwrap();
    let ours = all
        .iter()
        .filter(|(_, cmd, _)| cmd.contains("flag") || cmd.contains("send"));
    ours.map(|(server, cmd, _)| (server.clone(), cmd.clone())).collect()
}

fn pair(server: &str, cmd: &str) -> (String, String) {
    (server.into(), cmd.into())
}

fn aside(app: &App) -> bool {
    app.store.session("t").unwrap().aside
}

#[test]
fn setting_aside_on_a_machine_that_is_down_is_held_here() {
    let (mut app, calls) = app("disconnected");
    app.write_flags("t", json!({ "aside": true }), |_, reply, _| {
        assert_eq!(reply, Ok(Value::Null))
    });
    assert_eq!(sent(&calls), [pair(LOCAL, "hold_session_flags")]);
    let args = calls.lock().unwrap()[0].2.clone();
    assert_eq!((&args["machine"], &args["aside"]), (&json!("box"), &json!(true)));
}

#[test]
fn a_settle_or_a_pin_is_never_held() {
    for flags in [json!({ "archived": true, "aside": true }), json!({ "pinned": true })] {
        let (mut app, calls) = app("disconnected");
        app.write_flags("t", flags, |_, _, _| {});
        assert_eq!(sent(&calls), [pair("box", "set_session_flags")]);
    }
}

#[test]
fn a_newer_write_drops_what_was_held_first() {
    let (mut app, calls) = app("connected");
    app.hear(LOCAL, "held_flags_changed", held(json!({ "aside": true })));
    app.write_flags("t", json!({ "aside": false }), |_, reply, _| assert!(reply.is_ok()));
    assert_eq!(
        sent(&calls),
        [pair(LOCAL, "unhold_session_flags"), pair("box", "set_session_flags")]
    );
}

#[test]
fn a_held_flag_stays_over_a_row_read_again_and_goes_with_the_hold() {
    let (mut app, _) = app("disconnected");
    app.hear(LOCAL, "held_flags_changed", held(json!({ "aside": true })));
    assert!(aside(&app));
    app.hear("box", "session_changed", task(false));
    assert!(aside(&app), "the server's own row is stale");
    app.hear(LOCAL, "held_flags_changed", json!({ "held": [], "landed": [] }));
    assert!(!aside(&app));
}

#[test]
fn a_landed_flag_stays_on_the_row() {
    let (mut app, _) = app("connected");
    app.hear(LOCAL, "held_flags_changed", held(json!({ "aside": true })));
    let landed =
        json!([{ "server": "box", "item": session_json("t", "t", AT, json!({ "cwd": "/r", "aside": true })) }]);
    app.hear(LOCAL, "held_flags_changed", json!({ "held": [], "landed": landed }));
    assert!(aside(&app));
}

#[test]
fn a_held_settle_leaves_the_live_list_and_comes_back_if_dropped() {
    let (mut app, _) = app("disconnected");
    let live = |app: &App| app.store.sessions.iter().any(|i| i.session_id == "t");
    app.hear(LOCAL, "held_flags_changed", held(json!({ "archived": true })));
    assert!(!live(&app));
    app.hear(LOCAL, "held_flags_changed", json!({ "held": [], "landed": [] }));
    assert!(live(&app));
}

#[test]
fn a_message_goes_after_a_held_settle_is_dropped_and_ends_a_held_set_aside() {
    for (flag, order) in [
        (
            json!({ "archived": true }),
            [pair(LOCAL, "unhold_session_flags"), pair("box", "send_msg")],
        ),
        (
            json!({ "aside": true }),
            [pair("box", "send_msg"), pair(LOCAL, "release_held_flag")],
        ),
    ] {
        let (mut app, calls) = app("connected");
        app.hear(LOCAL, "held_flags_changed", held(flag));
        let was = app.machines.flags.of("t").cloned().unwrap();
        app.send_past_hold("box", json!({ "sessionId": "t" }), was, |_, _| {});
        assert_eq!(sent(&calls), order);
    }
}
