//! Routines driven through the real scheduler with a scripted `claude`. Their
//! own test binary, since they set `DRAY_HOME`, `PATH` and `TZ` for the process.
#![cfg(unix)]

use ade_lib::events::MessageSender;
use ade_lib::routines::{self, Schedule};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use ade_lib::store;
use chrono::{Local, TimeZone};
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

/// A job naming ABSORB reads one more message inside its own turn, the way
/// Claude Code takes one in at a tool's result, then ends it.
const CLAUDE: &str = r#"#!/bin/bash
case "$*" in *--input-format*) ;; *) echo "2.1.340 (Claude Code)"; exit ;; esac
replay() { case "$FLAGS" in *--replay-user-messages*) echo '{"isReplay":true,"session_id":"x","parent_tool_use_id":null,'"${1#\{}" ;; esac; }
FLAGS="$*"
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  replay "$line"
  case "$line" in *ABSORB*)
    echo '{"type":"assistant","message":{"model":"claude-haiku-4-5","id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"x"}}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":null,"session_id":"x"}'
    IFS= read -r more; replay "$more" ;;
  esac
  echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"All good","stop_reason":"end_turn","session_id":"x","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[],"terminal_reason":"completed"}'
done
"#;

fn bot(root: &Path, id: &str) -> Value {
    let path = root.join("home/bots").join(id);
    std::fs::create_dir_all(&path).unwrap();
    json!({ "id": id, "name": id, "path": path, "created": "2026-01-01T00:00:00Z" })
}

fn routine(id: &str, bot: &str, over: Value) -> Value {
    let mut r = json!({
        "id": id, "botId": bot, "name": id, "prompt": "Look around", "schedule": { "everyMinutes": 60 },
        "created": "2026-01-01T00:00:00Z", "nextRun": (Local::now() + chrono::Duration::days(1)).to_rfc3339(),
    });
    r.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    r
}

fn write(path: PathBuf, value: &[Value]) {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string(value).unwrap()).unwrap();
    std::fs::rename(tmp, path).unwrap();
}

/// The routine as saved, private fields included.
fn saved(home: &Path, id: &str) -> Value {
    let list: Vec<Value> = serde_json::from_slice(&std::fs::read(home.join("routines.json")).unwrap()).unwrap();
    list.into_iter().find(|r| r["id"] == id).unwrap_or(Value::Null)
}

