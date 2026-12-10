//! Public links to a session's dev servers, on the machine the dev server
//! runs on, so a link from a server keeps working with the Mac asleep. Each
//! link is an address of its own on Dray's relay, one [`relay::Bridge`] per
//! link, its keys kept in `<home>/share-links/<session>-<port>`, so sharing a
//! port again hands out the link it had before. See #434, #518 and #1999.
//!
//! The relay's addresses are one label each, with certificates in public CT
//! logs, so a link's host alone is soon known to scanners. So a link also
//! carries a key (`?dray=…`), checked here, inside TLS the relay cannot read;
//! a visitor who brought it gets a cookie, so the page's own requests need
//! nothing more.
//!
//! Only a port the session's Browser tab lists can be shared — its agent's
//! own servers, or one started in its checkout — so an agent cannot publish a
//! database or another project's server. A link lasts until it is stopped or
//! the session is settled or deleted; a server restart takes every one with it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use dray_proto::SharedPort;
use http_body_util::{Either, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, HeaderValue, CACHE_CONTROL, CONTENT_TYPE, COOKIE, HOST, ORIGIN, SET_COOKIE, UPGRADE};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

use crate::relay;

/// Under the Dray home: one directory of keys per link, and the spare.
const LINKS_DIR: &str = "share-links";
/// A link's keys made and certified ahead, so the next new link waits on no
/// certificate. Renamed into place by the share that takes it.
const SPARE: &str = "spare";
/// The query parameter carrying a link's key, and the cookie keeping it.
const KEY_PARAM: &str = "dray";
const KEY_COOKIE: &str = "dray_link";

struct Link {
    /// The Host-rewriting proxy the bridge points at. Aborted on drop.
    proxy: JoinHandle<()>,
    /// Dropped with the link, which ends its address and every visitor.
    _bridge: relay::Bridge,
    url: String,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.proxy.abort();
    }
}

#[derive(Default)]
struct Links {
    live: HashMap<(String, u16), Link>,
    /// How many times each link, and (`None`) each session's every link, has
    /// been stopped. A start that waited through the relay publishes only if
    /// neither moved meanwhile, or a stop or a settle landing in that wait
    /// would leave a public link nobody can see.
    stops: HashMap<(String, Option<u16>), u64>,
}

impl Links {
    fn stamp(&self, session: &str, port: u16) -> (u64, u64) {
        let count = |p| self.stops.get(&(session.to_string(), p)).copied().unwrap_or(0);
        (count(None), count(Some(port)))
    }

    fn bump(&mut self, session: &str, port: Option<u16>) {
        *self.stops.entry((session.to_string(), port)).or_default() += 1;
    }
}

static LINKS: LazyLock<Mutex<Links>> = LazyLock::new(Default::default);

fn links() -> std::sync::MutexGuard<'static, Links> {
    LINKS.lock().unwrap_or_else(|e| e.into_inner())
}

async fn links_root() -> anyhow::Result<PathBuf> {
    Ok(crate::store::get_home_app_dir().await?.join(LINKS_DIR))
}

/// A session id as a file name's start: anything but `[A-Za-z0-9_]` as `_`,
/// so `-` only ever separates it from the port.
fn file_safe(session: &str) -> String {
    session.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

fn link_dir(root: &Path, session: &str, port: u16) -> PathBuf {
    root.join(format!("{}-{port}", file_safe(session)))
}

/// Publishes one of the session's dev servers, answering its public URL.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn share_port(session_id: String, port: u16) -> Result<String, String> {
    start(&session_id, port, "app").await
}

/// Takes a link down. Stopping one that is not up is no error.
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn stop_share(session_id: String, port: u16) {
    stop(&session_id, port);
}

/// One session's live links by port, or every session's.
pub fn list(session: Option<&str>) -> Vec<SharedPort> {
    let links = links();
    let mut shares: Vec<SharedPort> = links
        .live
        .iter()
        .filter(|((s, _), _)| session.is_none_or(|session| s == session))
        .map(|((s, port), l)| SharedPort { port: *port, url: l.url.clone(), session_id: s.clone() })
        .collect();
    shares.sort_by(|a, b| (&a.session_id, a.port).cmp(&(&b.session_id, b.port)));
    shares
}

