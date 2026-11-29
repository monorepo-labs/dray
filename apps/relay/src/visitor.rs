//! Port 443. Every connection's ClientHello is read for its name and nothing
//! more: `<id>.<zone>` is a visitor, its raw TLS carried to that server's
//! bridge, where the server ends it with a key the relay never sees. Only the
//! zone itself, `relay.<domain>`, ends here, under the relay's own
//! certificate: the bridge's WebSocket and the health check.

use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use dray_relay::{Control, Opened};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::bridge::{Bridge, MAX_STREAMS};
use crate::guard::{self, Activity, Cut, Watched};
use crate::{bridge, limits, log, sni, Relay};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// The most an HTTP request head to the relay's own name may hold.
const HEAD_LIMIT: usize = 16 * 1024;
/// The largest bridge message: a data frame is at most 32 KiB and its id, and
/// the biggest control, a CSR, is a few KiB.
const MAX_MESSAGE: usize = 64 * 1024;

/// The relay's own TLS, swapped in when its certificate is issued or renewed.
pub type Own = Arc<RwLock<Option<TlsAcceptor>>>;

/// Port 443 for the life of the process, one task per connection under the caps.
pub async fn listen(relay: Arc<Relay>, listener: TcpListener) {
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                log!("tls.accept_failed", reason = e);
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let ip = limits::ip_key(peer);
        // Dropped without a word or a log line: either would cost more than
        // the connection did.
        if relay.limits.blocked.has(&ip) {
            continue;
        }
        let Ok(slot) = relay.limits.connections.clone().try_acquire_owned() else { continue };
        let _ = stream.set_nodelay(true);
        let relay = relay.clone();
        tokio::spawn(async move {
            arrive(relay, stream, peer.to_string(), ip).await;
            drop(slot);
        });
    }
}

async fn arrive(relay: Arc<Relay>, mut stream: TcpStream, peer: String, ip: String) {
    let started = Instant::now();
    let Some(pending) = relay.limits.pending.hold(&ip) else {
        return log!("visitor.refused", peer = peer, reason = "too_many_pending");
    };
    let (hello, sni) = match tokio::time::timeout(HELLO_TIMEOUT, sni::read_hello(&mut stream)).await {
        Ok(Ok(read)) => read,
        Ok(Err(reason)) => return log!("visitor.refused", peer = peer, reason = reason),
        Err(_) => return log!("visitor.refused", peer = peer, reason = "hello_timeout"),
    };
    drop(pending);
    let io = Prefixed { head: hello, at: 0, inner: stream };
    if sni == relay.zone {
        return own(relay, io, peer, ip).await;
    }
    let Some(id) = dray_relay::server_of(&sni, &relay.zone) else {
        return log!("visitor.refused", peer = peer, sni = sni, reason = "not_a_server_address");
    };
    let limits = &relay.limits;
    if limits.blocked.has(id) {
        return log!("visitor.refused", id = id, peer = peer, reason = "blocked");
    }
    if !limits.stream_ip.take(&ip) {
        return log!("visitor.refused", id = id, peer = peer, reason = "rate_limited_ip");
    }
    let Some(_per_ip) = limits.streams_per_ip.hold(&ip) else {
        return log!("visitor.refused", id = id, peer = peer, reason = "too_many_streams_ip");
    };
    let Some(bridge) = relay.registry.wait_for(id, dray_relay::HOLD).await else {
        return log!("visitor.miss", id = id, peer = peer, waited_ms = started.elapsed().as_millis());
    };
    // The server's own phones and Macs, which a flood from fresh addresses
    // must not lock out: see `limits::Proven`.
    let known = limits.proven.has(id, &ip);
    if !known && !limits.stream_server.take(id) {
        return log!("visitor.refused", id = id, peer = peer, reason = "rate_limited_server");
    }
    if bridge.streams.len() >= MAX_STREAMS && !(known && bridge.evict_unproven()) {
        return log!("visitor.refused", id = id, peer = peer, reason = "too_many_streams");
    }
    let conn = bridge.next_conn();
    let act = Activity::new();
    let opened = bridge.open_visitor(conn, act.clone());
    let _ = bridge.out.control.send(Control::Open { conn, peer: peer.clone(), sni: sni.clone() });
    let held_ms = started.elapsed().as_millis();
    let ended = carry(&bridge, conn, opened, io, &act, || limits.proven.remember(id, &ip)).await;
    let after_s = started.elapsed().as_secs();
    let proven = act.proven.load(std::sync::atomic::Ordering::Relaxed);
    match ended {
        Ok((up, down)) => log!("visitor.close", id = id, conn = conn, peer = peer, up = up, down = down, after_s = after_s, held_ms = held_ms, known = known, proven = proven),
        Err(reason) => log!("visitor.close", id = id, conn = conn, peer = peer, after_s = after_s, held_ms = held_ms, known = known, proven = proven, reason = reason),
    }
}