async fn until<T>(what: &str, mut read: impl FnMut() -> Option<T>) -> T {
    for _ in 0..400 {
        if let Some(found) = read() {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never: {what}");
}

fn chat(id: &str, cwd: &Value, over: Value) -> store::SessionIndexItem {
    let mut item = json!({
        "sessionId": id, "harness": "claude_code", "cwd": cwd, "projectPath": cwd, "title": id, "titleLocked": true,
        "model": "haiku", "permissionMode": "auto", "status": "idle", "archived": false, "pinned": false,
        "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z", "branch": null,
    });
    item.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    serde_json::from_value(item).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn routines_keep_their_time_their_runs_and_their_place() {
    let root = std::env::temp_dir().join(format!("dray-routine-runs-{}", std::process::id()));
    let (bin, home) = (root.join("bin"), root.join("home"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), CLAUDE).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("TZ", "America/New_York");
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));
    let tool = Arc::new(AtomicBool::new(false));
    let sink = {
        let tool = tool.clone();
        Sink::new(move |_, event| {
            if event["payload"]["type"] == "tool_call_started" {
                tool.store(true, SeqCst);
            }
        })
    };

    // The clocks skip 02:30 on Sunday 14 March 2027, the one day this runs.
    let sundays = Schedule::parse(None, Some("02:30"), Some("sun"), false).unwrap();
    let before = Local.with_ymd_and_hms(2027, 3, 7, 12, 0, 0).unwrap();
    assert_eq!(sundays.next_after(before), Local.with_ymd_and_hms(2027, 3, 21, 2, 30, 0).single(), "never runs again");

    let ops = bot(&root, "ops");
    let quiet = bot(&root, "quiet");
    let tomorrow = (Local::now() + chrono::Duration::days(1)).format("%Y-%m-%d");
    write(home.join("bots.json"), &[ops.clone(), quiet.clone()]);
    write(home.join("routines.json"), &[
        // Set in Tokyo, before the laptop came home to New York.
        routine("moved", "ops", json!({ "schedule": { "at": "09:00" }, "nextRun": format!("{tomorrow}T09:00:00+09:00") })),
        routine("cut", "ops", json!({ "paused": true, "nextRun": null, "retryDue": true })),
        routine("ask", "ops", json!({ "prompt": "ABSORB" })),
        // Its bot has no chat, so a run of it is a skip: a cheap tick.
        routine("tick", "quiet", json!({})),
    ]);
    store::append_session_index_item(chat("ops-chat", &ops["path"], json!({}))).await.unwrap();
    let reset = "2099-01-01T00:00:00Z";
    for (id, over) in [
        ("old-run", json!({ "routineRun": "ask", "continueAt": reset, "parentSessionId": "ops-chat" })),
        ("other-run", json!({ "routineRun": "moved", "continueAt": reset, "parentSessionId": "ops-chat" })),
    ] {
        store::append_session_index_item(chat(id, &ops["path"], over)).await.unwrap();
    }
    tokio::spawn(routines::run(sink.clone()));

    // Resumed on its schedule from now, not at once for the run it lost.
    routines::set_paused("cut", None, false).await.unwrap();
    assert_eq!(saved(&home, "cut").get("retryDue"), None, "ran the moment it was resumed");

    routines::run_now("tick", None).await.unwrap();
    until("the tick", || saved(&home, "tick").get("lastResult").cloned().filter(|r| !r.is_null())).await;
    let next = saved(&home, "moved")["nextRun"].as_str().unwrap().to_string();
    let next = chrono::DateTime::parse_from_rfc3339(&next).unwrap().with_timezone(&Local);
    assert_eq!(next.format("%Y-%m-%d %H:%M").to_string(), format!("{tomorrow} 09:00"), "ran at the old zone's time");

    // Its question answered inside the turn that asked, the run is over.
    routines::run_now("ask", None).await.unwrap();
    let run = until("the run", || saved(&home, "ask")["runSession"].as_str().map(str::to_string)).await;
    let read = |id: &'static str| async move { store::get_session_index_item(id).await.unwrap().unwrap().continue_at };
    until("the run's tool", || tool.load(SeqCst).then_some(())).await;
    assert_eq!(read("old-run").await, None, "an older run still goes on at the reset, beside this one");
    assert_eq!(read("other-run").await.as_deref(), Some(reset), "another routine's run lost its continue");
    routines::asked(&run);
    let item = store::get_session_index_item(&run).await.unwrap().unwrap();
    let from = MessageSender { session_id: "ops-chat".into(), title: "ops".into(), bot_id: Some("ops".into()), ..Default::default() };
    manager()
        .send_msg(
            &run, "[message from the Dray bot \"ops\" (ops-chat)]\n\nyes", &[], &[], item.harness, item.model, item.effort,
            item.permission_mode, false, &item.cwd, None, false, None, None, false, None, false, None, Some(from), None, None, &sink,
        )
        .await
        .unwrap();
    until("the answered run to end", || saved(&home, "ask")["lastResult"]["text"].as_str().map(|t| assert_eq!(t, "All good"))).await;

    // A bot landing while the scheduler ticks keeps its routines.
    let mut bots = vec![ops, quiet];
    for i in 0..150 {
        routines::run_now("tick", None).await.unwrap();
        let id = format!("import-{i}");
        bots.push(bot(&root, &id));
        write(home.join("bots.json"), &bots);
        let made = serde_json::from_value(bots.last().unwrap().clone()).unwrap();
        let every = Schedule::parse(Some("1h"), None, None, false).unwrap();
        routines::add(&made, "watch", "Look", every, None).await.unwrap();
        tokio::time::sleep(Duration::from_millis(i % 7)).await;
    }
    let kept = routines::list(None).await.unwrap().iter().filter(|r| r.bot_id.starts_with("import-")).count();
    manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(kept, 150, "a tick took an arriving bot's routines for a deleted bot's");
}