/// One start at a time, so two racing for one port cannot both open a bridge
/// under its keys.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Held while the spare is being certified, so no share renames it mid-way.
static WARMING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `via` is who asked — `app` for the reader, `cli` for an agent — reported
/// beside the feature and nothing else: no port, session or link.
pub async fn start(session: &str, port: u16, via: &'static str) -> Result<String, String> {
    let _held = STARTING.lock().await;
    if let Some(live) = list(Some(session)).into_iter().find(|s| s.port == port) {
        return Ok(live.url);
    }
    let stamp = links().stamp(session, port);
    let listed = crate::local_servers::list_local_servers(session.to_string()).await?;
    if !listed.iter().any(|s| s.port == port) {
        return Err(format!(
            "nothing in this session is serving port {port}. Only the session's own dev servers can be shared."
        ));
    }
    let root = links_root().await.map_err(|e| format!("{e:#}"))?;
    let dir = link_dir(&root, session, port);
    claim(&root, &dir);
    let key = link_key(&dir).map_err(|e| format!("could not keep the link's key: {e}"))?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| format!("could not listen: {e}"))?;
    let target = listener.local_addr().map_err(|e| format!("could not listen: {e}"))?.to_string();
    let front = Arc::new(Front { origin: OnceLock::new(), key: key.clone() });
    let proxy = tokio::spawn(proxy(listener, port, front.clone()));
    let bridge = relay::Bridge::open(&relay::configured().await, target, dir, format!("share {port}"));
    let origin = match bridge.ready().await {
        Ok(origin) => origin,
        Err(e) => {
            proxy.abort();
            return Err(format!("{e:#}"));
        }
    };
    let url = link_url(&origin, &key);
    let _ = front.origin.set(origin);
    let published = {
        let mut links = links();
        let current = links.stamp(session, port) == stamp;
        if current {
            links.live.insert((session.to_string(), port), Link { proxy, _bridge: bridge, url: url.clone() });
        } else {
            proxy.abort();
        }
        current
    };
    // So the next new link waits on no certificate either.
    tokio::spawn(warm());
    if !published {
        return Err("sharing was stopped before the link was ready".into());
    }
    crate::analytics::track("feature_used", serde_json::json!({ "feature": "share", "via": via }));
    Ok(url)
}

fn link_url(origin: &str, key: &str) -> String {
    format!("{}/?{KEY_PARAM}={key}", origin.trim_end_matches('/'))
}

/// Gives `dir` the spare's keys where it has none of its own and the spare
/// is certified. Not while it is being certified, which writes into it.
fn claim(root: &Path, dir: &Path) {
    let Ok(_warming) = WARMING.try_lock() else { return };
    let spare = root.join(SPARE);
    if !dir.exists() && spare.join("cert.pem").exists() {
        let _ = std::fs::rename(&spare, dir);
    }
}

/// The link's key, the same every time it is shared, made on its first.
fn link_key(dir: &Path) -> std::io::Result<String> {
    let path = dir.join("key");
    if let Ok(key) = std::fs::read_to_string(&path) {
        let key = key.trim();
        if !key.is_empty() {
            return Ok(key.to_string());
        }
    }
    std::fs::create_dir_all(dir)?;
    let key = uuid::Uuid::new_v4().simple().to_string();
    crate::store::write_private_atomic(&path, key.as_bytes())?;
    Ok(key)
}

/// Certifies a spare link ahead of the next share, so it waits on no
/// certificate. Only in a home that has shared before: a spare costs the
/// relay a certificate, which a server never sharing would waste. Does
/// nothing where one is ready; a failure is logged and the next share waits.
pub async fn warm() {
    let Ok(root) = links_root().await else { return };
    if !root.exists() {
        return;
    }
    let Ok(_held) = WARMING.try_lock() else { return };
    let spare = root.join(SPARE);
    if spare.join("cert.pem").exists() {
        return;
    }
    // Nothing listens on port 0, so a visitor finding the spare's name in
    // the CT logs is closed at once.
    let bridge = relay::Bridge::open(&relay::configured().await, "127.0.0.1:0".into(), spare, "share spare".into());
    match bridge.ready().await {
        Ok(_) => relay::log("share spare", "certified"),
        Err(e) => relay::log("share spare", &format!("could not certify: {e:#}")),
    }
}

pub fn stop(session: &str, port: u16) {
    let mut links = links();
    links.bump(session, Some(port));
    links.live.remove(&(session.to_string(), port));
}

