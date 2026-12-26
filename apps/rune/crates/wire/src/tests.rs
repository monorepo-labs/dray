//! The door as a whole, against a server made of a socket and a script.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;

use super::*;

const SOON: Duration = Duration::from_secs(10);

/// A home with a server in it: what it hears comes out of `heard`, what goes
/// into `say` it sends. Every connection after the first is the same to both,
/// bar one made while another is up, which asks for a file.
struct Server {
    home: PathBuf,
    heard: Receiver<Value>,
    say: UnboundedSender<Say>,
}

enum Say {
    Frame(Value),
    /// The frame as it is, whatever it holds.
    Raw(Message),
    Drop,
}

impl Server {
    /// `welcome` is the frame that admits a client.
    fn start(welcome: Value) -> Server {
        let home = Server::empty_home();
        let (heard_in, heard) = channel();
        let (say, mut lines) = unbounded_channel();
        let written = home.clone();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                std::fs::write(written.join("serve-token"), "tok\n").unwrap();
                std::fs::write(written.join("serve-port"), format!("{port}\nstamp\n1\n")).unwrap();
                while let Ok((stream, _)) = listener.accept().await {
                    let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                    let hello = ws.next().await.unwrap().unwrap().into_text().unwrap();
                    heard_in.send(serde_json::from_str(&hello).unwrap()).unwrap();
                    ws.send(Message::text(welcome.to_string())).await.unwrap();
                    loop {
                        tokio::select! {
                            // A close comes ahead of the client's next dial, which is no file.
                            biased;
                            frame = ws.next() => match frame {
                                Some(Ok(Message::Text(text))) => {
                                    if heard_in.send(serde_json::from_str(&text).unwrap()).is_err() {
                                        return;
                                    }
                                }
                                Some(Ok(Message::Ping(_))) => panic!("loopback is never pinged"),
                                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                                Some(Ok(_)) => {}
                            },
                            Ok((mut stream, _)) = listener.accept() => {
                                let (head, _) = request(&mut stream).await;
                                let answer = match head.contains("%2fattachments%2f") {
                                    true => respond("206 Partial Content", "Content-Range: bytes 0-2/3\r\n", b"png"),
                                    false => respond("404 Not Found", "", b""),
                                };
                                heard_in.send(head.into()).unwrap();
                                stream.write_all(&answer).await.unwrap();
                            }
                            line = lines.recv() => match line {
                                Some(Say::Frame(frame)) => ws.send(Message::text(frame.to_string())).await.unwrap(),
                                Some(Say::Raw(frame)) => ws.send(frame).await.unwrap(),
                                Some(Say::Drop) => break,
                                None => return,
                            },
                        }
                    }
                }
            });
        });
        Server { home, heard, say }
    }

    fn empty_home() -> PathBuf {
        let home = std::env::temp_dir().join(format!("wire-home-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    fn heard(&self) -> Value {
        self.heard.recv_timeout(SOON).expect("the server heard nothing")
    }

    fn heard_nothing(&self) {
        let heard = self.heard.recv_timeout(Duration::from_millis(200));
        assert!(heard.is_err(), "the server heard {heard:?}");
    }

    fn say(&self, frame: Value) {
        assert!(self.say.send(Say::Frame(frame)).is_ok());
    }

    fn drop_client(&self) {
        assert!(self.say.send(Say::Drop).is_ok());
    }
}

/// Without the network's own news, which a machine that has none sends at any moment.
fn attach(home: &std::path::Path) -> (Wire, Receiver<Signal>) {
    let (send, signals) = channel();
    let send = Mutex::new(send);
    let wire = Wire::attach_to(Some(home.into()), move |signal| {
        if !matches!(&signal, Signal::Event(event) if event.name == "network_changed") {
            let _ = send.lock().unwrap().send(signal);
        }
    });
    (wire, signals)
}

/// A server and a wire up to it, past the hello.
fn up() -> (Server, Wire, Receiver<Signal>) {
    let server = Server::start(json!({ "v": 1 }));
    let (wire, signals) = attach(&server.home);
    assert_eq!(server.heard(), json!({ "v": 1, "token": "tok", "client": "desktop" }));
    until_up(&signals);
    (server, wire, signals)
}

fn next(signals: &Receiver<Signal>) -> Signal {
    signals.recv_timeout(SOON).expect("no signal")
}

/// The server's port lands a moment after its home, so a `Down` can come first.
fn until_up(signals: &Receiver<Signal>) {
    while !matches!(next(signals), Signal::Up) {}
}

fn reply(send: &Sender<Reply>) -> impl FnOnce(Reply) + Send + 'static {
    let send = send.clone();
    move |reply| drop(send.send(reply))
}

