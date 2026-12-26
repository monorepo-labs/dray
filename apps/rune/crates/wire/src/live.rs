//! The connection to this machine's own server, kept up for the app's life.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use dray_core::machines::{Socket, Welcome, admit_with};
use dray_core::relay::sleep_until_some;
use dray_core::serve::{PORT_FILE, PROTOCOL, frame_in};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::runtime::{Builder, Handle};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::call::Slot;
use crate::files::Address;
use crate::{Done, Event, LOCAL, OnSignal, Reply, Signal};

/// Local, so retried at once: a restarted server is back within a second.
const RETRY: Duration = Duration::from_millis(500);
/// How long a call waits for a connection before it fails, so a server
/// restarting never reads as sessions gone.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 20 });

/// What the connection is called in an error.
pub(crate) const NAME: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This machine"
};
const HERE: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this machine"
};

struct Call {
    ticket: u64,
    cmd: String,
    args: Value,
    slot: Slot,
    asked: Instant,
}

enum Msg {
    Call(Call),
    /// The caller has already been answered; this tells the server.
    Cancel(u64),
    /// This app's answer to call `.1`, asked on connection `.0`.
    Reply(u64, u64, Reply),
    /// What the app hosts moved.
    Hosting,
}

/// Answers what the server asks of the app: the command, its arguments, and
/// where the answer goes.
pub(crate) type HostAnswer = Arc<dyn Fn(&str, Value, Done) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Host {
    pub browser: bool,
    pub answer: HostAnswer,
}

struct Shared {
    /// Where `serve-port` and `serve-token` are. `None` is `DRAY_HOME`.
    home: Option<PathBuf>,
    host: RwLock<Option<Host>>,
    address: Mutex<Option<Address>>,
}

impl Shared {
    fn host(&self) -> Option<Host> {
        self.host.read().unwrap().clone()
    }

    /// What a hello offers now: nothing, or to host with the browser or without.
    fn offer(&self) -> Option<bool> {
        self.host().map(|host| host.browser)
    }
}

/// The running connection. Dropping it ends its thread.
pub(crate) struct Live {
    msgs: UnboundedSender<Msg>,
    tickets: AtomicU64,
    shared: Arc<Shared>,
    runtime: Handle,
}

impl Live {
    pub(crate) fn start(home: Option<PathBuf>, on_signal: OnSignal) -> Live {
        let (msgs, inbox) = unbounded_channel();
        let shared = Arc::new(Shared {
            home,
            host: RwLock::default(),
            address: Mutex::default(),
        });
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("could not start the wire's runtime");
        let live = Live {
            // Not kept in the loop, which ends when the last sender goes.
            msgs,
            tickets: AtomicU64::new(1),
            shared: shared.clone(),
            runtime: runtime.handle().clone(),
        };
        let replies = live.msgs.downgrade();
        std::thread::Builder::new()
            .name("wire".into())
            .spawn(move || {
                runtime.block_on(async {
                    crate::net::start(on_signal.clone());
                    let mut line = Line {
                        inbox,
                        queue: VecDeque::new(),
                        shared,
                        on_signal,
                        replies,
                        connection: 0,
                    };
                    line.run().await;
                });
                runtime.shutdown_background();
            })
            .expect("could not start the wire's thread");
        live
    }

    /// Sends `cmd`. The ticket names the call for [`Live::cancel`].
    pub(crate) fn call(&self, cmd: &str, args: Value, slot: Slot) -> u64 {
        let ticket = self.tickets.fetch_add(1, Ordering::Relaxed);
        let call = Call {
            ticket,
            cmd: cmd.into(),
            args,
            slot,
            asked: Instant::now(),
        };
        if let Err(unsent) = self.msgs.send(Msg::Call(call))
            && let Msg::Call(call) = unsent.0
        {
            call.slot.answer(Err("Dray is closing".into()));
        }
        ticket
    }

    /// Tells the server to stop working on a call. It does for reads alone.
    pub(crate) fn cancel(&self, ticket: u64) {
        let _ = self.msgs.send(Msg::Cancel(ticket));
    }

    pub(crate) fn host(&self, host: Host) {
        *self.shared.host.write().unwrap() = Some(host);
        let _ = self.msgs.send(Msg::Hosting);
    }

    /// Where the connected server answers HTTP.
    pub(crate) fn address(&self) -> Result<Address, String> {
        let held = self.shared.address.lock().unwrap().clone();
        held.ok_or_else(|| "the server is not connected".into())
    }

