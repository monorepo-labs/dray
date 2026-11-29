//! Deadlines on a visitor once it is routed to a server, so a connection that
//! sends nothing cannot hold one of that server's [`MAX_STREAMS`] slots. The
//! ClientHello's own deadline sits in front of this, in visitor.rs, and holds
//! no server slot.
//!
//! Every client of a server pings within 25s (iOS and Android every 25s, the
//! app and piped ports every 15s), and every server closes an unauthenticated
//! connection within 20s of its TLS handshake (`ADMIT` twice in serve.rs), so
//! each limit sits well clear of both.
//!
//! [`MAX_STREAMS`]: crate::bridge::MAX_STREAMS

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;
use tokio::time::Instant;

/// From being routed to the visitor's first application-data record, which
/// follows its TLS Finished. The server gives a handshake 10s of its own;
/// this is longer, so the relay never cuts one the server would have taken.
pub const HANDSHAKE: Duration = Duration::from_secs(15);
/// Once the server has closed its side, how long the visitor has to close
/// its own. A real client closes as soon as it reads the server's close.
pub const LINGER: Duration = Duration::from_secs(5);
/// No byte either way for this long ends a stream: twelve of the slowest
/// client's pings. Only a suspended or vanished client goes this quiet, and
/// either reconnects the moment it is back.
pub const IDLE: Duration = Duration::from_secs(5 * 60);
/// A stream up this long, and not closed by its server, has passed the
/// server's token check: nothing unauthenticated lives past ~25s. Its
/// address is then [`Proven`](crate::limits::Proven) for that server.
pub const PROVEN_AFTER: Duration = Duration::from_secs(60);

const NEVER: u64 = u64::MAX;

/// What a visitor's stream has done, shared between its I/O and its guard.
/// Times are milliseconds since `base`.
pub struct Activity {
    base: Instant,
    last: AtomicU64,
    /// When the server closed its side; [`NEVER`] while it has not.
    server_closed: AtomicU64,
    secured: AtomicBool,
    pub proven: AtomicBool,
    evicted: AtomicBool,
    /// Wakes the guard for a deadline that moved earlier: an eviction, or
    /// the server's close starting [`LINGER`].
    woken: Notify,
}

impl Activity {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            base: Instant::now(),
            last: AtomicU64::new(0),
            server_closed: AtomicU64::new(NEVER),
            secured: AtomicBool::new(false),
            proven: AtomicBool::new(false),
            evicted: AtomicBool::new(false),
            woken: Notify::new(),
        })
    }

    fn now_ms(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }

    fn at(&self, ms: u64) -> Instant {
        self.base + Duration::from_millis(ms)
    }

    fn touch(&self) {
        self.last.store(self.now_ms(), Ordering::Relaxed);
    }

    /// When the stream was routed, which is when its guard starts.
    pub fn opened(&self) -> Instant {
        self.base
    }

    /// Ends the stream from outside: a proven visitor needs its slot.
    pub fn evict(&self) {
        self.evicted.store(true, Ordering::Relaxed);
        // `notify_one` keeps the wake for a guard not yet waiting.
        self.woken.notify_one();
    }

    /// Whether [`Activity::evict`] ended this stream, which its pump may
    /// notice first, through the reset that freed the slot.
    pub fn evicted(&self) -> bool {
        self.evicted.load(Ordering::Relaxed)
    }
}

/// Why a guard ended its stream, as the close line's `reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    Handshake,
    Linger,
    Idle,
    Evicted,
}

impl Cut {
    pub fn reason(self) -> &'static str {
        match self {
            Cut::Handshake => "handshake_timeout",
            Cut::Linger => "linger_timeout",
            Cut::Idle => "idle_timeout",
            Cut::Evicted => "evicted",
        }
    }
}