#[test]
fn a_call_goes_out_and_its_answer_comes_back() {
    let (server, wire, _signals) = up();
    let (send, answers) = channel();
    wire.call("work_status", json!({ "cwd": "/Users/me/app" }), reply(&send));
    let call = server.heard();
    assert_eq!(
        (&call["cmd"], &call["args"]),
        (&json!("work_status"), &json!({ "cwd": "/Users/me/app" }))
    );
    server.say(json!({ "id": call["id"], "ok": { "dirty": true } }));
    assert_eq!(answers.recv_timeout(SOON).unwrap(), Ok(json!({ "dirty": true })));

    wire.call("interrupt_session", json!({ "sessionId": "s" }), reply(&send));
    let call = server.heard();
    server.say(json!({ "id": call["id"], "err": { "message": "no such session", "code": 4 } }));
    let err = answers.recv_timeout(SOON).unwrap().unwrap_err();
    assert_eq!(error_text(&err), "no such session");
}

#[test]
fn events_arrive_in_order_text_or_deflated() {
    let (server, _wire, signals) = up();
    let long = "x".repeat(8 << 10);
    server.say(json!({ "event": "live_state", "payload": { "asks": [] } }));
    let big = json!({ "event": "doc_changed", "payload": long }).to_string();
    let deflated = dray_core::serve::frame_out(big, true);
    assert!(deflated.is_binary());
    assert!(server.say.send(Say::Raw(deflated)).is_ok());
    let Signal::Event(first) = next(&signals) else { panic!() };
    assert_eq!((first.server.as_str(), first.name.as_str()), (LOCAL, "live_state"));
    let Signal::Event(second) = next(&signals) else {
        panic!()
    };
    assert_eq!(second.payload, json!(long));
}

#[test]
fn a_binary_frame_that_will_not_inflate_ends_the_connection() {
    let (server, _wire, signals) = up();
    assert!(
        server
            .say
            .send(Say::Raw(Message::binary(b"not deflate".to_vec())))
            .is_ok()
    );
    assert!(matches!(next(&signals), Signal::Down(_)));
}

#[test]
fn a_drop_fails_what_was_out_and_reconnects() {
    let (server, wire, signals) = up();
    let (send, answers) = channel();
    wire.call("list_projects", Value::Null, reply(&send));
    server.heard();
    server.drop_client();
    assert_eq!(
        answers.recv_timeout(SOON).unwrap(),
        Err(format!("lost the connection to {}", live::NAME).into())
    );
    let Signal::Down(why) = next(&signals) else { panic!() };
    assert!(why.ends_with("restarted."), "{why}");

    // Asked while it is away, so it goes out on the next connection.
    wire.call("list_projects", Value::Null, reply(&send));
    assert_eq!(server.heard()["token"], "tok");
    until_up(&signals);
    let call = server.heard();
    assert_eq!(call["cmd"], "list_projects");
    server.say(json!({ "id": call["id"], "ok": [] }));
    assert_eq!(answers.recv_timeout(SOON).unwrap(), Ok(json!([])));
}

#[test]
fn a_call_waits_for_a_server_and_then_gives_up() {
    let (wire, signals) = attach(&Server::empty_home());
    let Signal::Down(why) = next(&signals) else { panic!() };
    assert!(why.ends_with("is starting."), "{why}");
    let (send, answers) = channel();
    wire.call("list_projects", Value::Null, reply(&send));
    assert!(answers.recv_timeout(Duration::from_secs(1)).is_err(), "it waits");
    assert_eq!(
        answers.recv_timeout(SOON).unwrap(),
        Err(format!("{} is not connected", live::NAME).into())
    );
}

