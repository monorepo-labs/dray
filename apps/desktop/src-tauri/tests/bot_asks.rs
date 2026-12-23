//! One bot's question to another, over the real session layer with a scripted
//! `claude`. Its own test binary, since it sets `DRAY_HOME` and `PATH`.
#![cfg(unix)]

use ade_lib::events::{AgentEventPayload, MessageSender};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use ade_lib::store;
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

/// Answers each message with a turn of its own. HOLD keeps its turn open, a
/// tool running, until the go file is there; DIE does the same, then exits.
/// PICTURE takes the next message in with its own, each a block of one echo, as
/// Claude Code does where one of them holds a picture. MUTE is read unsaid.
/// Whatever is written meanwhile waits for the next turn, as Claude Code's does
/// once the turn is on its last words.
const CLAUDE: &str = r#"#!/bin/bash
case "$*" in *--input-format*) ;; *) echo "2.1.340 (Claude Code)"; exit ;; esac
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  case "$*$line" in *MUTE*|*PICTURE*) ;; *--replay-user-messages*) echo '{"isReplay":true,"session_id":"x","parent_tool_use_id":null,'"${line#\{}" ;; esac
  said="an answer"
  case "$line" in *HOLD*|*DIE*)
    echo '{"type":"assistant","message":{"model":"claude-haiku-4-5","id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"x"}}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":null,"session_id":"x"}'
    until [ -e "$GO" ]; do sleep 0.05; done
    said="other work"
    case "$line" in *DIE*) exit 1 ;; esac ;;
  esac
  case "$line" in *PICTURE*)
    echo '{"type":"assistant","message":{"model":"claude-haiku-4-5","id":"m1","type":"message","role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"x"}}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":null,"session_id":"x"}'
    IFS= read -r more
    asked=$(sed 's/.*"content":\("\([^"\\]\|\\.\)*"\).*/\1/' <<< "$more")
    echo '{"type":"user","isReplay":true,"session_id":"x","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"text","text":"what is this?"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":""}},{"type":"text","text":'"$asked"'}]}}'
    said="a cat, and yes" ;;
  esac
  echo '{"type":"result","subtype":"success","is_error":false,"duration_ms":1,"duration_api_ms":1,"num_turns":1,"result":"'"$said"'","stop_reason":"end_turn","session_id":"x","total_cost_usd":0,"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[],"terminal_reason":"completed"}'
done
"#;

async fn send(to: &str, prompt: &str, ask: Option<&str>, sink: &Sink) {
    let item = store::get_session_index_item(to).await.unwrap().unwrap();
    let from = ask.map(|bot| MessageSender {
        session_id: format!("{bot}-chat"),
        title: bot.into(),
        bot_id: Some(bot.into()),
        chain: Some(uuid::Uuid::now_v7().to_string()),
        hop: Some(1),
        ask: Some(true),
        ..Default::default()
    });
    manager()
        .send_msg(
            to, prompt, &[], &[], item.harness, item.model, item.effort, item.permission_mode, false, &item.cwd, None,
            false, None, None, false, None, false, None, from, None, None, sink,
        )
        .await
        .unwrap();
}

/// The messages Dray passed back into `chat`, oldest first.
async fn replies(chat: &str) -> Vec<String> {
    let log = store::list_session_events(chat).await.unwrap();
    log.into_iter()
        .filter_map(|event| match event.payload {
            AgentEventPayload::UserMessage { text, from: Some(from), .. } if from.reply == Some(true) => {
                text.split_once("\n\n").map(|(_, said)| said.to_string())
            }
            _ => None,
        })
        .collect()
}