/// Waits out `act`'s deadlines and answers the first one missed; runs
/// `proven` once at [`PROVEN_AFTER`]. Never ends on its own otherwise, so it
/// is raced against the stream's pump.
pub async fn watch(act: &Activity, proven: impl FnOnce()) -> Cut {
    let mut proven = Some(proven);
    loop {
        if act.evicted() {
            return Cut::Evicted;
        }
        let now = Instant::now();
        let closed = act.server_closed.load(Ordering::Relaxed);
        let secured = act.secured.load(Ordering::Relaxed);
        let mut next = act.at(act.last.load(Ordering::Relaxed)) + IDLE;
        if now >= next {
            return Cut::Idle;
        }
        if !secured {
            let due = act.opened() + HANDSHAKE;
            if now >= due {
                return Cut::Handshake;
            }
            next = next.min(due);
        }
        if closed != NEVER {
            let due = act.at(closed) + LINGER;
            if now >= due {
                return Cut::Linger;
            }
            next = next.min(due);
        } else if proven.is_some() {
            let due = act.opened() + PROVEN_AFTER;
            if now >= due && secured {
                act.proven.store(true, Ordering::Relaxed);
                (proven.take().expect("checked"))();
            } else if now < due {
                next = next.min(due);
            }
        }
        tokio::select! {
            _ = tokio::time::sleep_until(next) => {}
            _ = act.woken.notified() => {}
        }
    }
}

/// A visitor's socket, reporting each byte moved and its server's close to
/// an [`Activity`], and watching its TLS records for the first application data.
pub struct Watched<S> {
    pub inner: S,
    pub act: Arc<Activity>,
    records: Records,
}