#[test]
fn an_aborted_read_is_dropped_at_once_and_the_server_told() {
    let (server, wire, _signals) = up();
    let (send, answers) = channel();
    let read = wire.call_to(None, "get_session_by_id", json!({ "sessionId": "s9" }), reply(&send));
    let call = server.heard();
    read.cancel();
    assert_eq!(answers.recv_timeout(SOON).unwrap(), Err(CANCELLED.into()));
    assert_eq!(server.heard(), json!({ "cancel": call["id"] }));
    // An answer already on its way lands on nobody.
    server.say(json!({ "id": call["id"], "ok": null }));
    assert!(answers.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn a_call_answered_elsewhere_has_one_answer_too() {
    let (send, answers) = channel();
    let (done, call) = cancellable(reply(&send));
    call.cancel();
    done(Ok(Value::Null));
    let (done, call) = cancellable(reply(&send));
    done(Ok(json!(1)));
    call.cancel();
    drop(send);
    assert_eq!(
        answers.iter().collect::<Vec<_>>(),
        [Err(CANCELLED.into()), Ok(json!(1))]
    );
}

#[test]
fn nothing_is_sent_for_a_call_answered_before_the_abort() {
    let (server, wire, _signals) = up();
    let (send, answers) = channel();
    let read = wire.call_to(Some(LOCAL), "list_projects", Value::Null, reply(&send));
    let call = server.heard();
    server.say(json!({ "id": call["id"], "ok": [] }));
    assert!(answers.recv_timeout(SOON).unwrap().is_ok());
    read.cancel();
    server.heard_nothing();
    assert!(answers.try_recv().is_err());
}

#[test]
fn a_call_dropped_before_the_connection_never_goes_out() {
    let home = Server::empty_home();
    let (wire, signals) = attach(&home);
    assert!(matches!(next(&signals), Signal::Down(_)));
    let (send, answers) = channel();
    let read = wire.call_to(None, "get_session_by_id", json!({ "sessionId": "s" }), reply(&send));
    read.cancel();
    assert_eq!(answers.recv_timeout(SOON).unwrap(), Err(CANCELLED.into()));
    let server = Server::start(json!({ "v": 1 }));
    for file in ["serve-token", "serve-port"] {
        for _ in 0..100 {
            if std::fs::copy(server.home.join(file), home.join(file)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert_eq!(server.heard()["v"], 1);
    server.heard_nothing();
}

#[test]
fn a_server_behind_its_own_binary_is_asked_to_restart_once_idle() {
    let server = Server::start(json!({ "v": 1, "stale": true }));
    let (_wire, _signals) = attach(&server.home);
    assert_eq!(server.heard()["v"], 1);
    assert_eq!(
        server.heard(),
        json!({ "id": 0, "cmd": "restart_when_idle", "args": {} })
    );
}

#[test]
fn the_server_asks_the_app_that_offered_to_host() {
    let server = Server::start(json!({ "v": 1 }));
    let (wire, signals) = attach(&server.home);
    assert!(server.heard().get("host").is_none());
    until_up(&signals);
    server.say(json!({ "call": 7, "cmd": "show_session", "args": {} }));
    assert_eq!(
        server.heard(),
        json!({ "reply": 7, "err": "the app does not answer show_session" })
    );

    // Only a hello can offer it, so the connection is made again.
    wire.host(true, |cmd, args, done| {
        done(match cmd {
            "show_session" => Ok(args["sessionId"].clone()),
            _ => Err("no".into()),
        })
    });
    let hello = server.heard();
    assert_eq!(hello["host"], json!({ "browser": true }));
    assert!(matches!(next(&signals), Signal::Up), "and nobody is told it went away");
    server.say(json!({ "call": 8, "cmd": "show_session", "args": { "sessionId": "s" } }));
    assert_eq!(server.heard(), json!({ "reply": 8, "ok": "s" }));
    server.say(json!({ "call": 9, "cmd": "other" }));
    assert_eq!(server.heard(), json!({ "reply": 9, "err": "no" }));
}

#[test]
fn an_answer_owed_to_a_server_that_went_reaches_no_other() {
    let server = Server::start(json!({ "v": 1 }));
    let (wire, signals) = attach(&server.home);
    let (send, owed) = channel();
    let send = Mutex::new(send);
    wire.host(false, move |_, _, done| drop(send.lock().unwrap().send(done)));
    until_up(&signals);
    // Hosting may have missed the first hello, which is then said again.
    while server.heard().get("host").is_none() {}
    server.say(json!({ "call": 1, "cmd": "request" }));
    let first = owed.recv_timeout(SOON).unwrap();
    server.drop_client();
    assert!(server.heard().get("host").is_some());
    server.say(json!({ "call": 1, "cmd": "request" }));
    let second = owed.recv_timeout(SOON).unwrap();
    first(Ok("old".into()));
    second(Ok("new".into()));
    assert_eq!(server.heard(), json!({ "reply": 1, "ok": "new" }));
}

#[test]
fn hosting_taken_up_mid_call_loses_no_answer() {
    let (server, wire, _signals) = up();
    let (send, answers) = channel();
    wire.call("list_projects", Value::Null, reply(&send));
    let call = server.heard();
    wire.host(false, |_, _, done| done(Ok(Value::Null)));
    server.heard_nothing();
    server.say(json!({ "id": call["id"], "ok": [] }));
    assert_eq!(answers.recv_timeout(SOON).unwrap(), Ok(json!([])));
    assert_eq!(server.heard()["host"], json!({ "browser": false }));
}

#[test]
fn a_browser_lent_later_is_offered_once_nothing_is_owed() {
    let server = Server::start(json!({ "v": 1 }));
    let (wire, signals) = attach(&server.home);
    let (send, owed) = channel();
    let send = Mutex::new(send);
    wire.host(false, move |_, _, done| drop(send.lock().unwrap().send(done)));
    until_up(&signals);
    while server.heard().get("host") != Some(&json!({ "browser": false })) {}
    server.say(json!({ "call": 1, "cmd": "stop_transcription" }));
    let words = owed.recv_timeout(SOON).unwrap();
    wire.host(true, |_, _, done| done(Ok("newer".into())));
    server.heard_nothing();
    words(Ok("said".into()));
    assert_eq!(server.heard(), json!({ "reply": 1, "ok": "said" }));
    assert_eq!(server.heard()["host"], json!({ "browser": true }));
    server.say(json!({ "call": 2, "cmd": "request" }));
    assert_eq!(server.heard(), json!({ "reply": 2, "ok": "newer" }));

    // Said again with nothing new, it costs no connection.
    wire.host(true, |_, _, done| done(Ok("newest".into())));
    server.heard_nothing();
}

/// Other machines that write down what reaches them.
#[derive(Default)]
struct Far {
    calls: Mutex<Vec<(String, String, Value)>>,
    cancels: Mutex<Vec<(String, u64)>>,
    held: Mutex<Vec<Done>>,
    address: Mutex<Option<Address>>,
}

impl Remotes for Far {
    fn call(&self, server: &str, _ticket: u64, cmd: &str, args: Value, done: Done) {
        self.calls.lock().unwrap().push((server.into(), cmd.into(), args));
        match cmd {
            "list_projects" => done(Ok(json!([{ "path": "/root/app", "name": "app" }]))),
            "get_session_by_id" => self.held.lock().unwrap().push(done),
            _ => done(Ok(Value::Null)),
        }
    }
    fn cancel(&self, server: &str, ticket: u64) {
        self.cancels.lock().unwrap().push((server.into(), ticket));
    }
    fn address(&self, _server: &str) -> Result<Address, String> {
        self.address
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "the server is not connected".into())
    }
}

fn far() -> (Wire, Arc<Far>) {
    let answers = ["notify_session", "work_status"].map(|cmd| {
        let answer: Answer = Arc::new(|args| Ok(args.clone()));
        (cmd.to_string(), answer)
    });
    let wire = Wire::fixture(answers.into());
    let far = Arc::new(Far::default());
    wire.reach(far.clone());
    (wire, far)
}

/// The reply to a call that answers before it returns.
fn asked(wire: &Wire, server: Option<&str>, cmd: &str, args: Value) -> Reply {
    let (send, answers) = channel();
    wire.call_to(server, cmd, args, reply(&send));
    answers.try_recv().expect("no answer")
}

#[test]
fn a_qualified_argument_routes_and_is_unwrapped() {
    let (wire, far) = far();
    let args = json!({ "sessionId": "s1", "cwd": "dray://vps1/root/app", "attachmentPaths": [] });
    asked(&wire, None, "send_msg", args).unwrap();
    let sent = json!({ "sessionId": "s1", "cwd": "/root/app", "attachmentPaths": [] });
    assert_eq!(far.calls.lock().unwrap()[0], ("vps1".into(), "send_msg".into(), sent));
    // The session learned its server, so the next call needs no path.
    assert_eq!(wire.server_of_session("s1"), "vps1");
    asked(&wire, None, "interrupt_session", json!({ "sessionId": "s1" })).unwrap();
    assert_eq!(far.calls.lock().unwrap()[1].0, "vps1");
    // One that acts on this Mac stays here whatever session it names.
    asked(&wire, None, "notify_session", json!({ "sessionId": "s1" })).unwrap();
    assert_eq!(far.calls.lock().unwrap().len(), 2);
    // A server given outright wins over both.
    asked(&wire, Some(LOCAL), "work_status", json!({ "sessionId": "s1" })).unwrap();
    assert_eq!(far.calls.lock().unwrap().len(), 2);
    // No session at all is not one to remember.
    asked(
        &wire,
        None,
        "send_msg",
        json!({ "sessionId": "", "cwd": "dray://vps1/a" }),
    )
    .unwrap();
    assert_eq!(wire.server_of_session(""), LOCAL);
}

#[test]
fn one_call_naming_two_servers_is_refused() {
    let (wire, far) = far();
    let err = asked(&wire, None, "x", json!({ "a": "dray://one/a", "b": "dray://two/b" })).unwrap_err();
    assert!(error_text(&err).contains("two servers"));
    assert!(far.calls.lock().unwrap().is_empty());
}

#[test]
fn the_paths_a_remote_answer_carries_are_qualified() {
    let (wire, _far) = far();
    let answer = asked(&wire, Some("vps1"), "list_projects", Value::Null).unwrap();
    assert_eq!(answer, json!([{ "path": "dray://vps1/root/app", "name": "app" }]));
}

#[test]
fn a_dropped_remote_read_is_cancelled_there() {
    let (wire, far) = far();
    let (send, answers) = channel();
    let read = wire.call_to(
        Some("vps1"),
        "get_session_by_id",
        json!({ "sessionId": "s9" }),
        reply(&send),
    );
    read.cancel();
    assert_eq!(answers.try_recv().unwrap(), Err(CANCELLED.into()));
    assert_eq!(far.cancels.lock().unwrap()[0].0, "vps1");
    for done in far.held.lock().unwrap().drain(..) {
        done(Ok(Value::Null));
    }
    assert!(answers.try_recv().is_err());
}

#[test]
fn a_server_nobody_reaches_says_so() {
    let wire = Wire::fixture(HashMap::new());
    let err = asked(&wire, Some("vps1"), "list_projects", Value::Null).unwrap_err();
    assert_eq!(err, "no server named vps1");
}

#[test]
fn a_part_answers_its_app_commands_and_failures_are_reported() {
    let wire = Wire::fixture(HashMap::new());
    let failed = Arc::new(Mutex::new(Vec::new()));
    let log = failed.clone();
    wire.on_failure(move |cmd, args, server, error| {
        let line = (cmd.to_string(), args.clone(), server.to_string(), error.clone());
        log.lock().unwrap().push(line);
    });
    wire.answer("check_update", |args, done| done(Ok(args["beta"].clone())));
    assert_eq!(
        asked(&wire, None, "check_update", json!({ "beta": true })),
        Ok(true.into())
    );
    assert!(failed.lock().unwrap().is_empty());
    asked(&wire, None, "add_project", json!({ "path": "/a" })).unwrap_err();
    let expected = (
        "add_project".into(),
        json!({ "path": "/a" }),
        LOCAL.into(),
        json!("no fixture for `add_project`"),
    );
    assert_eq!(failed.lock().unwrap()[..], [expected]);
}

#[test]
fn a_snapshot_can_be_offline() {
    let wire = Wire::fixture(HashMap::new());
    assert!(!wire.offline() && !wire.offline_failure("vps is not connected"));
    wire.set_offline(true);
    assert!(wire.offline() && wire.offline_failure("vps is not connected"));
    assert_eq!(asked(&wire, None, "network_offline", Value::Null), Ok(true.into()));
}

/// Answers each request in turn with what `answer` makes of its head and body.
/// The heads come out of the receiver.
fn http(answer: fn(&str, &[u8]) -> Vec<u8>) -> (Address, Receiver<String>) {
    let (send, heads) = channel();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = TcpListener::from_std(listener).unwrap();
            while let Ok((mut stream, _)) = listener.accept().await {
                let (head, body) = request(&mut stream).await;
                let answer = answer(&head, &body);
                if send.send(head).is_err() {
                    return;
                }
                stream.write_all(&answer).await.unwrap();
                stream.shutdown().await.ok();
            }
        });
    });
    let address = Address {
        base,
        token: "tok".into(),
        via: Some("m1".into()),
    };
    (address, heads)
}