/// Every link the session has, for settle and delete.
pub fn close_session(session: &str) {
    let mut links = links();
    links.bump(session, None);
    links.live.retain(|(s, _), _| s != session);
}

/// Forgets a deleted session's links for good, so a later session never
/// inherits an address someone was once sent.
pub async fn forget(session: &str) {
    if let Ok(root) = links_root().await {
        forget_in(&root, session);
    }
}

fn forget_in(root: &Path, session: &str) {
    let prefix = format!("{}-", file_safe(session));
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let port = name.to_str().and_then(|n| n.strip_prefix(&prefix));
        if port.is_some_and(|p| p.parse::<u16>().is_ok()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether a share can start without waiting on a certificate, so the row
/// can say which wait the reader is in: the link's own keys, else the spare.
/// A client from before #1999 names no link, and hears about the spare.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn share_ready(session_id: Option<String>, port: Option<u16>) -> bool {
    let Ok(root) = links_root().await else { return true };
    let own = session_id.zip(port).is_some_and(|(s, p)| link_dir(&root, &s, p).join("cert.pem").exists());
    own || root.join(SPARE).join("cert.pem").exists()
}

/// What every connection of one link is checked and rewritten against.
struct Front {
    /// `https://<host>`, once the relay names it.
    origin: OnceLock<String>,
    key: String,
}

/// How a request showed the link's key, if it did.
#[derive(Debug, PartialEq)]
enum Shown {
    Cookie,
    Query,
}

impl Front {
    /// Whether the request carries the key, in its query or cookie. Takes our
    /// cookie out of what reaches the dev server, which never set it.
    fn admit(&self, query: Option<&str>, headers: &mut HeaderMap) -> Option<Shown> {
        let mut carried = false;
        let mut ours = false;
        let mut kept = Vec::new();
        for value in headers.get_all(COOKIE) {
            for pair in value.to_str().unwrap_or_default().split(';').map(str::trim).filter(|p| !p.is_empty()) {
                match pair.split_once('=') {
                    Some((KEY_COOKIE, v)) => {
                        ours = true;
                        carried |= same(v, &self.key);
                    }
                    _ => kept.push(pair.to_string()),
                }
            }
        }
        if ours {
            headers.remove(COOKIE);
            if let Ok(kept) = HeaderValue::from_str(&kept.join("; ")) {
                if !kept.is_empty() {
                    headers.insert(COOKIE, kept);
                }
            }
        }
        if carried {
            return Some(Shown::Cookie);
        }
        let in_query = query.is_some_and(|q| q.split('&').any(|p| p.split_once('=').is_some_and(|(k, v)| k == KEY_PARAM && same(v, &self.key))));
        in_query.then_some(Shown::Query)
    }
}

/// Equal in time independent of where they first differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

type Body = Either<Incoming, Full<Bytes>>;

/// What a visitor without the key gets: the dev server is never reached.
fn refusal() -> Response<Body> {
    const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Link incomplete</title>\
        <p style=\"font:16px system-ui;margin:3em auto;max-width:28em\">This Dray link is missing its key. \
        Open the whole link you were sent, including the part after <code>?</code>.</p>";
    let mut res = Response::new(Either::Right(Full::new(Bytes::from_static(PAGE.as_bytes()))));
    *res.status_mut() = StatusCode::NOT_FOUND;
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// Forwards each connection to `localhost:<port>` as local traffic, once it
/// shows the link's key. The relay forwards bytes untouched, so the visitor's
/// `Host` names the link, and Vite and its kin refuse a Host they do not
/// know. Next's dev server also answers `/_next/*` 403 for any `Origin` but
/// localhost (#527), so the link's own origin is made local too; any other
/// passes untouched, and the dev server still refuses other sites.
async fn proxy(listener: TcpListener, port: u16, front: Arc<Front>) {
    // Owned here, so aborting the share aborts every open connection with it:
    // an idle stream or an HMR socket never ends on its own.
    let mut conns = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((visitor, _)) => drop(conns.spawn(visit(visitor, port, front.clone()))),
                Err(_) => return,
            },
            Some(_) = conns.join_next() => {}
        }
    }
}

