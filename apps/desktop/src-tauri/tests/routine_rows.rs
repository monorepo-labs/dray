//! What a bot's chat says of its routines' runs, through the real scheduler
//! with a scripted `claude`. Its own test binary, since it sets `DRAY_HOME`,
//! `PATH` and the run cap for the process.
#![cfg(unix)]

use ade_lib::events::AgentEventPayload as P;
use ade_lib::routines;
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use ade_lib::store;
use chrono::Local;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

/// Files what each agent is given. A job naming DIE ends the process mid-turn
/// and one naming HANG never answers, told by the prompt's own line, since a
/// report of either to the bot names neither.
const CLAUDE: &str = r#"#!/bin/bash
case "$*" in *--input-format*) ;; *) echo "2.1.340 (Claude Code)"; exit ;; esac
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo "$line" >> "$HEARD"
  case "$line" in *DIE*) exit 1 ;; *HANG*) sleep 60 ;; esac
  echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"NOTHING NEW","stop_reason":"end_turn","session_id":"x","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[],"terminal_reason":"completed"}'
done
"#;

fn routine(id: &str, bot: &str, over: Value) -> Value {
    let mut r = json!({
        "id": id, "botId": bot, "name": format!("The {id} one"), "prompt": "Look around", "schedule": { "everyMinutes": 60 },
        "created": "2026-01-01T00:00:00Z", "nextRun": (Local::now() + chrono::Duration::days(1)).to_rfc3339(),
    });
    r.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
    r
}

fn outcome(home: &Path, id: &str) -> Option<String> {
    let list: Vec<Value> = serde_json::from_slice(&std::fs::read(home.join("routines.json")).ok()?).ok()?;
    let routine = list.into_iter().find(|r| r["id"] == id)?;
    routine["lastResult"]["outcome"].as_str().map(str::to_string)
}

/// The rows in session `id`'s log: the routine, how it ended, and its minutes.
async fn rows(id: &str) -> Vec<(String, String, Option<u32>)> {
    let events = store::list_session_events(id).await.unwrap_or_default();
    let rows = events.into_iter().filter_map(|e| match e.payload {
        P::RoutineOutcome { routine_id, name, outcome, minutes } => {
            assert_eq!(name, format!("The {routine_id} one"));
            Some((routine_id, outcome, minutes))
        }
        _ => None,
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort();
    rows
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_says_which_of_its_routines_runs_did_not_get_through() {
    let root = std::env::temp_dir().join(format!("dray-routine-rows-{}", std::process::id()));
    let (bin, home, heard) = (root.join("bin"), root.join("home"), root.join("heard"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(home.join("bots/ops")).unwrap();
    std::fs::write(bin.join("claude"), CLAUDE).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("HEARD", &heard);
    std::env::set_var("DRAY_ROUTINE_CAP_SECS", "3");
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    // `gone` lost its folder, so no agent can start there.
    let bot = |id: &str| json!({ "id": id, "name": id, "path": home.join("bots").join(id), "created": "2026-01-01T00:00:00Z" });
    let yesterday = (Local::now() - chrono::Duration::days(1)).to_rfc3339();
    std::fs::write(home.join("bots.json"), json!([bot("ops"), bot("gone"), bot("mute")]).to_string()).unwrap();
    let list = json!([
        routine("missed", "ops", json!({ "schedule": { "at": "09:00" }, "nextRun": yesterday })),
        // An interval it slept through runs late instead, and finds nothing.
        routine("late", "ops", json!({ "nextRun": yesterday })),
        routine("slow", "ops", json!({ "prompt": "HANG" })),
        routine("dies", "ops", json!({ "prompt": "DIE" })),
        routine("cut", "ops", json!({ "runSession": "cut-run" })),
        routine("cut-twice", "ops", json!({ "runSession": "cut-run", "runIsRetry": true })),
        routine("broken-check", "ops", json!({ "check": "exit 3", "checkFailing": true })),
        routine("unstarted", "gone", json!({})),
        // Its bot has no chat to say it in.
        routine("unheard", "mute", json!({ "schedule": { "at": "09:00" }, "nextRun": yesterday })),
    ]);
    std::fs::write(home.join("routines.json"), list.to_string()).unwrap();
    for id in ["ops", "gone"] {
        let path = home.join("bots").join(id);
        let chat = json!({
            "sessionId": format!("{id}-chat"), "harness": "claude_code", "cwd": path, "projectPath": path, "title": id,
            "titleLocked": true, "model": "haiku", "permissionMode": "auto", "status": "idle", "archived": false, "pinned": false,
            "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z", "branch": null,
        });
        store::append_session_index_item(serde_json::from_value(chat).unwrap()).await.unwrap();
    }

    tokio::spawn(routines::run(Sink::new(|_, _| {})));
    for id in ["slow", "dies", "broken-check", "unstarted"] {
        routines::run_now(id, None).await.unwrap();
    }
    let ended = [
        ("missed", "missed"), ("late", "silent"), ("slow", "timed_out"), ("dies", "failed"), ("cut", "silent"),
        ("cut-twice", "failed"), ("broken-check", "check_failed"), ("unstarted", "failed"), ("unheard", "missed"),
    ];
    for (id, how) in ended {
        let mut found = None;
        for _ in 0..600 {
            found = outcome(&home, id);
            if found.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(found.as_deref(), Some(how), "{id}");
    }
    // The last row is written just after its result, and one too many would be too.
    tokio::time::sleep(Duration::from_millis(500)).await;

    let row = |id: &str, how: &str, minutes| (id.to_string(), how.to_string(), minutes);
    let ops = [row("cut-twice", "failed", None), row("dies", "failed", None), row("missed", "missed", None), row("slow", "timed_out", Some(1))];
    assert_eq!(rows("ops-chat").await, ops);
    assert_eq!(rows("gone-chat").await, [row("unstarted", "failed", None)]);
    let index = store::read_index().await.unwrap();
    for run in index.iter().filter(|i| i.routine_run.is_some()) {
        assert_eq!(rows(&run.session_id).await, [], "a run's own session says nothing");
    }
    // The bot is told of the run that died, as it always was, and of no row.
    let heard = std::fs::read_to_string(&heard).unwrap();
    let told: Vec<&str> = heard.lines().filter(|l| l.contains("message from the Dray routine")).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("The dies one") && !heard.contains("routine_outcome"));

    manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
}