async fn request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut got = Vec::new();
    let end = loop {
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        assert_ne!(stream.read_buf(&mut got).await.unwrap(), 0);
    };
    let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
    let length = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .map_or(0, |n| n.parse().unwrap());
    while got.len() < end + length {
        assert_ne!(stream.read_buf(&mut got).await.unwrap(), 0);
    }
    (head, got[end..].to_vec())
}

fn respond(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut answer = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend(body);
    answer
}

fn files_at(address: Address) -> (Wire, Arc<Far>) {
    let wire = Wire::fixture(HashMap::new());
    let far = Arc::new(Far {
        address: Mutex::new(Some(address)),
        ..Far::default()
    });
    wire.reach(far.clone());
    (wire, far)
}

fn read(wire: &Wire, path: &str, ask: Option<Ask>) -> Result<Fetched, String> {
    let (send, got) = channel();
    wire.file(path, ask, move |file| drop(send.send(file)));
    got.recv_timeout(SOON).unwrap()
}

#[test]
fn a_remote_picture_is_fetched_once_with_the_token_in_a_header() {
    let (at, heads) = http(|_, _| respond("200 OK", "Content-Type: image/png\r\n", b"png"));
    let (wire, _far) = files_at(at);
    let path = "dray://vps1/h/attachments/s1/019a2b3c-4d5e-7f60-8a9b-0c1d2e3f4a5b.png";
    for _ in 0..2 {
        let file = read(&wire, path, None).unwrap();
        assert_eq!((file.kind.as_str(), &file.body[..]), ("image/png", &b"png"[..]));
    }
    let head = heads.recv_timeout(SOON).unwrap();
    assert!(head.starts_with("get /file?path=%2fh%2fattachments%2f"), "{head}");
    assert!(head.contains("&via=m1 "), "{head}");
    assert!(head.contains("authorization: bearer tok"));
    assert!(heads.try_recv().is_err(), "the second came from memory");
    // A recording is rewritten under its own name, so it is always asked for.
    for _ in 0..2 {
        read(&wire, "dray://vps1/h/browser/recordings/a.mp4", None).unwrap();
        heads.recv_timeout(SOON).unwrap();
    }
}

