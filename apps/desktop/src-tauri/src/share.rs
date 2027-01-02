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
//! Each new address costs the relay a certificate, so addresses are reused:
//! a settled or deleted session's link keys go back to a pool with their link
//! key removed, and a new link takes one from there before minting its own.
//! Whoever kept the old link holds the old key, which opens nothing now.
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
use hyper::header::{HeaderMap, HeaderName, HeaderValue, CACHE_CONTROL, CONTENT_TYPE, COOKIE, HOST, ORIGIN, REFERER, SET_COOKIE, UPGRADE};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

use crate::relay;

/// Under the Dray home: one directory of keys per link, and the pool.
const LINKS_DIR: &str = "share-links";
/// Certified addresses no link holds, each a directory renamed into place by
/// the new link that takes it: retired links' and the one [`warm`] makes.
const POOL: &str = "pool";
/// Pool entries kept; past this a retired link's keys are deleted. Each one
/// renews its certificate when taken, so a bigger pool saves nothing more.
const POOL_MAX: usize = 8;
/// Where [`warm`] certifies a pool entry, out of [`claim`]'s sight until done.
const WARMING_PREFIX: &str = ".warming-";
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

/// One [`warm`] at a time, so two never certify an entry each.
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

/// Gives `dir` a pooled address where it has none of its own: the one whose
/// certificate is newest, so it renews last.
fn claim(root: &Path, dir: &Path) {
    if dir.exists() {
        return;
    }
    let Some(entry) = pooled(root).into_iter().next() else { return };
    if std::fs::rename(&entry, dir).is_ok() {
        // Retire removed it already; never let an old key open a new link.
        let _ = std::fs::remove_file(dir.join("key"));
    }
}

/// Certified pool entries, newest certificate first.
fn pooled(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root.join(POOL)) else { return Vec::new() };
    let mut certified: Vec<_> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| Some((std::fs::metadata(e.path().join("cert.pem")).ok()?.modified().ok()?, e.path())))
        .collect();
    certified.sort_by(|a, b| b.0.cmp(&a.0));
    certified.into_iter().map(|(_, path)| path).collect()
}

/// A session's link keys, back to the pool with their link key gone, or
/// deleted where the pool is full or they never got a certificate.
fn retire(root: &Path, session: &str) {
    let prefix = format!("{}-", file_safe(session));
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_str().and_then(|n| n.strip_prefix(&prefix)).is_some_and(|p| p.parse::<u16>().is_ok()) {
            continue;
        }
        let dir = entry.path();
        let unkeyed = match std::fs::remove_file(dir.join("key")) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        let pooled = unkeyed
            && dir.join("cert.pem").exists()
            && pooled(root).len() < POOL_MAX
            && std::fs::create_dir_all(root.join(POOL)).is_ok()
            && std::fs::rename(&dir, root.join(POOL).join(uuid::Uuid::new_v4().simple().to_string())).is_ok();
        if !pooled {
            let _ = std::fs::remove_dir_all(&dir);
        }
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

/// Keeps one certified address in the pool ahead of the next share, so it
/// waits on no certificate. Only in a home that has shared before: an
/// address costs the relay a certificate, which a server never sharing would
/// waste. A failure is logged and the next share waits.
pub async fn warm() {
    let Ok(root) = links_root().await else { return };
    if !root.exists() {
        return;
    }
    let Ok(_held) = WARMING.try_lock() else { return };
    if !pooled(&root).is_empty() {
        return;
    }
    let pool = root.join(POOL);
    // One an earlier warm left half done, so its keys are not wasted.
    let left = std::fs::read_dir(&pool)
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(WARMING_PREFIX))
        .map(|e| e.path());
    let dir = left.unwrap_or_else(|| pool.join(format!("{WARMING_PREFIX}{}", uuid::Uuid::new_v4().simple())));
    // Nothing listens on port 0, so a visitor finding the name in the CT
    // logs is closed at once.
    let bridge = relay::Bridge::open(&relay::configured().await, "127.0.0.1:0".into(), dir.clone(), "share pool".into());
    let certified = bridge.ready().await;
    drop(bridge);
    match certified {
        Ok(_) => {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().trim_start_matches(WARMING_PREFIX).to_string();
            let _ = std::fs::rename(&dir, pool.join(name));
            relay::log("share pool", "certified");
        }
        Err(e) => relay::log("share pool", &format!("could not certify: {e:#}")),
    }
}

