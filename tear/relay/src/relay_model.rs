//! The relay in-process (`apps/relay`): its real port-443 listener over
//! loopback TCP, its bridge `serve` over an in-memory WebSocket, its guard
//! and limits, all on a paused tokio clock so HOLD, LINGER, HANDSHAKE and
//! the bridge's silence timeout pass in no time and replay exactly.
//!
//! The servers are stand-ins on the far end of each bridge: they sign the
//! challenge, then route frames into `dray_relay::Streams` and pump each
//! visitor to an app the test drives, as `relay.rs` does minus TLS (the relay
//! never reads past the ClientHello, so a visitor's later bytes need not be
//! TLS). Visitors are plain TCP clients sending a hello naming their server.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AO};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dray_relay::{Control, Ordered, Outbound, Streams};
use futures_util::{SinkExt, StreamExt};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::protocol::Role;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use crate::{bridge, guard, issuer, limits, visitor, Keys, Relay};

const ZONE: &str = "relay.test";
const SERVERS: usize = 2;
const MAX_VISITORS: usize = 4;
const SIZES: [usize; 3] = [1, 3000, 40_000];
/// Waits a step may take, in seconds: below and past each of the relay's
/// deadlines (LINGER 5, HOLD 10, HANDSHAKE 15, bridge silence 30, IDLE 300).
const WAITS: [u64; 6] = [1, 6, 11, 16, 31, 305];

/// `--plant-bug`: the stand-in server ignores the relay's `end` frames, so a
/// visitor's close never reaches its app.
const BUG: &str = "end-dropped";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Act {
    /// Server `s` opens a new bridge; the newest attach wins.
    Attach { s: usize },
    /// Server `s` closes its newest bridge cleanly.
    Close { s: usize },
    /// Server `s`'s newest bridge goes silent without a close, as a socket on a lost network.
    Vanish { s: usize },
    /// A visitor dials server `s`'s name.
    Visit { s: usize },
    /// Visitor `v` sends an application-data record of `size` bytes.
    VSend { v: usize, size: usize },
    /// Visitor `v` half-closes.
    VShut { v: usize },
    /// Visitor `v` drops its socket.
    VDrop { v: usize },
    /// The server app behind visitor `v`'s stream writes `size` bytes.
    SSend { v: usize, size: usize },
    /// That app closes its side.
    SEnd { v: usize },
    /// The server resets the stream.
    SReset { v: usize },
    /// Virtual time passes.
    Wait { secs: u64 },
    /// SIGTERM: every bridge told to reconnect, new attaches refused.
    Drain,
}