#[test]
fn what_was_fetched_still_draws_with_its_server_down() {
    let (at, _heads) = http(|_, _| respond("200 OK", "Content-Type: image/png\r\n", b"abc"));
    let (wire, far) = files_at(at);
    let picture = "dray://vps1/h/attachments/s1/019a2b3c-4d5e-7f60-8a9b-0c1d2e3f4a5b.png";
    let video = "dray://vps1/h/browser/recordings/a.mp4";
    let both = || (read(&wire, picture, None), read(&wire, video, Some((0, None))));
    let first = both();
    assert!(first.0.is_ok() && first.1.is_ok());
    *far.address.lock().unwrap() = None;
    assert_eq!(both(), first);
    assert_eq!(
        read(&wire, "dray://vps1/other.png", None),
        Err("the server is not connected".into())
    );
}

#[test]
fn a_players_walk_through_a_video_is_one_fetch() {
    let (at, heads) = http(|head, _| {
        assert!(head.contains("range: bytes=0-1048575\r\n"), "{head}");
        respond(
            "206 Partial Content",
            "Content-Type: video/mp4\r\nContent-Range: bytes 0-99/100\r\n",
            &[7; 100],
        )
    });
    let (wire, _far) = files_at(at);
    let path = "dray://vps1/h/browser/recordings/a.mp4";
    let header = read(&wire, path, Some((0, Some(7)))).unwrap();
    assert_eq!((header.body.len(), header.span), (8, Some(Span { first: 0, len: 100 })));
    assert_eq!(read(&wire, path, Some((28, None))).unwrap().body.len(), 72);
    heads.recv_timeout(SOON).unwrap();
    assert!(heads.try_recv().is_err());
}

