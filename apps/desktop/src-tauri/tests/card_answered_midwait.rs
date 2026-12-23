//! Two assistants on one card: one answers it just as the other's wait finds
//! it. Its own test binary, since it moves `DRAY_HOME` and `PATH` for the
//! whole process.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::mcp::for_machine;
use ade_lib::models::{Effort, ModelId};
use ade_lib::sink::Sink;
use serde_json::{json, Value};
use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::task::Poll;
use std::time::Duration;

const ID: &str = "0193d1a0-0000-7000-8000-000000002454";

/// Asks about a command, then works for a moment and asks about the next.
const CLAUDE: &str = r#"#!/bin/sh
case "$*" in
  *"--input-format"*) ;;
  *) echo "2.1.340 (Claude Code)"; exit ;;
esac
n=0
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*|*'"type":"control_response"'*)
      n=$((n + 1)); [ $n = 1 ] || sleep 1
      echo '{"type":"control_request","request_id":"r'$n'","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"t'$n'"}}' ;;
  esac
done
"#;

async fn tool(name: &str, args: Value, sink: &Sink) -> Value {
    for_machine(name.into(), args, sink.clone()).await.unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wait_never_says_done_over_a_running_turn() {
    let root = std::env::temp_dir().join(format!("dray-midwait-{}", std::process::id()));
    let (bin, project) = (root.join("bin"), root.join("project"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(bin.join("claude"), CLAUDE).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let sink = Sink::new(|event, payload| ade_lib::serve::HUB.publish(event, &payload));
    ade_lib::session::manager()
        .send_msg(
            ID, "go", &[], &[], Harness::ClaudeCode, ModelId::new("haiku"), None::<Effort>,
            ApprovalPolicy::default(), false, &project.to_string_lossy(), None, false, None, None, true, None, false,
            Some("title"), None, None, None, &sink,
        )
        .await
        .unwrap();

    let read = json!({ "session_id": ID });
    let mut wrong = Vec::new();
    // Where in its work the wait is when the answer lands: one step further
    // each time.
    for step in 0..8 {
        let card = loop {
            let now = tool("read_session", read.clone(), &sink).await;
            if let Some(card) = now["open_cards"].get(0) {
                break card.clone();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        let mut wait = Box::pin(tool("wait_for_session", json!({ "session_id": ID, "seconds": 1 }), &sink));
        let mut polls = 0;
        let early = std::future::poll_fn(|cx| match wait.as_mut().poll(cx) {
            Poll::Ready(answer) => Poll::Ready(Some(answer)),
            Poll::Pending if polls == step => Poll::Ready(None),
            Poll::Pending => {
                polls += 1;
                Poll::Pending
            }
        })
        .await;
        let option = card["options"].as_array().unwrap().iter().find(|o| o["allows"] == true).unwrap();
        let answer = json!({ "session_id": ID, "request_id": card["request_id"], "option_id": option["option_id"], "user_said": "yes" });
        tool("answer_card", answer, &sink).await;
        let waited = match early {
            Some(answer) => answer,
            None => wait.await,
        };
        let open = !waited["open_cards"].as_array().unwrap().is_empty();
        if waited["timed_out"] == false && waited["status"] == "in_progress" && !open {
            wrong.push(step);
        }
    }

    ade_lib::session::manager().stop_all().await;
    let _ = std::fs::remove_dir_all(&root);
    assert!(wrong.is_empty(), "said done with the turn still running, answered at steps {wrong:?}");
}