#[derive(Default)]
struct Reader {
    got: AtomicU64,
    bad_at: AtomicU64,
    eof: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Reader {
    /// Checks `bytes` against what the other end sent so far, from offset `got`.
    fn feed(&self, bytes: &[u8], sent: &Mutex<Vec<u8>>) {
        let at = self.got.load(AO::SeqCst) as usize;
        let sent = sent.lock().unwrap();
        if self.bad_at.load(AO::SeqCst) == 0 {
            if let Some(i) = (0..bytes.len()).find(|&i| sent.get(at + i) != Some(&bytes[i])) {
                self.bad_at.store((at + i + 1) as u64, AO::SeqCst);
            }
        }
        self.got.store((at + bytes.len()) as u64, AO::SeqCst);
    }
}

/// The app end of one visitor's stream on its server.
struct SrvStream {
    bridge: usize,
    conn: u32,
    streams: Streams,
    out: Outbound,
    writes: mpsc::UnboundedSender<Option<Vec<u8>>>,
    sent: Arc<Mutex<Vec<u8>>>,
    shut: AtomicBool,
    reader: Arc<Reader>,
    pump: Arc<Mutex<Option<Result<(u64, u64), String>>>>,
    /// Virtual ms when its app closed its side.
    ended_at: Mutex<Option<u64>>,
    reset: AtomicBool,
}

#[derive(Default)]
struct BState {
    attached: bool,
    refused: Option<String>,
    closed: Option<String>,
    drained: bool,
    /// Visitors routed here whose server's newest attach was another bridge.
    misrouted: Vec<String>,
}

struct BridgeConn {
    n: usize,
    state: Arc<Mutex<BState>>,
    cmd: mpsc::UnboundedSender<BCmd>,
    gone: bool,
}

enum BCmd {
    Close,
    Vanish,
}

struct Server {
    key: Arc<Ed25519KeyPair>,
    id: String,
    bridges: Vec<BridgeConn>,
    /// The newest bridge `n` the relay said `attached` to, shared with every bridge task.
    newest: Arc<AtomicUsize>,
}

struct VisitorC {
    s: usize,
    peer: String,
    arrived_ms: u64,
    writes: mpsc::UnboundedSender<Option<Vec<u8>>>,
    /// The hello and every record, as sent.
    sent: Arc<Mutex<Vec<u8>>>,
    reader: Arc<Reader>,
    /// The task holding the read half, aborted with the writer on a drop so
    /// the whole socket closes, not just its write half as on a shut.
    read_task: tokio::task::AbortHandle,
    shut: bool,
    dropped: bool,
    /// Bytes sent after the hello, in data records.
    records: u64,
    /// A bridge of its server had vanished within the bridge timeout when it
    /// arrived, so the relay may have routed it there, where nobody reads.
    maybe_lost: bool,
}

type SentByPeer = Arc<Mutex<HashMap<String, Arc<Mutex<Vec<u8>>>>>>;

pub struct RelayApp {
    rt: Runtime,
    relay: Arc<Relay>,
    port: u16,
    start: Instant,
    servers: Vec<Server>,
    visitors: Vec<VisitorC>,
    /// The server's stream for each visitor, by the visitor's peer address.
    routed: Arc<Mutex<HashMap<String, Arc<SrvStream>>>>,
    next_bridge: usize,
    drained: bool,
    paused: bool,
    sent_by_peer: SentByPeer,
    /// Virtual ms of the last action that moved a visitor's bytes or closed one.
    last_traffic: u64,
    /// Virtual ms each server's newest bridge vanished.
    vanished_at: Vec<Option<u64>>,
}

fn now_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

/// A TLS 1.3-shaped ClientHello carrying `name` in its server_name extension:
/// enough for the relay's `sni::read_hello`, which reads nothing else.
fn hello(name: &str) -> Vec<u8> {
    let name = name.as_bytes();
    let mut sni = Vec::new();
    sni.extend_from_slice(&((name.len() + 3) as u16).to_be_bytes());
    sni.push(0);
    sni.extend_from_slice(&(name.len() as u16).to_be_bytes());
    sni.extend_from_slice(name);
    let mut exts = Vec::new();
    exts.extend_from_slice(&0u16.to_be_bytes());
    exts.extend_from_slice(&(sni.len() as u16).to_be_bytes());
    exts.extend_from_slice(&sni);
    let mut body = vec![3, 3];
    body.extend_from_slice(&[7u8; 32]);
    body.push(0); // session id
    body.extend_from_slice(&[0, 2, 0x13, 0x01]); // one cipher suite
    body.extend_from_slice(&[1, 0]); // null compression
    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);
    let mut msg = vec![1];
    msg.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
    msg.extend_from_slice(&body);
    let mut rec = vec![0x16, 3, 1];
    rec.extend_from_slice(&(msg.len() as u16).to_be_bytes());
    rec.extend_from_slice(&msg);
    rec
}

fn record(size: usize, salt: u64) -> Vec<u8> {
    let mut r = vec![23, 3, 3];
    r.extend_from_slice(&(size as u16).to_be_bytes());
    r.extend((0..size as u64).map(|i| ((i * 31 + salt) % 251) as u8));
    r
}

fn text(c: &Control) -> Message {
    Message::Text(serde_json::to_string(c).unwrap().into())
}

