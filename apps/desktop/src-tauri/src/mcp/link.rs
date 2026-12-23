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
use tokio::sync::mpsc;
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
const PROBE: Duration = Duration::from_secs(5);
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
    Ok(Ticket {
        url: url.to_string(),
        ticket: ticket.to_string(),
        life: Duration::from_secs(body["expiresIn"].as_u64().unwrap_or(600)),
        skew: issued.map_or(0, |at| at - chrono::Utc::now().timestamp()),
    })
}

/// Holds the line for the life of the process, while there is a link to hold
/// it under.
pub async fn run(sink: Sink) {
    let mut network = crate::netwatch::changes();
    let mut backoff = BACKOFF_MIN;
    loop {
        let wait = match org_link::credential(&sink).await {
            None => NOTHING_TO_DO,
            Some(cred) => {
                let began = Instant::now();
                let ended = match ticket(&cred).await {
                    Err(NoTicket::Never) => None,
                    Err(NoTicket::Retry(why)) => Some(why),
                    Ok(ticket) => Some(hold(&cred, ticket, &sink, &mut network).await),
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
            _ = org_link::moved() => backoff = BACKOFF_MIN,
            Some(_) = network.recv() => backoff = BACKOFF_MIN,
        }
    }
}

/// One line, from dialling to its end; answers why it ended.
async fn hold(cred: &Credential, first: Ticket, sink: &Sink, network: &mut mpsc::Receiver<crate::netwatch::Change>) -> String {
    let url = format!("{}{}", first.url.replacen("http", "ws", 1), wire::PATH);
    let mut request = match url.into_client_request() {
        Ok(request) => request,
        Err(e) => return format!("a bad address: {e}"),
    };
    let Ok(bearer) = format!("Bearer {}", first.ticket).parse() else { return "a bad ticket".into() };
    request.headers_mut().insert("authorization", bearer);
    let config = WebSocketConfig::default().max_message_size(Some(wire::MAX_MESSAGE)).max_frame_size(Some(wire::MAX_MESSAGE));
    let dial = tokio_tungstenite::connect_async_tls_with_config(request, Some(config), true, crate::machines::tls());
    let ws = match tokio::time::timeout(TIMEOUT, dial).await {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return e.to_string(),
        Err(_) => return "it did not answer in time".into(),
    };
    crate::relay::log("mcp", "line to the MCP service up");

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
    let mut skew = first.skew;
    let mut ping = tokio::time::interval(wire::HEARTBEAT);
    let mut deadline = tokio::time::Instant::now() + wire::IDLE;
    let renewal = tokio::time::sleep(first.life / 2);
    tokio::pin!(renewal);
    let why = loop {
        tokio::select! {
            message = inbound.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(why))) => break why.map_or("closed".into(), |w| format!("closed: {}", w.reason)),
                    Some(Ok(_)) => { deadline = tokio::time::Instant::now() + wire::IDLE; continue }
                    Some(Err(e)) => break e.to_string(),
                    None => break "closed".into(),
                };
                deadline = tokio::time::Instant::now() + wire::IDLE;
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
            }
            _ = tokio::time::sleep_until(deadline) => break "nothing heard for a while".into(),
            _ = &mut renewal => {
                let next = match ticket(cred).await {
                    Ok(next) => next,
                    Err(NoTicket::Never) => break "no longer linked".into(),
                    // Half its life is left to try again in.
                    Err(NoTicket::Retry(_)) => {
                        renewal.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(30));
                        continue;
                    }
                };
                skew = next.skew;
                renewal.as_mut().reset(tokio::time::Instant::now() + next.life / 2);
                let _ = tell.send(frame(&Tell::Ticket { ticket: next.ticket })).await;
            }
            _ = org_link::moved() => {
                if org_link::credential(sink).await.is_none_or(|now| now.token != cred.token) {
                    break "the link changed".into();
                }
            }
            Some(_) = network.recv() => {
                deadline = tokio::time::Instant::now() + PROBE;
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
    read_permit(permit, &key, &cred.server_id, chrono::Utc::now().timestamp() + skew)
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
}