/// One visitor's connection, request by request, with WebSocket upgrades
/// (HMR) spliced through whole.
async fn visit(visitor: TcpStream, port: u16, front: Arc<Front>) {
    // The upstream driver and any spliced upgrade, held so they end with this task.
    let tasks = Arc::new(Mutex::new(JoinSet::new()));
    // Dialled on the first request, and again whenever the dev server has
    // closed an idle one, which it may well do before the visitor does.
    let sender = Arc::new(tokio::sync::Mutex::new(None));
    let host = HeaderValue::from_str(&format!("localhost:{port}")).expect("ascii");
    // With the port, to match `Host`, or Next's server actions refuse the pair.
    let local = HeaderValue::from_str(&format!("http://localhost:{port}")).expect("ascii");
    let spliced = tasks.clone();
    let service = hyper::service::service_fn(move |mut req: Request<Incoming>| {
        let (sender, host, local, front, spliced) = (sender.clone(), host.clone(), local.clone(), front.clone(), spliced.clone());
        async move {
            let query = req.uri().query().map(str::to_string);
            let Some(shown) = front.admit(query.as_deref(), req.headers_mut()) else {
                return Ok(refusal());
            };
            req.headers_mut().insert(HOST, host);
            let from_link = req.headers().get(ORIGIN).zip(front.origin.get()).is_some_and(|(o, l)| o.as_bytes() == l.as_bytes());
            if from_link {
                req.headers_mut().insert(ORIGIN, local);
            }
            let upgrading = req.headers().contains_key(UPGRADE).then(|| hyper::upgrade::on(&mut req));
            let mut upstream = sender.lock().await;
            if upstream.as_ref().is_none_or(hyper::client::conn::http1::SendRequest::is_closed) {
                *upstream = Some(dial(port, &spliced).await?);
            }
            let mut res = upstream.as_mut().expect("dialled above").send_request(req).await.map_err(std::io::Error::other)?;
            if let (Some(visitor), StatusCode::SWITCHING_PROTOCOLS) = (upgrading, res.status()) {
                let server = hyper::upgrade::on(&mut res);
                spliced.lock().unwrap().spawn(async move {
                    if let (Ok(visitor), Ok(server)) = tokio::join!(visitor, server) {
                        let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(visitor), &mut TokioIo::new(server)).await;
                    }
                });
            }
            if shown == Shown::Query {
                // Host-only, so no other link or relay address ever sees it.
                let cookie = format!("{KEY_COOKIE}={}; Path=/; Max-Age=2592000; HttpOnly; Secure; SameSite=Lax", front.key);
                res.headers_mut().append(SET_COOKIE, HeaderValue::from_str(&cookie).expect("ascii"));
            }
            Ok::<_, std::io::Error>(res.map(Either::Left))
        }
    });
    let _ = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(visitor), service)
        .with_upgrades()
        .await;
    let mut tasks = std::mem::take(&mut *tasks.lock().unwrap());
    while tasks.join_next().await.is_some() {}
}