/// Opens visitor stream `conn` on the server side, as `relay.rs`'s `open`.
#[allow(clippy::too_many_arguments)]
fn open_stream(bridge: usize, conn: u32, peer: &str, streams: &Streams, out: &Outbound, routed: &Mutex<HashMap<String, Arc<SrvStream>>>, sent_by_peer: SentByPeer, start: Instant) {
    let opened = streams.open(conn);
    let (near, app) = tokio::io::duplex(4096);
    let (mut app_r, mut app_w) = tokio::io::split(app);
    let (writes, mut write_rx) = mpsc::unbounded_channel::<Option<Vec<u8>>>();
    let pump = Arc::new(Mutex::new(None));
    let reader = Arc::new(Reader::default());
    let s = Arc::new(SrvStream {
        bridge,
        conn,
        streams: streams.clone(),
        out: out.clone(),
        writes,
        sent: Arc::default(),
        shut: AtomicBool::new(false),
        reader: reader.clone(),
        pump: pump.clone(),
        ended_at: Mutex::new(None),
        reset: AtomicBool::new(false),
    });
    let _ = start;
    routed.lock().unwrap().insert(peer.to_string(), s);
    let (st, o) = (streams.clone(), out.clone());
    tokio::spawn(async move {
        let r = st.pump(opened, near, o).await.map_err(|e| format!("{e:?}"));
        *pump.lock().unwrap() = Some(r);
    });
    tokio::spawn(async move {
        while let Some(cmd) = write_rx.recv().await {
            match cmd {
                Some(bytes) => {
                    if app_w.write_all(&bytes).await.is_err() {
                        return;
                    }
                }
                None => {
                    let _ = app_w.shutdown().await;
                }
            }
        }
    });
    // The visitor's bytes are checked against what it sent once it is known.
    let peer = peer.to_string();
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match app_r.read(&mut buf).await {
                Ok(0) => return reader.eof.store(true, AO::SeqCst),
                Ok(n) => {
                    let sent = sent_by_peer.lock().unwrap().get(&peer).cloned();
                    match sent {
                        Some(sent) => reader.feed(&buf[..n], &sent),
                        None => *reader.error.lock().unwrap() = Some(format!("bytes from unknown peer {peer}")),
                    }
                }
                Err(e) => return *reader.error.lock().unwrap() = Some(e.to_string()),
            }
        }
    });
}