impl<S> Watched<S> {
    pub fn new(inner: S, act: Arc<Activity>) -> Self {
        Self { inner, act, records: Records::default() }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Watched<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let polled = Pin::new(&mut self.inner).poll_read(cx, buf);
        let read = &buf.filled()[before..];
        if !read.is_empty() {
            self.act.touch();
            if !self.act.secured.load(Ordering::Relaxed) && self.records.feed(read) {
                self.act.secured.store(true, Ordering::Relaxed);
            }
        }
        polled
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Watched<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        let polled = Pin::new(&mut self.inner).poll_write(cx, buf);
        if matches!(polled, Poll::Ready(Ok(n)) if n > 0) {
            self.act.touch();
        }
        polled
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    /// The pump shuts the visitor's side down only on the server's `end`.
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let now = self.act.now_ms();
        if self.act.server_closed.compare_exchange(NEVER, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            self.act.woken.notify_one();
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Walks the TLS record headers in what a client sends, however the reads
/// split them, until one carries application data (type 23): in TLS 1.3 the
/// client's Finished itself, in 1.2 the request that follows it.
#[derive(Default)]
struct Records {
    header: [u8; 5],
    have: usize,
    skip: usize,
}

impl Records {
    fn feed(&mut self, mut data: &[u8]) -> bool {
        while !data.is_empty() {
            if self.skip > 0 {
                let n = self.skip.min(data.len());
                self.skip -= n;
                data = &data[n..];
                continue;
            }
            self.header[self.have] = data[0];
            self.have += 1;
            data = &data[1..];
            if self.have == 5 {
                if self.header[0] == 23 {
                    return true;
                }
                self.skip = u16::from_be_bytes([self.header[3], self.header[4]]) as usize;
                self.have = 0;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn record(kind: u8, len: usize) -> Vec<u8> {
        let mut r = vec![kind, 3, 3];
        r.extend_from_slice(&(len as u16).to_be_bytes());
        r.extend(std::iter::repeat_n(0x17, len));
        r
    }

    #[test]
    fn records_find_the_first_application_data_however_split() {
        // A hello and a change-cipher-spec whose bodies are full of 23s, then data.
        let mut flight = record(22, 300);
        flight.extend(record(20, 1));
        let before = flight.len();
        flight.extend(record(23, 40));
        for split in [1, 2, 3, 5, 7, 64, flight.len()] {
            let mut r = Records::default();
            let mut seen = None;
            for (i, chunk) in flight.chunks(split).enumerate() {
                if r.feed(chunk) {
                    seen = Some(i * split + chunk.len());
                    break;
                }
            }
            let at = seen.unwrap_or_else(|| panic!("no data found at split {split}"));
            assert!(at > before && at <= before + 5 + split, "split {split}: at {at}");
        }
        let mut r = Records::default();
        assert!(!r.feed(&record(22, 300)), "a handshake record is not data");
    }

    #[tokio::test(start_paused = true)]
    async fn a_visitor_that_never_finishes_its_handshake_is_cut() {
        let act = Activity::new();
        let started = Instant::now();
        assert_eq!(watch(&act, || {}).await, Cut::Handshake);
        assert_eq!(started.elapsed(), HANDSHAKE);
    }

    /// A stream whose server has closed, and a visitor that never does.
    #[tokio::test(start_paused = true)]
    async fn a_visitor_left_open_after_its_server_closes_is_cut() {
        let act = Activity::new();
        let (near, mut far) = tokio::io::duplex(1024);
        let mut io = Watched::new(near, act.clone());
        far.write_all(&record(23, 10)).await.unwrap();
        let mut buf = [0u8; 64];
        let _ = io.read(&mut buf).await.unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
        io.shutdown().await.unwrap();
        let closed = Instant::now();
        assert_eq!(watch(&act, || {}).await, Cut::Linger);
        assert_eq!(closed.elapsed(), LINGER);
    }

    #[tokio::test(start_paused = true)]
    async fn pings_keep_a_stream_up_and_silence_ends_it() {
        let act = Activity::new();
        let (near, mut far) = tokio::io::duplex(1024);
        let mut io = Watched::new(near, act.clone());
        let proven = Arc::new(AtomicBool::new(false));
        let guard = tokio::spawn({
            let (act, proven) = (act.clone(), proven.clone());
            async move { watch(&act, move || proven.store(true, Ordering::Relaxed)).await }
        });
        far.write_all(&record(23, 10)).await.unwrap();
        let mut buf = [0u8; 64];
        let _ = io.read(&mut buf).await.unwrap();
        // An hour of a phone's 25s pings, each answered.
        for _ in 0..(3600 / 25) {
            tokio::time::sleep(Duration::from_secs(25)).await;
            far.write_all(&record(23, 4)).await.unwrap();
            let _ = io.read(&mut buf).await.unwrap();
            io.write_all(b"pong").await.unwrap();
            let _ = far.read(&mut buf).await.unwrap();
        }
        assert!(!guard.is_finished(), "an hour of pings is never cut");
        assert!(proven.load(Ordering::Relaxed) && act.proven.load(Ordering::Relaxed));
        let quiet = Instant::now();
        assert_eq!(guard.await.unwrap(), Cut::Idle);
        assert_eq!(quiet.elapsed(), IDLE);
    }

    #[tokio::test(start_paused = true)]
    async fn bytes_from_the_server_alone_keep_a_stream_up() {
        let act = Activity::new();
        let (near, mut far) = tokio::io::duplex(1 << 20);
        let mut io = Watched::new(near, act.clone());
        far.write_all(&record(23, 10)).await.unwrap();
        let mut buf = [0u8; 64];
        let _ = io.read(&mut buf).await.unwrap();
        let guard = tokio::spawn({
            let act = act.clone();
            async move { watch(&act, || {}).await }
        });
        // A long download: the visitor sends nothing for ten minutes.
        for _ in 0..600 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            io.write_all(&[0; 512]).await.unwrap();
        }
        assert!(!guard.is_finished());
        guard.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_closed_by_its_server_is_never_proven() {
        let act = Activity::new();
        let (near, mut far) = tokio::io::duplex(1024);
        let mut io = Watched::new(near, act.clone());
        far.write_all(&record(23, 10)).await.unwrap();
        let mut buf = [0u8; 64];
        let _ = io.read(&mut buf).await.unwrap();
        io.shutdown().await.unwrap();
        let mut proven = false;
        assert_eq!(watch(&act, || proven = true).await, Cut::Linger);
        assert!(!proven && !act.proven.load(Ordering::Relaxed));
    }

    /// The guard sleeps toward a deadline minutes off; a close must wake it.
    #[tokio::test(start_paused = true)]
    async fn a_close_long_after_proving_still_lingers_five_seconds() {
        let act = Activity::new();
        let (near, mut far) = tokio::io::duplex(1024);
        let mut io = Watched::new(near, act.clone());
        far.write_all(&record(23, 10)).await.unwrap();
        let mut buf = [0u8; 64];
        let _ = io.read(&mut buf).await.unwrap();
        let guard = tokio::spawn({
            let act = act.clone();
            async move { watch(&act, || {}).await }
        });
        tokio::time::sleep(PROVEN_AFTER + Duration::from_secs(40)).await;
        assert!(act.proven.load(Ordering::Relaxed));
        io.shutdown().await.unwrap();
        let closed = Instant::now();
        assert_eq!(guard.await.unwrap(), Cut::Linger);
        assert_eq!(closed.elapsed(), LINGER);
    }

    #[tokio::test(start_paused = true)]
    async fn an_eviction_ends_the_watch_even_before_it_waits() {
        let act = Activity::new();
        act.evict();
        assert_eq!(watch(&act, || {}).await, Cut::Evicted);
    }
}
