//! An agent written by hand, for tests of a whole read loop: what the test says
//! arrives on a real child's stdout, and every event the loop sends is kept.

use crate::session::StatusTracker;
use crate::sink::Sink;
use serde_json::Value;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

pub struct Agent {
    stdin: Option<ChildStdin>,
    events: Arc<Mutex<Vec<Value>>>,
    session_id: String,
    _child: Child,
}

impl Agent {
    pub fn new(session_id: &str) -> (Self, ChildStdout) {
        let mut child = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take().unwrap());
        (Self { stdin, events: Default::default(), session_id: session_id.to_string(), _child: child }, stdout)
    }

    pub fn sink(&self) -> Sink {
        let events = self.events.clone();
        Sink::new(move |_, event| events.lock().unwrap().push(event["payload"].clone()))
    }

    /// Writes one line, of whatever bytes.
    pub async fn say(&mut self, line: impl AsRef<[u8]>) {
        let stdin = self.stdin.as_mut().expect("the agent has exited");
        stdin.write_all(line.as_ref()).await.unwrap();
        stdin.write_all(b"\n").await.unwrap();
        stdin.flush().await.unwrap();
    }

    pub fn exit(&mut self) {
        self.stdin = None;
    }

    pub fn sent(&self, kind: &str) -> Vec<Value> {
        self.events.lock().unwrap().iter().filter(|e| e["type"] == kind).cloned().collect()
    }

    /// Waits for `count` events of a kind, and fails saying what came instead.
    pub async fn sends(&self, kind: &str, count: usize) -> Vec<Value> {
        for _ in 0..500 {
            let sent = self.sent(kind);
            if sent.len() >= count {
                return sent;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("wanted {count} {kind}, got {:?}", self.events.lock().unwrap());
    }

    /// Waits for `status` to have no turn running. Its `turn_completed` is sent
    /// first, and closing it comes after some work on the disk.
    pub async fn turn_closes(&self, status: &tokio::sync::Mutex<StatusTracker>) {
        for _ in 0..500 {
            if !status.lock().await.turn_in_flight() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the turn never closed, after {:?}", self.events.lock().unwrap());
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        if let Some(home) = crate::store::home_override() {
            let _ = std::fs::remove_file(home.join("sessions").join(format!("{}.jsonl", self.session_id)));
        }
    }
}
