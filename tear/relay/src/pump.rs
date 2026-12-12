//! The stream pump (`crates/dray-relay`), both ends of a bridge in one
//! process: the relay's `Streams` and the server's, each stream's two pumps
//! and the two apps on their sockets. The wire between them routes frames the
//! way both bridge loops do (controls first, data in order), so what is under
//! test is `Streams` and `pump` alone, credit and all.
//!
//! Every byte written follows a pattern keyed by its offset, so a reader
//! checks order and exactly-once without keeping what was sent.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dray_relay::{Control, Ordered, Outbound, Streams};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};

/// `--plant-bug`: the wire loses every other `window` frame, so credit
/// handed back never all arrives.
const BUG: &str = "window-dropped";

/// Sizes a write may take: one byte, under a payload, one payload, past an
/// ack step, past the whole window.
const SIZES: [usize; 5] = [1, 1000, 32 * 1024, 70_000, 300_000];
const MAX_STREAMS: usize = 3;

/// 0 is the relay's side (a visitor's app), 1 the server's.
pub type SideIx = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Act {
    Open,
    Write { k: usize, side: SideIx, size: usize },
    Shutdown { k: usize, side: SideIx },
    Pause { k: usize, side: SideIx },
    Resume { k: usize, side: SideIx },
    /// One end resets the stream, as the relay's `close_visitor` with a cut
    /// does: its own map first, then a `reset` to the far side.
    Cut { k: usize, side: SideIx },
    /// The bridge drops: both ends reset every stream.
    DropBridge,
}

fn pattern(conn: u32, dir: usize, at: u64) -> u8 {
    ((at * 31 + dir as u64 * 7 + conn as u64 * 13) % 251) as u8
}

#[derive(Default)]
struct Reader {
    got: AtomicU64,
    /// The first offset whose byte broke the pattern, plus one; 0 while none has.
    bad_at: AtomicU64,
    eof: AtomicBool,
    error: Mutex<Option<String>>,
}

struct End {
    /// Bytes this side's app asked to write.
    asked: u64,
    shut: bool,
    writes: mpsc::UnboundedSender<Option<usize>>,
    reading: watch::Sender<bool>,
    /// What this side's app reads: the other side's bytes.
    reader: Arc<Reader>,
    pump: Arc<Mutex<Option<Result<(u64, u64), String>>>>,
}

struct Stream {
    conn: u32,
    ends: [End; 2],
    /// Reset by a cut or a dropped bridge: from then on only "ends cleanly" holds.
    broken: bool,
}

pub struct PumpApp {
    rt: Runtime,
    sides: [Streams; 2],
    /// What each side sends on: routed into the other side.
    outs: [Outbound; 2],
    streams: Vec<Stream>,
    next_conn: u32,
}

/// Carries one side's frames into the other's streams, as a bridge's writer
/// (controls drained first) and the far reader do together.
fn wire(into: Streams, back: mpsc::UnboundedSender<Control>, lose_windows: bool) -> Outbound {
    let (control, mut controls) = mpsc::unbounded_channel::<Control>();
    let (data, mut datas) = mpsc::channel::<Ordered>(64);
    let mut windows = 0u64;
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                Some(c) = controls.recv() => match c {
                    Control::Window { conn, bytes } => {
                        windows += 1;
                        if !(lose_windows && windows % 2 == 0) {
                            into.window(conn, bytes);
                        }
                    }
                    Control::End { conn } => into.end(conn),
                    Control::Reset { conn, .. } => into.reset(conn),
                    _ => {}
                },
                Some(o) = datas.recv() => match o {
                    Ordered::Data(conn, bytes) => {
                        if !into.data(conn, &bytes) {
                            let _ = back.send(Control::Reset { conn, reason: "window exceeded".into() });
                        }
                    }
                    Ordered::End(conn) => into.end(conn),
                },
                else => return,
            }
        }
    });
    Outbound { control, data }
}