    pub(crate) fn runtime(&self) -> &Handle {
        &self.runtime
    }
}

/// How a connection ended.
enum End {
    Lost,
    /// Dropped here, to say hello again as the host.
    Again,
    /// The app is gone.
    Closed,
}

struct Line {
    inbox: UnboundedReceiver<Msg>,
    /// Calls waiting for a connection, oldest first.
    queue: VecDeque<Call>,
    shared: Arc<Shared>,
    on_signal: OnSignal,
    replies: tokio::sync::mpsc::WeakUnboundedSender<Msg>,
    /// Counts connections. A restarted server numbers its calls from 1 again,
    /// so an answer owed to the last one would settle another call on this.
    connection: u64,
}

impl Line {
    async fn run(&mut self) {
        let mut said = None;
        loop {
            let shared = self.shared.clone();
            let Some(dialed) = self.meanwhile(dial(&shared)).await else {
                return;
            };
            let reason = match dialed {
                Ok((socket, address, offered)) => {
                    said = None;
                    *self.shared.address.lock().unwrap() = Some(address);
                    (self.on_signal)(Signal::Up);
                    let end = self.serve(socket, offered).await;
                    *self.shared.address.lock().unwrap() = None;
                    match end {
                        End::Lost => format!("The server on {HERE} restarted."),
                        End::Again => continue,
                        End::Closed => return,
                    }
                }
                Err(reason) => reason,
            };
            if said.as_ref() != Some(&reason) {
                log::info!("not connected: {reason}");
                (self.on_signal)(Signal::Down(reason.clone()));
                said = Some(reason);
            }
            if self.meanwhile(tokio::time::sleep(RETRY)).await.is_none() {
                return;
            }
        }
    }

    /// Waits for `work` with no connection up, holding the calls that come in.
    /// `None` once the app is gone.
    async fn meanwhile<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        tokio::pin!(work);
        loop {
            let deadline = self.queue.front().map(|call| call.asked + PATIENCE);
            tokio::select! {
                done = &mut work => return Some(done),
                msg = self.inbox.recv() => match msg? {
                    Msg::Call(call) => self.queue.push_back(call),
                    Msg::Cancel(ticket) => self.queue.retain(|call| call.ticket != ticket),
                    // Read off `shared` at the next dial.
                    Msg::Hosting => {}
                    Msg::Reply(..) => log::debug!("the server that asked is gone"),
                },
                _ = sleep_until_some(deadline) => {
                    let late = self.queue.pop_front().expect("it set the deadline");
                    late.slot.answer(Err(format!("{NAME} is not connected").into()));
                }
            }
        }
    }

    /// Carries one connection until it drops.
    ///
    /// No pings: loopback cannot die silently, and a server the reader's
    /// machine slept through is still there.
    async fn serve(&mut self, socket: Socket, mut offered: Option<bool>) -> End {
        let (mut out, mut frames) = socket.split();
        let mut pending: HashMap<u64, Slot> = HashMap::new();
        self.connection += 1;
        let end = loop {
            let offer = self.shared.offer();
            match (offered, offer) {
                // Only a hello makes a host, and the answers still to come would
                // be lost with the connection.
                (None, Some(_)) if pending.is_empty() => break End::Again,
                // Said on this connection: a host that went, even to come
                // straight back, takes the Island's other machines with it.
                (Some(said), Some(browser)) if said != browser => {
                    let frame = json!({ "host": { "browser": browser } });
                    if out.send(Message::text(frame.to_string())).await.is_err() {
                        break End::Lost;
                    }
                    offered = offer;
                }
                _ => {}
            }
            let msg = if let Some(call) = self.queue.pop_front() {
                Msg::Call(call)
            } else {
                tokio::select! {
                    msg = self.inbox.recv() => match msg {
                        Some(msg) => msg,
                        None => break End::Closed,
                    },
                    frame = frames.next() => {
                        let Some(Ok(frame)) = frame else { break End::Lost };
                        if frame.is_close() || !self.take(frame, &mut pending) {
                            break End::Lost;
                        }
                        continue;
                    }
                }
            };
            let frame = match msg {
                Msg::Call(call) => {
                    let frame = json!({ "id": call.ticket, "cmd": call.cmd, "args": call.args });
                    pending.insert(call.ticket, call.slot);
                    frame
                }
                // Answered already, so there is nothing to stop.
                Msg::Cancel(ticket) if pending.remove(&ticket).is_none() => continue,
                Msg::Cancel(ticket) => json!({ "cancel": ticket }),
                Msg::Reply(asked_on, ..) if asked_on != self.connection => continue,
                Msg::Reply(_, call, Ok(ok)) => json!({ "reply": call, "ok": ok }),
                Msg::Reply(_, call, Err(err)) => json!({ "reply": call, "err": err }),
                // Seen to at the top.
                Msg::Hosting => continue,
            };
            if out.send(Message::text(frame.to_string())).await.is_err() {
                break End::Lost;
            }
        };
        for slot in pending.into_values() {
            slot.answer(Err(format!("lost the connection to {NAME}").into()));
        }
        out.close().await.ok();
        end
    }

    /// One frame in. `false` for one that says the server is broken.
    fn take(&self, frame: Message, pending: &mut HashMap<u64, Slot>) -> bool {
        let binary = frame.is_binary();
        let Some(text) = frame_in(frame) else { return !binary };
        let mut frame: Value = match serde_json::from_str(&text) {
            Ok(frame) => frame,
            Err(e) => {
                log::warn!("unreadable frame: {e}");
                return true;
            }
        };
        if let Some(name) = frame["event"].as_str().map(str::to_string) {
            (self.on_signal)(Signal::Event(Event {
                server: LOCAL.into(),
                name,
                payload: frame["payload"].take(),
            }));
        } else if let Some(call) = frame["call"].as_u64() {
            self.asked(call, frame);
        } else if let Some(slot) = frame["id"].as_u64().and_then(|id| pending.remove(&id)) {
            slot.answer(match frame.get_mut("err") {
                Some(err) => Err(err.take()),
                None => Ok(frame["ok"].take()),
            });
        }
        true
    }

    /// The server asking the app, which it does of the one that offered to host.
    fn asked(&self, call: u64, mut frame: Value) {
        let (replies, connection) = (self.replies.clone(), self.connection);
        let done: Done = Box::new(move |reply| {
            if let Some(replies) = replies.upgrade() {
                let _ = replies.send(Msg::Reply(connection, call, reply));
            }
        });
        let args = frame["args"].take();
        let cmd = frame["cmd"].as_str().unwrap_or_default();
        match self.shared.host() {
            Some(host) => (host.answer)(cmd, args, done),
            None => done(Err(format!("the app does not answer {cmd}").into())),
        }
    }
}

