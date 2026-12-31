//! The two doors: assistants post to the root, or to `/mcp`, and servers dial
//! `/v1/server`.

use std::{
    collections::HashMap,
    convert::Infallible,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use dray_certs::{ip_key, Counts, Held, Slot};
use dray_mcp::wire;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header, Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
};
use tokio_tungstenite::{
    tungstenite::{
        handshake::derive_accept_key,
        protocol::{Role, WebSocketConfig},
    },
    WebSocketStream,
};

use crate::{
    guide,
    health::Health,
    lines::{Counted, Lines},
    protocol,
    router::{Everywhere, Found},
    site::{No, Site, SITE_AWAY},
    watch::Watched,
};

const BODY_LIMIT: usize = 1 << 20;
const HEADERS: Duration = Duration::from_secs(10);
/// How long a caller may take over TLS before it has said a word.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// How long a caller may take over sending its body.
const BODY: Duration = Duration::from_secs(30);
/// Bad tokens one address may send in a minute, each a question to the site.
/// High, as one cloud assistant's users share a few addresses.
const BAD_TOKENS: u32 = 300;
const MINUTE: Duration = Duration::from_secs(60);
/// Connections open at once, servers' lines aside: hyper lets go of those.
const AT_ONCE: usize = 8192;
/// Of those, how many one address may hold that have not signed in yet. High,
/// as one cloud assistant's users share a few addresses: each is signed in, and
/// off this count, moments after it connects.
const ARRIVING: usize = 1024;
/// Servers' lines held at once: past it a new server is told to try again, so
/// open files (`LimitNOFILE`, 65,536) are left for calls.
const LINES: usize = 40_000;
/// Read at a time from a server's line, and held for as long as it is open:
/// the default 128 KB was nearly all a line cost.
const LINE_BUFFER: usize = 4 << 10;
/// The assistants that run in a browser tab or say which site they act for.
/// Any other page's `Origin` is refused, against DNS rebinding; most clients
/// are servers and send none.
const ASSISTANT_ORIGINS: [&str; 6] = [
    "https://claude.ai",
    "https://claude.com",
    "https://chatgpt.com",
    "https://grok.com",
    "https://www.cursor.com",
    "https://cursor.com",
];

pub struct Service {
    /// This service's own address, which every token and ticket names.
    pub origin: String,
    pub site: Site,
    pub lines: Lines,
    pub found: Found,
    pub health: Health,
    bad: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    most: usize,
}

impl Service {
    pub fn new(origin: String, site: Site) -> Service {
        Service {
            origin,
            site,
            lines: Lines::default(),
            found: Found::default(),
            health: Health::default(),
            bad: Mutex::default(),
            most: LINES,
        }
    }

    fn guessing(&self, from: IpAddr) -> bool {
        let bad = self.bad.lock().unwrap_or_else(|e| e.into_inner());
        bad.get(&from).is_some_and(|(since, n)| since.elapsed() < MINUTE && *n >= BAD_TOKENS)
    }

    fn guessed(&self, from: IpAddr) {
        let mut bad = self.bad.lock().unwrap_or_else(|e| e.into_inner());
        let count = bad.entry(from).or_insert((Instant::now(), 0));
        if count.0.elapsed() >= MINUTE {
            *count = (Instant::now(), 0);
        }
        count.1 += 1;
    }

    /// Drops what is only held to be used again soon.
    pub fn forget_old(&self) {
        self.site.forget_old();
        self.bad.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, (since, _)| since.elapsed() < MINUTE);
    }
}

/// Who is on a connection, and its place among those its address holds that
/// have yet to sign in.
struct Caller {
    ip: IpAddr,
    arriving: Mutex<Option<Held>>,
}

impl Caller {
    fn signed_in(&self) {
        self.arriving.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Serves whoever arrives, over TLS where `tls` is given. Until that holds a
/// certificate, everyone is hung up on.
pub async fn listen(listener: TcpListener, service: Arc<Service>, tls: Option<Slot>) {
    // Behind someone else's TLS, everyone comes from that proxy's address.
    let arriving = if tls.is_some() { ARRIVING } else { AT_ONCE };
    listen_within(listener, service, tls, AT_ONCE, arriving).await
}

async fn listen_within(listener: TcpListener, service: Arc<Service>, tls: Option<Slot>, at_once: usize, arriving: usize) {
    let room = Arc::new(tokio::sync::Semaphore::new(at_once));
    let arriving = Counts::new(arriving);
    loop {
        let Ok(turn) = room.clone().acquire_owned().await else { return };
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            // Out of file handles, say: the next try is no better at once.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Some(held) = arriving.hold(&ip_key(peer)) else {
            service.health.count("address_full");
            continue;
        };
        let _ = stream.set_nodelay(true);
        let service = service.clone();
        let from = Caller { ip: peer.ip(), arriving: Mutex::new(Some(held)) };
        let tls = tls.as_ref().map(|slot| slot.read().unwrap_or_else(|e| e.into_inner()).clone());
        tokio::spawn(async move {
            match tls {
                None => connection(stream, from, service).await,
                Some(None) => service.health.count("no_certificate"),
                Some(Some(tls)) => {
                    if let Ok(Ok(stream)) = tokio::time::timeout(HANDSHAKE, tls.accept(stream)).await {
                        connection(stream, from, service).await;
                    }
                }
            }
            drop(turn);
        });
    }
}

async fn connection<S>(stream: S, from: Caller, service: Arc<Service>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let from = Arc::new(from);
    let handler = hyper::service::service_fn(move |req| {
        let (service, from) = (service.clone(), from.clone());
        async move { Ok::<_, Infallible>(handle(req, &from, service).await) }
    });
    // An idle one is closed with the wait for its next headers.
    let _ = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADERS)
        .serve_connection(TokioIo::new(stream), handler)
        .with_upgrades()
        .await;
}