impl PumpApp {
    fn new(bug: bool) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().expect("runtime");
        let sides = [Streams::default(), Streams::default()];
        let outs = rt.block_on(async {
            // Each wire needs the other's control sender for its window-exceeded reset.
            let (a_back, mut a_back_rx) = mpsc::unbounded_channel::<Control>();
            let (b_back, mut b_back_rx) = mpsc::unbounded_channel::<Control>();
            let to_b = wire(sides[1].clone(), b_back, bug);
            let to_a = wire(sides[0].clone(), a_back, bug);
            // A reset sent "back" is the far side's own control send.
            let (to_a_ctl, to_b_ctl) = (to_a.control.clone(), to_b.control.clone());
            tokio::spawn(async move {
                while let Some(c) = b_back_rx.recv().await {
                    let _ = to_a_ctl.send(c);
                }
            });
            tokio::spawn(async move {
                while let Some(c) = a_back_rx.recv().await {
                    let _ = to_b_ctl.send(c);
                }
            });
            [to_b, to_a]
        });
        Self { rt, sides, outs, streams: Vec::new(), next_conn: 1 }
    }

    /// Lets every task run until all of them wait: a paused clock only moves
    /// once nothing else can.
    fn settle(&self) {
        self.rt.block_on(async {
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });
    }

    fn open(&mut self) {
        let conn = self.next_conn;
        self.next_conn += 1;
        let _guard = self.rt.enter();
        let mut ends = Vec::new();
        for side in 0..2 {
            let opened = self.sides[side].open(conn);
            let (near, app) = tokio::io::duplex(4096);
            let (mut app_r, mut app_w) = tokio::io::split(app);
            let pump = Arc::new(Mutex::new(None));
            let streams = self.sides[side].clone();
            let out = self.outs[side].clone();
            let done = pump.clone();
            tokio::spawn(async move {
                let r = streams.pump(opened, near, out).await.map_err(|e| format!("{e:?}"));
                *done.lock().unwrap() = Some(r);
            });
            // This side's app writes direction `side`.
            let (writes, mut write_rx) = mpsc::unbounded_channel::<Option<usize>>();
            tokio::spawn(async move {
                let mut at = 0u64;
                while let Some(cmd) = write_rx.recv().await {
                    match cmd {
                        Some(n) => {
                            let buf: Vec<u8> = (0..n as u64).map(|i| pattern(conn, side, at + i)).collect();
                            at += n as u64;
                            if app_w.write_all(&buf).await.is_err() {
                                return;
                            }
                        }
                        None => {
                            let _ = app_w.shutdown().await;
                        }
                    }
                }
            });
            // And reads the other direction.
            let reader = Arc::new(Reader::default());
            let (reading, mut reading_rx) = watch::channel(true);
            let r = reader.clone();
            let dir = 1 - side;
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                loop {
                    while !*reading_rx.borrow() {
                        if reading_rx.changed().await.is_err() {
                            return;
                        }
                    }
                    match app_r.read(&mut buf).await {
                        Ok(0) => {
                            r.eof.store(true, AtomicOrdering::SeqCst);
                            return;
                        }
                        Ok(n) => {
                            let at = r.got.load(AtomicOrdering::SeqCst);
                            if r.bad_at.load(AtomicOrdering::SeqCst) == 0 {
                                if let Some(i) = (0..n).find(|&i| buf[i] != pattern(conn, dir, at + i as u64)) {
                                    r.bad_at.store(at + i as u64 + 1, AtomicOrdering::SeqCst);
                                }
                            }
                            r.got.store(at + n as u64, AtomicOrdering::SeqCst);
                        }
                        Err(e) => {
                            *r.error.lock().unwrap() = Some(e.to_string());
                            return;
                        }
                    }
                }
            });
            ends.push(End { asked: 0, shut: false, writes, reading, reader, pump });
        }
        let ends: [End; 2] = ends.try_into().ok().expect("two ends");
        self.streams.push(Stream { conn, ends, broken: false });
    }

    fn apply(&mut self, act: Act) {
        let _guard = self.rt.enter();
        match act {
            Act::Open => self.open(),
            Act::Write { k, side, size } => {
                let end = &mut self.streams[k].ends[side];
                // A round can put the shutdown first; the app then writes nothing.
                if end.shut {
                    return;
                }
                end.asked += size as u64;
                let _ = end.writes.send(Some(size));
            }
            Act::Shutdown { k, side } => {
                let end = &mut self.streams[k].ends[side];
                end.shut = true;
                let _ = end.writes.send(None);
            }
            Act::Pause { k, side } => {
                let _ = self.streams[k].ends[side].reading.send(false);
            }
            Act::Resume { k, side } => {
                let _ = self.streams[k].ends[side].reading.send(true);
            }
            Act::Cut { k, side } => {
                let conn = self.streams[k].conn;
                self.streams[k].broken = true;
                self.sides[side].reset(conn);
                let _ = self.outs[side].control.send(Control::Reset { conn, reason: "cut".into() });
            }
            Act::DropBridge => {
                for s in &mut self.streams {
                    s.broken = true;
                }
                self.sides[0].reset_all();
                self.sides[1].reset_all();
            }
        }
    }
}

