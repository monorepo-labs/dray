//! Calls through real lines to made-up servers, on a paused clock.

use dray_mcp::wire::Tell;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{Error, Message};

use super::*;
use crate::health::Health;

/// Both ends of a socket, with no socket.
struct Pipe {
    out: Option<mpsc::UnboundedSender<Message>>,
    read: mpsc::UnboundedReceiver<Message>,
}

fn pipe() -> (Pipe, Pipe) {
    let (a, b) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
    (Pipe { out: Some(a.0), read: b.1 }, Pipe { out: Some(b.0), read: a.1 })
}

impl Stream for Pipe {
    type Item = Result<Message, Error>;
    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
        self.read.poll_recv(cx).map(|m| m.map(Ok))
    }
}

impl Sink<Message> for Pipe {
    type Error = Error;
    fn poll_ready(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Error>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn start_send(self: std::pin::Pin<&mut Self>, item: Message) -> Result<(), Error> {
        self.out.as_ref().and_then(|out| out.send(item).ok()).ok_or(Error::ConnectionClosed)
    }
    fn poll_flush(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Error>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn poll_close(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Error>> {
        self.out = None;
        std::task::Poll::Ready(Ok(()))
    }
}

type Says = fn(&Ask) -> Option<Reply>;

/// A server on the line that answers what `says` does, or hangs up on `None`.
async fn server(lines: &Arc<Lines>, id: &str, says: Says) -> tokio::task::JoinHandle<()> {
    let (ours, mut theirs) = pipe();
    let (lines, id) = (lines.clone(), id.to_string());
    let on = lines.clone();
    let holding = id.clone();
    tokio::spawn(async move { on.hold(holding, i64::MAX, ours, Arc::default(), |_| async { None }).await });
    let task = tokio::spawn(async move {
        let mut ping = tokio::time::interval(dray_mcp::wire::HEARTBEAT);
        loop {
            tokio::select! {
                _ = ping.tick() => { let _ = theirs.send(Message::Ping(Default::default())).await; }
                message = theirs.next() => {
                    let Some(Ok(message)) = message else { return };
                    let Message::Text(text) = message else { continue };
                    let ask: Ask = serde_json::from_str(&text).unwrap();
                    let (Ask::Call { id, .. } | Ask::Find { id, .. }) = &ask;
                    let Some(reply) = says(&ask) else { return };
                    let tell = serde_json::to_string(&Tell::Answer { id: *id, reply }).unwrap();
                    let _ = theirs.send(Message::Text(tell.into())).await;
                }
            }
        }
    });
    assert!(lines.wait_for(&id, Duration::from_secs(1)).await);
    task
}

struct World {
    lines: Arc<Lines>,
    found: Found,
    health: Health,
}

impl World {
    fn new() -> World {
        World { lines: Arc::default(), found: Found::default(), health: Health::default() }
    }

    fn of(&self, servers: &[(&str, &str, &str)], access: &str) -> Everywhere<'_> {
        let servers: Vec<Value> = servers
            .iter()
            .map(|(id, name, org)| json!({ "id": id, "name": name, "org": org, "seenAt": null, "permit": format!("permit-{id}") }))
            .collect();
        let session = serde_json::from_value(json!({ "access": access, "servers": servers, "permitFor": 60 })).unwrap();
        Everywhere { session: Arc::new(session), lines: &self.lines, found: &self.found, health: &self.health, site: "https://site", on: Default::default() }
    }
}

const TWO: [(&str, &str, &str); 2] = [("s1", "Mac", "Home"), ("s2", "Box", "Work")];

/// A server with one session, one project of its own and one both have.
fn mac(ask: &Ask) -> Option<Reply> {
    Some(holds(ask, "s1", "a1", "app"))
}

fn linux(ask: &Ask) -> Option<Reply> {
    Some(holds(ask, "s2", "b1", "api"))
}

fn holds(ask: &Ask, id: &str, session: &str, project: &str) -> Reply {
    match ask {
        Ask::Find { permit, what, .. } => {
            assert_eq!(permit, &format!("permit-{id}"), "each server is shown its own permit alone");
            let here = match what {
                What::Session(s) => s == session,
                What::Project(p) => p == project || p == "shared",
                What::Bot(b) => b == "Ops",
                What::Machine(_) => false,
            };
            let on = match what {
                What::Machine(m) if m == "vps" && id == "s2" => vec!["vps".into()],
                _ => vec![],
            };
            Reply::Found { here, on }
        }
        Ask::Call { permit, tool, args, .. } => {
            assert_eq!(permit, &format!("permit-{id}"));
            let at = if id == "s1" { "2026-01-01T12:00:00Z" } else { "2026-01-01T13:30:00+02:00" };
            match tool.as_str() {
                "list_sessions" => Reply::Ok(json!({ "sessions": [{ "session_id": session, "modified": at }] })),
                "list_machines" if id == "s2" => Reply::Ok(json!({ "servers": [{ "name": "vps", "on": true }, { "name": "Mac", "on": true }] })),
                "list_machines" => Reply::Ok(json!({ "servers": [] })),
                "list_drafts" => Reply::UnknownTool,
                "list_plugins" => Reply::Ok(json!({ "data": { "name": args["name"], "installed": id == "s1" } })),
                "stop_session" => Reply::Failed("no turn is running".into()),
                "start_session" => Reply::Ok(json!({ "machine": null, "got": args })),
                _ => Reply::Ok(json!({ "tool": tool, "got": args })),
            }
        }
    }
}

async fn call(at: &Everywhere<'_>, name: &str, args: Value) -> Result<Value, String> {
    let said = at.call(&json!({ "name": name, "arguments": args })).await.expect("a known tool");
    match said["isError"] == true {
        true => Err(said["content"][0]["text"].as_str().unwrap().into()),
        false => Ok(said["structuredContent"].clone()),
    }
}

#[tokio::test(start_paused = true)]
async fn a_call_goes_to_the_server_it_is_about() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    let at = world.of(&TWO, "full");
    assert_eq!(call(&at, "read_session", json!({ "session_id": "b1" })).await.unwrap()["machine"], "Box");
    assert_eq!(call(&at, "start_session", json!({ "prompt": "x", "project": "app" })).await.unwrap()["machine"], "Mac");
    let named = call(&at, "start_session", json!({ "prompt": "x", "machine": "box" })).await.unwrap();
    assert_eq!(named["machine"], "Box");
    assert_eq!(named["got"], json!({ "prompt": "x" }), "the server isn't told its own name");
    // One it reaches, said in full or by itself.
    for machine in ["Box/vps", "vps"] {
        let through = call(&at, "read_bot", json!({ "bot": "Ops", "machine": machine })).await.unwrap();
        assert_eq!((through["machine"].as_str(), through["got"]["machine"].as_str()), (Some("Box/vps"), Some("vps")));
    }
    // A failure says whose it is.
    assert_eq!(call(&at, "stop_session", json!({ "session_id": "a1" })).await.unwrap_err(), "Mac: no turn is running");
}

#[tokio::test(start_paused = true)]
async fn two_that_fit_are_asked_about_never_guessed() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    let at = world.of(&TWO, "full");
    for args in [json!({ "prompt": "x" }), json!({ "prompt": "x", "project": "shared" }), json!({ "prompt": "x", "no_project": true })] {
        assert_eq!(call(&at, "start_session", args).await.unwrap_err(), "Which server: Mac, Box? Ask your user if they haven't said, then pass it as machine.");
    }
    assert!(call(&at, "send_to_bot", json!({ "bot": "ops", "message": "x" })).await.is_err());
    assert!(call(&at, "send_to_bot", json!({ "bot": "Ops", "message": "x" })).await.unwrap_err().starts_with("Which server: "));
    assert!(call(&at, "start_session", json!({ "prompt": "x", "machine": "boat" })).await.unwrap_err().contains("Mac/boat"));
    assert!(call(&at, "read_session", json!({ "session_id": "nope" })).await.unwrap_err().starts_with("There is no session nope"));
}

