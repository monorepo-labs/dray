//! MCP sign-in through drayhq.com (#874). The server keeps its own OAuth and
//! hands only the "who are you" step to the site:
//!
//! 1. The sign-in page's Continue pushes the flow to the site with this
//!    server's link credential ([`begin`]), so the site knows the address it
//!    returns to is this server's and never takes one from the browser.
//! 2. The reader signs in there; the site checks the allow list and org
//!    membership and sends the browser back to `/oauth/dray` with an Ed25519
//!    JWT, audience this server's id, nonce this flow's.
//! 3. [`finish`] checks it against the site's JWKS and the flow ends in an
//!    ordinary authorization code.
//!
//! Every later MCP call asks the site again ([`admit`]), so taking someone
//! off the allow list cuts their assistants off at once.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use dray_mcp::jwt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::auth::{Access, AuthorizeAsk};
use crate::{
    org_link::{self, Credential},
    sink::Sink,
};

/// As long as the site keeps its half of the flow waiting.
const FLOW_LIFE: Duration = Duration::from_secs(10 * 60);
/// Flows begun and never finished. Each costs a call to the site under this
/// server's credential, so the bound is on the site's side too.
const MAX_FLOWS: usize = 100;
/// Continue is open to anyone who reaches the page, and the site keeps only
/// so many waiting sign-ins a server, the oldest making room. Held under
/// that, a flood can't push out a sign-in someone is in the middle of.
const BEGINS_PER_MINUTE: usize = 10;
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long an answer about someone's access is trusted. Short, so removal is
/// felt at once, but long enough that a burst of tool calls asks once.
const ACCESS_FRESH: Duration = Duration::from_secs(10);
/// How long a yes outlives the site being unreachable, so an outage at
/// drayhq.com doesn't take every assistant down with it.
const ACCESS_GRACE: Duration = Duration::from_secs(10 * 60);
/// Clock skew forgiven on the assertion's expiry.
const LEEWAY_SECS: i64 = 60;

/// The Dray account an assistant was signed in with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrayUser {
    pub id: String,
    pub email: String,
    pub name: String,
}

struct Flow {
    ask: AuthorizeAsk,
    born: Instant,
}

struct Seen {
    allowed: bool,
    checked: Instant,
    last_yes: Option<Instant>,
}

#[derive(Default)]
struct Memory {
    flows: HashMap<String, Flow>,
    begins: std::collections::VecDeque<Instant>,
    /// Keyed by [`seen_key`], so an answer never outlives the link it was
    /// given under.
    access: HashMap<String, Seen>,
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Default::default);

fn memory() -> std::sync::MutexGuard<'static, Memory> {
    MEMORY.lock().unwrap_or_else(|e| e.into_inner())
}

/// The credential's hash with the user. Every link mints a new credential,
/// so unlinking and linking again, or moving to another org, starts clean.
fn seen_key(cred: &Credential, user: &str) -> String {
    use sha2::Digest;
    let link: String = sha2::Sha256::digest(cred.token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("{link}:{user}")
}

/// `drayhq.com` for `https://www.drayhq.com`, as the page's button names it.
pub fn site_host(site: &str) -> String {
    let host = site.split_once("://").map_or(site, |(_, rest)| rest);
    host.strip_prefix("www.").unwrap_or(host).trim_end_matches('/').to_string()
}

const UNLINKED: &str = "This server is no longer linked to a Dray account. Link it again, then connect.";

/// Pushes a sign-in to the site and answers where to send the browser.
/// The flow's state comes with it, for the browser to carry back.
pub async fn begin(cred: &Credential, ask: AuthorizeAsk, base: &str, client: &str, redirect_host: &str) -> Result<(String, String), String> {
    {
        let mut memory = memory();
        let window = Instant::now().checked_sub(Duration::from_secs(60));
        memory.begins.retain(|at| window.is_none_or(|w| *at > w));
        if memory.begins.len() >= BEGINS_PER_MINUTE {
            return Err("Too many sign-ins at once. Try again in a minute.".into());
        }
        memory.begins.push_back(Instant::now());
    }
    let state = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let site = site_host(&cred.site);
    let answer = crate::http()
        .post(format!("{}/api/mcp/sign-in", cred.site))
        .bearer_auth(&cred.token)
        .json(&json!({
            "returnUrl": format!("{base}/oauth/dray"),
            "state": state,
            "client": client,
            "redirectHost": redirect_host,
        }))
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| format!("Couldn't reach {site}. Try again in a minute."))?;
    if answer.status() == reqwest::StatusCode::UNAUTHORIZED {
        org_link::recheck_soon();
        return Err(UNLINKED.into());
    }
    let ok = answer.status().is_success();
    let body: Value = answer.json().await.unwrap_or_default();
    let url = body["url"].as_str().filter(|_| ok).ok_or_else(|| format!("{site} refused this sign-in. Try again in a minute."))?;
    let mut memory = memory();
    memory.flows.retain(|_, f| f.born.elapsed() < FLOW_LIFE);
    if memory.flows.len() >= MAX_FLOWS {
        let oldest = memory.flows.iter().min_by_key(|(_, f)| f.born).map(|(k, _)| k.clone());
        memory.flows.remove(&oldest.unwrap_or_default());
    }
    memory.flows.insert(state.clone(), Flow { ask, born: Instant::now() });
    Ok((url.to_string(), state))
}