async fn wait_for_replies(chat: &str, count: usize) -> Vec<String> {
    for _ in 0..300 {
        let found = replies(chat).await;
        if found.len() >= count {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    replies(chat).await
}

/// Waits for a scripted agent to say its tool runs, and forgets it did.
async fn running(tool: &AtomicBool) {
    while !tool.swap(false, SeqCst) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// One thread, so what a turn's end leaves to do runs in the order it was left.
#[tokio::test]
async fn whoever_asked_a_bot_hears_back_once_from_the_right_turn() {
    let root = std::env::temp_dir().join(format!("dray-bot-asks-{}", std::process::id()));
    let (bin, home, go) = (root.join("bin"), root.join("home"), root.join("go"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), CLAUDE).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", &home);
    std::env::set_var("GO", &go);
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let mut bots = Vec::new();
    for id in ["asker", "worker", "crasher", "gone"] {
        let path = home.join("bots").join(id);
        std::fs::create_dir_all(&path).unwrap();
        bots.push(json!({ "id": id, "name": id, "path": path, "created": "2026-01-01T00:00:00Z" }));
        let item = json!({
            "sessionId": format!("{id}-chat"), "harness": "claude_code", "cwd": path, "projectPath": path, "title": id,
            "titleLocked": true, "model": "haiku", "permissionMode": "auto", "status": "idle", "archived": false,
            "pinned": false, "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z", "branch": null,
        });
        store::append_session_index_item(serde_json::from_value(item).unwrap()).await.unwrap();
    }
    std::fs::write(home.join("bots.json"), serde_json::to_string(&bots).unwrap()).unwrap();

    // Set, the next turn of the worker's to end is met by a server restart.
    let (restart, closed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let tool = Arc::new(AtomicBool::new(false));
    let sink = {
        let (restart, closed, tool) = (restart.clone(), closed.clone(), tool.clone());
        Sink::new(move |name, event| {
            if name == "agent_event" && event["payload"]["type"] == "tool_call_started" {
                tool.store(true, SeqCst);
            }
            let ended = name == "session_status" && event["sessionId"] == "worker-chat" && event["status"] == "completed";
            if ended && restart.swap(false, SeqCst) {
                let closed = closed.clone();
                tokio::spawn(async move { closed.store(manager().close_if_idle().await, SeqCst) });
            }
        })
    };

    // Asked while a turn runs, too late for that turn to read it.
    send("worker-chat", "HOLD", None, &sink).await;
    running(&tool).await;
    send("worker-chat", "is it done?", Some("asker"), &sink).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::write(&go, "").unwrap();
    assert_eq!(wait_for_replies("asker-chat", 1).await, ["an answer"], "answered by the turn before it");

    // The asked bot's process dies. The one waiting is told, though the answer
    // before its own had nowhere to go.
    std::fs::remove_file(&go).unwrap();
    send("crasher-chat", "DIE", Some("gone"), &sink).await;
    running(&tool).await;
    send("crasher-chat", "is it done?", Some("asker"), &sink).await;
    std::fs::remove_dir_all(home.join("bots/gone")).unwrap();
    std::fs::write(&go, "").unwrap();
    let told = wait_for_replies("asker-chat", 2).await;
    assert!(told.last().unwrap().contains("exited mid-turn"), "never told the bot died: {told:?}");

    // The turn's end and a restart at once: the answer goes before the exit.
    restart.store(true, SeqCst);
    send("worker-chat", "and now?", Some("asker"), &sink).await;
    let told = wait_for_replies("asker-chat", 3).await;
    let closed = closed.load(SeqCst);

    // Read in one go with a picture the user sent.
    send("worker-chat", "PICTURE", None, &sink).await;
    running(&tool).await;
    let sent = std::time::Instant::now();
    send("worker-chat", "is it a \"cat\"?", Some("asker"), &sink).await;
    let pictured = wait_for_replies("asker-chat", 4).await;
    let took = sent.elapsed();

    // Read, but the agent never says so. Its turn over and no other opened, the
    // asker is not left waiting.
    send("worker-chat", "MUTE", Some("asker"), &sink).await;
    let muted = wait_for_replies("asker-chat", 5).await;
    manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
    assert!(!closed, "the server closed with an answer still to pass back");
    assert_eq!(told.len(), 3, "{told:?}");
    assert_eq!(pictured.last().unwrap(), "a cat, and yes");
    assert!(took < ade_lib::bots::talk::NEXT_TURN, "only answered once no other turn opened");
    assert_eq!(muted.len(), 5, "left waiting for good: {muted:?}");
}