#[tokio::test(start_paused = true)]
async fn servers_with_one_name_are_told_apart_by_org() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    let at = world.of(&[("s1", "Mac", "Home"), ("s2", "Mac", "Work")], "full");
    let why = call(&at, "list_projects", json!({ "machine": "Mac" })).await.unwrap_err();
    assert_eq!(why, "More than one server is called Mac. Pass one of: Mac (Home), Mac (Work).");
    assert_eq!(call(&at, "read_bot", json!({ "bot": "Ops", "machine": "Mac (Work)" })).await.unwrap()["machine"], "Mac (Work)");
    let same = world.of(&[("s1aaaaaaa", "Mac", "Home"), ("s2bbbbbbb", "Mac", "Home")], "full");
    assert_eq!(same.label(&same.session.servers[1]), "Mac (Home, s2bbbb)");
}

#[tokio::test(start_paused = true)]
async fn a_list_joins_every_server_newest_first() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    let at = world.of(&TWO, "full");
    let all = call(&at, "list_sessions", json!({})).await.unwrap();
    // 13:30+02:00 is before 12:00Z, whatever the text says.
    let rows: Vec<_> = all["sessions"].as_array().unwrap().iter().map(|s| (s["session_id"].as_str().unwrap(), s["machine"].as_str().unwrap())).collect();
    assert_eq!(rows, [("a1", "Mac"), ("b1", "Box")]);
    assert_eq!(call(&at, "list_sessions", json!({ "limit": 1 })).await.unwrap()["sessions"].as_array().unwrap().len(), 1);
    // A project one server has is asked of that one alone.
    assert_eq!(call(&at, "list_sessions", json!({ "project": "api" })).await.unwrap()["machine"], "Box");
    // One thing looked up by name, as every server has it.
    let plugin = call(&at, "list_plugins", json!({ "name": "cubicle" })).await.unwrap();
    let found: Vec<_> = plugin["data"].as_array().unwrap().iter().map(|p| (p["machine"].as_str().unwrap(), p["installed"] == true)).collect();
    assert_eq!(found, [("Mac", true), ("Box", false)]);
    let old = call(&at, "list_drafts", json!({})).await.unwrap_err();
    assert!(old.contains("Dray on Mac is too old for list_drafts. Update it there."), "{old}");
}

