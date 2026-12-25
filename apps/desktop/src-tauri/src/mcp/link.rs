//! This server's line to the MCP service at `mcp.drayhq.com`: one WebSocket it
//! dials itself, over which the service passes assistants' calls
//! ([`dray_mcp::wire`]). It needs no open port, no relay and no Remote access.
//!
//! A linked server holds it all the time. What lets a call in is the permit
//! that comes with each: drayhq.com's own signature over who is asking, for
//! this server, for the next minute. The service can't write one, so this
//! checks it here rather than taking the service's word.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use dray_mcp::{
    catalog, jwt,
    wire::{self, Ask, Reply, Tell},
    Access,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig, Message};

use super::tools;
use crate::{
    org_link::{self, Credential},
    sink::Sink,
};

const TIMEOUT: Duration = Duration::from_secs(10);
const BACKOFF_MIN: Duration = Duration::from_millis(500);
const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// A line that held this long starts the backoff over.
const STEADY: Duration = Duration::from_secs(60);
/// While the site runs no service, or this server isn't linked.
const NOTHING_TO_DO: Duration = Duration::from_secs(60 * 60);
/// After a network change a line must answer a ping this fast, or its socket
/// sits on an address that is gone.
const PROBE: Duration = if cfg!(test) { Duration::from_millis(300) } else { Duration::from_secs(5) };
/// The tests' own is well over the 850 ms macOS lets pass between
/// acknowledging what a slow reader took.
const IDLE: Duration = if cfg!(test) { Duration::from_secs(3) } else { wire::IDLE };
const HEARTBEAT: Duration = if cfg!(test) { Duration::from_millis(100) } else { wire::HEARTBEAT };
/// How long before a renewal that failed is tried again.
const RENEW_AGAIN: Duration = Duration::from_secs(30);
/// Seconds of difference forgiven between this clock and the site's, once
/// [`Ticket::skew`] has taken most of it out.
const LEEWAY_SECS: i64 = 5;
/// Calls run at once for the whole line; more wait their turn.
const AT_ONCE: usize = 64;

struct Ticket {
    /// The service's address, as the site names it.
    url: String,
    ticket: String,
    life: Duration,
    /// How far the site's clock is ahead of this one. A laptop's can be
    /// minutes out, and a permit lives for one.
    skew: i64,
    /// When `skew` was read, by the clock that is never set and the one that is.
    read_at: (Instant, i64),
}

/// This machine's clock, in unix seconds.
fn wall() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Whether this machine's clock was set between the two, as a sandbox's is a
/// while after it wakes. The skew read before that is then wrong by as much,
/// and every permit reads as expired.
fn clock_set(then: (Instant, i64), now: (Instant, i64)) -> bool {
    let passed = now.0.duration_since(then.0).as_secs() as i64;
    (now.1 - then.1 - passed).abs() > LEEWAY_SECS
}

enum NoTicket {
    /// Unlinked, or the site runs no service: nothing to retry soon.
    Never,
    Retry(String),
}

async fn ticket(cred: &Credential) -> Result<Ticket, NoTicket> {
    let answer = crate::http()
        .post(format!("{}/api/mcp/ticket", cred.site))
        .bearer_auth(&cred.token)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|e| NoTicket::Retry(e.to_string()))?;
    match answer.status().as_u16() {
        200 => {}
        401 => {
            org_link::recheck_soon();
            return Err(NoTicket::Never);
        }
        404 => return Err(NoTicket::Never),
        status => return Err(NoTicket::Retry(format!("the site answered {status}"))),
    }
    let body: Value = answer.json().await.map_err(|e| NoTicket::Retry(e.to_string()))?;
    let (Some(url), Some(ticket)) = (body["url"].as_str(), body["ticket"].as_str()) else {
        return Err(NoTicket::Retry("the site's answer held no ticket".into()));
    };
    let issued = jwt::peek(ticket).and_then(|c| c["iat"].as_i64());
    let read_at = (Instant::now(), wall());
    Ok(Ticket {
        url: url.to_string(),
        ticket: ticket.to_string(),
        life: Duration::from_secs(body["expiresIn"].as_u64().unwrap_or(600)),
        skew: issued.map_or(0, |at| at - read_at.1),
        read_at,
    })
}