/// How a trip to the site ended.
pub enum Finished {
    Allowed { ask: AuthorizeAsk, access: Access, user: DrayUser },
    Cancelled(AuthorizeAsk),
}

fn take_flow(state: &str) -> Option<AuthorizeAsk> {
    let mut memory = memory();
    memory.flows.remove(state).filter(|f| f.born.elapsed() < FLOW_LIFE).map(|f| f.ask)
}

/// `GET /oauth/dray`: the site sends the browser back with an assertion, or
/// with `error=access_denied` when the reader cancelled. A flow `began` does
/// not know as this browser's is left alone for the one that started it.
pub async fn finish(cred: &Credential, query: &HashMap<String, String>, began: impl Fn(&str) -> bool) -> Result<Finished, String> {
    if query.get("error").is_some_and(|e| e == "access_denied") {
        let state = query.get("state").ok_or(EXPIRED)?;
        if !began(state) {
            return Err(ELSEWHERE.into());
        }
        let ask = take_flow(state).ok_or(EXPIRED)?;
        return Ok(Finished::Cancelled(ask));
    }
    let token = query.get("assertion").ok_or(EXPIRED)?;
    let kid = jwt::kid(token).ok_or(UNREADABLE)?;
    let key = key(&cred.site, &kid).await.ok_or(UNREADABLE)?;
    let claims = verify(token, &key, &cred.server_id, chrono::Utc::now().timestamp()).map_err(|_| UNREADABLE)?;
    if !began(&claims.nonce) {
        return Err(ELSEWHERE.into());
    }
    let ask = take_flow(&claims.nonce).ok_or(EXPIRED)?;
    let access = if claims.access == "read" { Access::Read } else { Access::Full };
    let user = DrayUser { id: claims.sub, email: claims.email, name: claims.name };
    // A sign-in that just said yes needn't be asked about again for a while.
    memory().access.insert(
        seen_key(cred, &user.id),
        Seen { allowed: true, checked: Instant::now(), last_yes: Some(Instant::now()) },
    );
    Ok(Finished::Allowed { ask, access, user })
}

const EXPIRED: &str = "This sign-in has expired. Start again from your assistant.";
const ELSEWHERE: &str = "This sign-in began in another browser. Finish it there, or start again from your assistant.";
const UNREADABLE: &str = "drayhq.com's answer couldn't be checked. Start again from your assistant.";

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
    nonce: String,
    access: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    name: String,
}

/// Checks an assertion's signature, audience and expiry, and that it names a
/// person and a flow.
fn verify(token: &str, key: &[u8], server_id: &str, now: i64) -> Result<Claims, &'static str> {
    let claims: Claims =
        serde_json::from_value(jwt::verify(token, key, server_id, now, LEEWAY_SECS)?).map_err(|_| "payload")?;
    if claims.sub.is_empty() || claims.nonce.is_empty() {
        return Err("claims");
    }
    Ok(claims)
}