/// One bridge of a stand-in server, from the relay's challenge to its close.
#[allow(clippy::too_many_arguments)]
async fn run_bridge(
    relay: Arc<Relay>,
    n: usize,
    s: usize,
    key: Arc<Ed25519KeyPair>,
    newest: Arc<AtomicUsize>,
    state: Arc<Mutex<BState>>,
    mut cmds: mpsc::UnboundedReceiver<BCmd>,
    routed: Arc<Mutex<HashMap<String, Arc<SrvStream>>>>,
    sent_by_peer: SentByPeer,
    start: Instant,
    drop_ends: bool,
) {
    let (near, far) = tokio::io::duplex(1 << 20);
    let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default();
    let relay_ws = WebSocketStream::from_raw_socket(near, Role::Server, Some(config)).await;
    let ip = format!("10.0.0.{}", s + 1);
    tokio::spawn(bridge::serve(relay, relay_ws, None, format!("{ip}:4000{n}"), ip));
    let ws = WebSocketStream::from_raw_socket(far, Role::Client, None).await;
    let (mut sink, mut stream) = ws.split();
    let next = |m: Option<Result<Message, _>>| match m {
        Some(Ok(Message::Text(t))) => serde_json::from_str::<Control>(&t).ok(),
        _ => None,
    };
    let Some(Control::Challenge { nonce, .. }) = next(stream.next().await) else {
        state.lock().unwrap().refused = Some("no challenge".into());
        return;
    };
    let attach = Control::Attach {
        protocol: dray_relay::PROTOCOL,
        key: dray_relay::encode_key(key.public_key().as_ref()),
        signature: dray_relay::encode_key(key.sign(&dray_relay::attach_message(&nonce)).as_ref()),
        version: "tear".into(),
    };
    if sink.send(text(&attach)).await.is_err() {
        state.lock().unwrap().refused = Some("send attach".into());
        return;
    }
    match next(stream.next().await) {
        Some(Control::Attached { .. }) => {
            state.lock().unwrap().attached = true;
            newest.store(n, AO::SeqCst);
        }
        Some(Control::AttachError { code, .. }) => {
            state.lock().unwrap().refused = Some(code);
            return;
        }
        other => {
            state.lock().unwrap().refused = Some(format!("{other:?}"));
            return;
        }
    }
    let (control_tx, mut control_rx) = mpsc::unbounded_channel::<Control>();
    let (data_tx, mut data_rx) = mpsc::channel::<Ordered>(64);
    let out = Outbound { control: control_tx.clone(), data: data_tx };
    let streams = Streams::default();
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(dray_relay::HEARTBEAT);
        ping.tick().await;
        loop {
            let msg = tokio::select! {
                biased;
                Some(c) = control_rx.recv() => text(&c),
                Some(o) = data_rx.recv() => match o {
                    Ordered::Data(conn, bytes) => Message::Binary(dray_relay::encode_data(conn, &bytes).into()),
                    Ordered::End(conn) => text(&Control::End { conn }),
                },
                _ = ping.tick() => Message::Ping(Default::default()),
                else => break,
            };
            if sink.send(msg).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let why = loop {
        tokio::select! {
            cmd = cmds.recv() => match cmd {
                Some(BCmd::Close) | None => break "closed by server".to_string(),
                Some(BCmd::Vanish) => {
                    // Silent: neither side of the socket is touched again.
                    writer.abort();
                    let _held = stream;
                    std::future::pending::<()>().await;
                    unreachable!();
                }
            },
            msg = stream.next() => match msg {
                Some(Ok(Message::Binary(frame))) => {
                    let Some((conn, payload)) = dray_relay::decode_data(&frame) else { continue };
                    if !streams.data(conn, payload) {
                        let _ = control_tx.send(Control::Reset { conn, reason: "window exceeded".into() });
                    }
                }
                Some(Ok(Message::Text(t))) => match serde_json::from_str::<Control>(&t) {
                    Ok(Control::Open { conn, peer, sni }) => {
                        let mine = newest.load(AO::SeqCst);
                        if mine != n {
                            state.lock().unwrap().misrouted.push(format!("{peer} on bridge {n}, newest {mine}"));
                        }
                        let _ = sni;
                        open_stream(n, conn, &peer, &streams, &out, &routed, sent_by_peer.clone(), start);
                    }
                    Ok(Control::Window { conn, bytes }) => streams.window(conn, bytes),
                    Ok(Control::End { .. }) if drop_ends => {}
                    Ok(Control::End { conn }) => streams.end(conn),
                    Ok(Control::Reset { conn, .. }) => streams.reset(conn),
                    Ok(Control::Drain { .. }) => state.lock().unwrap().drained = true,
                    _ => {}
                },
                Some(Ok(Message::Close(_))) => break "closed by relay".to_string(),
                Some(Ok(_)) => {}
                Some(Err(e)) => break format!("read: {e}"),
                None => break "eof".to_string(),
            },
        }
    };
    writer.abort();
    streams.reset_all();
    state.lock().unwrap().closed = Some(why);
}

impl RelayApp {
    fn new(ctx: &HostCtx) -> Result<Self, Failure> {
        Self::new_with(ctx, true)
    }

    fn new_with(ctx: &HostCtx, paused: bool) -> Result<Self, Failure> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(paused)
            .build()
            .map_err(|e| Failure::assert("runtime", e.to_string()))?;
        let dir = std::path::PathBuf::from(&ctx.data_dir).join("ca");
        let dev = issuer::Dev::open(dir, 90).map_err(|e| Failure::assert("dev-ca", e))?;
        let relay = Arc::new(Relay {
            zone: ZONE.into(),
            public_port: 443,
            instance: "tear".into(),
            keys: Keys::parse("", false),
            limits: Arc::new(limits::Limits::default()),
            registry: bridge::Registry::default(),
            issuing: issuer::Issuing::new(issuer::Issuer::Dev(dev)),
            own: Default::default(),
            draining: Default::default(),
        });
        let (port, start) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(visitor::listen(relay.clone(), listener));
            (port, Instant::now())
        });
        let servers = (0..SERVERS)
            .map(|s| {
                let key = Ed25519KeyPair::from_seed_unchecked(&[s as u8 + 1; 32]).unwrap();
                let id = dray_relay::server_id(key.public_key().as_ref());
                Server { key: Arc::new(key), id, bridges: Vec::new(), newest: Arc::new(AtomicUsize::new(usize::MAX)) }
            })
            .collect();
        Ok(Self {
            rt,
            relay,
            port,
            start,
            servers,
            visitors: Vec::new(),
            routed: Arc::default(),
            next_bridge: 0,
            drained: false,
            paused,
            sent_by_peer: Arc::default(),
            last_traffic: 0,
            vanished_at: vec![None; SERVERS],
        })
    }

    /// Runs every task until all of them wait, without moving the clock.
    /// Real loopback TCP sits under the relay's listener, and a paused clock
    /// left to auto-advance lost a visitor's bytes in this host (a real clock
    /// delivered them), so time moves only by [`RelayApp::pass`].
    fn settle(&self) {
        if self.paused {
            self.rt.block_on(async {
                for _ in 0..400 {
                    tokio::task::yield_now().await;
                }
            });
        } else {
            self.rt.block_on(async {
                for _ in 0..40 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            });
        }
    }

    /// Moves the clock `secs` on, 100ms at a time, letting everything run between.
    fn pass(&self, secs: u64) {
        if !self.paused {
            return self.rt.block_on(tokio::time::sleep(Duration::from_secs(secs)));
        }
        for _ in 0..secs * 10 {
            self.rt.block_on(tokio::time::advance(Duration::from_millis(100)));
            self.settle();
        }
    }

    fn now(&self) -> u64 {
        let _g = self.rt.enter();
        now_ms(self.start)
    }

    fn srv(&self, v: usize) -> Option<Arc<SrvStream>> {
        self.routed.lock().unwrap().get(&self.visitors[v].peer).cloned()
    }

    fn apply(&mut self, act: Act, bug: bool) {
        let _g = self.rt.enter();
        if !matches!(act, Act::Attach { .. } | Act::Wait { .. } | Act::Drain) {
            self.last_traffic = now_ms(self.start);
        }
        match act {
            Act::Attach { s } => {
                let n = self.next_bridge;
                self.next_bridge += 1;
                let state = Arc::new(Mutex::new(BState::default()));
                let (cmd, cmds) = mpsc::unbounded_channel();
                let srv = &mut self.servers[s];
                tokio::spawn(run_bridge(
                    self.relay.clone(),
                    n,
                    s,
                    srv.key.clone(),
                    srv.newest.clone(),
                    state.clone(),
                    cmds,
                    self.routed.clone(),
                    self.sent_by_peer.clone(),
                    self.start,
                    bug,
                ));
                srv.bridges.push(BridgeConn { n, state, cmd, gone: false });
            }
            Act::Close { s } | Act::Vanish { s } => {
                if let Some(b) = self.servers[s].bridges.iter_mut().rev().find(|b| !b.gone) {
                    b.gone = true;
                    if matches!(act, Act::Vanish { .. }) {
                        self.vanished_at[s] = Some(now_ms(self.start));
                        // A visitor its server hasn't taken yet may have been
                        // sent to this bridge, in the same round as well.
                        let routed = self.routed.lock().unwrap();
                        for vis in self.visitors.iter_mut().filter(|vis| vis.s == s && !routed.contains_key(&vis.peer)) {
                            vis.maybe_lost = true;
                        }
                    }
                    let _ = b.cmd.send(if matches!(act, Act::Close { .. }) { BCmd::Close } else { BCmd::Vanish });
                }
            }
            Act::Visit { s } => {
                let name = format!("{}.{ZONE}", self.servers[s].id);
                let port = self.port;
                let stream = self.rt.block_on(async move { TcpStream::connect(("127.0.0.1", port)).await.expect("connect") });
                // Nagle would hold a second small write for the relay's
                // delayed ACK, which runs on the kernel's real clock while this
                // one is paused: a virtual minute is microseconds to it.
                let _ = stream.set_nodelay(true);
                let peer = stream.local_addr().unwrap().to_string();
                let (mut r, mut w) = stream.into_split();
                let hello = hello(&name);
                let sent = Arc::new(Mutex::new(hello.clone()));
                self.sent_by_peer.lock().unwrap().insert(peer.clone(), sent.clone());
                let (writes, mut write_rx) = mpsc::unbounded_channel::<Option<Vec<u8>>>();
                let _ = writes.send(Some(hello));
                tokio::spawn(async move {
                    while let Some(cmd) = write_rx.recv().await {
                        match cmd {
                            Some(bytes) => {
                                if w.write_all(&bytes).await.is_err() {
                                    return;
                                }
                            }
                            None => {
                                let _ = w.shutdown().await;
                            }
                        }
                    }
                    // The sender dropped: the socket goes with it.
                });
                let reader = Arc::new(Reader::default());
                let (rd, routed, p) = (reader.clone(), self.routed.clone(), peer.clone());
                let read_task = tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    loop {
                        match r.read(&mut buf).await {
                            Ok(0) => return rd.eof.store(true, AO::SeqCst),
                            Ok(n) => {
                                let srv = routed.lock().unwrap().get(&p).cloned();
                                match srv {
                                    Some(srv) => rd.feed(&buf[..n], &srv.sent),
                                    None => *rd.error.lock().unwrap() = Some("bytes before any server".into()),
                                }
                            }
                            Err(e) => return *rd.error.lock().unwrap() = Some(e.to_string()),
                        }
                    }
                })
                .abort_handle();
                let arrived_ms = now_ms(self.start);
                let silence = dray_relay::IDLE_TIMEOUT.as_millis() as u64 + 2000;
                let maybe_lost = self.vanished_at[s].is_some_and(|t| arrived_ms < t + silence);
                self.visitors.push(VisitorC { s, peer, arrived_ms, writes, sent, reader, read_task, shut: false, dropped: false, records: 0, maybe_lost });
            }
            Act::VSend { v, size } => {
                let vis = &mut self.visitors[v];
                if vis.shut || vis.dropped {
                    return;
                }
                let rec = record(size, v as u64 * 3 + vis.records);
                vis.records += size as u64;
                vis.sent.lock().unwrap().extend_from_slice(&rec);
                let _ = vis.writes.send(Some(rec));
            }
            Act::VShut { v } => {
                let vis = &mut self.visitors[v];
                if !vis.dropped {
                    vis.shut = true;
                    let _ = vis.writes.send(None);
                }
            }
            Act::VDrop { v } => {
                let vis = &mut self.visitors[v];
                vis.dropped = true;
                // A fresh channel drops the old sender, which ends the writer
                // and its half; the read half goes with its task.
                vis.writes = mpsc::unbounded_channel().0;
                vis.read_task.abort();
            }
            Act::SSend { v, size } => {
                if let Some(srv) = self.srv(v) {
                    if srv.shut.load(AO::SeqCst) {
                        return;
                    }
                    let salt = srv.sent.lock().unwrap().len() as u64;
                    let bytes: Vec<u8> = (0..size as u64).map(|i| ((i * 17 + salt + 5) % 253) as u8).collect();
                    srv.sent.lock().unwrap().extend_from_slice(&bytes);
                    let _ = srv.writes.send(Some(bytes));
                }
            }
            Act::SEnd { v } => {
                if let Some(srv) = self.srv(v) {
                    if !srv.shut.swap(true, AO::SeqCst) {
                        *srv.ended_at.lock().unwrap() = Some(now_ms(self.start));
                        let _ = srv.writes.send(None);
                    }
                }
            }
            Act::SReset { v } => {
                if let Some(srv) = self.srv(v) {
                    srv.reset.store(true, AO::SeqCst);
                    srv.streams.reset(srv.conn);
                    let _ = srv.out.control.send(Control::Reset { conn: srv.conn, reason: "server reset".into() });
                }
            }
            Act::Wait { secs } => self.pass(secs),
            Act::Drain => {
                self.drained = true;
                self.relay.draining.store(true, AO::SeqCst);
                self.relay.registry.drain("relay restarting");
            }
        }
    }
}