pub fn stop(session: &str, port: u16) {
    let mut links = links();
    links.bump(session, Some(port));
    links.live.remove(&(session.to_string(), port));
}

/// Every link the session has, for settle and delete. Its addresses go back
/// to the pool: a settled session shares nothing more.
pub async fn close_session(session: &str) {
    {
        let mut links = links();
        links.bump(session, None);
        links.live.retain(|(s, _), _| s != session);
    }
    if let Ok(root) = links_root().await {
        retire(&root, session);
    }
}

/// Whether a share can start without waiting on a certificate, so the row
/// can say which wait the reader is in: the link's own keys, else the pool.
/// A client from before #1999 names no link, and hears about the pool.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn share_ready(session_id: Option<String>, port: Option<u16>) -> bool {
    let Ok(root) = links_root().await else { return true };
    let own = session_id.zip(port).is_some_and(|(s, p)| link_dir(&root, &s, p).join("cert.pem").exists());
    own || !pooled(&root).is_empty()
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
    /// `stale`: the browser still holds an earlier link's key for this
    /// address, so what that link's app left in it is cleared.
    Query { stale: bool },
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
        in_query.then_some(Shown::Query { stale: ours })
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
                Err(e) => crate::serve::accept_failed("share", &e).await,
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
            // The key is a bearer secret. Once admitted it must not ride on to
            // the dev server, whose access log would keep the whole request
            // line; the cookie carries it from here on. (The browser's address
            // bar still holds it — the `Referer` that carries cross-origin is
            // governed by the policy set below, not by this strip.)
            *req.uri_mut() = without_key(req.uri());
            // The shared page's own same-origin requests carry the page URL —
            // key and all — in `Referer`, which a `same-origin` policy sends in
            // full. Drop the key from it here, or the dev server's log catches
            // it anyway. A value we cannot rebuild is removed rather than left.
            if let Some(clean) = req.headers().get(REFERER).and_then(|v| v.to_str().ok()).map(referer_without_key) {
                match HeaderValue::from_str(&clean) {
                    Ok(v) => drop(req.headers_mut().insert(REFERER, v)),
                    Err(_) => drop(req.headers_mut().remove(REFERER)),
                }
            }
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
            // The key sits in the address bar, so a loose referrer policy would
            // hand it to a third party the page loads. Keep a policy the dev
            // server set that already withholds the full URL cross-origin;
            // otherwise set `same-origin`. Not `no-referrer`: that also sends
            // `Origin: null` on a form POST, which breaks the dev server's own
            // origin checks.
            let referrer_policy = HeaderName::from_static("referrer-policy");
            let dev_policy = res
                .headers()
                .get_all(&referrer_policy)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .collect::<Vec<_>>()
                .join(",");
            if !referrer_keeps_key(&dev_policy) {
                res.headers_mut().insert(referrer_policy, HeaderValue::from_static("same-origin"));
            }
            if let Shown::Query { stale } = shown {
                // Host-only, so no other link or relay address ever sees it.
                let cookie = format!("{KEY_COOKIE}={}; Path=/; Max-Age=2592000; HttpOnly; Secure; SameSite=Lax", front.key);
                res.headers_mut().append(SET_COOKIE, HeaderValue::from_str(&cookie).expect("ascii"));
                // A pooled address is a reused origin: an earlier link's service
                // worker or storage must not run under this one.
                if stale {
                    res.headers_mut().insert(HeaderName::from_static("clear-site-data"), HeaderValue::from_static("\"cache\", \"storage\""));
                }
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

/// The request target with the link's key dropped, keeping every other query
/// parameter and the path. A bare `dray` (no `=`) is dropped too.
fn without_key(uri: &hyper::Uri) -> hyper::Uri {
    let path = uri.path();
    let kept: Vec<&str> = uri
        .query()
        .into_iter()
        .flat_map(|q| q.split('&'))
        .filter(|p| !p.is_empty() && p.split('=').next().unwrap_or(p) != KEY_PARAM)
        .collect();
    let target = if kept.is_empty() { path.to_string() } else { format!("{path}?{}", kept.join("&")) };
    target.parse().unwrap_or_else(|_| uri.clone())
}

/// A `Referer` value with the link's key dropped from its query, keeping the
/// scheme, host, path and every other parameter. Operates on the string so the
/// absolute URL stays absolute (unlike [`without_key`], which keeps only the
/// path and query). A value with no query is returned unchanged.
fn referer_without_key(referer: &str) -> String {
    let Some((base, query)) = referer.split_once('?') else { return referer.to_string() };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|p| !p.is_empty() && p.split('=').next().unwrap_or(p) != KEY_PARAM)
        .collect();
    if kept.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

/// Whether a dev server's own `Referrer-Policy` already keeps a request's full
/// URL — and so the link's key, which rides the first one — from reaching
/// another origin. A browser honours the last token it recognises, so that is
/// the one judged; the two that leak (`unsafe-url`, `no-referrer-when-downgrade`)
/// send the whole URL cross-site. An empty or unrecognised value is `false`, so
/// we set `same-origin` ourselves rather than trust the browser's default.
fn referrer_keeps_key(policy: &str) -> bool {
    policy
        .split(',')
        .rev()
        .map(str::trim)
        .find_map(|token| match token {
            "unsafe-url" | "no-referrer-when-downgrade" => Some(false),
            "no-referrer" | "origin" | "origin-when-cross-origin" | "same-origin" | "strict-origin"
            | "strict-origin-when-cross-origin" => Some(true),
            _ => None,
        })
        .unwrap_or(false)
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
        assert_eq!(f.admit(Some("a=1&dray=k3y"), &mut h), Some(Shown::Query { stale: false }));
        assert_eq!(f.admit(Some("xdray=k3y"), &mut h), None);

        h.insert(COOKIE, HeaderValue::from_static("theme=dark; dray_link=k3y; sid=1"));
        assert_eq!(f.admit(None, &mut h), Some(Shown::Cookie));
        assert_eq!(h.get(COOKIE).unwrap(), "theme=dark; sid=1", "the app's own cookies pass");

        h.insert(COOKIE, HeaderValue::from_static("dray_link=k3y"));
        assert_eq!(f.admit(None, &mut h), Some(Shown::Cookie));
        assert!(h.get(COOKIE).is_none());

        h.insert(COOKIE, HeaderValue::from_static("dray_link=old"));
        assert_eq!(f.admit(None, &mut h), None, "another link's key");
        h.insert(COOKIE, HeaderValue::from_static("dray_link=old; a=1"));
        assert_eq!(f.admit(Some("dray=k3y"), &mut h), Some(Shown::Query { stale: true }), "a reused address");
        assert_eq!(h.get(COOKIE).unwrap(), "a=1");
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
    }

    #[test]
    fn a_link_is_its_origin_and_key() {
        assert_eq!(link_url("https://id.relay.drayhq.com", "k"), "https://id.relay.drayhq.com/?dray=k");
        assert_eq!(link_url("https://id.relay.localhost:8443/", "k"), "https://id.relay.localhost:8443/?dray=k");
        assert_eq!(file_safe("a1-b2/../c"), "a1_b2____c");
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().into_string().unwrap()).collect()).unwrap_or_default();
        names.sort();
        names
    }

    /// A link dir with an identity and, where `certified`, a certificate.
    fn made(dir: &Path, id: &str, certified: bool) -> String {
        let key = link_key(dir).unwrap();
        std::fs::write(dir.join("identity.pk8"), id).unwrap();
        if certified {
            std::fs::write(dir.join("cert.pem"), "cert").unwrap();
        }
        key
    }

    #[test]
    fn keys_last_and_settling_pools_only_its_own_certified_links() {
        let root = std::env::temp_dir().join(format!("dray-share-keys-{}", uuid::Uuid::new_v4().simple()));
        let key = made(&link_dir(&root, "s-1", 5173), "a", true);
        assert_eq!(link_key(&link_dir(&root, "s-1", 5173)).unwrap(), key, "shared again, the same key");
        assert_ne!(made(&link_dir(&root, "s-1", 3000), "b", false), key, "a key per link");
        made(&link_dir(&root, "s-10", 80), "c", true);

        retire(&root, "s-1");
        assert_eq!(names(&root), ["pool", "s_10-80"], "s-10's stays");
        let pool = names(&root.join(POOL));
        assert_eq!(pool.len(), 1, "the uncertified one is deleted, not pooled: {pool:?}");
        let entry = root.join(POOL).join(&pool[0]);
        assert_eq!(std::fs::read_to_string(entry.join("identity.pk8")).unwrap(), "a");
        assert!(!entry.join("key").exists(), "its link key goes with the session");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_link_takes_a_pooled_address_with_a_new_key() {
        let root = std::env::temp_dir().join(format!("dray-share-pool-{}", uuid::Uuid::new_v4().simple()));
        let old = made(&link_dir(&root, "old", 5173), "reused", true);
        retire(&root, "old");
        std::fs::create_dir_all(root.join(POOL).join(format!("{WARMING_PREFIX}x"))).unwrap();
        std::fs::write(root.join(POOL).join(format!("{WARMING_PREFIX}x")).join("cert.pem"), "x").unwrap();

        let dir = link_dir(&root, "new", 3000);
        claim(&root, &dir);
        assert_eq!(std::fs::read_to_string(dir.join("identity.pk8")).unwrap(), "reused", "the same address");
        let new = link_key(&dir).unwrap();
        assert_ne!(new, old, "the old link's key opens nothing");
        assert_eq!(names(&root.join(POOL)), [format!("{WARMING_PREFIX}x")], "one still warming is never taken");

        made(&link_dir(&root, "third", 1), "own", true);
        claim(&root, &link_dir(&root, "third", 1));
        assert_eq!(std::fs::read_to_string(link_dir(&root, "third", 1).join("identity.pk8")).unwrap(), "own", "a link with keys keeps them");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_full_pool_deletes_what_it_cannot_keep() {
        let root = std::env::temp_dir().join(format!("dray-share-full-{}", uuid::Uuid::new_v4().simple()));
        for port in 0..(POOL_MAX as u16 + 2) {
            made(&link_dir(&root, "s", port), "x", true);
        }
        retire(&root, "s");
        assert_eq!(names(&root.join(POOL)).len(), POOL_MAX);
        assert_eq!(names(&root), ["pool"], "the rest are gone");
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
        assert!(!keyed.to_lowercase().contains("clear-site-data"), "a first visit keeps the app's storage");

        let reused = get(addr, "/?dray=k3y", "cookie: dray_link=an-earlier-link\r\n").await;
        assert!(reused.starts_with("HTTP/1.1 200"), "{reused}");
        assert!(reused.to_lowercase().contains("clear-site-data: \"cache\", \"storage\""), "{reused}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_outlives_a_failed_accept() {
        crate::test_accept::outlives_failed_accepts(|fd| async {
            let listener = TcpListener::from_std(fd.into()).unwrap();
            proxy(listener, 1, front(None)).await
        });
    }

    /// A link through a real relay, in a throwaway `DRAY_HOME`: a visitor
    /// reaches the dev server as local traffic only with the key, a dropped
    /// bridge ends the link, the link comes back the same, and once settled its
    /// address serves the next link under a new key alone. `DRAY_RELAY`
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

        let root = home.join(LINKS_DIR);
        let dir = link_dir(&root, "s", 1);
        let key = link_key(&dir).unwrap();
        let open = |dir: PathBuf, key: String| async move {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let target = listener.local_addr().unwrap().to_string();
            let f = Arc::new(Front { origin: OnceLock::new(), key });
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

        let (origin, bridge, proxy) = open(dir.clone(), key.clone()).await;
        let (status, body) = reach(link_url(&origin, &key)).await;
        assert_eq!((status, body), (200, format!("localhost:{port}|")));
        let (status, _) = reach(format!("{origin}/")).await;
        assert_eq!(status, 404, "the host alone is not enough");

        drop((bridge, proxy));
        let gone = client.get(link_url(&origin, &key)).send().await;
        assert!(gone.as_ref().map_or(true, |a| a.status() != 200), "stopped, it ends: {gone:?}");
        let (again, bridge, proxy) = open(dir.clone(), key.clone()).await;
        assert_eq!(again, origin, "shared again, the same link");
        let (status, _) = reach(link_url(&origin, &key)).await;
        assert_eq!(status, 200);

        // Settled: the address goes to the next new link, under a new key.
        drop((bridge, proxy));
        retire(&root, "s");
        let next = link_dir(&root, "t", 2);
        claim(&root, &next);
        let new_key = link_key(&next).unwrap();
        let (reused, _bridge, _proxy) = open(next, new_key.clone()).await;
        assert_eq!(reused, origin, "the same address, no new certificate");
        let (status, _) = reach(link_url(&origin, &key)).await;
        assert_eq!(status, 404, "the old link opens nothing");
        let (status, _) = reach(link_url(&origin, &new_key)).await;
        assert_eq!(status, 200);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_key_is_dropped_from_the_forwarded_target() {
        let at = |t: &str| without_key(&t.parse().unwrap()).to_string();
        assert_eq!(at("/?dray=k3y"), "/");
        assert_eq!(at("/app.js?dray=k3y"), "/app.js");
        assert_eq!(at("/?a=1&dray=k3y&b=2"), "/?a=1&b=2");
        assert_eq!(at("/?dray=k3y&a=1"), "/?a=1");
        assert_eq!(at("/?dray"), "/");
        assert_eq!(at("/x?a=1"), "/x?a=1", "nothing else is touched");

        // A Referer keeps its scheme, host and path; only the key goes.
        let r = referer_without_key;
        assert_eq!(r("https://abc.relay.drayhq.com/p?dray=k3y"), "https://abc.relay.drayhq.com/p");
        assert_eq!(r("https://abc.relay.drayhq.com/p?x=1&dray=k3y&y=2"), "https://abc.relay.drayhq.com/p?x=1&y=2");
        assert_eq!(r("https://abc.relay.drayhq.com/p"), "https://abc.relay.drayhq.com/p", "no query, unchanged");
    }

    #[test]
    fn a_loose_referrer_policy_is_replaced_and_a_safe_one_kept() {
        for ok in ["same-origin", "no-referrer", "strict-origin-when-cross-origin", "origin",
                   "unsafe-url, same-origin", "no-referrer-when-downgrade,strict-origin"] {
            assert!(referrer_keeps_key(ok), "should keep: {ok:?}");
        }
        for bad in ["", "unsafe-url", "no-referrer-when-downgrade", "garbage",
                    "same-origin, unsafe-url", "strict-origin,no-referrer-when-downgrade"] {
            assert!(!referrer_keeps_key(bad), "should set ours: {bad:?}");
        }
    }

    /// The link's key is a bearer secret. Once a request is admitted the key
    /// must not travel on to the dev server, whose access log would keep the
    /// whole request line — a form POST with a body included — and the answer
    /// must carry a referrer policy that withholds the key from third parties
    /// without nulling the browser's `Origin` (so `same-origin`, not
    /// `no-referrer`). A policy the dev server already set safely is kept.
    #[tokio::test]
    async fn the_dev_server_never_sees_the_key_and_the_policy_protects_it() {
        // `referer` is a header the visitor sends; `send` the referrer policy
        // the dev server answers with. The dev server reads the whole request
        // — headers and the declared body — before replying, so a body split
        // across TCP reads is not mistaken for a stripped one.
        async fn run(method: &str, path: &str, body: &str, referer: Option<&str>, send: Option<&str>) -> (String, String) {
            let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = server.local_addr().unwrap().port();
            let send = send.map(str::to_string);
            let seen = tokio::spawn(async move {
                let (mut s, _) = server.accept().await.unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 1024];
                loop {
                    let n = s.read(&mut buf).await.unwrap();
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                    // Done once the headers and the declared body are both in.
                    if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
                        let len: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        if got.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                let got = String::from_utf8_lossy(&got).to_string();
                let policy = send.map(|p| format!("referrer-policy: {p}\r\n")).unwrap_or_default();
                let reply = format!("HTTP/1.1 200 OK\r\n{policy}content-length: 2\r\nconnection: close\r\n\r\nok");
                s.write_all(reply.as_bytes()).await.unwrap();
                got
            });
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(proxy(listener, port, front(None)));

            let mut visitor = TcpStream::connect(addr).await.unwrap();
            let referer = referer.map(|r| format!("referer: {r}\r\n")).unwrap_or_default();
            let req = format!(
                "{method} {path} HTTP/1.1\r\nhost: abc.relay.drayhq.com\r\nconnection: close\r\n{referer}\
                 content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            visitor.write_all(req.as_bytes()).await.unwrap();
            let mut answer = String::new();
            visitor.read_to_string(&mut answer).await.unwrap();
            (seen.await.unwrap(), answer)
        }

        // A form POST carrying the key in the URL and in a same-origin
        // `Referer`: the body reaches the dev server, the key reaches it in
        // neither the request line nor the `Referer`, and the answer is
        // `same-origin`.
        let (requested, answer) = run(
            "POST",
            "/submit?a=1&dray=k3y",
            "name=ok&dray=k3y",
            Some("https://abc.relay.drayhq.com/page?x=1&dray=k3y"),
            None,
        )
        .await;
        let line = |name: &str| requested.lines().find(|l| l.to_lowercase().starts_with(name)).unwrap_or_default();
        let request_line = requested.lines().next().unwrap_or_default();
        assert!(!request_line.contains("k3y"), "key in the request line: {requested}");
        assert!(request_line.contains("a=1"), "other params kept: {requested}");
        let referer = line("referer:");
        assert!(!referer.contains("k3y"), "key in the referer: {requested}");
        assert!(referer.contains("x=1"), "the rest of the referer is kept: {requested}");
        assert!(requested.contains("name=ok&dray=k3y"), "the body is forwarded whole: {requested}");
        assert!(answer.to_lowercase().contains("referrer-policy: same-origin"), "{answer}");
        assert!(!answer.to_lowercase().contains("no-referrer"), "never no-referrer: {answer}");

        // A dev server that already sets a safe policy keeps it; a loose one is replaced.
        let (_, kept) = run("GET", "/?dray=k3y", "", None, Some("strict-origin")).await;
        assert_eq!(kept.to_lowercase().matches("referrer-policy").count(), 1, "{kept}");
        assert!(kept.to_lowercase().contains("referrer-policy: strict-origin"), "{kept}");
        let (_, replaced) = run("GET", "/?dray=k3y", "", None, Some("unsafe-url")).await;
        assert!(replaced.to_lowercase().contains("referrer-policy: same-origin"), "{replaced}");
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

