//! How much a client of `dray-serve` may send before its token is accepted,
//! and that nothing after it is held to that. Its own test binary, since it
//! moves `DRAY_HOME` for the whole process.

use ade_lib::{machines, serve, sink::Sink};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::protocol::frame::{coding, Frame};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

const LIMIT: usize = 64 * 1024;
const MIB: usize = 1024 * 1024;

/// The one home every test here shares.
static HOME: LazyLock<PathBuf> = LazyLock::new(|| {
    let root = std::env::temp_dir().join(format!("dray-serve-sizes-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&root).unwrap();
    std::env::set_var("DRAY_HOME", &root);
    std::env::set_var("DRAY_NO_ANALYTICS", "1");
    root
});

async fn server() -> String {
    LazyLock::force(&HOME);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let nowhere = Path::new("/nonexistent").into();
    tokio::spawn(serve::listen(listener, serve::HUB.clone(), Sink::new(|_, _| {}), "tok".into(), nowhere, false));
    url
}

async fn dial(url: &str) -> Client {
    tokio_tungstenite::connect_async(url).await.unwrap().0
}

fn hello(more: Value) -> Message {
    let mut hello = json!({ "v": serve::PROTOCOL, "token": "tok" });
    hello.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    Message::text(hello.to_string())
}

/// The next text frame with `key`, or `None` once the server has hung up.
async fn next(ws: &mut Client, key: &str) -> Option<Value> {
    let read = async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let frame: Value = serde_json::from_str(&text).unwrap();
                    if frame.get(key).is_some() {
                        return Some(frame);
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), read).await.expect("neither an answer nor a close")
}

#[tokio::test]
async fn a_frame_declared_past_the_limit_is_refused_by_its_header() {
    let mut ws = dial(&server().await).await;
    let MaybeTlsStream::Plain(tcp) = ws.get_mut() else { unreachable!() };
    let mut header = vec![0x81, 0x80 | 127];
    header.extend_from_slice(&(LIMIT as u64 + 1).to_be_bytes());
    header.extend_from_slice(&[0; 4]);
    tcp.write_all(&header).await.unwrap();
    assert_eq!(next(&mut ws, "v").await, None);
}

#[tokio::test]
async fn a_hello_is_admitted_up_to_the_limit() {
    let url = server().await;
    for (size, admitted) in [(LIMIT - 1024, true), (LIMIT + 1, false), (MIB, false)] {
        let mut ws = dial(&url).await;
        // The server may hang up before all of it is sent.
        let _ = ws.send(hello(json!({ "client": "x".repeat(size) }))).await;
        assert_eq!(next(&mut ws, "v").await.is_some(), admitted, "{size}");
    }
}

/// Neither pieces of one message nor small whole ones add up past the limit.
#[tokio::test]
async fn frames_before_the_hello_count_together() {
    let url = server().await;
    let piece = |first| {
        let kind = if first { coding::Data::Text } else { coding::Data::Continue };
        Message::Frame(Frame::message(vec![b' '; 1024], coding::OpCode::Data(kind), false))
    };
    for pings in [true, false] {
        let mut ws = dial(&url).await;
        for n in 0..LIMIT / 100 {
            let frame = if pings { Message::Ping(vec![0; 100].into()) } else { piece(n == 0) };
            if ws.send(frame).await.is_err() {
                break;
            }
        }
        if pings {
            let _ = ws.send(hello(json!({}))).await;
        }
        assert_eq!(next(&mut ws, "v").await, None, "pings: {pings}");
    }
}

/// Both calls are on the wire with the hello, before any answer.
#[tokio::test]
async fn calls_sent_with_the_hello_are_answered_whatever_their_size() {
    let mut ws = dial(&server().await).await;
    let call = |id: u32, size: usize| Message::text(json!({ "id": id, "cmd": "nothing", "args": { "x": "x".repeat(size) } }).to_string());
    ws.feed(Message::Ping(Default::default())).await.unwrap();
    ws.feed(hello(json!({}))).await.unwrap();
    ws.feed(call(1, 10)).await.unwrap();
    ws.feed(call(2, 15 * MIB)).await.unwrap();
    ws.flush().await.unwrap();
    let mut answered = vec![next(&mut ws, "id").await.unwrap()["id"].as_u64(), next(&mut ws, "id").await.unwrap()["id"].as_u64()];
    answered.sort();
    assert_eq!(answered, [Some(1), Some(2)]);
}

#[tokio::test]
async fn a_forwarded_port_gets_what_follows_the_hello() {
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = echo.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut tcp, _) = echo.accept().await.unwrap();
        let (mut read, mut write) = tcp.split();
        tokio::io::copy(&mut read, &mut write).await.ok();
    });
    let sent: Vec<u8> = (0..4 * MIB).map(|n| (n % 251) as u8).collect();
    let (mut write, mut read) = dial(&server().await).await.split();
    let body = sent.clone();
    let sending = tokio::spawn(async move {
        write.feed(hello(json!({ "forward": port }))).await.unwrap();
        write.feed(Message::binary(body)).await.unwrap();
        write.flush().await.unwrap();
        write
    });
    let mut back = Vec::new();
    while back.len() < sent.len() {
        let frame = tokio::time::timeout(Duration::from_secs(5), read.next()).await.expect("the rest of it");
        if let Message::Binary(bytes) = frame.unwrap().unwrap() {
            back.extend_from_slice(&bytes);
        }
    }
    assert!(back == sent);
    drop(sending.await.unwrap());
}

/// A shared machine, answering each call with how long it was.
async fn machine() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                ws.next().await;
                let _ = ws.send(Message::text(json!({ "v": serve::PROTOCOL }).to_string())).await;
                while let Some(Ok(frame)) = ws.next().await {
                    if let Message::Text(text) = frame {
                        let _ = ws.send(Message::text(json!({ "id": 1, "ok": text.len() }).to_string())).await;
                    }
                }
            });
        }
    });
    url
}

#[tokio::test]
async fn a_shared_machine_gets_what_follows_the_hello() {
    let url = server().await;
    let saved = serde_json::from_value(json!({ "id": "m1", "name": "vps", "url": machine().await })).unwrap();
    machines::save(|_| vec![saved]).await.unwrap();
    machines::set_sharing(true).await.unwrap();

    let mut ws = dial(&url).await;
    let call = "x".repeat(8 * MIB);
    ws.feed(hello(json!({ "via": "m1" }))).await.unwrap();
    ws.feed(Message::text(call.clone())).await.unwrap();
    ws.flush().await.unwrap();
    assert_eq!(next(&mut ws, "ok").await.unwrap()["ok"], call.len());
}

/// Real time for the test, paused time for the server: a loop that never waits
/// never lets the paused clock move.
#[cfg(unix)]
#[test]
fn a_failed_accept_waits_before_the_next() {
    use std::io::Write;
    LazyLock::force(&HOME);
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let real = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let near = std::net::TcpStream::connect(real.local_addr().unwrap()).unwrap();
        real.accept().unwrap().0.write_all(b"ready").unwrap();
        near.set_nonblocking(true).unwrap();
        // Connected, not listening: every accept on it fails.
        let broken = std::net::TcpListener::from(std::os::fd::OwnedFd::from(near));
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        runtime.block_on(async move {
            let listener = TcpListener::from_std(broken).unwrap();
            let nowhere = Path::new("/nonexistent").into();
            tokio::spawn(serve::listen(listener, serve::HUB.clone(), Sink::new(|_, _| {}), "tok".into(), nowhere, false));
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        done.send(()).unwrap();
    });
    assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok(), "it never waited");
}