#[derive(Serialize)]
pub struct EndSnap {
    asked: u64,
    shut: bool,
    reading: bool,
    got: u64,
    eof: bool,
    pump: Option<Result<(u64, u64), String>>,
}

#[derive(Serialize)]
pub struct StreamSnap {
    conn: u32,
    broken: bool,
    ends: [EndSnap; 2],
}

#[derive(Serialize)]
pub struct PumpSnap {
    streams: Vec<StreamSnap>,
    open: [usize; 2],
}

impl PumpApp {
    fn snap(&self) -> PumpSnap {
        let streams = self
            .streams
            .iter()
            .map(|s| StreamSnap {
                conn: s.conn,
                broken: s.broken,
                ends: [0, 1].map(|i| {
                    let e = &s.ends[i];
                    EndSnap {
                        asked: e.asked,
                        shut: e.shut,
                        reading: *e.reading.borrow(),
                        got: e.reader.got.load(AtomicOrdering::SeqCst),
                        eof: e.reader.eof.load(AtomicOrdering::SeqCst),
                        pump: e.pump.lock().unwrap().clone(),
                    }
                }),
            })
            .collect();
        PumpSnap { streams, open: [self.sides[0].len(), self.sides[1].len()] }
    }
}

pub struct PumpHost;

impl Host for PumpHost {
    type App = PumpApp;
    type Action = Act;
    type Reply = ();
    type Snap = PumpSnap;

    fn open(&self, ctx: &HostCtx) -> Result<PumpApp, Failure> {
        Ok(PumpApp::new(ctx.bug.as_deref() == Some(BUG)))
    }

    fn act(&self, app: &mut PumpApp, action: Act, _ctx: &HostCtx) -> Result<(), Failure> {
        app.apply(action);
        app.settle();
        Ok(())
    }

    /// A round's actions land in the same tick, then everything runs.
    fn round(&self, app: &mut PumpApp, actions: Vec<Act>, _ctx: &HostCtx) -> Result<Vec<()>, Failure> {
        let n = actions.len();
        for a in actions {
            app.apply(a);
        }
        app.settle();
        Ok(vec![(); n])
    }

    fn observe(&self, app: &PumpApp, _ctx: &HostCtx) -> Option<PumpSnap> {
        Some(app.snap())
    }
}

pub struct PumpTest;

impl Test for PumpTest {
    type State = ();
    type Action = Act;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "pump".into(),
            description: Some("Both ends of a bridge's streams: credit, order, close and reset".into()),
            max_steps: Some(20),
            bug: Some(BUG.into()),
            services: None,
            hosts: vec!["pump".into()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("pump", PumpHost)
    }

    fn state(&self) {}

    fn choices(&self, w: &World<'_, ()>) -> Vec<Choice<Act>> {
        let app = w.app::<PumpApp>("pump");
        let mut c = Vec::new();
        if app.streams.len() < MAX_STREAMS {
            c.push(Choice::exact(Act::Open).weight(2));
        }
        for (k, s) in app.streams.iter().enumerate() {
            if s.broken {
                continue;
            }
            for side in 0..2 {
                let e = &s.ends[side];
                if !e.shut {
                    for size in SIZES {
                        c.push(Choice::exact(Act::Write { k, side, size }).weight(2));
                    }
                    c.push(Choice::exact(Act::Shutdown { k, side }).weight(2));
                }
                if *e.reading.borrow() {
                    c.push(Choice::exact(Act::Pause { k, side }));
                } else {
                    c.push(Choice::exact(Act::Resume { k, side }).weight(3));
                }
                c.push(Choice::exact(Act::Cut { k, side }));
            }
        }
        if !app.streams.is_empty() {
            c.push(Choice::exact(Act::DropBridge));
        }
        c
    }

    fn act(&self, w: &mut World<'_, ()>, action: Act) -> Result<(), Failure> {
        w.send("pump", action);
        Ok(())
    }

    fn reply(&self, _w: &mut World<'_, ()>, _sent: &Sent, _reply: Value) -> Result<(), Failure> {
        Ok(())
    }

