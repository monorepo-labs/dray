//! A bot's task on another machine asking for a secret, answered in the bot's
//! chat while the server is still reading that machine's asks (#2415). Its own
//! test binary, since it moves `DRAY_HOME` for the whole process. The task's
//! machine is a stand-in answering the two calls this path makes.

use ade_lib::events::{AgentEvent, AgentEventPayload};
use ade_lib::{machines, remote_reports, secrets, sink::Sink, store};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Message;

const CHAT: &str = "0193d1a0-0000-7000-8000-000000002415";
const TASK: &str = "0193d1a0-0000-7000-8000-000000002416";

/// The task's machine: its open asks, what it was sent, and a read it can
/// hold between listing the asks and answering.
#[derive(Default)]
struct TaskMachine {
    asks: Mutex<Vec<Value>>,
    delivered: Mutex<Vec<Value>>,
    hold: Mutex<bool>,
    reading: Notify,
    release: Notify,
}

impl TaskMachine {
    fn ask(&self, id: &str, name: &str, more: Value) {
        let mut ask = json!({ "requestId": id, "sessionId": TASK, "child": TASK, "title": "Task", "name": name, "reason": "why" });
        ask.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        self.asks.lock().unwrap().push(ask);
    }

    fn close(&self, id: &Value) {
        self.asks.lock().unwrap().retain(|a| &a["requestId"] != id);
    }

    async fn run(&self, cmd: &str, args: Value) -> Value {
        match cmd {
            "parent_reports" => {
                let asks = self.asks.lock().unwrap().clone();
                if std::mem::take(&mut *self.hold.lock().unwrap()) {
                    self.reading.notify_one();
                    self.release.notified().await;
                }
                json!({ "reports": [], "gone": [], "secrets": asks })
            }
            "secret_deliver" | "secret_deliver_many" => {
                let answers = args["answers"].as_array().cloned().unwrap_or_else(|| vec![args.clone()]);
                for answer in answers {
                    self.close(&answer["requestId"]);
                    self.delivered.lock().unwrap().push(answer);
                }
                Value::Null
            }
            other => panic!("the task's machine was asked to {other}"),
        }
    }

    async fn serve(self: Arc<Self>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let machine = self.clone();
                tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                    ws.next().await;
                    let _ = ws.send(Message::text(json!({ "v": ade_lib::serve::PROTOCOL }).to_string())).await;
                    while let Some(Ok(frame)) = ws.next().await {
                        let Message::Text(text) = frame else { continue };
                        let call: Value = serde_json::from_str(&text).unwrap();
                        let ok = machine.run(call["cmd"].as_str().unwrap(), call["args"].clone()).await;
                        let _ = ws.send(Message::text(json!({ "id": call["id"], "ok": ok }).to_string())).await;
                    }
                });
            }
        });
        url
    }
}

/// The open cards in the bot's chat: the task's id for each ask, and the card's own.
fn cards() -> Vec<(String, String)> {
    let of = |e: AgentEvent| match e.payload {
        AgentEventPayload::SecretRequested { request_id, task: Some(t), .. } => Some((t.request_id, request_id)),
        _ => None,
    };
    secrets::open_cards().into_iter().filter_map(of).collect()
}

async fn card(ask: &str) -> String {
    for _ in 0..500 {
        if let Some((_, id)) = cards().into_iter().find(|(a, _)| a == ask) {
            return id;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{ask} drew no card: {:?}", cards());
}

/// Collects from the task's machine, at once and then every ten seconds.
fn collecting() -> tokio::task::JoinHandle<()> {
    tokio::spawn(remote_reports::run(Sink::new(|_, _| {})))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answered_ask_is_not_carded_again_from_an_older_read() {
    let root = std::env::temp_dir().join(format!("dray-relayed-secret-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&root).unwrap();
    std::env::set_var("DRAY_HOME", &root);
    std::env::set_var("DRAY_NO_ANALYTICS", "1");

    let machine = Arc::new(TaskMachine::default());
    let url = machine.clone().serve().await;
    let saved = serde_json::from_value(json!({ "id": "m1", "name": "vps", "url": url })).unwrap();
    machines::save(|_| vec![saved]).await.unwrap();
    std::fs::write(root.join("remote-tasks.json"), json!([{ "machine": "m1", "child": TASK, "parent": CHAT }]).to_string()).unwrap();
    let chat = json!({
        "sessionId": CHAT, "harness": "claude_code", "cwd": root, "projectPath": root, "branch": null, "worktreeName": null,
        "title": "Bot", "status": "idle", "model": "haiku", "effort": null, "permissionMode": "auto",
        "created": "2026-12-23T00:00:00Z", "modified": "2026-12-23T00:00:00Z", "archived": false, "pinned": false,
    });
    store::append_session_index_item(serde_json::from_value(chat).unwrap()).await.unwrap();

    let saved = json!({ "saved": "KEY" });
    let signin = json!({ "url": "https://example.com/device", "signIn": { "service": "Example", "code": "AB-12", "paste": false } });
    // What each card asks for, and how its fields are answered.
    let cases = [
        ("pasted", vec![("KEY", json!({}), json!({ "value": "made-up-value" }))]),
        ("saved", vec![("KEY", saved, json!({ "useSaved": true }))]),
        ("declined", vec![("KEY", json!({}), json!({}))]),
        ("signed in", vec![("EXAMPLE_SIGNIN", signin, json!({ "done": true }))]),
        (
            "two in one card",
            vec![
                ("KEY", json!({ "group": "g" }), json!({ "value": "made-up-value" })),
                ("OTHER", json!({ "group": "g" }), json!({})),
            ],
        ),
    ];
    for (case, asks) in cases {
        let id = |name: &str, nth: &str| format!("{case}: {name} {nth}");
        for (name, ask, _) in &asks {
            machine.ask(&id(name, "first"), name, ask.clone());
        }
        let round = collecting();
        let mut replies = Vec::new();
        for (name, _, reply) in &asks {
            let mut reply = reply.clone();
            reply["requestId"] = json!(card(&id(name, "first")).await);
            replies.push(serde_json::from_value(reply).unwrap());
        }
        round.abort();
        let _ = round.await;

        // Listed after the asks being answered, so its card says they were handled.
        machine.ask(&id("MARK", "first"), "MARK", json!({}));
        *machine.hold.lock().unwrap() = true;
        let round = collecting();
        machine.reading.notified().await;
        secrets::answer_secret_requests(CHAT.into(), replies, None, Sink::new(|_, _| {})).await.unwrap_or_else(|e| panic!("{case}: {e:?}"));
        for (name, ask, _) in &asks {
            machine.ask(&id(name, "second"), name, ask.clone());
        }
        machine.release.notify_one();
        card(&id("MARK", "first")).await;
        let again: Vec<_> = cards().into_iter().filter(|(a, _)| a != &id("MARK", "first")).collect();
        assert!(again.is_empty(), "{case}: an older read drew the answered card again: {again:?}");
        round.abort();
        let _ = round.await;

        // The same names asked again right after are new asks, and draw their cards.
        let round = collecting();
        for (name, ..) in &asks {
            card(&id(name, "second")).await;
        }
        round.abort();
        let _ = round.await;
        assert_eq!(machine.delivered.lock().unwrap().drain(..).count(), asks.len(), "{case}: sent once each");

        machine.asks.lock().unwrap().clear();
        let round = collecting();
        for _ in 0..500 {
            if cards().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(cards().is_empty(), "{case}: cards the task took back stay open");
        round.abort();
        let _ = round.await;
    }
    let _ = std::fs::remove_dir_all(&root);
}