/// Holds the line for the life of the process, while there is a link to hold
/// it under.
pub async fn run(sink: Sink) {
    let mut network = crate::netwatch::changes();
    let mut moves = org_link::moves();
    let mut backoff = BACKOFF_MIN;
    loop {
        // Before the read, so a change from here on ends whatever wait follows.
        moves.mark_unchanged();
        let wait = match org_link::credential(&sink).await {
            None => NOTHING_TO_DO,
            Some(cred) => {
                let began = Instant::now();
                let ended = match ticket(&cred).await {
                    Err(NoTicket::Never) => None,
                    Err(NoTicket::Retry(why)) => Some(why),
                    Ok(ticket) => Some(hold(&cred, ticket, &sink, &mut network, &mut moves).await),
                };
                match ended {
                    None => NOTHING_TO_DO,
                    Some(why) => {
                        backoff = if began.elapsed() > STEADY { BACKOFF_MIN } else { (backoff * 2).min(BACKOFF_MAX) };
                        crate::relay::log("mcp", &format!("no line to the MCP service: {why}"));
                        backoff
                    }
                }
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            Ok(()) = moves.changed() => backoff = BACKOFF_MIN,
            Some(_) = network.recv() => backoff = BACKOFF_MIN,
        }
    }
}

/// One line, from dialling to its end; answers why it ended.
async fn hold(
    cred: &Credential,
    first: Ticket,
    sink: &Sink,
    network: &mut mpsc::Receiver<crate::netwatch::Change>,
    moves: &mut watch::Receiver<()>,
) -> String {
    let url = format!("{}{}", first.url.replacen("http", "ws", 1), wire::PATH);
    let mut request = match url.into_client_request() {
        Ok(request) => request,
        Err(e) => return format!("a bad address: {e}"),
    };
    let Ok(bearer) = format!("Bearer {}", first.ticket).parse() else { return "a bad ticket".into() };
    request.headers_mut().insert("authorization", bearer);
    let config = WebSocketConfig::default().max_message_size(Some(wire::MAX_MESSAGE)).max_frame_size(Some(wire::MAX_MESSAGE));
    let ws = match tokio::time::timeout(TIMEOUT, crate::wire::dial(request, Some(config), false)).await {
        Ok(Ok(ws)) => ws,
        Ok(Err(e)) => return e.to_string(),
        Err(_) => return "it did not answer in time".into(),
    };
    crate::relay::log("mcp", "line to the MCP service up");

    let line = ws.get_ref().get_ref().line();
    let (mut out, mut inbound) = ws.split();
    let (tell, mut told) = mpsc::channel::<Message>(16);
    // A writer of its own, so a screenshot on a slow uplink holds up the
    // answers behind it and never the reading.
    let writer = tokio::spawn(async move {
        while let Some(message) = told.recv().await {
            if out.send(message).await.is_err() {
                break;
            }
        }
    });
    let room = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    let (mut skew, mut read_at) = (first.skew, first.read_at);
    let mut ping = tokio::time::interval(HEARTBEAT);
    // When to have heard more by, and what had been when that was set.
    let due_in = |wait| (tokio::time::Instant::now() + wait, line.heard());
    let mut due = due_in(IDLE);
    let renewal = tokio::time::sleep(first.life / 2);
    tokio::pin!(renewal);
    let why = loop {
        tokio::select! {
            message = inbound.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(why))) => break why.map_or("closed".into(), |w| format!("closed: {}", w.reason)),
                    Some(Ok(_)) => { due = due_in(IDLE); continue }
                    Some(Err(e)) => break e.to_string(),
                    None => break "closed".into(),
                };
                due = due_in(IDLE);
                // One this server is too old to read has an id at best, and
                // the service gives up on it by itself.
                let Ok(ask) = serde_json::from_str::<Ask>(&text) else { continue };
                let (cred, sink, tell, room) = (cred.clone(), sink.clone(), tell.clone(), room.clone());
                tokio::spawn(async move {
                    let _turn = room.acquire_owned().await;
                    let (id, reply) = answer(ask, &cred, skew, &sink).await;
                    let _ = tell.send(frame(&Tell::Answer { id, reply })).await;
                });
            }
            _ = ping.tick() => {
                // Full means answers are queued behind a slow uplink, which is
                // a line in use rather than a dead one.
                let _ = tell.try_send(Message::Ping(Default::default()));
                let soon = tokio::time::Instant::now() + RENEW_AGAIN;
                if renewal.deadline() > soon && clock_set(read_at, (Instant::now(), wall())) {
                    renewal.as_mut().reset(tokio::time::Instant::now());
                }
            }
            _ = tokio::time::sleep_until(due.0) => {
                // A pong waits behind a long answer on a slow uplink, whose
                // bytes are still arriving there one by one.
                if line.heard() == due.1 {
                    break "nothing heard for a while".into();
                }
                due = due_in(IDLE);
            }
            _ = &mut renewal => {
                let next = match ticket(cred).await {
                    Ok(next) => next,
                    Err(NoTicket::Never) => break "no longer linked".into(),
                    // Half its life is left to try again in.
                    Err(NoTicket::Retry(_)) => {
                        renewal.as_mut().reset(tokio::time::Instant::now() + RENEW_AGAIN);
                        continue;
                    }
                };
                (skew, read_at) = (next.skew, next.read_at);
                renewal.as_mut().reset(tokio::time::Instant::now() + next.life / 2);
                let _ = tell.send(frame(&Tell::Ticket { ticket: next.ticket })).await;
            }
            Ok(()) = moves.changed() => {
                if org_link::credential(sink).await.is_none_or(|now| now.token != cred.token) {
                    break "the link changed".into();
                }
            }
            Some(_) = network.recv() => {
                // One still unanswered keeps its deadline, or a network moving
                // every few seconds would put it off for good.
                let probe = due_in(PROBE);
                if probe.0 < due.0 {
                    due = probe;
                }
                let _ = tell.try_send(Message::Ping(Default::default()));
            }
        }
    };
    writer.abort();
    why
}

