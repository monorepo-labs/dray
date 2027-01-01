//! Port 443. Every connection's ClientHello is read for its name and nothing
//! more: `<id>.<zone>` is a visitor, its raw TLS carried to that server's
//! bridge, where the server ends it with a key the relay never sees. Only the
//! zone itself, `relay.<domain>`, ends here, under the relay's own
//! certificate: the bridge's WebSocket and the health check.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use dray_certs::read_head;
use dray_relay::{Control, Opened};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::bridge::{Bridge, MAX_STREAMS};
use crate::guard::{self, Activity, Cut, Watched};
use crate::{bridge, limits, log, sni, Relay};

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a client of the relay's own name may take over reading one answer.
pub const SEND: Duration = Duration::from_secs(10);
/// The largest bridge message: a data frame is at most 32 KiB and its id, and
/// the biggest control, a CSR, is a few KiB.
const MAX_MESSAGE: usize = 64 * 1024;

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
    let io = Prefixed { head: hello, at: 0, inner: stream };
    if sni == relay.zone {
        return own(relay, io, peer, ip, pending).await;
    }
    drop(pending);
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
/// server's bridge. `pending` is held until that bridge is attached.
async fn own<S>(relay: Arc<Relay>, io: S, peer: String, ip: String, pending: limits::Held)
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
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
        let _ = tokio::time::timeout(SEND, async {
            let _ = tls.write_all(reply.as_bytes()).await;
            let _ = tls.shutdown().await;
        })
        .await;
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
    match tokio::time::timeout(SEND, tokio_tungstenite::accept_hdr_async_with_config(replayed, callback, Some(config))).await {
        Ok(Ok(ws)) => bridge::serve(relay, ws, key, peer, ip, pending).await,
        Ok(Err(e)) => log!("bridge.handshake_failed", peer = peer, reason = e),
        Err(_) => log!("bridge.handshake_failed", peer = peer, reason = "timeout"),
    }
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
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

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

    /// A relay for `relay.test` that takes `KEY` as a named one, and a TLS
    /// client that trusts it.
    fn relay_and_client() -> (Arc<Relay>, tokio_rustls::TlsConnector) {
        use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["relay.test".to_string()]).unwrap().self_signed(&key).unwrap();
        let der = CertificateDer::from(cert.der().to_vec());
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let server = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![der.clone()], PrivatePkcs8KeyDer::from(key.serialize_der()).into())
            .unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(der).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let relay = Relay {
            zone: "relay.test".into(),
            public_port: 443,
            instance: "test".into(),
            keys: crate::Keys::parse(&format!("test:{KEY}"), false),
            limits: Default::default(),
            registry: Default::default(),
            issuing: crate::Issuing::new(crate::Issuer::None),
            own: Arc::new(std::sync::RwLock::new(Some(tokio_rustls::TlsAcceptor::from(Arc::new(server))))),
            draining: Default::default(),
        };
        (Arc::new(relay), tokio_rustls::TlsConnector::from(Arc::new(client)))
    }

    const KEY: &str = "a-key-of-the-tests";
    const FROM: &str = "127.0.0.1";

    async fn dial<S>(client: &tokio_rustls::TlsConnector, io: S) -> std::io::Result<tokio_rustls::client::TlsStream<S>>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        client.connect("relay.test".try_into().unwrap(), io).await
    }

    type Bridging<S> = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<S>>;

    /// A server's side of the bridge, as far as the relay's challenge.
    async fn challenged<S>(client: &tokio_rustls::TlsConnector, io: S) -> Option<(Bridging<S>, String)>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let tls = dial(client, io).await.ok()?;
        let url = format!("wss://relay.test{}?key={KEY}", dray_relay::BRIDGE_PATH);
        let (mut ws, _) = tokio_tungstenite::client_async(url, tls).await.ok()?;
        match control(&mut ws).await? {
            Control::Challenge { nonce, .. } => Some((ws, nonce)),
            other => panic!("not a challenge: {other:?}"),
        }
    }

    async fn control<S>(ws: &mut Bridging<S>) -> Option<Control>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        serde_json::from_str(ws.next().await?.ok()?.to_text().ok()?).ok()
    }

    fn attach(nonce: &str) -> Message {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let key = Ed25519KeyPair::from_seed_unchecked(&bridge::random::<32>()).unwrap();
        let attach = Control::Attach {
            protocol: dray_relay::PROTOCOL,
            key: dray_relay::encode_key(key.public_key().as_ref()),
            signature: dray_relay::encode_key(key.sign(&dray_relay::attach_message(nonce)).as_ref()),
            version: "test".into(),
        };
        Message::text(serde_json::to_string(&attach).unwrap())
    }

    async fn listening(relay: &Arc<Relay>) -> std::net::SocketAddr {
        let listener = TcpListener::bind((FROM, 0)).await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(listen(relay.clone(), listener));
        at
    }

    /// Whether `FROM` can hold another connection, once the relay has settled.
    async fn has_room(relay: &Relay) -> bool {
        tokio::time::sleep(Duration::from_millis(300)).await;
        relay.limits.pending.hold(FROM).is_some()
    }

    #[tokio::test]
    async fn a_connection_to_the_relays_name_is_pending_after_tls() {
        let (relay, client) = relay_and_client();
        let at = listening(&relay).await;
        let mut open = Vec::new();
        for _ in 0..limits::PENDING_PER_IP {
            open.push(dial(&client, TcpStream::connect(at).await.unwrap()).await.unwrap());
        }
        assert!(!has_room(&relay).await);
        assert!(dial(&client, TcpStream::connect(at).await.unwrap()).await.is_err(), "one more is closed");
        drop(open);
        assert!(has_room(&relay).await, "given back as they end");
    }

    #[tokio::test]
    async fn a_connection_to_the_relays_name_is_pending_until_it_attaches() {
        let (relay, client) = relay_and_client();
        let at = listening(&relay).await;
        let mut open = Vec::new();
        for _ in 0..limits::PENDING_PER_IP {
            open.push(challenged(&client, TcpStream::connect(at).await.unwrap()).await.unwrap());
        }
        assert!(!has_room(&relay).await);
        let (mut ws, nonce) = open.pop().unwrap();
        ws.send(attach(&nonce)).await.unwrap();
        assert!(matches!(control(&mut ws).await, Some(Control::Attached { .. })));
        assert!(has_room(&relay).await, "attached, it is counted as a bridge instead");
    }

    #[tokio::test]
    async fn one_address_attaches_every_bridge_it_may_hold() {
        let (relay, client) = relay_and_client();
        let at = listening(&relay).await;
        let mut attaching = tokio::task::JoinSet::new();
        for _ in 0..limits::BRIDGES_PER_IP {
            let client = client.clone();
            attaching.spawn(async move {
                loop {
                    if let Some((mut ws, nonce)) = challenged(&client, TcpStream::connect(at).await.unwrap()).await {
                        ws.send(attach(&nonce)).await.unwrap();
                        assert!(matches!(control(&mut ws).await, Some(Control::Attached { .. })));
                        return ws;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            });
        }
        let held = attaching.join_all().await;
        assert_eq!(relay.registry.counts().0, held.len());
        assert!(has_room(&relay).await);
        let (mut ws, nonce) = challenged(&client, TcpStream::connect(at).await.unwrap()).await.unwrap();
        ws.send(attach(&nonce)).await.unwrap();
        assert!(matches!(control(&mut ws).await, Some(Control::AttachError { code, .. }) if code == dray_relay::codes::RATE_LIMITED));
    }

    /// The relay's end of a pipe whose client stops reading once `shut`.
    struct Unread<S> {
        inner: S,
        shut: Arc<std::sync::atomic::AtomicBool>,
    }

    impl<S: AsyncRead + Unpin> AsyncRead for Unread<S> {
        fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_read(cx, buf)
        }
    }

    impl<S: AsyncWrite + Unpin> AsyncWrite for Unread<S> {
        fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
            if self.shut.load(std::sync::atomic::Ordering::SeqCst) {
                return Poll::Pending;
            }
            Pin::new(&mut self.inner).poll_write(cx, buf)
        }
        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_flush(cx)
        }
        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.inner).poll_shutdown(cx)
        }
    }

    /// Runs `own` against a client that stops reading where `client` sets the
    /// flag it is given, and answers whether the relay let go of it.
    async fn lets_go<F>(client: impl FnOnce(tokio_rustls::TlsConnector, tokio::io::DuplexStream, Arc<std::sync::atomic::AtomicBool>) -> F) -> bool
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let (relay, tls) = relay_and_client();
        let (near, far) = tokio::io::duplex(64 * 1024);
        let shut = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let io = Unread { inner: far, shut: shut.clone() };
        let client = tokio::spawn(client(tls, near, shut));
        let pending = relay.limits.pending.hold(FROM).unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(120), own(relay, io, FROM.into(), FROM.into(), pending)).await;
        client.abort();
        ended.is_ok()
    }

    /// Stops the relay's writes once it has nothing left to send.
    async fn stop_reading(shut: &std::sync::atomic::AtomicBool) {
        tokio::time::sleep(Duration::from_millis(10)).await;
        shut.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_nobody_reads_is_given_up() {
        let bridge = format!(
            "GET {} HTTP/1.1\r\nHost: relay.test\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            dray_relay::BRIDGE_PATH
        );
        let mut held = Vec::new();
        for (what, request) in [
            ("healthz", "GET /healthz HTTP/1.1\r\n\r\n".to_string()),
            ("status", "GET /status HTTP/1.1\r\n\r\n".to_string()),
            ("upgrade", bridge.clone()),
            ("another path", bridge.replace(dray_relay::BRIDGE_PATH, "/other")),
        ] {
            let gone = lets_go(move |client, io, shut| async move {
                let mut tls = dial(&client, io).await.unwrap();
                stop_reading(&shut).await;
                tls.write_all(request.as_bytes()).await.unwrap();
                std::future::pending().await
            });
            if !gone.await {
                held.push(what);
            }
        }
        assert!(held.is_empty(), "still held: {held:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_nobody_reads_is_given_up() {
        let gone = lets_go(|client, io, shut| async move {
            let (mut ws, _) = challenged(&client, io).await.unwrap();
            stop_reading(&shut).await;
            ws.send(attach("another nonce")).await.unwrap();
            std::future::pending().await
        });
        assert!(gone.await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_challenge_nobody_reads_is_given_up() {
        let (relay, _) = relay_and_client();
        let (_near, far) = tokio::io::duplex(16);
        let ws = tokio_tungstenite::WebSocketStream::from_raw_socket(far, tokio_tungstenite::tungstenite::protocol::Role::Server, None).await;
        let pending = relay.limits.pending.hold(FROM).unwrap();
        let served = bridge::serve(relay, ws, None, FROM.into(), FROM.into(), pending);
        assert!(tokio::time::timeout(Duration::from_secs(120), served).await.is_ok());
    }
}