/// Connects and says hello, and what that hello offered. Reads the
/// port and token afresh each time: the server picks a new port every start.
async fn dial(shared: &Shared) -> Result<(Socket, Address, Option<bool>), String> {
    let home = match &shared.home {
        Some(home) => home.clone(),
        None => dray_core::store::get_home_app_dir().await.map_err(|e| e.to_string())?,
    };
    let read = async |name: &str| tokio::fs::read_to_string(home.join(name)).await;
    let starting = || format!("The server on {HERE} is starting.");
    let written = read(PORT_FILE).await.unwrap_or_default();
    let port: u16 = written
        .lines()
        .next()
        .and_then(|port| port.trim().parse().ok())
        .ok_or_else(starting)?;
    let token = read("serve-token").await.map_err(|_| starting())?.trim().to_string();
    let url = format!("ws://127.0.0.1:{port}");
    let mut hello = json!({ "v": PROTOCOL, "token": token, "client": "desktop" });
    let offered = shared.offer();
    if let Some(browser) = offered {
        hello["host"] = json!({ "browser": browser });
    }
    let (mut socket, welcome) = admit_with(&url, hello).await?;
    restart_if_stale(&mut socket, &welcome).await;
    let address = Address {
        base: format!("http://127.0.0.1:{port}"),
        token,
        via: None,
    };
    Ok((socket, address, offered))
}

/// A server running older code than its own binary on disk restarts once idle.
///
/// Dray.app's server never says so of itself: that app compares the stamp in
/// `serve-port` with its own binary, which is the server's. Ours is not, so
/// judging by it would restart a good server forever.
async fn restart_if_stale(socket: &mut Socket, welcome: &Welcome) {
    if welcome.stale {
        // Calls start at 1, so the reply has no waiter and is dropped.
        let restart = json!({ "id": 0, "cmd": "restart_when_idle", "args": {} });
        let _ = socket.send(Message::text(restart.to_string())).await;
    }
}