#[derive(Serialize)]
pub struct VisitorSnap {
    s: usize,
    arrived_ms: u64,
    routed_bridge: Option<usize>,
    sent: u64,
    got: u64,
    eof: bool,
    error: Option<String>,
    server_got: Option<u64>,
    server_pump: Option<Option<Result<(u64, u64), String>>>,
}

#[derive(Serialize)]
pub struct RelaySnap {
    now_ms: u64,
    bridges: usize,
    streams: usize,
    servers: Vec<Vec<(usize, bool, Option<String>, Option<String>, bool)>>,
    visitors: Vec<VisitorSnap>,
}

impl RelayApp {
    fn snap(&self) -> RelaySnap {
        let (bridges, streams) = self.relay.registry.counts();
        RelaySnap {
            now_ms: self.now(),
            bridges,
            streams,
            servers: self
                .servers
                .iter()
                .map(|s| {
                    s.bridges
                        .iter()
                        .map(|b| {
                            let st = b.state.lock().unwrap();
                            (b.n, st.attached, st.refused.clone(), st.closed.clone(), b.gone)
                        })
                        .collect()
                })
                .collect(),
            visitors: self
                .visitors
                .iter()
                .enumerate()
                .map(|(v, vis)| {
                    let srv = self.srv(v);
                    VisitorSnap {
                        s: vis.s,
                        arrived_ms: vis.arrived_ms,
                        routed_bridge: srv.as_ref().map(|x| x.bridge),
                        sent: vis.sent.lock().unwrap().len() as u64,
                        got: vis.reader.got.load(AO::SeqCst),
                        eof: vis.reader.eof.load(AO::SeqCst),
                        error: vis.reader.error.lock().unwrap().clone(),
                        server_got: srv.as_ref().map(|x| x.reader.got.load(AO::SeqCst)),
                        server_pump: srv.as_ref().map(|x| x.pump.lock().unwrap().clone()),
                    }
                })
                .collect(),
        }
    }
}

