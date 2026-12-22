//! A pi prompt an extension's question holds up, which must not hold the
//! session's lock with it: Stop, settle and the next send all want that. Its
//! own test binary, since it moves `DRAY_HOME` and `PATH` for the process.
#![cfg(unix)]

use ade_lib::events::ApprovalPolicy;
use ade_lib::harness::Harness;
use ade_lib::models::{Effort, ModelId};
use ade_lib::session::manager;
use ade_lib::sink::Sink;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Asks before accepting any prompt, then says it handled it, or refuses one
/// that says so. Everything else is accepted at once.
const PI: &str = r#"#!/bin/bash
while IFS= read -r line; do
  id=$(sed -n 's/.*"id":"\([^"]*\)".*/\1/p' <<< "$line")
  case "$line" in
    *'"type":"prompt"'*)
      held=$id; prompt=$line
      echo '{"type":"extension_ui_request","id":"ask","method":"confirm","title":"Go?","message":"sure?"}' ;;
    *'"type":"extension_ui_response"'*)
      case "$prompt" in
        *refuse*) echo '{"id":"'$held'","type":"response","command":"prompt","success":false,"error":"no such command"}' ;;
        *) echo '{"id":"'$held'","type":"response","command":"prompt","success":true,"data":{"disposition":"handled"}}' ;;
      esac ;;
    *) echo '{"id":"'$id'","type":"response","command":"any","success":true,"data":{}}' ;;
  esac
done
"#;

/// Every one of these used to wait for as long as the question did.
async fn soon<T>(what: &str, work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), work).await.unwrap_or_else(|_| panic!("{what} waited on the reader"))
}

type Events = Arc<Mutex<Vec<Value>>>;

async fn next(events: &Events, kind: &str) -> Value {
    for _ in 0..200 {
        let mut events = events.lock().unwrap();
        if let Some(at) = events.iter().position(|payload| payload["type"] == kind) {
            return events.drain(..=at).next_back().unwrap();
        }
        drop(events);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no {kind}: {:?}", events.lock().unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_held_by_a_question_lets_go_of_the_session() {
    let root = std::env::temp_dir().join(format!("dray-held-prompt-{}", std::process::id()));
    let (bin, project) = (root.join("bin"), root.join("project"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(bin.join("pi"), PI).unwrap();
    std::fs::set_permissions(bin.join("pi"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()));

    let cwd = project.to_string_lossy().into_owned();
    let events = Events::default();
    let sink = {
        let events = events.clone();
        Sink::new(move |_, event| events.lock().unwrap().push(event["payload"].clone()))
    };
    let id = "0193d1a0-0000-7000-8000-000000000820";
    let send = |prompt: &'static str, new: bool| {
        manager().send_msg(
            id, prompt, &[], &[], Harness::Pi, ModelId::new("p/m"), None::<Effort>, ApprovalPolicy::default(),
            false, &cwd, None, false, None, None, new, None, false, Some("title"), None, None, None, &sink,
        )
    };

    // The turn stays open behind the question, so a settle is refused rather
    // than left waiting, and an answer with no run to follow closes it.
    soon("the first send", send("/askme", true)).await.unwrap();
    let ask = next(&events, "questions_asked").await;
    assert!(soon("a look at the turn", manager().turn_in_flight(id)).await);
    assert!(soon("a settle", manager().lock_idle(id)).await.is_err());
    let yes = HashMap::from([(ask["questions"][0]["question"].as_str().unwrap_or("Go?").to_string(), "Yes".to_string())]);
    manager().answer_questions(id, ask["requestId"].as_str().unwrap(), yes, &sink).await.unwrap();
    assert_eq!(next(&events, "turn_completed").await["status"], "success");
    assert!(soon("a settle", manager().lock_idle(id)).await.is_ok());

    // Stop takes the question back, and that is a stopped turn, never a
    // success, though pi answers the same.
    soon("a later send", send("/askme", false)).await.unwrap();
    next(&events, "questions_asked").await;
    soon("Stop", manager().interrupt(id, &sink)).await.unwrap();
    let end = next(&events, "turn_completed").await;
    assert_eq!((&end["status"], &end["stopReason"]), (&json!("error"), &json!("aborted")));

    // A refusal the send is no longer there to return says why itself.
    soon("a later send", send("/refuse", false)).await.unwrap();
    let ask = next(&events, "questions_asked").await;
    manager().answer_questions(id, ask["requestId"].as_str().unwrap(), HashMap::new(), &sink).await.unwrap();
    let end = next(&events, "turn_completed").await;
    assert_eq!(end["status"], json!("error"));
    assert_eq!(end["finalText"], "This message could not be sent: prompt failed: no such command");
    assert!(!manager().turn_in_flight(id).await);

    // Nor does shutting down wait.
    soon("a later send", send("/askme", false)).await.unwrap();
    next(&events, "questions_asked").await;
    soon("shutdown", manager().stop_all()).await;
    let _ = std::fs::remove_dir_all(&root);
}