fn frame(tell: &Tell) -> Message {
    Message::Text(serde_json::to_string(tell).unwrap_or_default().into())
}

async fn answer(ask: Ask, cred: &Credential, skew: i64, sink: &Sink) -> (u64, Reply) {
    let (id, permit) = match &ask {
        Ask::Call { id, permit, .. } | Ask::Find { id, permit, .. } => (*id, permit),
    };
    let access = match permitted(permit, cred, skew).await {
        Ok(access) => access,
        Err(why) => return (id, Reply::Refused(why.into())),
    };
    let reply = match ask {
        Ask::Call { tool, args, .. } => call(&tool, &args, access, sink).await,
        Ask::Find { what, .. } => {
            let (here, on) = tools::find(&what).await;
            Reply::Found { here, on }
        }
    };
    (id, reply)
}

async fn call(tool: &str, args: &Value, access: Access, sink: &Sink) -> Reply {
    match catalog::reads(tool) {
        None => Reply::UnknownTool,
        // The service hides these already; this is the server's own word.
        Some(false) if access == Access::Read => Reply::Failed(tools::READ_ONLY.into()),
        Some(_) => match tools::place(tool, args, access, sink).await {
            Ok(value) => Reply::Ok(value),
            Err(why) => Reply::Failed(why),
        },
    }
}

/// What a permit allows here, or why it allows nothing.
async fn permitted(permit: &str, cred: &Credential, skew: i64) -> Result<Access, &'static str> {
    let kid = jwt::kid(permit).ok_or("not a permit")?;
    let key = key(&cred.site, &kid).await.ok_or("no key to check it with")?;
    read_permit(permit, &key, &cred.server_id, wall() + skew)
}

/// The site's public key `kid`. One key set per site this process has met: a
/// server moved to another by `DRAY_ACCOUNT_URL` must not use the last one's.
async fn key(site: &str, kid: &str) -> Option<Vec<u8>> {
    static SITES: LazyLock<Mutex<HashMap<String, Arc<jwt::Keys>>>> = LazyLock::new(Default::default);
    let keys = SITES.lock().unwrap_or_else(|e| e.into_inner()).entry(site.to_string()).or_default().clone();
    let url = format!("{site}/api/auth/jwks");
    keys.get(kid, || async move { crate::http().get(url).timeout(TIMEOUT).send().await.ok()?.json().await.ok() }).await
}