pub struct RelayHost;

impl Host for RelayHost {
    type App = RelayApp;
    type Action = Act;
    type Reply = ();
    type Snap = RelaySnap;

    fn open(&self, ctx: &HostCtx) -> Result<RelayApp, Failure> {
        let app = RelayApp::new(ctx)?;
        app.settle();
        Ok(app)
    }

    fn act(&self, app: &mut RelayApp, action: Act, ctx: &HostCtx) -> Result<(), Failure> {
        app.apply(action, ctx.bug.as_deref() == Some(BUG));
        app.settle();
        Ok(())
    }

    fn round(&self, app: &mut RelayApp, actions: Vec<Act>, ctx: &HostCtx) -> Result<Vec<()>, Failure> {
        let n = actions.len();
        for a in actions {
            app.apply(a, ctx.bug.as_deref() == Some(BUG));
        }
        app.settle();
        Ok(vec![(); n])
    }

    fn observe(&self, app: &RelayApp, _ctx: &HostCtx) -> Option<RelaySnap> {
        Some(app.snap())
    }
}

pub struct RelayTest;

impl Test for RelayTest {
    type State = ();
    type Action = Act;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "relay".into(),
            description: Some("The relay in-process: attach and replace, hold, guard deadlines, limits".into()),
            max_steps: Some(16),
            bug: Some(BUG.into()),
            services: None,
            hosts: vec!["relay".into()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("relay", RelayHost)
    }

