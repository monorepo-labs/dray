//! This computer's Dray server, as the Mac island and the iOS app reach it:
//! one WebSocket to `dray --serve`, address and token read from `serve-port`
//! and `serve-token` in the home Dray hands over as `DRAY_HOME`. The wire is
//! `serve.rs`'s; see its module comment.

use crate::asks::Ask;
use crate::bots::Bot;
use crate::transcript::{self, Queued};
use futures::channel::oneshot;
use polling::{Event, Events, Poller};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;
use tungstenite::{Message, WebSocket};

/// `serve.rs`'s `PROTOCOL`. The server refuses any other.
const PROTOCOL: u32 = 1;

/// One session as the index lists it: the fields the island reads, each
/// lenient, so a renamed one shows up as a missing value and not a dead socket.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub session_id: String,
    pub title: String,
    pub project_path: String,
    pub status: String,
    pub modified: String,
    pub hidden: Option<bool>,
    pub archived: Option<bool>,
    /// Set aside by the reader: started, not wanted now. Out of the switcher.
    pub aside: Option<bool>,
    // What a reply is sent with: the session's own settings, read fresh.
    pub harness: String,
    pub model: String,
    pub effort: Option<String>,
    pub permission_mode: String,
    pub fast: Option<bool>,
    pub cwd: String,
    /// A bot task's one line to the reader, written by its bot.
    pub need: Option<Need>,
    /// Its worktree, or that it had one: a draft saved from it asks for one too.
    pub worktree_name: Option<String>,
    pub worktree_removed: Option<bool>,
    /// Who a task reports to: its parent session, a bot that adopted it, or
    /// the routine that ran it. Any of them means its words are not the reader's.
    pub parent_session_id: Option<String>,
    pub adopted_by: Option<String>,
    pub routine_run: Option<String>,
}

/// A bot task's need: drawn only while written after the task last moved.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Need {
    pub text: String,
    pub at: String,
}

impl Session {
    /// A task a bot started, any session started by another, or a bot's
    /// routine run: what it says goes to whoever started it, never the reader.
    pub fn reports_to_bot(&self) -> bool {
        self.hidden == Some(true)
            || self.routine_run.is_some()
            || self.adopted_by.is_some()
            || self.parent_session_id.as_deref().is_some_and(|p| !p.is_empty() && p != self.session_id)
    }

    pub fn project(&self) -> &str {
        Path::new(&self.project_path).file_name().and_then(|n| n.to_str()).unwrap_or("")
    }
}

#[derive(Debug)]
pub enum Update {
    /// No server to reach: Dray has not started one, or it is restarting.
    Unreachable,
    /// The server turned the hello away, with its own sentence.
    Refused(String),
    Sessions(Vec<Session>),
    /// One session's entry, new or changed.
    Session(Session),
    Status { session_id: String, status: String, modified: Option<String> },
    Title { session_id: String, title: String },
    /// The cards waiting, background tasks running and prompts held, as the server holds
    /// them on every connect.
    Live { asks: Vec<Ask>, tasks: HashMap<String, usize>, queued: Vec<(String, Vec<Queued>)> },
    Asked(Ask),
    Decided { session_id: String, request_id: String },
    Tasks { session_id: String, count: usize },
    /// This computer's bots, as `list_bots` answers.
    Bots(Vec<Bot>),
    /// A bot was made, renamed or removed: read the list again.
    BotsChanged,
    /// A main-thread turn's milestone, which voice and bubbles follow.
    Turn { session_id: String, turn: Turn },
    /// One event of a session whose transcript is held.
    Logged { session_id: String, event: transcript::Event },
    /// The prompts a session holds until its turn reaches a boundary.
    Queue(String, Vec<Queued>),
}

/// What a reply's bubble and voice are made from: the prompt that opened a
/// turn, the newest words, and its end.
#[derive(Debug)]
pub enum Turn {
    /// `typed` is a prompt the reader wrote, here or anywhere: neither a
    /// kickoff Dray sent nor one relayed from another session.
    Prompt { kickoff: bool, typed: bool },
    Text(String),
    Ended { failed: bool, final_text: Option<String> },
}