type Answer = Response<Full<Bytes>>;

/// Where a sign-in's details are read (RFC 9728), with the address's own path after it.
const RESOURCE: &str = "/.well-known/oauth-protected-resource";

/// The addresses an assistant may be given, each as what follows the origin.
/// Clients compare the one they were given with the one named back, so each
/// names itself. `/mcp` came first and people are connected through it.
fn address(path: &str) -> Option<&'static str> {
    match path {
        "/" => Some(""),
        "/mcp" => Some("/mcp"),
        _ => None,
    }
}

fn reply(status: StatusCode, content_type: &'static str, body: impl Into<Bytes>) -> Answer {
    let mut answer = Response::new(Full::new(body.into()));
    *answer.status_mut() = status;
    if !content_type.is_empty() {
        answer.headers_mut().insert(header::CONTENT_TYPE, header::HeaderValue::from_static(content_type));
    }
    answer.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    answer
}

fn json_reply(status: StatusCode, body: &Value) -> Answer {
    reply(status, "application/json", body.to_string())
}

fn refusal(status: StatusCode, code: i64, why: &str) -> Answer {
    json_reply(status, &protocol::error(Value::Null, code, why))
}

async fn handle(req: Request<Incoming>, from: &Caller, service: Arc<Service>) -> Answer {
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.split_once(' '))
        .filter(|(kind, _)| kind.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim().to_string());
    if let Some(address) = address(req.uri().path()) {
        return assistant(req, address, bearer, from, &service).await;
    }
    match (req.method(), req.uri().path()) {
        (&Method::GET, RESOURCE) => json_reply(StatusCode::OK, &resource(&service.origin, &service.site.base)),
        (&Method::GET, path) if path.strip_prefix(RESOURCE) == Some("/mcp") => {
            json_reply(StatusCode::OK, &resource(&format!("{}/mcp", service.origin), &service.site.base))
        }
        (&Method::GET, wire::PATH) => dial(req, bearer, service).await,
        (&Method::GET, "/health") => reply(StatusCode::OK, "text/plain", "ok"),
        _ => reply(StatusCode::NOT_FOUND, "", ""),
    }
}

async fn assistant(req: Request<Incoming>, address: &str, bearer: Option<String>, from: &Caller, service: &Service) -> Answer {
    match *req.method() {
        Method::POST => call(req, address, bearer, from, service).await,
        // Someone holding the address and wanting in, not a client after a stream.
        Method::GET if bearer.is_none() && !accepts(&req, "text/event-stream") => {
            // A browser, or an assistant's page reader, asks for these where
            // `curl` takes anything.
            let pages = accepts(&req, "text/html") || accepts(&req, "text/markdown");
            let text = if pages { guide::pointer } else { guide::text };
            let url = format!("{}{address}", service.origin);
            reply(StatusCode::OK, "text/plain; charset=utf-8", text(&url, &service.site.base))
        }
        // No server-sent stream and no sessions to end: both are optional.
        _ => {
            let mut answer = reply(StatusCode::METHOD_NOT_ALLOWED, "", "");
            answer.headers_mut().insert(header::ALLOW, header::HeaderValue::from_static("POST"));
            answer
        }
    }
}

fn accepts(req: &Request<Incoming>, kind: &str) -> bool {
    req.headers().get(header::ACCEPT).and_then(|a| a.to_str().ok()).is_some_and(|a| a.contains(kind))
}

/// Who signs people in at `url` (RFC 9728).
fn resource(url: &str, site: &str) -> Value {
    json!({
        "resource": url,
        "resource_name": "Dray",
        "authorization_servers": [format!("{site}/api/auth")],
        "scopes_supported": ["dray:read", "dray:full"],
        "bearer_methods_supported": ["header"],
    })
}