/// The server is what refuses a path outside, a `..` or a link, so none is
/// opened here first, however readable.
#[test]
fn this_macs_files_come_through_its_server_which_can_refuse() {
    let (server, wire, _signals) = up();
    let outside = server.home.join("shot.png");
    std::fs::write(&outside, b"here").unwrap();
    for path in [outside.to_str().unwrap(), "/h/shots/../secret.png", "/dev/zero"] {
        assert_eq!(read(&wire, path, None), Err("404 Not Found".into()));
        let asked = server.heard();
        let name = path.to_lowercase().replace('/', "%2f");
        assert!(asked.as_str().unwrap().contains(&name), "{asked}");
    }
    // Asked for each time: a recording made again keeps its name.
    for _ in 0..2 {
        let part = read(&wire, "/h/attachments/a.mp4", Some((0, None))).unwrap();
        assert_eq!(
            (part.span, &part.body[..]),
            (Some(Span { first: 0, len: 3 }), &b"png"[..])
        );
        assert!(server.heard().as_str().unwrap().contains("range: bytes=0-4194303"));
    }
}

#[test]
fn a_file_the_server_will_not_give_fails_with_its_status() {
    let (at, _heads) = http(|_, _| respond("404 Not Found", "", b""));
    assert_eq!(
        read(&files_at(at).0, "dray://vps1/etc/passwd", None),
        Err("404 Not Found".into())
    );
    let wire = Wire::fixture(HashMap::new());
    assert_eq!(read(&wire, "dray://vps1/a.png", None), Err("no such server".into()));
}