/// What a call answers: the `ok` value, or the server's own sentence.
pub type Reply = Result<Value, String>;

enum Outbound {
    List,
    Bots,
    Call(String, Value, oneshot::Sender<Reply>),
}

/// The home Dray's server lives in: `DRAY_HOME` as the app hands it over, or
/// a release's `~/.dray`.
fn home() -> Option<PathBuf> {
    std::env::var_os("DRAY_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join(".dray")))
}

/// Read at every connect, since a restarted server listens on a fresh port.
/// `serve-port`'s first line is the port; later lines are the server's own.
fn address() -> Option<(String, String)> {
    let home = home()?;
    let port = std::fs::read_to_string(home.join("serve-port")).ok()?;
    let port = port.lines().next()?.trim().to_string();
    let token = std::fs::read_to_string(home.join("serve-token")).ok()?.trim().to_string();
    (!port.is_empty() && !token.is_empty()).then(|| (format!("ws://127.0.0.1:{port}"), token))
}

/// Hands calls to the connection thread.
pub struct Server {
    asks: Sender<Outbound>,
    /// Wakes the thread off the socket it waits on, so a call goes out at once.
    bell: Arc<Poller>,
    followed: Followed,
}

/// Sessions whose transcript is held, the only ones whose every event crosses to the panel.
type Followed = Arc<Mutex<HashSet<String>>>;

impl Server {
    /// Hands over each event a session logs from here on.
    pub fn follow(&self, session_id: &str) {
        self.followed.lock().expect("never poisoned").insert(session_id.into());
    }

    /// Stops, for every session but the ones still held.
    pub fn unfollow(&self, held: impl Fn(&str) -> bool) {
        self.followed.lock().expect("never poisoned").retain(|id| held(id));
    }

    fn ask(&self, ask: Outbound) {
        let _ = self.asks.send(ask);
        // After the send. Rung before the thread waits, it still ends that wait.
        let _ = self.bell.notify();
    }

    /// The index changes without telling other clients — the sidebar's own
    /// settle and delete emit nothing — so the panel asks again on each open.
    pub fn relist(&self) {
        self.ask(Outbound::List);
    }

    /// Reads the bots again, which name and draw their chats.
    pub fn list_bots(&self) {
        self.ask(Outbound::Bots);
    }

    /// One command, answered once the server replies. With no connection up
    /// it answers at once, so a click never waits on a socket that is down.
    pub fn call(&self, cmd: &str, args: Value) -> oneshot::Receiver<Reply> {
        let (tx, rx) = oneshot::channel();
        self.ask(Outbound::Call(cmd.to_string(), args, tx));
        rx
    }
}

/// Keeps a connection up for the island's life on a thread of its own,
/// calling `on_update` from that thread.
pub fn run(on_update: impl Fn(Update) + Send + 'static) -> Server {
    let (sender, asks) = std::sync::mpsc::channel();
    let bell = Arc::new(Poller::new().expect("a poller"));
    let waiter = bell.clone();
    let followed = Followed::default();
    let follows = followed.clone();
    std::thread::Builder::new()
        .name("island-server".into())
        .spawn(move || {
            loop {
                // A call made while no socket is up is refused now, not held:
                // a held answer could land on a card the reader already left.
                while let Ok(ask) = asks.try_recv() {
                    if let Outbound::Call(_, _, reply) = ask {
                        let _ = reply.send(Err("Dray's server isn't reachable.".into()));
                    }
                }
                let wait = match connect(&on_update, &asks, &waiter, &follows) {
                    Ok(()) => Duration::from_secs(1),
                    Err(Gone::Refused(why)) => {
                        on_update(Update::Refused(why));
                        // A refused token is fixed by Dray writing a new one,
                        // which the next read picks up; no need to hammer.
                        Duration::from_secs(5)
                    }
                    Err(Gone::Unreachable) => {
                        on_update(Update::Unreachable);
                        Duration::from_secs(2)
                    }
                };
                std::thread::sleep(wait);
            }
        })
        .expect("server thread");
    Server { asks: sender, bell, followed }
}

enum Gone {
    Unreachable,
    Refused(String),
}

/// One connection, from hello to the socket dropping.
fn connect(on_update: &impl Fn(Update), asks: &Receiver<Outbound>, bell: &Poller, followed: &Followed) -> Result<(), Gone> {
    let (url, token) = address().ok_or(Gone::Unreachable)?;
    let stream = TcpStream::connect(url.trim_start_matches("ws://")).map_err(|_| Gone::Unreachable)?;
    let (mut socket, _) = tungstenite::client(url.as_str(), stream).map_err(|_| Gone::Unreachable)?;
    // `client` is what the server counts the island's use by, and is what
    // `island_links` answers to. `deltas`: no streamed words, it draws none.
    let hello = json!({ "v": PROTOCOL, "token": token, "client": "island", "deltas": false });
    socket.send(Message::text(hello.to_string())).map_err(|_| Gone::Unreachable)?;
    let welcome = next_json(&mut socket).ok_or(Gone::Unreachable)?;
    if let Some(err) = welcome.get("err").and_then(Value::as_str) {
        return Err(Gone::Refused(err.to_string()));
    }
    // Only after the handshake, which a read that would block fails.
    socket.get_ref().set_nonblocking(true).map_err(|_| Gone::Unreachable)?;
    // SAFETY: deleted below, before the socket goes.
    unsafe { bell.add(socket.get_ref(), Event::none(0)) }.map_err(|_| Gone::Unreachable)?;
    talk(on_update, asks, bell, followed, &mut socket);
    let _ = bell.delete(socket.get_ref());
    Ok(())
}

/// Answers and asks over one connection, until its socket drops.
fn talk(on_update: &impl Fn(Update), asks: &Receiver<Outbound>, bell: &Poller, followed: &Followed, socket: &mut WebSocket<TcpStream>) {
    let mut events = Events::new();
    let mut calls = Calls::default();
    if !calls.send(socket, Outbound::List) || !calls.send(socket, Outbound::Bots) {
        return;
    }
    loop {
        // Every pass, not only after a quiet read: a server streaming at us
        // never lets the socket go quiet, and an answer held back would
        // leave its agent blocked.
        if !send_waiting(socket, &mut calls, asks) {
            break;
        }
        let Some(all_out) = written(socket.flush()) else { break };
        match socket.read() {
            Ok(Message::Text(text)) => {
                let Ok(frame) = serde_json::from_str::<Value>(&text) else { continue };
                if let Some(id) = frame.get("id").and_then(Value::as_u64) {
                    if let Some(update) = calls.answer(id, frame) {
                        on_update(update);
                    }
                } else {
                    if let Some(update) = logged(&frame, followed) {
                        on_update(update);
                    }
                    if let Some(update) = read(frame) {
                        on_update(update);
                    }
                }
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            // Nothing left to read: wait for the server or a call, whichever
            // comes first, or for room to finish a write. tungstenite keeps a
            // half-read frame buffered, so one cut here resumes where it left off.
            Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                events.clear();
                let waited = bell.modify(socket.get_ref(), Event::new(0, true, !all_out)).and_then(|_| bell.wait(&mut events, None));
                if waited.is_err_and(|e| e.kind() != ErrorKind::Interrupted) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    // Whatever was waiting on this socket learns it went.
    for (_, reply) in calls.waiting.drain() {
        let _ = reply.send(Err("The connection to Dray's server dropped.".into()));
    }
}

/// Whether a write is all out, or `None` once the socket has gone. One a full
/// socket cut short is held by tungstenite, and the next flush carries on.
fn written(result: tungstenite::Result<()>) -> Option<bool> {
    match result {
        Ok(()) => Some(true),
        Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Some(false),
        Err(_) => None,
    }
}

/// Sends whatever the island has asked for since the last pass; `false`
/// once the socket has gone.
fn send_waiting(socket: &mut WebSocket<TcpStream>, calls: &mut Calls, asks: &Receiver<Outbound>) -> bool {
    let mut listed = false;
    while let Ok(ask) = asks.try_recv() {
        // A burst of relists is one list.
        if matches!(ask, Outbound::List) && std::mem::replace(&mut listed, true) {
            continue;
        }
        if !calls.send(socket, ask) {
            return false;
        }
    }
    true
}

/// Calls sent on one connection and not yet answered.
#[derive(Default)]
struct Calls {
    next: u64,
    lists: Vec<u64>,
    bots: Vec<u64>,
    waiting: HashMap<u64, oneshot::Sender<Reply>>,
}

impl Calls {
    /// `false` once the socket has gone.
    fn send(&mut self, socket: &mut WebSocket<TcpStream>, ask: Outbound) -> bool {
        self.next += 1;
        let id = self.next;
        let frame = match ask {
            Outbound::List => {
                self.lists.push(id);
                json!({ "id": id, "cmd": "list_session_index_items", "args": { "archived": false } })
            }
            Outbound::Bots => {
                self.bots.push(id);
                json!({ "id": id, "cmd": "list_bots", "args": {} })
            }
            Outbound::Call(cmd, args, reply) => {
                self.waiting.insert(id, reply);
                json!({ "id": id, "cmd": cmd, "args": args })
            }
        };
        written(socket.write(Message::text(frame.to_string()))).is_some()
    }

    fn answer(&mut self, id: u64, mut frame: Value) -> Option<Update> {
        if let Some(at) = self.lists.iter().position(|l| *l == id) {
            self.lists.remove(at);
            return serde_json::from_value(frame.get_mut("ok")?.take()).ok().map(Update::Sessions);
        }
        if let Some(at) = self.bots.iter().position(|b| *b == id) {
            self.bots.remove(at);
            return serde_json::from_value(frame.get_mut("ok")?.take()).ok().map(Update::Bots);
        }
        let reply = self.waiting.remove(&id)?;
        let answer = match frame.get_mut("err") {
            Some(err) => Err(err.as_str().map(str::to_string).unwrap_or_else(|| err.to_string())),
            None => Ok(frame.get_mut("ok").map(Value::take).unwrap_or(Value::Null)),
        };
        let _ = reply.send(answer);
        None
    }
}

/// The next text frame as JSON, skipping pings and anything unparseable.
/// `None` once the socket has closed.
fn next_json(socket: &mut WebSocket<TcpStream>) -> Option<Value> {
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => match serde_json::from_str(&text) {
                Ok(value) => return Some(value),
                Err(_) => continue,
            },
            Ok(Message::Close(_)) | Err(_) => return None,
            Ok(_) => continue,
        }
    }
}

/// An event of a session whose transcript is held, cut down to what a turn draws.
fn logged(frame: &Value, followed: &Followed) -> Option<Update> {
    let payload = frame.get("payload").filter(|_| frame["event"] == "agent_event")?;
    let session_id = payload.get("sessionId")?.as_str()?;
    if !followed.lock().expect("never poisoned").contains(session_id) {
        return None;
    }
    Some(Update::Logged { session_id: session_id.into(), event: transcript::event(payload)? })
}

/// What one event means to the island; most mean nothing yet.
fn read(mut frame: Value) -> Option<Update> {
    let name = frame.get("event")?.as_str()?.to_string();
    let payload = frame.get_mut("payload")?.take();
    let text = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_string);
    match name.as_str() {
        "session_created" | "session_changed" => serde_json::from_value(payload).ok().map(Update::Session),
        "session_status" => Some(Update::Status {
            session_id: text("sessionId")?,
            status: text("status")?,
            modified: text("modified"),
        }),
        "session_title" => Some(Update::Title { session_id: text("sessionId")?, title: text("title")? }),
        "agent_event" => agent_event(&payload),
        "bots_changed" => Some(Update::BotsChanged),
        "queue_changed" => transcript::queued(&payload).map(|(id, held)| Update::Queue(id, held)),
        "live_state" => {
            let list = |key: &str| payload.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
            let asks = list("asks").iter().filter_map(Ask::from_event).collect();
            let tasks = list("tasks")
                .iter()
                .filter_map(|e| match agent_event(e)? {
                    Update::Tasks { session_id, count } => Some((session_id, count)),
                    _ => None,
                })
                .collect();
            let queued = list("queued").iter().filter_map(transcript::queued).collect();
            Some(Update::Live { asks, tasks, queued })
        }
        _ => None,
    }
}

/// The few agent events the island reads: asks coming and going, and
/// background tasks, which keep a finished turn's asks answerable.
fn agent_event(event: &Value) -> Option<Update> {
    let payload = event.get("payload")?;
    let session_id = event.get("sessionId")?.as_str()?.to_string();
    match payload.get("type")?.as_str()? {
        "permission_requested" | "questions_asked" => Ask::from_event(event).map(Update::Asked),
        "permission_decided" => Some(Update::Decided {
            session_id,
            request_id: payload.get("requestId")?.as_str()?.to_string(),
        }),
        "background_tasks_changed" => Some(Update::Tasks {
            session_id,
            count: payload.get("tasks").and_then(Value::as_array).map_or(0, Vec::len),
        }),
        kind => {
            // A subagent's words are its own, never the turn's reply.
            if event.get("subagent").is_some_and(|s| !s.is_null()) {
                return None;
            }
            let turn = match kind {
                "user_message" => {
                    let kickoff = payload.get("kickoff").and_then(Value::as_bool).unwrap_or(false);
                    let relayed = payload.get("from").is_some_and(|f| !f.is_null());
                    Turn::Prompt { kickoff, typed: !kickoff && !relayed }
                }
                "assistant_text" => Turn::Text(payload.get("text")?.as_str()?.to_string()),
                "turn_completed" => Turn::Ended {
                    failed: payload.get("status").and_then(Value::as_str) == Some("error"),
                    final_text: payload.get("finalText").and_then(Value::as_str).map(str::to_string),
                },
                _ => return None,
            };
            Some(Update::Turn { session_id, turn })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    /// Calls while the socket is quiet, against a server that answers `reply` to each.
    fn rounds(args: Value, reply: Value, slow: Duration) -> Vec<Duration> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let answer = reply.clone();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            while let Ok(Message::Text(text)) = socket.read() {
                std::thread::sleep(slow);
                let id = serde_json::from_str::<Value>(&text).unwrap()["id"].clone();
                let _ = socket.send(Message::text(json!({ "id": id, "ok": answer }).to_string()));
            }
        });
        let (asks, waiting) = std::sync::mpsc::channel();
        let bell = Arc::new(Poller::new().unwrap());
        let server = Server { asks, bell: bell.clone(), followed: Followed::default() };
        std::thread::spawn(move || {
            let (mut socket, _) = tungstenite::client(format!("ws://{address}"), TcpStream::connect(address).unwrap()).unwrap();
            socket.get_ref().set_nonblocking(true).unwrap();
            // SAFETY: deleted below, before the socket goes.
            unsafe { bell.add(socket.get_ref(), Event::none(0)) }.unwrap();
            talk(&|_| {}, &waiting, &bell, &Followed::default(), &mut socket);
            let _ = bell.delete(socket.get_ref());
        });
        let took = (0..5).map(|_| {
            std::thread::sleep(Duration::from_millis(60));
            let since = Instant::now();
            let answer = futures::executor::block_on(server.call("ping", args.clone())).unwrap().unwrap();
            assert_eq!(answer, reply);
            since.elapsed()
        });
        took.collect()
    }

    #[test]
    fn a_call_on_a_quiet_socket_goes_at_once() {
        let mut took = rounds(json!({}), json!("pong"), Duration::ZERO);
        took.sort();
        // The median, since a busy machine may stall one. The old wait was up to 200ms.
        assert!(took[2] < Duration::from_millis(50), "{took:?}");
    }

    #[test]
    fn frames_too_big_for_one_read_or_write_arrive_whole() {
        let big = json!("x".repeat(6 << 20));
        rounds(json!({ "text": big }), big, Duration::from_millis(20));
    }
}