/// Carries a routed visitor's bytes over its bridge until either side ends
/// it or it misses one of [`guard`]'s deadlines, which resets it on the server.
async fn carry<S>(bridge: &Bridge, conn: u32, opened: Opened, io: S, act: &Arc<Activity>, proven: impl FnOnce()) -> Result<(u64, u64), String>
where
    S: AsyncRead + AsyncWrite + Send + Unpin,
{
    let io = Watched::new(io, act.clone());
    // The pump is dropped on a cut, socket and all: a visitor that reads
    // nothing can leave it parked in a write no reset would wake.
    let (mut ended, mut cut) = tokio::select! {
        ended = bridge.streams.pump(opened, io, bridge.out.clone()) => (ended.map_err(|e| format!("{e:?}")), None),
        cut = guard::watch(act, proven) => (Err(cut.reason().to_string()), Some(cut)),
    };
    if cut.is_none() && act.evicted() {
        cut = Some(Cut::Evicted);
        ended = Err(Cut::Evicted.reason().into());
    }
    bridge.close_visitor(conn, cut.map(Cut::reason));
    ended
}

/// The relay's own name: TLS ends here, then `/healthz`, `/status`, or a
/// server's bridge.
async fn own(relay: Arc<Relay>, io: Prefixed<TcpStream>, peer: String, ip: String) {
    let acceptor = relay.own.read().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(acceptor) = acceptor else {
        return log!("own.refused", peer = peer, reason = "no certificate yet");
    };
    let mut tls = match tokio::time::timeout(HELLO_TIMEOUT, acceptor.accept(io)).await {
        Ok(Ok(tls)) => tls,
        Ok(Err(e)) => return log!("own.tls_failed", peer = peer, reason = e),
        Err(_) => return log!("own.tls_failed", peer = peer, reason = "timeout"),
    };
    let head = match tokio::time::timeout(HELLO_TIMEOUT, read_head(&mut tls)).await {
        Ok(Some(head)) => head,
        _ => return,
    };
    let line = String::from_utf8_lossy(&head[..head.iter().position(|b| *b == b'\r').unwrap_or(head.len())]).to_string();
    if line.starts_with("GET /healthz ") || line.starts_with("GET /status ") {
        let body = if line.starts_with("GET /status ") {
            let (bridges, streams) = relay.registry.counts();
            serde_json::json!({ "instance": relay.instance, "bridges": bridges, "streams": streams }).to_string()
        } else {
            "ok".to_string()
        };
        let reply = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = tls.write_all(reply.as_bytes()).await;
        let _ = tls.shutdown().await;
        return;
    }
    let mut key = None;
    let callback = |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
        if req.uri().path() != dray_relay::BRIDGE_PATH {
            let mut err = ErrorResponse::new(Some("not found".into()));
            *err.status_mut() = StatusCode::NOT_FOUND;
            return Err(err);
        }
        key = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("key=")).map(str::to_string));
        Ok(res)
    };
    let replayed = Prefixed { head, at: 0, inner: tls };
    // Before the attach is checked anyone may send here, and tungstenite's
    // default would assemble a fragmented message of any size in memory.
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    match tokio_tungstenite::accept_hdr_async_with_config(replayed, callback, Some(config)).await {
        Ok(ws) => bridge::serve(relay, ws, key, peer, ip).await,
        Err(e) => log!("bridge.handshake_failed", peer = peer, reason = e),
    }
}