#[test]
fn an_upload_says_how_far_it_is_and_where_it_landed() {
    let (at, heads) = http(|_, body| {
        assert_eq!(body.len(), 300 << 10);
        respond("200 OK", "", b"/h/attachments/uploads/a b.wav")
    });
    let file = Server::empty_home().join("a b.wav");
    std::fs::write(&file, vec![1; 300 << 10]).unwrap();
    let server = Server::start(json!({ "v": 1 }));
    let (wire, signals) = attach(&server.home);
    wire.reach(Arc::new(Far {
        address: Mutex::new(Some(at)),
        ..Far::default()
    }));
    until_up(&signals);
    let (send, answers) = channel();
    let args = json!({ "server": "vps1", "path": file, "id": "u1" });
    wire.call_to(Some(LOCAL), "upload_attachment", args, reply(&send));
    assert_eq!(
        answers.recv_timeout(SOON).unwrap(),
        Ok(json!("/h/attachments/uploads/a b.wav"))
    );
    let head = heads.recv_timeout(SOON).unwrap();
    assert!(
        head.starts_with("post /upload?name=a+b.wav&via=m1 ") || head.contains("name=a%20b.wav"),
        "{head}"
    );
    let total = 300 << 10;
    for sent in [256 << 10, total] {
        let Signal::Event(event) = next(&signals) else { panic!() };
        assert_eq!(event.name, "upload_progress");
        assert_eq!(event.payload, json!({ "id": "u1", "sent": sent, "total": total }));
    }
}

#[test]
fn an_upload_that_cannot_be_says_why() {
    let upload = |wire: &Wire, path: &std::path::Path| {
        let (send, got) = channel();
        wire.upload("vps1", &path.to_string_lossy(), "u", move |r| drop(send.send(r)));
        got.recv_timeout(SOON).unwrap().unwrap_err()
    };
    let home = Server::empty_home();
    let wire = Wire::fixture(HashMap::new());
    assert!(upload(&wire, &home.join("gone.wav")).starts_with("Could not read gone.wav: "));

    let big = home.join("big.mov");
    std::fs::File::create(&big).unwrap().set_len((100 << 20) + 1).unwrap();
    assert_eq!(
        upload(&wire, &big),
        "big.mov is over 100MB, the most a remote server takes."
    );

    let small = home.join("a.png");
    std::fs::write(&small, b"x").unwrap();
    assert_eq!(upload(&wire, &small), "no such server");
    let (at, _heads) = http(|_, _| respond("400 Bad Request", "", b""));
    assert_eq!(
        upload(&files_at(at).0, &small),
        "Could not upload a.png (400 Bad Request). Update Dray on the server if it is older than this app."
    );
}
