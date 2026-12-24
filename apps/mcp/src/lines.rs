//! The lines servers hold open to us, and passing one call down one of them.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use chrono::{DateTime, Utc};
use dray_mcp::wire::{self, Ask, Reply, Tell};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    sync::{mpsc, oneshot, Notify},
    time::Instant,
};
use tokio_tungstenite::tungstenite::{Error, Message};

/// Calls waiting to be written to one server; past it the server is behind.
const QUEUE: usize = 64;

/// One server's line.
struct Line {
    /// Tells this line from the one that replaced it.
    turn: u64,
    out: mpsc::Sender<Message>,
    waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Reply>>>>,
}

#[derive(Default)]
pub struct Lines {
    open: Mutex<HashMap<String, Line>>,
    /// When each server that is gone was last here, since this process began.
    seen: Mutex<HashMap<String, DateTime<Utc>>>,
    arrived: Notify,
    next: AtomicU64,
    closed: AtomicBool,
}

/// A stream counting the bytes read off it. A long answer is one message, and
/// on a slow uplink its bytes are all that is heard for minutes.
pub struct Counted<T> {
    pub io: T,
    pub read: Arc<AtomicU64>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Counted<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let polled = Pin::new(&mut self.io).poll_read(cx, buf);
        self.read.fetch_add((buf.filled().len() - before) as u64, Ordering::Relaxed);
        polled
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Counted<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Why a call has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// No line, so nothing was sent.
    Offline,
    /// Sent, and then the line went or no answer came in time.
    Midway,
}

impl Lines {
    pub fn online(&self, server: &str) -> bool {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(server)
    }

    pub fn count(&self) -> usize {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn last_seen(&self, server: &str) -> Option<DateTime<Utc>> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).get(server).copied()
    }

    /// Ends every line and takes no more, so each call under way is answered
    /// that its line went before this process does.
    pub fn close(&self) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        self.closed.store(true, Ordering::Relaxed);
        for (_, line) in open.drain() {
            line.waiting.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    /// Waits for a server that isn't here to come back, as after a restart.
    pub async fn wait_for(&self, server: &str, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        loop {
            let arrived = self.arrived.notified();
            tokio::pin!(arrived);
            // Listening before looking, or a line landing in between is missed.
            arrived.as_mut().enable();
            if self.online(server) {
                return true;
            }
            if tokio::time::timeout_at(until, arrived).await.is_err() {
                return self.online(server);
            }
        }
    }

    /// Sends what `ask` makes of a fresh id, and waits up to `limit`.
    pub async fn ask(&self, server: &str, limit: Duration, ask: impl FnOnce(u64) -> Ask) -> Result<Reply, Lost> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let text = serde_json::to_string(&ask(id)).unwrap_or_default();
        let (answer, answered) = oneshot::channel();
        let (out, waiting) = {
            let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            let line = open.get(server).ok_or(Lost::Offline)?;
            line.waiting.lock().unwrap_or_else(|e| e.into_inner()).insert(id, answer);
            (line.out.clone(), line.waiting.clone())
        };
        // However this ends, a caller that hung up included, the id is dropped.
        let _forget = Forget { id, waiting };
        out.try_send(Message::Text(text.into())).map_err(|_| Lost::Offline)?;
        match tokio::time::timeout(limit, answered).await {
            Ok(Ok(reply)) => Ok(reply),
            _ => Err(Lost::Midway),
        }
    }

    /// Runs one server's line until it ends. `renew` reads a fresh ticket and
    /// answers the server it is for and when it ends. `read_so_far` counts
    /// what arrived, as [`Counted`] does.
    pub async fn hold<S, F>(&self, server: String, mut until: i64, socket: S, read_so_far: Arc<AtomicU64>, renew: impl Fn(String) -> F)
    where
        S: Stream<Item = Result<Message, Error>> + Sink<Message, Error = Error> + Unpin + Send + 'static,
        F: std::future::Future<Output = Option<(String, i64)>>,
    {
        let (mut write, mut read) = socket.split();
        let (out, mut queued) = mpsc::channel::<Message>(QUEUE);
        let writer = tokio::spawn(async move {
            while let Some(message) = queued.recv().await {
                if write.send(message).await.is_err() {
                    break;
                }
            }
            let _ = write.close().await;
        });
        let turn = self.next.fetch_add(1, Ordering::Relaxed);
        let waiting = Arc::new(Mutex::new(HashMap::new()));
        // A server dialling again has lost the line before it, whatever we
        // still think of that one: the newer takes its place.
        let line = Line { turn, out: out.clone(), waiting: waiting.clone() };
        {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::Relaxed) {
                return;
            }
            open.insert(server.clone(), line);
        }
        self.arrived.notify_waiters();

        let mut quiet = Instant::now() + wire::IDLE;
        let mut counted = 0;
        let mut check = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                message = read.next() => {
                    let Some(Ok(message)) = message else { break };
                    quiet = Instant::now() + wire::IDLE;
                    match message {
                        Message::Text(text) => match serde_json::from_str::<Tell>(&text) {
                            Ok(Tell::Answer { id, reply }) => {
                                if let Some(answer) = waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                                    let _ = answer.send(reply);
                                }
                            }
                            Ok(Tell::Ticket { ticket }) => match renew(ticket).await {
                                Some((same, ends)) if same == server => until = ends,
                                _ => break,
                            },
                            // A newer server's word for something else.
                            Err(_) => {}
                        },
                        Message::Ping(payload) => { let _ = out.try_send(Message::Pong(payload)); }
                        Message::Close(_) => break,
                        _ => {}
                    }
                }
                _ = check.tick() => {
                    let now = read_so_far.load(Ordering::Relaxed);
                    if now != counted {
                        counted = now;
                        quiet = Instant::now() + wire::IDLE;
                    }
                    let replaced = self.open.lock().unwrap_or_else(|e| e.into_inner()).get(&server).is_none_or(|l| l.turn != turn);
                    if replaced || Instant::now() > quiet || Utc::now().timestamp() > until {
                        break;
                    }
                }
            }
        }
        {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            if open.get(&server).is_some_and(|l| l.turn == turn) {
                open.remove(&server);
                self.seen.lock().unwrap_or_else(|e| e.into_inner()).insert(server, Utc::now());
            }
        }
        // Dropping the senders is what tells each caller its line went.
        waiting.lock().unwrap_or_else(|e| e.into_inner()).clear();
        writer.abort();
    }
}

struct Forget {
    id: u64,
    waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Reply>>>>,
}

impl Drop for Forget {
    fn drop(&mut self) {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.id);
    }
}