    fn state(&self) {}

    fn choices(&self, w: &World<'_, ()>) -> Vec<Choice<Act>> {
        let app = w.app::<RelayApp>("relay");
        let mut c = Vec::new();
        for s in 0..SERVERS {
            c.push(Choice::exact(Act::Attach { s }).weight(3));
            if app.servers[s].bridges.iter().any(|b| !b.gone) {
                c.push(Choice::exact(Act::Close { s }));
                c.push(Choice::exact(Act::Vanish { s }));
            }
            if app.visitors.len() < MAX_VISITORS {
                c.push(Choice::exact(Act::Visit { s }).weight(3));
            }
        }
        for (v, vis) in app.visitors.iter().enumerate() {
            if vis.dropped {
                continue;
            }
            if !vis.shut {
                for size in SIZES {
                    c.push(Choice::exact(Act::VSend { v, size }).weight(2));
                }
                c.push(Choice::exact(Act::VShut { v }));
            }
            c.push(Choice::exact(Act::VDrop { v }));
            if app.srv(v).is_some() {
                for size in SIZES {
                    c.push(Choice::exact(Act::SSend { v, size }).weight(2));
                }
                c.push(Choice::exact(Act::SEnd { v }));
                c.push(Choice::exact(Act::SReset { v }));
            }
        }
        for secs in WAITS {
            c.push(Choice::exact(Act::Wait { secs }));
        }
        if !app.drained {
            c.push(Choice::exact(Act::Drain));
        }
        c
    }

    fn act(&self, w: &mut World<'_, ()>, action: Act) -> Result<(), Failure> {
        w.send("relay", action);
        Ok(())
    }

    fn reply(&self, _w: &mut World<'_, ()>, _sent: &Sent, _reply: Value) -> Result<(), Failure> {
        Ok(())
    }