#[tokio::test(start_paused = true)]
async fn an_offline_server_is_waited_for_then_named() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    let gone = server(&world.lines, "s2", linux).await;
    let at = world.of(&TWO, "full");
    call(&at, "read_session", json!({ "session_id": "b1" })).await.unwrap();
    gone.abort();
    while world.lines.online("s2") {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let began = tokio::time::Instant::now();
    let why = call(&at, "send_message", json!({ "session_id": "b1", "message": "x" })).await.unwrap_err();
    assert_eq!(why, "Box is offline, last seen just now. Nothing was sent.");
    assert_eq!(began.elapsed().as_secs(), 10);
    // A list doesn't wait: it gives what it has.
    let all = call(&at, "list_sessions", json!({})).await.unwrap();
    assert_eq!(all["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(all["unreachable"], json!(["Box is offline, last seen just now."]));
    // Not found among those up, with one down: it may be there.
    let why = call(&at, "read_session", json!({ "session_id": "b2" })).await.unwrap_err();
    assert_eq!(why, "No server that answered has session b2. Box is offline, last seen just now. Nothing was sent.");
    let machines = call(&at, "list_machines", json!({})).await.unwrap();
    assert_eq!(machines["machines"][1], json!({ "name": "Box", "organization": "Work", "online": false, "last_seen": "just now" }));

    // Back within the wait, as after a restart, the call just works.
    let lines = world.lines.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        server(&lines, "s2", linux).await;
    });
    assert_eq!(call(&at, "read_session", json!({ "session_id": "b1" })).await.unwrap()["machine"], "Box");
    assert_eq!(world.health.take().unwrap(), "offline=1");
}

#[tokio::test(start_paused = true)]
async fn a_line_lost_midway_never_claims_nothing_happened() {
    let world = World::new();
    server(&world.lines, "s1", |_| None).await;
    let at = world.of(&[TWO[0]], "full");
    let why = call(&at, "start_session", json!({ "prompt": "x" })).await.unwrap_err();
    assert!(why.contains("This may have gone through: check before trying again."), "{why}");
    server(&world.lines, "s1", |_| None).await;
    let why = call(&at, "list_projects", json!({})).await.unwrap_err();
    assert!(why.ends_with("Try again."), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_call_nobody_answers_ends_before_the_client_gives_up() {
    let world = World::new();
    // Alive, and silent about the call.
    let (ours, mut theirs) = pipe();
    let lines = world.lines.clone();
    tokio::spawn(async move { lines.hold("s1".into(), i64::MAX, ours, Arc::default(), |_| async { None }).await });
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = theirs.send(Message::Ping(Default::default())).await;
        }
    });
    let at = world.of(&[TWO[0]], "full");
    let began = tokio::time::Instant::now();
    assert!(call(&at, "read_session", json!({ "session_id": "a1" })).await.is_err());
    assert_eq!(began.elapsed().as_secs(), 90);
}

