//! Signing in without a browser of the assistant's own (RFC 8628): it asks for
//! a link and a code, shows both to its user, and asks again until they have
//! signed in on whatever they have to hand. This is how an agent told to
//! "connect Dray" from a terminal, or a client that only takes a header, gets
//! its token. A pairing code sent with the first ask settles it at once.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use super::{
    account::DrayUser,
    auth::{self, Access},
    guide,
};
use crate::{org_link, sink::Sink};

pub const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
pub const GONE: &str = "This code has expired or was already used. Ask your assistant for a new one.";

const LIFE: Duration = Duration::from_secs(10 * 60);
const INTERVAL_SECS: u64 = 5;
/// Anyone who reaches the address may ask, so asks are held to a rate, and
/// the count to more than that rate can fill in a code's life.
const STARTS_PER_MINUTE: usize = 20;
const MAX_WAITING: usize = 250;
/// Leaves room for the code beside it in the 80 the site takes.
const NAME_CHARS: usize = 60;

enum Answer {
    Waiting,
    Allowed(Access, DrayUser),
    Denied,
}

struct Device {
    name: String,
    user_code: String,
    answer: Answer,
    born: Instant,
    asked: Option<Instant>,
}

#[derive(Default)]
struct Memory {
    /// Keyed by the device code's hash.
    devices: HashMap<String, Device>,
    starts: std::collections::VecDeque<Instant>,
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Default::default);

fn memory() -> std::sync::MutexGuard<'static, Memory> {
    let mut memory = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    memory.devices.retain(|_, d| d.born.elapsed() < LIFE);
    memory
}

/// `POST /oauth/device_authorization`, as a form or as JSON. Answers `(status, body)`.
pub async fn start(body: &[u8], base: &str, sink: &Sink) -> (u16, Value) {
    let fields = auth::fields(body);
    let given = |k: &str| fields.get(k).map(|v| v.trim()).filter(|v| !v.is_empty());
    {
        let mut memory = memory();
        let window = Instant::now().checked_sub(Duration::from_secs(60));
        memory.starts.retain(|at| window.is_none_or(|w| *at > w));
        if memory.starts.len() >= STARTS_PER_MINUTE || memory.devices.len() >= MAX_WAITING {
            return (429, json!({ "error": "temporarily_unavailable", "error_description": "too many sign-ins at once; try again in a minute" }));
        }
        memory.starts.push_back(Instant::now());
    }
    if org_link::credential(sink).await.is_none() {
        let why = "This server isn't linked to a Dray account, so nothing can connect to it. Its owner links it with `dray login`, or from the Dray app.";
        return (403, json!({ "error": "access_denied", "error_description": why }));
    }
    let paired = given("pairing_code").is_some();
    let answer = match given("pairing_code") {
        Some(code) => match auth::redeem_for(code, sink).await {
            Ok((access, user)) => Answer::Allowed(access, user),
            Err(why) => return (400, json!({ "error": "access_denied", "error_description": why })),
        },
        None => Answer::Waiting,
    };
    let name = match (given("client_name"), given("client_id")) {
        (Some(name), _) => Some(name.to_string()),
        (None, Some(id)) => auth::name_of(id).await,
        _ => None,
    };
    let device_code = auth::secret("");
    let user_code = auth::typed_code();
    let device = Device { name: label(name), user_code: user_code.clone(), answer, born: Instant::now(), asked: None };
    memory().devices.insert(auth::hash(&device_code), device);
    let shown = auth::show_code(&user_code);
    (
        200,
        json!({
            "device_code": device_code,
            "user_code": shown,
            "verification_uri": format!("{base}/oauth/device"),
            "verification_uri_complete": format!("{base}/oauth/device?user_code={shown}"),
            "expires_in": LIFE.as_secs(),
            "interval": INTERVAL_SECS,
            "next": guide::next(base, paired),
        }),
    )
}

/// The name an assistant gives itself, in one line of plain characters.
fn label(name: Option<String>) -> String {
    let name: String = name.unwrap_or_default().chars().filter(|c| !c.is_control()).take(NAME_CHARS).collect();
    match name.trim() {
        "" => "An assistant".into(),
        name => name.into(),
    }
}

