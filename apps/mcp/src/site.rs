//! What drayhq.com says: who a token belongs to, and which servers it reaches
//! now. Asked again every few seconds and never written down.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use dray_mcp::{jwt, Access};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Digest;

/// How long an answer is used before asking again: what someone dropped from
/// an org keeps for, at most.
const FRESH: Duration = Duration::from_secs(10);
/// How long a no is believed, so a client retrying a dead token asks little.
const REFUSED: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(10);
/// Asks of the site at once. Anyone can send tokens here.
const AT_ONCE: usize = 64;
const MOST_KEPT: usize = 10_000;
/// A permit this close to its end is not sent: the server would refuse it.
const MARGIN: Duration = Duration::from_secs(10);

/// One of a person's servers.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub name: String,
    pub org: String,
    /// When the site last heard from it, to the hour.
    pub seen_at: Option<DateTime<Utc>>,
    pub permit: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub access: Access,
    pub servers: Vec<Server>,
    /// Seconds each permit lives.
    permit_for: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum No {
    /// Not signed in, or signed out since.
    Token,
    /// The site can't be asked, and the last answer is too old to lean on.
    Site,
}

pub const SITE_AWAY: &str = "Can't reach drayhq.com to check this account's access. Try again in a minute.";

struct Held {
    answer: Result<Arc<Session>, No>,
    at: Instant,
}

pub struct Site {
    pub base: String,
    secret: String,
    http: reqwest::Client,
    held: Mutex<HashMap<[u8; 32], Held>>,
    room: tokio::sync::Semaphore,
    keys: jwt::Keys,
    /// [`FRESH`], shorter in tests.
    pub fresh: Duration,
}

impl Site {
    pub fn new(base: String, secret: String) -> Site {
        Site {
            base,
            secret,
            http: reqwest::Client::builder().timeout(TIMEOUT).build().expect("an http client"),
            held: Mutex::default(),
            room: tokio::sync::Semaphore::new(AT_ONCE),
            keys: jwt::Keys::new(),
            fresh: FRESH,
        }
    }

    /// Who `token` is and what it reaches. When the site can't be asked, the
    /// last yes stands for as long as its permits do, under a minute.
    pub async fn session(&self, token: &str) -> Result<Arc<Session>, No> {
        // Ours start so; anything else is not worth a question.
        if !token.starts_with("dma_") || token.len() > 200 {
            return Err(No::Token);
        }
        let key: [u8; 32] = sha2::Sha256::digest(token.as_bytes()).into();
        let last = {
            let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
            match held.get(&key) {
                Some(h) if h.at.elapsed() < if h.answer.is_ok() { self.fresh } else { REFUSED } => return h.answer.clone(),
                Some(Held { answer: Ok(session), at }) if at.elapsed() + MARGIN < Duration::from_secs(session.permit_for) => {
                    Some(session.clone())
                }
                _ => None,
            }
        };
        let at = Instant::now();
        let answer = self.ask(token).await;
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        // A later question may be answered first, and an older yes must not
        // undo its no.
        if let Some(newer) = held.get(&key).filter(|h| h.at > at) {
            return newer.answer.clone();
        }
        let Ok(answer) = answer else { return last.ok_or(No::Site) };
        if held.len() >= MOST_KEPT {
            held.retain(|_, h| h.at.elapsed() < FRESH);
            if held.len() >= MOST_KEPT {
                held.clear();
            }
        }
        held.insert(key, Held { answer: answer.clone(), at });
        answer
    }

    /// Drops everything old enough to be asked about again, so a token that
    /// stopped being used isn't held for the life of the process.
    pub fn forget_old(&self) {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, h| h.at.elapsed() < Duration::from_secs(60));
    }

    async fn ask(&self, token: &str) -> Result<Result<Arc<Session>, No>, ()> {
        let _turn = self.room.acquire().await.map_err(|_| ())?;
        let answer = self
            .http
            .post(format!("{}/api/mcp/session", self.base))
            .bearer_auth(&self.secret)
            .json(&json!({ "token": token }))
            .send()
            .await
            .map_err(|_| ())?;
        match answer.status().as_u16() {
            200 => answer.json::<Session>().await.map(|s| Ok(Arc::new(s))).map_err(|_| ()),
            401 => Ok(Err(No::Token)),
            // A wrong secret is ours to mend, never the assistant's to sign in over.
            _ => Err(()),
        }
    }

    /// The server a ticket was given to, and when the ticket ends.
    pub async fn ticket(&self, ticket: &str, audience: &str) -> Option<(String, i64)> {
        let url = format!("{}/api/auth/jwks", self.base);
        let fetch = || async { self.http.get(url).send().await.ok()?.json::<Value>().await.ok() };
        let key = self.keys.get(&jwt::kid(ticket)?, fetch).await?;
        let claims = jwt::verify(ticket, &key, audience, Utc::now().timestamp(), 5).ok()?;
        if claims["use"] != jwt::LINK {
            return None;
        }
        Some((claims["sub"].as_str()?.to_string(), claims["exp"].as_i64()?))
    }
}
