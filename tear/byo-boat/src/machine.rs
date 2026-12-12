//! Stands in for dray-serve on each task machine: the serve wire's hello,
//! then `list_session_index_items` and `machine_idle`, the two calls this
//! server's `watch` and wake make there. What the machine answers — sessions
//! live or settled, busy or idle so long — is the test's to set, as a task's
//! own life on that machine is outside the code under test.

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Debug, Default)]
pub struct Sessions {
    /// Sessions not settled; each is `in_progress` while `busy`.
    pub live: usize,
    pub settled: usize,
    /// A turn is running.
    pub busy: bool,
    /// Seconds since anything ran, while not busy.
    pub idle_seconds: u64,
}

#[derive(Default)]
struct Inner {
    /// By token, which the hello carries.
    machines: HashMap<String, Sessions>,
    /// (token, command) for every call answered.
    calls: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct StandIn {
    pub url: String,
    inner: Arc<Mutex<Inner>>,
}

impl StandIn {
    pub async fn start() -> StandIn {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let inner = Arc::new(Mutex::new(Inner::default()));
        let served = inner.clone();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                let inner = served.clone();
                tokio::spawn(async move {
                    let _ = serve(inner, stream).await;
                });
            }
        });
        StandIn { url, inner }
    }

    pub fn reset(&self) {
        *self.inner.lock().unwrap() = Inner::default();
    }

    pub fn add(&self, token: &str) {
        self.inner.lock().unwrap().machines.insert(token.to_string(), Sessions::default());
    }

    pub fn edit(&self, token: &str, change: impl FnOnce(&mut Sessions)) {
        if let Some(s) = self.inner.lock().unwrap().machines.get_mut(token) {
            change(s);
        }
    }

    pub fn get(&self, token: &str) -> Sessions {
        self.inner.lock().unwrap().machines.get(token).cloned().unwrap_or_default()
    }

    pub fn calls(&self) -> Vec<(String, String)> {
        self.inner.lock().unwrap().calls.clone()
    }
}

fn row(i: usize, status: &str) -> Value {
    json!({ "sessionId": format!("s{i}"), "status": status, "projectPath": "/home/user/dray/r" })
}

async fn serve(inner: Arc<Mutex<Inner>>, stream: tokio::net::TcpStream) -> Result<(), String> {
    let mut ws = tokio_tungstenite::accept_async(stream).await.map_err(|e| e.to_string())?;
    let hello = loop {
        match ws.next().await {
            Some(Ok(Message::Text(t))) => break serde_json::from_str::<Value>(&t).unwrap_or_default(),
            Some(Ok(_)) => continue,
            _ => return Ok(()),
        }
    };
    let token = hello.get("token").and_then(Value::as_str).unwrap_or_default().to_string();
    if !inner.lock().unwrap().machines.contains_key(&token) {
        let _ = ws.send(Message::text(json!({ "err": "unauthorized" }).to_string())).await;
        return Ok(());
    }
    ws.send(Message::text(json!({ "version": "stand-in", "os": "linux" }).to_string())).await.map_err(|e| e.to_string())?;
    while let Some(Ok(message)) = ws.next().await {
        let Message::Text(text) = message else { continue };
        let frame: Value = serde_json::from_str(&text).unwrap_or_default();
        let id = frame.get("id").cloned().unwrap_or(Value::Null);
        let cmd = frame.get("cmd").and_then(Value::as_str).unwrap_or_default().to_string();
        let answer = {
            let mut inner = inner.lock().unwrap();
            inner.calls.push((token.clone(), cmd.clone()));
            let s = inner.machines.get(&token).cloned().unwrap_or_default();
            match cmd.as_str() {
                "list_session_index_items" => {
                    let archived = frame.pointer("/args/archived").and_then(Value::as_bool).unwrap_or(false);
                    let rows: Vec<Value> = if archived {
                        (0..s.settled).map(|i| row(100 + i, "idle")).collect()
                    } else {
                        (0..s.live).map(|i| row(i, if s.busy { "in_progress" } else { "idle" })).collect()
                    };
                    json!({ "id": id, "ok": rows })
                }
                "machine_idle" => json!({ "id": id, "ok": { "idle": !s.busy, "idleSeconds": if s.busy { 0 } else { s.idle_seconds } } }),
                _ => json!({ "id": id, "err": format!("unknown command {cmd}") }),
            }
        };
        ws.send(Message::text(answer.to_string())).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}
