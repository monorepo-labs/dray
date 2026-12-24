//! What an assistant is told while something else happens. Its own test binary,
//! since it moves `DRAY_HOME`, `DRAY_ACCOUNT_URL` and `PATH` for the process.
#![cfg(unix)]

use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use ade_lib::{
    events::ApprovalPolicy,
    harness::Harness,
    models::{Effort, ModelId},
    sink::Sink,
};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// Answers a prompt in four seconds, and reads nothing for two more: the gap
/// between a turn ending and the message queued behind it opening the next.
const CLAUDE: &str = r#"#!/bin/sh
case "$*" in
  *"--input-format"*) ;;
  *) echo "2.1.340 (Claude Code)"; exit ;;
esac
n=0
while read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  n=$((n+1))
  if [ $n = 1 ]; then sleep 4; else sleep 1; fi
  echo '{"type":"assistant","message":{"model":"m","id":"m'$n'","type":"message","role":"assistant","content":[{"type":"text","text":"answer '$n'"}],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":1,"output_tokens":1}},"parent_tool_use_id":null,"session_id":"s"}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"answer '$n'","session_id":"s"}'
  sleep 2
done
"#;

static ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    let root = std::env::temp_dir().join(format!("dray-mcp-{}", std::process::id()));
    for dir in ["bin", "home", "project"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let claude = root.join("bin/claude");
    std::fs::write(&claude, CLAUDE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("DRAY_HOME", root.join("home"));
    std::env::set_var("PATH", format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap()));
    root
});

const ID: &str = "0193d1a0-0000-7000-8000-000000002452";

async fn send(prompt: &str, new: bool) {
    let cwd = ROOT.join("project").to_string_lossy().into_owned();
    ade_lib::session::manager()
        .send_msg(
            ID, prompt, &[], &[], Harness::ClaudeCode, ModelId::new("haiku"), None::<Effort>,
            ApprovalPolicy::default(), false, &cwd, None, false, None, None, new, None, false,
            Some("title"), None, None, None, &Sink::new(|_, _| {}),
        )
        .await
        .unwrap_or_else(|e| panic!("{e:#}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wait_outlasts_the_message_queued_behind_the_turn() {
    LazyLock::force(&ROOT);
    send("first", true).await;
    // Longer than a pipe holds, so its write waits for the child to read.
    send(&"x".repeat(200_000), false).await;
    let wait = ade_lib::mcp::for_machine("wait_for_session".into(), json!({ "session_id": ID }), Sink::new(|_, _| {}));
    let answer = wait.await.unwrap();
    ade_lib::session::manager().stop_all().await;
    assert_eq!((&answer["reply"], &answer["timed_out"]), (&json!("answer 2"), &json!(false)));
}

static TICKETS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The site. It approves a code at once, and takes longer over a ticket for
/// the credential that code replaces, then refuses it.
async fn site(mut stream: TcpStream) {
    let (mut asked, mut buf) = (Vec::new(), [0; 4096]);
    while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf).await {
            Ok(n) if n > 0 => asked.extend(&buf[..n]),
            _ => return,
        }
    }
    let asked = String::from_utf8_lossy(&asked).to_lowercase();
    let org = json!({ "id": "o1", "name": "Home", "slug": "home" });
    let (status, body) = match asked.split_whitespace().nth(1).unwrap_or_default() {
        "/api/link" => (200, json!({ "verificationUriComplete": "u", "verificationUri": "u", "userCode": "AB", "deviceCode": "d", "interval": 1 })),
        "/api/link/token" => (200, json!({ "token": "new", "server": { "id": "s1", "name": "Mac" }, "org": org })),
        "/api/mcp/ticket" => {
            let old = asked.contains("bearer old");
            TICKETS.lock().unwrap().push(if old { "old" } else { "new" }.into());
            if old {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            (401, Value::Null)
        }
        _ => (200, json!({ "server": { "id": "s1", "name": "Mac" }, "org": org })),
    };
    let body = body.to_string();
    let head = format!("HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
    let _ = stream.write_all((head + &body).as_bytes()).await;
}

fn tickets() -> Vec<String> {
    TICKETS.lock().unwrap().clone()
}

async fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..100 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{what}: {:?}", tickets());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_linked_again_while_its_line_signs_in_takes_the_new_link() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    std::env::set_var("DRAY_ACCOUNT_URL", &at);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(site(stream));
        }
    });
    let held = json!({ "token": "old", "serverId": "s1", "serverName": "Mac", "org": { "id": "o1", "name": "Home", "slug": "home" }, "site": at });
    std::fs::write(ROOT.join("home/org-link.json"), held.to_string()).unwrap();

    let sink = Sink::new(|_, _| {});
    tokio::spawn(ade_lib::mcp::link::run(sink.clone()));
    until("no first ticket", || !tickets().is_empty()).await;
    ade_lib::org_link::start(sink).await.unwrap();
    until("never asked under the new link", || tickets().last().is_some_and(|t| t == "new")).await;
}