/// A connection to the dev server, its driver held in `tasks`.
async fn dial(port: u16, tasks: &Mutex<JoinSet<()>>) -> std::io::Result<hyper::client::conn::http1::SendRequest<Incoming>> {
    // `localhost`, not `127.0.0.1`: a dev server may listen on `::1` alone.
    let upstream = TcpStream::connect(("localhost", port)).await?;
    let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(upstream)).await.map_err(std::io::Error::other)?;
    let mut tasks = tasks.lock().unwrap();
    // Reap drivers of connections the dev server already closed.
    while tasks.try_join_next().is_some() {}
    tasks.spawn(async move { drop(conn.with_upgrades().await) });
    Ok(sender)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const KEY: &str = "k3y";

    fn front(origin: Option<&str>) -> Arc<Front> {
        let origin = origin.map(|o| OnceLock::from(o.to_string())).unwrap_or_default();
        Arc::new(Front { origin, key: KEY.into() })
    }

    #[test]
    fn a_stop_during_the_wait_moves_the_stamp() {
        let mut t = Links::default();
        let before = t.stamp("s", 5173);
        t.bump("s", Some(3000));
        t.bump("other", None);
        assert_eq!(t.stamp("s", 5173), before, "another port or session leaves it");
        t.bump("s", Some(5173));
        assert_ne!(t.stamp("s", 5173), before);
        let before = t.stamp("s", 5173);
        t.bump("s", None);
        assert_ne!(t.stamp("s", 5173), before, "a settle stops every port");
    }

    #[test]
    fn the_key_shows_by_query_or_cookie_and_our_cookie_never_reaches_the_dev_server() {
        let f = front(None);
        let mut h = HeaderMap::new();
        assert_eq!(f.admit(None, &mut h), None);
        assert_eq!(f.admit(Some("dray=wrong"), &mut h), None);
        assert_eq!(f.admit(Some("a=1&dray=k3y"), &mut h), Some(Shown::Query));
        assert_eq!(f.admit(Some("xdray=k3y"), &mut h), None);

        h.insert(COOKIE, HeaderValue::from_static("theme=dark; dray_link=k3y; sid=1"));
        assert_eq!(f.admit(None, &mut h), Some(Shown::Cookie));
        assert_eq!(h.get(COOKIE).unwrap(), "theme=dark; sid=1", "the app's own cookies pass");

        h.insert(COOKIE, HeaderValue::from_static("dray_link=k3y"));
        assert_eq!(f.admit(None, &mut h), Some(Shown::Cookie));
        assert!(h.get(COOKIE).is_none());

        h.insert(COOKIE, HeaderValue::from_static("dray_link=old"));
        assert_eq!(f.admit(None, &mut h), None, "another link's key");
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
    }

    #[test]
    fn a_link_is_its_origin_and_key() {
        assert_eq!(link_url("https://id.relay.drayhq.com", "k"), "https://id.relay.drayhq.com/?dray=k");
        assert_eq!(link_url("https://id.relay.localhost:8443/", "k"), "https://id.relay.localhost:8443/?dray=k");
        assert_eq!(file_safe("a1-b2/../c"), "a1_b2____c");
    }

    #[test]
    fn keys_last_and_a_delete_forgets_only_its_own_links() {
        let root = std::env::temp_dir().join(format!("dray-share-keys-{}", uuid::Uuid::new_v4().simple()));
        let key = link_key(&link_dir(&root, "s-1", 5173)).unwrap();
        assert_eq!(link_key(&link_dir(&root, "s-1", 5173)).unwrap(), key, "shared again, the same key");
        assert_ne!(link_key(&link_dir(&root, "s-1", 3000)).unwrap(), key, "a key per link");
        link_key(&link_dir(&root, "s-10", 80)).unwrap();
        std::fs::create_dir_all(root.join(SPARE)).unwrap();

        forget_in(&root, "s-1");
        let mut left: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["s_10-80", "spare"], "not s-10's, nor the spare");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_certified_spare_becomes_a_new_link() {
        let root = std::env::temp_dir().join(format!("dray-share-spare-{}", uuid::Uuid::new_v4().simple()));
        let spare = root.join(SPARE);
        std::fs::create_dir_all(&spare).unwrap();
        let dir = link_dir(&root, "s", 1);
        claim(&root, &dir);
        assert!(!dir.exists(), "an uncertified spare is left to finish");
        std::fs::write(spare.join("cert.pem"), "x").unwrap();
        std::fs::write(spare.join("identity.pk8"), "id").unwrap();
        claim(&root, &dir);
        assert_eq!(std::fs::read_to_string(dir.join("identity.pk8")).unwrap(), "id");
        assert!(!spare.exists());
        std::fs::create_dir_all(&spare).unwrap();
        std::fs::write(spare.join("cert.pem"), "y").unwrap();
        claim(&root, &dir);
        assert!(spare.exists(), "a link with keys keeps them");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A dev server answering with the Host and Cookie it was sent, the way
    /// Vite judges a Host. Counts the connections it took.
    async fn echo_server() -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        let dialled = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = dialled.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = server.accept().await {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                    let field = |name: &str| head.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("").trim().to_string();
                    let body = format!("{}|{}", field("host: "), field("cookie: "));
                    let reply = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                    let _ = s.write_all(reply.as_bytes()).await;
                });
            }
        });
        (port, dialled)
    }

    async fn get(addr: std::net::SocketAddr, path: &str, extra: &str) -> String {
        let mut visitor = TcpStream::connect(addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nhost: abc.relay.drayhq.com\r\nconnection: close\r\n{extra}\r\n");
        visitor.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        visitor.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn a_visitor_without_the_key_never_reaches_the_dev_server() {
        let (port, dialled) = echo_server().await;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, port, front(None)));

        let bare = get(addr, "/", "").await;
        assert!(bare.starts_with("HTTP/1.1 404"), "{bare}");
        assert!(bare.contains("missing its key"));
        assert_eq!(dialled.load(std::sync::atomic::Ordering::SeqCst), 0, "the dev server never heard of it");

        let keyed = get(addr, "/?dray=k3y", "").await;
        assert!(keyed.starts_with("HTTP/1.1 200"), "{keyed}");
        assert!(keyed.to_lowercase().contains("set-cookie: dray_link=k3y; path=/;"), "{keyed}");
        assert!(keyed.ends_with(&format!("localhost:{port}|")), "{keyed}");

        let cookied = get(addr, "/app.js", "cookie: a=1; dray_link=k3y\r\n").await;
        assert!(cookied.ends_with(&format!("localhost:{port}|a=1")), "{cookied}");
        assert!(!cookied.to_lowercase().contains("set-cookie"), "{cookied}");
    }

    /// A link through a real relay, in a throwaway `DRAY_HOME`: a visitor
    /// reaches the dev server as local traffic only with the key, a dropped
    /// bridge ends the link, and the link comes back the same. `DRAY_RELAY`
    /// names a relay other than relay.drayhq.com, `DRAY_TEST_CA` the CA a
    /// local one signs with.
    ///
    /// ```text
    /// cargo test share::tests::a_link_reaches_the_dev_server -- --ignored --nocapture
    /// ```
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn a_link_reaches_the_dev_server() {
        crate::install_tls();
        let home = std::env::temp_dir().join(format!("dray-share-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("DRAY_HOME", &home);
        let (port, _) = echo_server().await;
        let mut client = reqwest::Client::builder();
        if let Ok(ca) = std::env::var("DRAY_TEST_CA") {
            client = client.add_root_certificate(reqwest::Certificate::from_pem(&std::fs::read(ca).unwrap()).unwrap());
        }
        let client = client.build().unwrap();

        let dir = home.join(LINKS_DIR).join("s-1");
        let key = link_key(&dir).unwrap();
        let open = || async {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let target = listener.local_addr().unwrap().to_string();
            let f = Arc::new(Front { origin: OnceLock::new(), key: key.clone() });
            let proxy = tokio::spawn(proxy(listener, port, f.clone()));
            let t0 = std::time::Instant::now();
            let bridge = relay::Bridge::open(&relay::configured().await, target, dir.clone(), "share test".into());
            let origin = bridge.ready().await.unwrap();
            eprintln!("link {origin} in {:?}", t0.elapsed());
            let _ = f.origin.set(origin.clone());
            (origin, bridge, proxy)
        };
        let reach = |url: String| {
            let client = client.clone();
            async move {
                let t0 = std::time::Instant::now();
                loop {
                    match client.get(&url).send().await {
                        Ok(answer) => break (answer.status().as_u16(), answer.text().await.unwrap()),
                        Err(e) => {
                            assert!(t0.elapsed() < std::time::Duration::from_secs(60), "never reached: {e}");
                            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                        }
                    }
                }
            }
        };

        let (origin, bridge, proxy) = open().await;
        let (status, body) = reach(link_url(&origin, &key)).await;
        assert_eq!((status, body), (200, format!("localhost:{port}|")));
        let (status, _) = reach(format!("{origin}/")).await;
        assert_eq!(status, 404, "the host alone is not enough");

        drop((bridge, proxy));
        let gone = client.get(link_url(&origin, &key)).send().await;
        assert!(gone.as_ref().map_or(true, |a| a.status() != 200), "stopped, it ends: {gone:?}");
        let (again, _bridge, _proxy) = open().await;
        assert_eq!(again, origin, "shared again, the same link");
        let (status, _) = reach(link_url(&origin, &key)).await;
        assert_eq!(status, 200);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// A WebSocket — Vite's hot reload — is spliced through whole after the
    /// upgrade.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn the_proxy_carries_a_websocket() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (s, _) = server.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                ws.send(Message::text(format!("echo {text}"))).await.unwrap();
            }
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, port, front(None)));

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/hmr?dray={KEY}")).await.unwrap();
        for word in ["one", "two"] {
            ws.send(Message::text(word)).await.unwrap();
            let Some(Ok(Message::Text(back))) = ws.next().await else { panic!("no echo") };
            assert_eq!(back.as_str(), format!("echo {word}"));
        }
    }

    /// The link's own `Origin` reaches the dev server as localhost, the way
    /// Next's `/_next/*` and server actions want it; another site's does not.
    #[tokio::test]
    async fn only_the_links_own_origin_is_made_local() {
        const LINK: &str = "https://abc.relay.drayhq.com";
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        let seen = tokio::spawn(async move {
            let mut heads = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = server.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).await.unwrap();
                heads.push(String::from_utf8_lossy(&buf[..n]).to_lowercase());
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await.unwrap();
            }
            heads
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, port, front(Some(LINK))));
        for origin in [LINK, "https://evil.example"] {
            let mut visitor = TcpStream::connect(addr).await.unwrap();
            let req = format!("GET /_next/x.js HTTP/1.1\r\nhost: abc.relay.drayhq.com\r\norigin: {origin}\r\ncookie: dray_link={KEY}\r\n\r\n");
            visitor.write_all(req.as_bytes()).await.unwrap();
            let mut buf = [0u8; 512];
            let _ = visitor.read(&mut buf).await.unwrap();
        }
        let heads = seen.await.unwrap();
        assert!(heads[0].contains(&format!("origin: http://localhost:{port}\r\n")), "{}", heads[0]);
        assert!(heads[1].contains("origin: https://evil.example\r\n"), "{}", heads[1]);
    }

    /// A stream the dev server never ends is closed when the share is.
    #[tokio::test]
    async fn stopping_the_proxy_closes_an_open_relay() {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let proxy = tokio::spawn(proxy(listener, port, front(None)));
        let mut visitor = TcpStream::connect(addr).await.unwrap();
        visitor.write_all(format!("GET /stream?dray={KEY} HTTP/1.1\r\nhost: x\r\n\r\n").as_bytes()).await.unwrap();
        let (mut conn, _) = server.accept().await.unwrap();
        let mut head = [0u8; 256];
        let _ = conn.read(&mut head).await.unwrap();
        proxy.abort();
        let mut rest = Vec::new();
        let closed = tokio::time::timeout(std::time::Duration::from_secs(2), conn.read_to_end(&mut rest)).await;
        assert!(closed.is_ok(), "the relay outlived its proxy");
    }

    /// The dev server sees `Host: localhost:<port>` on every request of a
    /// kept-alive connection, whatever the visitor sent.
    #[tokio::test]
    async fn the_proxy_rewrites_every_host() {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        let seen = tokio::spawn(async move {
            let (mut s, _) = server.accept().await.unwrap();
            let mut heads = String::new();
            let mut buf = [0u8; 4096];
            for _ in 0..2 {
                let n = s.read(&mut buf).await.unwrap();
                heads.push_str(&String::from_utf8_lossy(&buf[..n]));
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await.unwrap();
            }
            heads
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, port, front(None)));

        let mut visitor = TcpStream::connect(addr).await.unwrap();
        let mut buf = [0u8; 4096];
        for path in ["/a", "/b"] {
            let req = format!("GET {path} HTTP/1.1\r\nhost: abc.relay.drayhq.com\r\ncookie: dray_link={KEY}\r\n\r\n");
            visitor.write_all(req.as_bytes()).await.unwrap();
            let n = visitor.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).ends_with("ok"));
        }
        let heads = seen.await.unwrap().to_lowercase();
        assert_eq!(heads.matches(&format!("host: localhost:{port}")).count(), 2, "{heads}");
        assert!(!heads.contains("relay.drayhq.com"), "{heads}");
    }

    /// A dev server dropping an idle connection costs the visitor nothing:
    /// their next request goes out on a fresh one.
    #[tokio::test]
    async fn a_dropped_upstream_is_dialled_again() {
        let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            // One request per connection, then closed, with no `connection: close`.
            while let Ok((mut s, _)) = server.accept().await {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await;
            }
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, port, front(None)));

        let mut visitor = TcpStream::connect(addr).await.unwrap();
        let mut buf = [0u8; 4096];
        for _ in 0..2 {
            visitor.write_all(format!("GET / HTTP/1.1\r\nhost: x\r\ncookie: dray_link={KEY}\r\n\r\n").as_bytes()).await.unwrap();
            let n = visitor.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).ends_with("ok"), "{}", String::from_utf8_lossy(&buf[..n]));
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
}