    fn check(&self, w: &World<'_, ()>) -> Result<(), Failure> {
        let app = w.app::<RelayApp>("relay");
        let now = app.now();
        let hold = dray_relay::HOLD.as_millis() as u64;
        let linger = guard::LINGER.as_millis() as u64;
        let slack = 1500;
        for (s, srv) in app.servers.iter().enumerate() {
            for b in &srv.bridges {
                let st = b.state.lock().unwrap();
                if let Some(m) = st.misrouted.first() {
                    return Err(Failure::assert("routed-to-newest", format!("server {s}: visitor {m}")));
                }
                if app.drained && st.attached && st.closed.is_none() && !b.gone && !st.drained {
                    return Err(Failure::assert("drain-reaches-every-bridge", format!("server {s} bridge {} never heard drain", b.n)));
                }
            }
        }
        let live_for = |s: usize| app.servers[s].bridges.iter().any(|b| {
            let st = b.state.lock().unwrap();
            st.attached && st.closed.is_none() && !b.gone
        });
        for (v, vis) in app.visitors.iter().enumerate() {
            let r = &vis.reader;
            if r.bad_at.load(AO::SeqCst) != 0 {
                return Err(Failure::assert("in-order-once", format!("visitor {v} read a wrong byte at {}", r.bad_at.load(AO::SeqCst) - 1)));
            }
            if let Some(e) = r.error.lock().unwrap().as_deref().filter(|e| e.starts_with("bytes before")) {
                return Err(Failure::assert("bytes-from-nowhere", format!("visitor {v}: {e}")));
            }
            let srv = app.srv(v);
            if let Some(srv) = &srv {
                if srv.reader.bad_at.load(AO::SeqCst) != 0 {
                    return Err(Failure::assert("in-order-once", format!("server app of visitor {v} read a wrong byte at {}", srv.reader.bad_at.load(AO::SeqCst) - 1)));
                }
                if let Some(e) = srv.reader.error.lock().unwrap().as_deref().filter(|e| e.starts_with("bytes from")) {
                    return Err(Failure::assert("bytes-from-nowhere", e.to_string()));
                }
                // A stream nothing has cut carries every byte, and a close, both ways.
                let bridge_up = app.servers[vis.s].bridges.iter().any(|b| b.n == srv.bridge && !b.gone && b.state.lock().unwrap().closed.is_none());
                // A pump that ended cleanly still owes every byte both ways.
                let pump_clean = matches!(*srv.pump.lock().unwrap(), None | Some(Ok(_)));
                let up = bridge_up && pump_clean && !vis.dropped && !srv.reset.load(AO::SeqCst) && r.error.lock().unwrap().is_none();
                if up {
                    let sent = vis.sent.lock().unwrap().len() as u64;
                    let got = srv.reader.got.load(AO::SeqCst);
                    if got != sent {
                        return Err(Failure::mismatch("visitor-bytes-delivered", sent, got));
                    }
                    if vis.shut && !srv.reader.eof.load(AO::SeqCst) {
                        return Err(Failure::assert("end-reaches-server", format!("visitor {v} closed after {sent} bytes; its server's app saw no end")));
                    }
                    // An end the server sent must come after every byte it sent.
                    let ssent = srv.sent.lock().unwrap().len() as u64;
                    if (!r.eof.load(AO::SeqCst) || srv.shut.load(AO::SeqCst)) && r.got.load(AO::SeqCst) != ssent {
                        return Err(Failure::mismatch("server-bytes-delivered", ssent, r.got.load(AO::SeqCst)));
                    }
                }
                // Once the server has closed its side, the visitor has LINGER to close its own.
                if let Some(t) = *srv.ended_at.lock().unwrap() {
                    if bridge_up && now >= t + linger + slack && srv.pump.lock().unwrap().is_none() && !vis.dropped {
                        return Err(Failure::assert("linger-ends-stream", format!("visitor {v}: server closed at {t}ms, stream still up at {now}ms")));
                    }
                }
            } else if !vis.dropped && !vis.maybe_lost && r.error.lock().unwrap().is_none() && !r.eof.load(AO::SeqCst) {
                // Not routed and not refused: only a visitor still held may be here.
                if now >= vis.arrived_ms + hold + slack {
                    return Err(Failure::assert("held-within-hold", format!("visitor {v} arrived at {}ms, still waiting at {now}ms", vis.arrived_ms)));
                }
                if live_for(vis.s) && !app.drained {
                    return Err(Failure::assert("held-visitor-routed", format!("visitor {v} waits though server {} is attached", vis.s)));
                }
            }
        }
        // Past IDLE with nothing moving, every stream must be gone and every count back.
        let idle_ms = guard::IDLE.as_millis() as u64;
        if !app.visitors.is_empty() && now >= app.last_traffic + idle_ms + 2000 {
            let (_, streams) = app.relay.registry.counts();
            if streams != 0 {
                return Err(Failure::mismatch("streams-drain-to-zero", 0, streams));
            }
            // Every per-address count given back: all of 127.0.0.1's slots free again.
            let held: Vec<_> = (0..limits::STREAMS_PER_IP).map_while(|_| app.relay.limits.streams_per_ip.hold("127.0.0.1")).collect();
            if held.len() != limits::STREAMS_PER_IP {
                return Err(Failure::mismatch("stream-slots-given-back", limits::STREAMS_PER_IP, held.len()));
            }
        }
        Ok(())
    }
}