async fn call(req: Request<Incoming>, address: &str, bearer: Option<String>, from: &Caller, service: &Service) -> Answer {
    // Against a page rebinding its name here; the token is what lets a call in.
    let welcome = req.headers().get(header::ORIGIN).is_none_or(|o| o.to_str().is_ok_and(|o| origin_ok(o, &service.origin)));
    if !welcome {
        return refusal(StatusCode::FORBIDDEN, -32600, "origin not allowed");
    }
    let Some(token) = bearer else { return unauthorized(service, address) };
    if service.guessing(from.ip) {
        service.health.count("too_many_bad_tokens");
        return refusal(StatusCode::TOO_MANY_REQUESTS, -32000, "Too many sign-ins that don't work. Wait a minute.");
    }
    let session = match service.site.session(&token).await {
        Ok(session) => session,
        Err(No::Token) => {
            service.guessed(from.ip);
            return unauthorized(service, address);
        }
        // Not a 401: that would send the assistant to sign in again, and a
        // sign-in needs the site too.
        Err(No::Site) => {
            service.health.count("site");
            return refusal(StatusCode::SERVICE_UNAVAILABLE, -32000, SITE_AWAY);
        }
    };
    from.signed_in();
    let headers = req.headers().clone();
    let body = tokio::time::timeout(BODY, Limited::new(req.into_body(), BODY_LIMIT).collect()).await;
    let bytes = match body {
        Ok(Ok(body)) => body.to_bytes(),
        Ok(Err(_)) => return refusal(StatusCode::PAYLOAD_TOO_LARGE, -32600, "request too large"),
        Err(_) => return refusal(StatusCode::REQUEST_TIMEOUT, -32600, "request too slow"),
    };
    let tools = Everywhere {
        session,
        lines: &service.lines,
        found: &service.found,
        health: &service.health,
        site: &service.site.base,
        on: Mutex::default(),
    };
    let tools = Watched::new(tools, &service.site, &token);
    match protocol::serve(&bytes, &headers, &tools).await {
        // A batch goes back whole: its other calls may have changed something.
        (_, Some(answer)) if tools.signed_out() && !answer.is_array() => unauthorized(service, address),
        (status, Some(answer)) => json_reply(status, &answer),
        (status, None) => reply(status, "", ""),
    }
}

fn origin_ok(origin: &str, own: &str) -> bool {
    if origin == own || ASSISTANT_ORIGINS.contains(&origin) {
        return true;
    }
    let Some(rest) = origin.strip_prefix("http://") else { return false };
    // The whole authority, and never with a userinfo part: `localhost:80@evil`
    // names `evil`, not localhost, so match the host itself, not a prefix.
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[').and(authority.find(']')) {
        Some(end) => &authority[..=end],
        None => authority.split(':').next().unwrap_or_default(),
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

/// No good token. The pointer is what starts a sign-in: Claude ignores it on
/// anything but a 401.
fn unauthorized(service: &Service, address: &str) -> Answer {
    let origin = &service.origin;
    let how = format!("Not signed in. GET {origin}{address} says how to connect, in plain text.");
    let mut answer = json_reply(StatusCode::UNAUTHORIZED, &json!({ "error": "invalid_token", "error_description": how }));
    let challenge = format!("Bearer resource_metadata=\"{origin}{RESOURCE}{address}\", scope=\"dray:read dray:full\"");
    if let Ok(challenge) = challenge.parse() {
        answer.headers_mut().insert(header::WWW_AUTHENTICATE, challenge);
    }
    answer
}

/// A server dialling in, let through on its ticket from drayhq.com.
async fn dial(mut req: Request<Incoming>, ticket: Option<String>, service: Arc<Service>) -> Answer {
    let upgrade = |name| req.headers().get(name).and_then(|h: &header::HeaderValue| h.to_str().ok()).unwrap_or_default().to_lowercase();
    let key = req.headers().get(header::SEC_WEBSOCKET_KEY).cloned();
    let Some(key) = key.filter(|_| upgrade(header::UPGRADE) == "websocket" && upgrade(header::CONNECTION).contains("upgrade")) else {
        return reply(StatusCode::UPGRADE_REQUIRED, "", "");
    };
    let held = match &ticket {
        Some(ticket) => service.site.ticket(ticket, &service.origin).await,
        None => None,
    };
    let Some((server, until)) = held else {
        service.health.count("bad_ticket");
        return reply(StatusCode::UNAUTHORIZED, "", "");
    };
    // One dialling again takes its own place back.
    if service.lines.count() >= service.most && !service.lines.online(&server) {
        service.health.count("full");
        return reply(StatusCode::SERVICE_UNAVAILABLE, "", "");
    }
    let on = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        let Ok(io) = on.await else { return };
        let read = Arc::default();
        let io = Counted { io: TokioIo::new(io), read: Arc::clone(&read) };
        let config = WebSocketConfig::default().read_buffer_size(LINE_BUFFER).max_message_size(Some(wire::MAX_MESSAGE)).max_frame_size(Some(wire::MAX_MESSAGE));
        let socket = WebSocketStream::from_raw_socket(io, Role::Server, Some(config)).await;
        let renew = |ticket: String| {
            let service = service.clone();
            async move { service.site.ticket(&ticket, &service.origin).await }
        };
        service.lines.hold(server, until, socket, read, renew).await;
    });
    let mut answer = reply(StatusCode::SWITCHING_PROTOCOLS, "", "");
    let headers = answer.headers_mut();
    headers.insert(header::UPGRADE, header::HeaderValue::from_static("websocket"));
    headers.insert(header::CONNECTION, header::HeaderValue::from_static("Upgrade"));
    if let Ok(accept) = derive_accept_key(key.as_bytes()).parse() {
        headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
    }
    answer
}

#[cfg(test)]
mod tests;