/// The site's public key `kid`. One key set per site this process has met: a
/// server moved to another by `DRAY_ACCOUNT_URL` must not use the last one's.
pub(super) async fn key(site: &str, kid: &str) -> Option<Vec<u8>> {
    static SITES: LazyLock<Mutex<HashMap<String, std::sync::Arc<jwt::Keys>>>> = LazyLock::new(Default::default);
    let keys = SITES.lock().unwrap_or_else(|e| e.into_inner()).entry(site.to_string()).or_default().clone();
    let url = format!("{site}/api/auth/jwks");
    keys.get(kid, || async move { crate::http().get(url).timeout(TIMEOUT).send().await.ok()?.json().await.ok() }).await
}

/// Whether an MCP call or a refresh may go ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    Yes,
    /// This server isn't linked, so no assistant may use it.
    Unlinked,
    /// The account that signed the assistant in has lost access.
    Refused,
    /// The site couldn't be asked and the last yes is too old to lean on.
    Unreachable,
}

/// The person a pairing code will belong to: the account `id`, or whoever
/// linked this server. Refused where they may not connect an assistant to it.
pub async fn who(sink: &Sink, id: Option<&str>) -> Result<DrayUser, String> {
    let cred = org_link::credential(sink).await.ok_or("Link this server to a Dray account first.")?;
    let site = site_host(&cred.site);
    let answer = crate::http()
        .post(format!("{}/api/mcp/access", cred.site))
        .bearer_auth(&cred.token)
        .json(&json!({ "userId": id }))
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|_| format!("Couldn't reach {site}. Try again in a minute."))?;
    if answer.status() == reqwest::StatusCode::UNAUTHORIZED {
        org_link::recheck_soon();
        return Err(UNLINKED.into());
    }
    let body: Value = answer.json().await.unwrap_or_default();
    let user = serde_json::from_value::<DrayUser>(body["user"].clone()).ok();
    let whose = if id.is_some() { "Your account" } else { "Whoever linked this server" };
    user.filter(|_| body["allowed"] == true)
        .ok_or_else(|| format!("{whose} can't connect assistants to it. Someone in its organization can allow that at {site}, under Servers."))
}

/// Every MCP call's check: the server must be linked, and the person the
/// assistant acts for must still be allowed there, however it was signed in.
pub async fn admit(sink: &Sink, user: &str) -> Admit {
    let Some(cred) = org_link::credential(sink).await else { return Admit::Unlinked };
    let key = seen_key(&cred, user);
    {
        let memory = memory();
        if let Some(seen) = memory.access.get(&key).filter(|s| s.checked.elapsed() < ACCESS_FRESH) {
            return if seen.allowed { Admit::Yes } else { Admit::Refused };
        }
    }
    let answer = crate::http()
        .post(format!("{}/api/mcp/access", cred.site))
        .bearer_auth(&cred.token)
        .json(&json!({ "userId": user }))
        .timeout(TIMEOUT)
        .send()
        .await;
    let told = match answer {
        Ok(a) if a.status() == reqwest::StatusCode::UNAUTHORIZED => {
            org_link::recheck_soon();
            return Admit::Unlinked;
        }
        Ok(a) if a.status().is_success() => a.json::<Value>().await.ok().and_then(|b| b["allowed"].as_bool()),
        _ => None,
    };
    let mut memory = memory();
    let last_yes = memory.access.get(&key).and_then(|s| s.last_yes);
    match told {
        Some(allowed) => {
            let last_yes = if allowed { Some(Instant::now()) } else { None };
            memory.access.insert(key, Seen { allowed, checked: Instant::now(), last_yes });
            if allowed { Admit::Yes } else { Admit::Refused }
        }
        None if last_yes.is_some_and(|at| at.elapsed() < ACCESS_GRACE) => Admit::Yes,
        None => Admit::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assertion_must_name_a_person_and_a_flow() {
        let signer = jwt::Signer::new();
        let claims = |nonce: &str| json!({ "sub": "u1", "aud": "server-1", "exp": 1_000, "nonce": nonce, "access": "read" });
        let read = verify(&signer.sign(&claims("n1")), &signer.key(), "server-1", 900).unwrap();
        assert_eq!((read.sub.as_str(), read.nonce.as_str(), read.access.as_str()), ("u1", "n1", "read"));
        assert_eq!(verify(&signer.sign(&claims("")), &signer.key(), "server-1", 900).unwrap_err(), "claims");
    }

    #[test]
    fn the_button_names_the_bare_site() {
        assert_eq!(site_host("https://www.drayhq.com"), "drayhq.com");
        assert_eq!(site_host("http://localhost:3000/"), "localhost:3000");
    }
}