    fn check(&self, w: &World<'_, ()>) -> Result<(), Failure> {
        let app = w.app::<PumpApp>("pump");
        let snap = app.snap();
        for (s, st) in app.streams.iter().zip(&snap.streams) {
            let conn = s.conn;
            for side in 0..2 {
                let reader = &s.ends[side].reader;
                let from = &st.ends[1 - side];
                let me = &st.ends[side];
                let bad = reader.bad_at.load(AtomicOrdering::SeqCst);
                if bad != 0 {
                    return Err(Failure::assert("in-order-once", format!("stream {conn}: side {side} read a wrong byte at offset {}", bad - 1)));
                }
                if me.got > from.asked {
                    return Err(Failure::assert("no-extra-bytes", format!("stream {conn}: side {side} read {} of {} sent", me.got, from.asked)));
                }
                if let Some(e) = reader.error.lock().unwrap().clone() {
                    if !s.broken {
                        return Err(Failure::assert("no-read-error", format!("stream {conn}: side {side}: {e}")));
                    }
                }
                if !s.broken && me.reading {
                    // Nothing holds the bytes back: the far app wrote them, this one reads.
                    if me.got != from.asked {
                        return Err(Failure::mismatch("all-delivered", from.asked, me.got));
                    }
                    if from.shut && !me.eof {
                        return Err(Failure::assert("end-delivered", format!("stream {conn}: side {} shut, side {side} saw no end after all {} bytes", 1 - side, me.got)));
                    }
                }
            }
            let both_done = st.ends.iter().all(|e| e.pump.is_some());
            // Found by this model: a reset wakes a pump only where it waits on
            // the bridge. Its up half reads its app holding credit already, and
            // its down half writes to its app, so a pump whose halves are each
            // done or parked in that I/O runs on. Up is parked while its app has
            // not closed; down is done once the far side closed, or parked while
            // its app is not reading. See `repro` below and README.md.
            let parked = (0..2).any(|i| {
                let (me, far) = (&st.ends[i], &st.ends[1 - i]);
                let down_stuck = far.shut || !me.reading;
                me.pump.is_none() && (!me.shut || !me.reading) && down_stuck
            });
            if s.broken && !both_done && parked {
                return Err(Failure::known_bug("reset-misses-parked-read"));
            }
            if s.broken && !both_done {
                return Err(Failure::assert("reset-ends-pumps", format!("stream {conn} was reset but a pump still runs: {:?}", st.ends.iter().map(|e| e.pump.clone()).collect::<Vec<_>>())));
            }
            let finished = !s.broken && st.ends.iter().all(|e| e.shut && e.reading);
            if finished {
                for side in 0..2 {
                    match &st.ends[side].pump {
                        Some(Ok((up, down))) => {
                            let (me, from) = (&st.ends[side], &st.ends[1 - side]);
                            if *up != me.asked || *down != from.asked {
                                return Err(Failure::assert("pump-counts", format!("stream {conn} side {side}: pump says up {up} down {down}, apps wrote {} and {}", me.asked, from.asked)));
                            }
                        }
                        other => return Err(Failure::assert("clean-close", format!("stream {conn} side {side}: both apps closed, pump is {other:?}"))),
                    }
                }
            }
            if both_done {
                for side in 0..2 {
                    if app.sides[side].len() > 0 && app.streams.iter().all(|x| x.ends.iter().all(|e| e.pump.lock().unwrap().is_some())) {
                        return Err(Failure::assert("no-leak", format!("every pump ended, side {side} still holds {} streams", app.sides[side].len())));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Plain repros of what the model found, against the real crate alone.
#[cfg(test)]
mod repro {
    use super::*;

    /// `Streams::reset` says the pump "stops both ways". After the far side's
    /// `end` its down half is done, and its up half sits in a read of a local
    /// app that has not written: neither the closed credit nor the dropped
    /// queue reaches it, so the pump runs on.
    #[tokio::test(start_paused = true)]
    async fn a_reset_after_the_far_end_leaves_the_pump_running() {
        let streams = Streams::default();
        let (control, _controls) = mpsc::unbounded_channel();
        let (data, _datas) = mpsc::channel(64);
        let opened = streams.open(1);
        let (near, _app) = tokio::io::duplex(4096);
        let pump = tokio::spawn({
            let s = streams.clone();
            async move { s.pump(opened, near, Outbound { control, data }).await }
        });
        streams.end(1);
        tokio::time::sleep(Duration::from_millis(1)).await;
        streams.reset(1);
        let ended = tokio::time::timeout(Duration::from_secs(3600), pump).await;
        assert!(ended.is_err(), "the pump ended after the reset: {ended:?}");
        assert!(streams.is_empty(), "though the map has forgotten it");
    }
}