/// An HTTP request head, through its blank line, or `None` past
/// [`HEAD_LIMIT`] or a close. Read whole so the path can be routed on, then
/// replayed to the WebSocket handshake.
pub async fn read_head<S: AsyncRead + Unpin>(stream: &mut S) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > HEAD_LIMIT {
            return None;
        }
        let n = stream.read(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    Some(head)
}

/// A stream with bytes already read put back in front of it.
pub struct Prefixed<S> {
    pub head: Vec<u8>,
    pub at: usize,
    pub inner: S,
}

impl<S: AsyncRead + Unpin> AsyncRead for Prefixed<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        if self.at < self.head.len() {
            let n = (self.head.len() - self.at).min(buf.remaining());
            let at = self.at;
            buf.put_slice(&self.head[at..at + n]);
            self.at += n;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Prefixed<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dray_relay::Ordered;

    /// The hole this closes: a server ends its side, the pump half-closes the
    /// visitor and waits for its FIN, and a visitor that never sends one held
    /// the slot for good.
    #[tokio::test(start_paused = true)]
    async fn a_visitor_ignoring_its_servers_close_gives_its_slot_back() {
        let (bridge, mut controls, mut datas) = Bridge::for_test();
        let act = Activity::new();
        let opened = bridge.open_visitor(7, act.clone());
        let (near, mut visitor) = tokio::io::duplex(4096);
        // A TLS 1.3 client's Finished, then nothing ever again.
        visitor.write_all(&[23, 3, 3, 0, 2, 0, 0]).await.unwrap();
        let carrying = tokio::spawn({
            let bridge = bridge.clone();
            async move { carry(&bridge, 7, opened, near, &act, || {}).await }
        });
        assert!(matches!(datas.recv().await, Some(Ordered::Data(7, _))));
        bridge.streams.end(7);
        let closed = tokio::time::Instant::now();
        let ended = carrying.await.unwrap();
        assert_eq!(ended, Err("linger_timeout".into()));
        assert_eq!(closed.elapsed(), guard::LINGER);
        assert!(bridge.streams.is_empty(), "the slot is free");
        assert!(matches!(controls.try_recv(), Ok(Control::Reset { conn: 7, .. })), "the server is told");
        let mut rest = Vec::new();
        assert_eq!(visitor.read_to_end(&mut rest).await.unwrap(), 0, "the visitor's socket is closed");
    }

    #[tokio::test(start_paused = true)]
    async fn an_evicted_visitor_is_cut_and_its_server_told() {
        let (bridge, mut controls, _datas) = Bridge::for_test();
        let act = Activity::new();
        let opened = bridge.open_visitor(3, act.clone());
        let (near, _visitor) = tokio::io::duplex(4096);
        let carrying = tokio::spawn({
            let bridge = bridge.clone();
            async move { carry(&bridge, 3, opened, near, &act, || {}).await }
        });
        tokio::task::yield_now().await;
        assert!(bridge.evict_unproven());
        assert_eq!(carrying.await.unwrap(), Err("evicted".into()));
        assert!(matches!(controls.try_recv(), Ok(Control::Reset { conn: 3, .. })));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stream_both_sides_close_ends_with_its_counts() {
        let (bridge, _controls, mut datas) = Bridge::for_test();
        let act = Activity::new();
        let opened = bridge.open_visitor(5, act.clone());
        let (near, mut visitor) = tokio::io::duplex(4096);
        visitor.write_all(&[23, 3, 3, 0, 1, 9]).await.unwrap();
        visitor.shutdown().await.unwrap();
        let carrying = tokio::spawn({
            let bridge = bridge.clone();
            async move { carry(&bridge, 5, opened, near, &act, || {}).await }
        });
        assert!(matches!(datas.recv().await, Some(Ordered::Data(5, _))));
        assert!(matches!(datas.recv().await, Some(Ordered::End(5))));
        bridge.streams.end(5);
        assert_eq!(carrying.await.unwrap(), Ok((6, 0)));
    }
}