fn read_permit(permit: &str, key: &[u8], server: &str, now: i64) -> Result<Access, &'static str> {
    let claims = jwt::verify(permit, key, server, now, LEEWAY_SECS)?;
    // The site signs other things for this server under the same key.
    if claims["use"] != jwt::PERMIT || claims["sub"].as_str().is_none_or(str::is_empty) {
        return Err("not a permit");
    }
    match claims["access"].as_str() {
        Some("full") => Ok(Access::Full),
        Some("read") => Ok(Access::Read),
        _ => Err("not a permit"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn permit(over: Value) -> Value {
        let mut claims = json!({ "use": "mcp-permit", "sub": "u1", "aud": "s1", "exp": 1_000, "access": "full" });
        claims.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        claims
    }

    #[test]
    fn a_permit_lets_in_one_person_at_one_server_for_one_minute() {
        let signer = jwt::Signer::new();
        let read = |claims: Value, server: &str, now| read_permit(&signer.sign(&claims), &signer.key(), server, now);
        assert_eq!(read(permit(json!({})), "s1", 990), Ok(Access::Full));
        assert_eq!(read(permit(json!({ "access": "read" })), "s1", 990), Ok(Access::Read));
        assert_eq!(read(permit(json!({})), "s2", 990), Err("audience"));
        assert_eq!(read(permit(json!({})), "s1", 1_006), Err("expired"));
        assert_eq!(read(permit(json!({ "sub": "" })), "s1", 990), Err("not a permit"));
        assert_eq!(read(permit(json!({ "access": "root" })), "s1", 990), Err("not a permit"));
        let other = jwt::Signer::new();
        assert_eq!(read_permit(&other.sign(&permit(json!({}))), &signer.key(), "s1", 990), Err("signature"));
    }

    /// A ticket is signed with the same key.
    #[test]
    fn nothing_else_the_site_signs_passes_for_a_permit() {
        let signer = jwt::Signer::new();
        for kind in [json!("mcp-link"), Value::Null] {
            let token = signer.sign(&permit(json!({ "use": kind })));
            assert_eq!(read_permit(&token, &signer.key(), "s1", 990), Err("not a permit"));
        }
    }

    #[tokio::test]
    async fn read_only_holds_on_the_server_too() {
        let sink = Sink::new(|_, _| {});
        assert!(matches!(call("start_session", &json!({}), Access::Read, &sink).await, Reply::Failed(why) if why.contains("read-only")));
        assert_eq!(call("no_such_tool", &json!({}), Access::Full, &sink).await, Reply::UnknownTool);
    }

    fn held(url: String, read_at: (Instant, i64)) -> (Credential, Ticket) {
        let cred = Credential { site: url.clone(), token: "t".into(), server_id: "s1".into() };
        (cred, Ticket { url, ticket: "t".into(), life: Duration::from_secs(600), skew: 0, read_at })
    }

    async fn holding(cred: Credential, first: Ticket) -> String {
        let (_moved, mut moves) = watch::channel(());
        let (_net, mut network) = mpsc::channel(1);
        hold(&cred, first, &Sink::new(|_, _| {}), &mut network, &mut moves).await
    }

    /// Thousands of answers to a service that reads a few KB at a time and
    /// never pongs: its pong would wait behind them.
    #[tokio::test]
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    async fn a_line_is_kept_while_the_service_takes_a_long_answer() {
        use tokio::io::AsyncReadExt;
        let listening = tokio::net::TcpSocket::new_v4().unwrap();
        listening.set_recv_buffer_size(8 << 10).unwrap();
        listening.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let listener = listening.listen(1).unwrap();
        let (cred, first) = held(format!("http://{}", listener.local_addr().unwrap()), (Instant::now(), wall()));
        let line = tokio::spawn(holding(cred, first));

        let mut ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
        for id in 0..12000 {
            let ask = Ask::Call { id, permit: "no permit".into(), tool: "list_projects".into(), args: Value::Null };
            ws.feed(Message::Text(serde_json::to_string(&ask).unwrap().into())).await.unwrap();
        }
        ws.flush().await.unwrap();
        let mut tcp = ws.into_inner();
        let slow = Instant::now();
        while slow.elapsed() < IDLE * 3 / 2 {
            assert!(tcp.read(&mut [0; 2048]).await.unwrap() > 0 && !line.is_finished(), "dropped mid-answer");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        // Nothing taken any more, which is a dead line once what was asked is
        // all read off it. Counted in turns, since a starved machine can take
        // any length of time over that.
        for _ in 0..600 {
            if line.is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(line.is_finished(), "a dead line is dropped");
        let why = line.await.unwrap();
        assert_eq!(why, "nothing heard for a while");
    }

    /// The permits of a server whose clock was set read as expired until the
    /// next ticket, five minutes off.
    #[tokio::test]
    async fn a_clock_set_after_the_ticket_fetches_another() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (cred, first) = held(url.clone(), (Instant::now(), wall() - 600));
        let _line = tokio::spawn(holding(cred, first));
        let ws = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();

        let (mut site, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await.expect("no new ticket").unwrap();
        let _ = site.read(&mut [0; 4096]).await.unwrap();
        let body = json!({ "url": url, "ticket": "fresh", "expiresIn": 600 }).to_string();
        let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
        site.write_all((head + &body).as_bytes()).await.unwrap();

        let told = ws.filter_map(|m| async { m.ok().filter(Message::is_text) }).boxed().next().await.unwrap();
        assert!(told.to_text().unwrap().contains("fresh"));
        assert!(tokio::time::timeout(Duration::from_millis(500), listener.accept()).await.is_err(), "one ticket mends it");
    }
}