/// The name of the assistant waiting on `user_code`.
pub fn waiting(user_code: &str) -> Option<String> {
    let memory = memory();
    let device = memory.devices.values().find(|d| d.user_code == user_code)?;
    matches!(device.answer, Answer::Waiting).then(|| device.name.clone())
}

/// Settles a waiting code, once. False where it is gone or already settled.
fn settle(user_code: &str, answer: Answer) -> bool {
    let mut memory = memory();
    let found = memory.devices.values_mut().find(|d| d.user_code == user_code && matches!(d.answer, Answer::Waiting));
    found.map(|d| d.answer = answer).is_some()
}

pub fn allow(user_code: &str, access: Access, user: DrayUser) -> bool {
    settle(user_code, Answer::Allowed(access, user))
}

pub fn deny(user_code: &str) {
    settle(user_code, Answer::Denied);
}

/// `POST /oauth/token` with a device code: the token, or why not yet.
pub async fn poll(device_code: &str, sink: &Sink) -> (u16, Value) {
    let (name, access, user) = {
        let mut memory = memory();
        let key = auth::hash(device_code);
        let Some(device) = memory.devices.get_mut(&key) else {
            return auth::token_error("expired_token", "this code has expired or was used; start again");
        };
        match device.answer {
            Answer::Waiting => {
                // A second's slack, since a loop sleeping exactly the interval lands early.
                let soon = device.asked.is_some_and(|at| at.elapsed() < Duration::from_secs(INTERVAL_SECS - 1));
                device.asked = Some(Instant::now());
                return match soon {
                    true => auth::token_error("slow_down", "ask every 5 seconds"),
                    false => auth::token_error("authorization_pending", "the user has not signed in yet"),
                };
            }
            Answer::Denied => {
                memory.devices.remove(&key);
                return auth::token_error("access_denied", "the user said no");
            }
            Answer::Allowed(..) => {}
        }
        match memory.devices.remove(&key) {
            Some(Device { name, answer: Answer::Allowed(access, user), .. }) => (name, access, user),
            _ => return auth::token_error("expired_token", "start again"),
        }
    };
    match auth::grant_device(name, access, user, sink).await {
        Ok(token) => (
            200,
            json!({
                "access_token": token,
                "token_type": "Bearer",
                // Rolling: a token in use never reaches it.
                "expires_in": auth::REFRESH_DAYS * 24 * 60 * 60,
            }),
        ),
        Err(e) => (500, json!({ "error": "server_error", "error_description": format!("{e:#}") })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(user_code: &str) -> Device {
        Device { name: "Claude Code".into(), user_code: user_code.into(), answer: Answer::Waiting, born: Instant::now(), asked: None }
    }

    fn user() -> DrayUser {
        DrayUser { id: "u".into(), email: "a@b.c".into(), name: "A".into() }
    }

    #[test]
    fn a_code_is_settled_once() {
        memory().devices.insert("once".into(), device("AAAABBBB"));
        assert_eq!(waiting("AAAABBBB").as_deref(), Some("Claude Code"));
        assert!(allow("AAAABBBB", Access::Read, user()));
        assert!(waiting("AAAABBBB").is_none(), "its page has nothing left to offer");
        assert!(!allow("AAAABBBB", Access::Full, user()), "a second yes can't widen the first");
    }

    #[tokio::test]
    async fn a_poll_says_pending_then_slow_down_then_no() {
        let sink = Sink::new(|_, _| {});
        memory().devices.insert(auth::hash("dc"), device("CCCCDDDD"));
        assert_eq!(poll("dc", &sink).await.1["error"], "authorization_pending");
        assert_eq!(poll("dc", &sink).await.1["error"], "slow_down");
        deny("CCCCDDDD");
        assert_eq!(poll("dc", &sink).await.1["error"], "access_denied");
        assert_eq!(poll("dc", &sink).await.1["error"], "expired_token", "and then it is gone");
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(label(None), "An assistant");
        assert_eq!(label(Some("Claude\nCode".into())), "ClaudeCode");
        assert_eq!(label(Some("x".repeat(500))).chars().count(), NAME_CHARS);
    }
}