#[tokio::test(start_paused = true)]
async fn a_server_slow_to_look_is_never_called_offline() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    // Alive, and still looking.
    let (ours, mut theirs) = pipe();
    let lines = world.lines.clone();
    tokio::spawn(async move { lines.hold("s2".into(), i64::MAX, ours, Arc::default(), |_| async { None }).await });
    assert!(world.lines.wait_for("s2", Duration::from_secs(1)).await);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = theirs.send(Message::Ping(Default::default())).await;
        }
    });
    let why = call(&world.of(&TWO, "full"), "send_message", json!({ "session_id": "b1", "message": "x" })).await.unwrap_err();
    assert_eq!(why, "No server that answered has session b1. Box did not answer in time. Nothing was sent.");
}

#[tokio::test(start_paused = true)]
async fn read_only_sees_and_calls_no_change() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    let at = world.of(&TWO, "read");
    assert!(at.list().iter().all(|t| t["name"] != "start_session"));
    assert!(call(&at, "start_session", json!({ "prompt": "x" })).await.unwrap_err().contains("read-only"));
    assert!(at.call(&json!({ "name": "no_such_tool" })).await.is_none());
    // Nor the machines a server reaches.
    assert!(call(&at, "list_machines", json!({})).await.unwrap()["machines"][1].get("reaches").is_none());
    let full = call(&world.of(&TWO, "full"), "list_machines", json!({})).await.unwrap();
    assert_eq!(full["machines"][1]["reaches"], json!([{ "name": "Box/vps", "on": true }]), "a linked one is listed once");
}

#[tokio::test(start_paused = true)]
async fn a_server_taken_away_is_gone_even_for_a_session_just_used() {
    let world = World::new();
    server(&world.lines, "s1", mac).await;
    server(&world.lines, "s2", linux).await;
    call(&world.of(&TWO, "full"), "read_session", json!({ "session_id": "b1" })).await.unwrap();
    // Dropped from the org: the next answer from the site has one server.
    let why = call(&world.of(&TWO[..1], "full"), "read_session", json!({ "session_id": "b1" })).await;
    assert_eq!(why.unwrap()["machine"], "Mac", "asked of the one left, under its own permit");
    let gone = call(&world.of(&TWO[..1], "full"), "list_projects", json!({ "machine": "Box" })).await.unwrap_err();
    assert_eq!(gone, "There is no machine Box on any of your user's servers: Mac.");
    let boat = call(&world.of(&TWO[..1], "full"), "start_session", json!({ "prompt": "x", "machine": "boat" })).await.unwrap();
    assert_eq!(boat["got"]["machine"], "boat");
    let none = call(&world.of(&[], "full"), "list_sessions", json!({})).await.unwrap_err();
    assert!(none.contains("https://site/docs/reference/missing-server"));
}

#[test]
fn time_reads_like_a_person_says_it() {
    let said = |minutes| ago(Utc::now() - chrono::Duration::minutes(minutes));
    assert_eq!([said(0), said(1), said(59), said(60), said(150), said(2880)].join("|"), "just now|1 minute ago|59 minutes ago|1 hour ago|2 hours ago|2 days ago");
}

/// A long answer on a slow uplink is one message, minutes in the making.
#[tokio::test(start_paused = true)]
async fn a_line_is_kept_while_bytes_of_a_long_answer_arrive() {
    let lines: Arc<Lines> = Arc::default();
    let (ours, _theirs) = pipe();
    let (on, read) = (lines.clone(), Arc::new(std::sync::atomic::AtomicU64::new(0)));
    let so_far = read.clone();
    tokio::spawn(async move { on.hold("s1".into(), i64::MAX, ours, so_far, |_| async { None }).await });
    assert!(lines.wait_for("s1", Duration::from_secs(1)).await);
    for _ in 0..24 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        read.fetch_add(4096, std::sync::atomic::Ordering::Relaxed);
        assert!(lines.online("s1"), "dropped with its answer still arriving");
    }
    tokio::time::sleep(dray_mcp::wire::IDLE + Duration::from_secs(3)).await;
    assert!(!lines.online("s1"), "kept with nothing arriving");
}

#[tokio::test]
async fn what_is_read_off_a_line_is_counted() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (io, mut far) = tokio::io::duplex(64);
    let read: Arc<std::sync::atomic::AtomicU64> = Arc::default();
    let mut counted = crate::lines::Counted { io, read: read.clone() };
    far.write_all(b"hello").await.unwrap();
    counted.read_exact(&mut [0; 5]).await.unwrap();
    assert_eq!(read.load(std::sync::atomic::Ordering::Relaxed), 5);
}
