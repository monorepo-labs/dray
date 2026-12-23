//! Just enough OAuth 2.1 for Grok Bot, Claude and ChatGPT to sign in to
//! `/mcp`. Who is signing in is settled at drayhq.com ([`super::account`]), or
//! by a pairing code standing in for a password; either only on a server
//! linked to an org. OAuth because it is
//! the one method all three take: Grok Bot's connectors are OAuth only, and a
//! token in the URL is forbidden by the spec and cannot be revoked per client.
//!
//! A client names itself by its own document ([`super::client_doc`]) or
//! registers here (DCR), and every one is public, proving itself with PKCE.
//! One that can't open a browser asks for a link and a code instead
//! ([`super::device`]). What an assistant holds is a grant: a person's, listed,
//! revocable, kept across restarts in `mcp.json`. Access tokens live in memory
//! alone, so a restart costs a client one refresh, which every client does on
//! a `401`; a device's one token is the exception, kept in the book as a hash.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Digest;
use ts_rs::TS;

use super::{
    account::{self, Admit, DrayUser},
    client_doc, device,
};
use crate::{org_link, sink::Sink, store};

/// A pairing code is typed by hand, so it is short; this keeps a guess at it
/// short-lived too.
const PAIRING_LIFE: Duration = Duration::from_secs(10 * 60);
const CODE_LIFE: Duration = Duration::from_secs(5 * 60);
const ACCESS_LIFE: Duration = Duration::from_secs(60 * 60);
/// Rolling: every refresh moves it, so an assistant in use never signs out.
pub(super) const REFRESH_DAYS: i64 = 30;
/// How often a device's token in use moves its own end.
const TOUCH_HOURS: i64 = 1;
/// Wrong codes tolerated before every outstanding code is thrown away. With
/// ~39 bits a code, ten guesses are nothing, and a reader whose code died
/// mints another.
const MAX_FAILURES: u32 = 10;
/// How long a registered client is kept with no assistant signed in: a month
/// for one that never was, half a year after the last sign-in. ChatGPT
/// registers once per connector and reuses that id for good, so one forgotten
/// here can only be deleted and added again.
const UNUSED_CLIENT_DAYS: i64 = 30;
const USED_CLIENT_DAYS: i64 = 180;
/// Registration is open to anyone who reaches the address, so what it may
/// store is bounded three ways: per client, in count, and in rate. Past
/// [`MAX_PENDING`] the oldest clients that never signed in make room.
const MAX_REDIRECTS: usize = 10;
const MAX_REDIRECT_LEN: usize = 2048;
const MAX_PENDING: usize = 100;
const REGISTRATIONS_PER_MINUTE: usize = 20;
/// Unambiguous when read off a screen: no 0/O, 1/I/L, U.
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";

/// An assistant calls from its maker's cloud, which is on nobody's tailnet.
const TAILNET_ONLY: &str = "Remote access here goes over Tailscale, which only your own devices can reach. \
    An assistant runs in its company's cloud, so switch Remote access to Dray's relay first.";

pub const CHANGED: &str = "mcp_assistants_changed";

/// What an assistant may do. Chosen when the code is made, carried by the
/// grant for its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Full,
    Read,
}

impl From<Access> for dray_mcp::Access {
    fn from(access: Access) -> Self {
        match access {
            Access::Full => Self::Full,
            Access::Read => Self::Read,
        }
    }
}

/// One connected assistant, as Settings → Servers and `dray server assistant
/// ls` list it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AssistantSummary {
    pub id: String,
    /// What the client called itself when it registered: "Claude", "Grok".
    pub name: String,
    pub access: Access,
    pub created: String,
    /// Moves on each token refresh, so it is right to the hour.
    pub last_used: String,
    /// The Dray account it acts for: who signed in, or whose pairing code it used.
    pub user: Option<String>,
}

/// A code waiting to be typed into an assistant's sign-in page.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    /// The MCP URL to paste into the assistant.
    pub url: String,
    /// `ABCD-EFGH`.
    pub code: String,
    pub expires_in_secs: u64,
    pub access: Access,
    /// The account the code is good for. Whoever uses it connects as them.
    pub user: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Client {
    id: String,
    #[serde(default)]
    name: Option<String>,
    redirect_uris: Vec<String>,
    created: String,
    /// When an assistant last signed in as it.
    #[serde(default)]
    signed_in: Option<String>,
}

impl Client {
    /// Whether it is worth keeping with no grant of its own.
    fn fresh(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        let (since, days) = match &self.signed_in {
            Some(at) => (at, USED_CLIENT_DAYS),
            None => (&self.created, UNUSED_CLIENT_DAYS),
        };
        chrono::DateTime::parse_from_rfc3339(since).is_ok_and(|t| t + chrono::Duration::days(days) > now)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    id: String,
    client_id: String,
    name: String,
    access: Access,
    created: String,
    last_used: String,
    /// The refresh token's hash, never the token.
    refresh: String,
    expires: String,
    /// Whose it is, asked about again on every call. None only in a file from
    /// before pairing codes had an owner, and such a grant admits nobody.
    #[serde(default)]
    user: Option<DrayUser>,
    /// A device's one token, hashed: it has nothing to refresh with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    clients: Vec<Client>,
    #[serde(default)]
    grants: Vec<Grant>,
}

struct Code {
    client_id: String,
    /// What the grant is listed as.
    name: String,
    redirect_uri: String,
    challenge: String,
    access: Access,
    user: DrayUser,
    born: Instant,
}

/// What a good token stands for: its grant, what it may do, and whose it is,
/// which the caller asks [`account::admit`] about.
#[derive(Debug, Clone)]
pub struct Caller {
    pub grant: String,
    pub access: Access,
    pub user: String,
}

struct Live {
    caller: Caller,
    born: Instant,
}

/// A pairing code: whose, and what it lets an assistant do.
struct Paired {
    access: Access,
    user: DrayUser,
    born: Instant,
}

#[derive(Default)]
struct Memory {
    pairings: HashMap<String, Paired>,
    failures: u32,
    /// Keyed by the code's hash, like everything a client holds.
    codes: HashMap<String, Code>,
    access: HashMap<String, Live>,
    registrations: std::collections::VecDeque<Instant>,
}

static MEMORY: LazyLock<Mutex<Memory>> = LazyLock::new(Default::default);
/// Held across a read-change-write of `mcp.json`.
static BOOK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn memory() -> std::sync::MutexGuard<'static, Memory> {
    MEMORY.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub(super) fn hash(secret: &str) -> String {
    sha2::Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn secret(prefix: &str) -> String {
    format!("{prefix}{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

async fn book_path() -> Result<std::path::PathBuf> {
    Ok(store::get_home_app_dir().await?.join("mcp.json"))
}

/// An unreadable file reads as empty: every assistant signs in again, which
/// beats a server that can no longer answer `/mcp` at all.
async fn read_book() -> Result<Book> {
    let path = book_path().await?;
    Ok(match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Book::default(),
        Err(e) => return Err(e).with_context(|| format!("could not read {}", path.display())),
    })
}

async fn write_book(book: &Book) -> Result<()> {
    let path = book_path().await?;
    let bytes = serde_json::to_vec_pretty(book)?;
    store::write_private_atomic(&path, &bytes).with_context(|| format!("could not write {}", path.display()))
}

/// Mints a pairing code for an assistant to sign in with, turning Remote
/// access on first if it is off, since that address is the only one an
/// assistant's cloud can reach. `replaces` is a code this one stands in for,
/// which dies now rather than in ten minutes: switching a dialog to read-only
/// must not leave its full-access code good. The code belongs to `owner`, and
/// what it connects ends with that person's access.
pub async fn pair(sink: Sink, read_only: bool, replaces: Option<String>, owner: Owner) -> Result<Pairing, String> {
    if let Some(old) = replaces {
        memory().pairings.remove(&normalize(&old));
    }
    let reach = crate::remote_access::get_remote_access();
    // Refused rather than switched: a new address signs out every paired device.
    if reach.tailscale {
        return Err(TAILNET_ONLY.into());
    }
    let user = match owner {
        Owner::Account(id) => account::who(&sink, Some(&id)).await?,
        Owner::Linker => account::who(&sink, None).await?,
    };
    if !reach.on {
        crate::remote_access::set_remote_access(sink, true, None).await?;
    }
    // A first start provisions a certificate, which has taken minutes.
    let deadline = Instant::now() + Duration::from_secs(150);
    let address = loop {
        let now = crate::remote_access::get_remote_access();
        if let Some(address) = now.address {
            break address;
        }
        if !now.on {
            return Err("Remote access was turned off.".into());
        }
        if Instant::now() > deadline {
            return Err(now.error.unwrap_or_else(|| "Remote access is still starting. Try again in a minute.".into()));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    let access = if read_only { Access::Read } else { Access::Full };
    let raw = typed_code();
    let email = user.email.clone();
    {
        let mut memory = memory();
        memory.pairings.retain(|_, p| p.born.elapsed() < PAIRING_LIFE);
        memory.pairings.insert(raw.clone(), Paired { access, user, born: Instant::now() });
    }
    Ok(Pairing {
        url: format!("{}/mcp", address.replacen("wss://", "https://", 1).trim_end_matches('/')),
        code: show_code(&raw),
        expires_in_secs: PAIRING_LIFE.as_secs(),
        access,
        user: email,
    })
}

/// Whose a pairing code is.
pub enum Owner {
    /// The Dray account with this id: the app's own, when it asks for a code.
    Account(String),
    /// Whoever linked this server, for a code made on the machine itself.
    Linker,
}

/// Eight characters someone can read off a screen and type.
pub(super) fn typed_code() -> String {
    uuid::Uuid::new_v4().as_bytes().iter().take(8).map(|b| CODE_ALPHABET[*b as usize % CODE_ALPHABET.len()] as char).collect()
}

/// `ABCD-EFGH`.
pub(super) fn show_code(raw: &str) -> String {
    format!("{}-{}", &raw[..4], &raw[4..])
}

/// A code as stored: dashes, spaces and case dropped.
pub(super) fn normalize(code: &str) -> String {
    code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase()
}

/// Takes a typed code, once. Wrong ones count against every outstanding code.
fn redeem(typed: &str) -> Option<(Access, DrayUser)> {
    let typed = normalize(typed);
    let mut memory = memory();
    memory.pairings.retain(|_, p| p.born.elapsed() < PAIRING_LIFE);
    if let Some(paired) = memory.pairings.remove(&typed) {
        return Some((paired.access, paired.user));
    }
    memory.failures += 1;
    if memory.failures >= MAX_FAILURES {
        memory.pairings.clear();
        memory.failures = 0;
    }
    None
}

/// [`redeem`], refused where the code's owner has lost access since making it.
pub(super) async fn redeem_for(typed: &str, sink: &Sink) -> Result<(Access, DrayUser), String> {
    let (access, user) = redeem(typed).ok_or("That code is wrong or has expired. Make a new one in Dray.")?;
    match account::admit(sink, &user.id).await {
        Admit::Yes => Ok((access, user)),
        Admit::Unreachable => Err("Can't reach drayhq.com to check that code. Make a new one and try again in a minute.".into()),
        Admit::Unlinked | Admit::Refused => Err("Whoever made that code no longer has access to this server.".into()),
    }
}

pub async fn assistants() -> Result<Vec<AssistantSummary>, String> {
    let book = read_book().await.map_err(|e| format!("{e:#}"))?;
    let now = chrono::Utc::now();
    Ok(book
        .grants
        .into_iter()
        .filter(|g| live(&g.expires, now))
        .map(|g| AssistantSummary {
            id: g.id,
            name: g.name,
            access: g.access,
            created: g.created,
            last_used: g.last_used,
            user: g.user.map(|u| u.email),
        })
        .collect())
}

/// Signs an assistant out: its refresh token stops working at once, and so do
/// the access tokens it holds.
pub async fn revoke(sink: Sink, id: String) -> Result<Vec<AssistantSummary>, String> {
    {
        let _held = BOOK.lock().await;
        let mut book = read_book().await.map_err(|e| format!("{e:#}"))?;
        let before = book.grants.len();
        book.grants.retain(|g| g.id != id);
        if book.grants.len() == before {
            return Err(format!("no assistant {id}"));
        }
        write_book(&book).await.map_err(|e| format!("{e:#}"))?;
        memory().access.retain(|_, live| live.caller.grant != id);
    }
    let _ = sink.emit(CHANGED, ());
    assistants().await
}

/// Drops the grant of someone who lost access. Its live tokens go with it, or
/// restoring the person before they expire would revive a grant no list shows
/// and nothing can revoke.
pub async fn forget(id: &str, sink: &Sink) {
    if revoke(sink.clone(), id.to_string()).await.is_err() {
        memory().access.retain(|_, live| live.caller.grant != id);
    }
}

fn live(expires: &str, now: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::DateTime::parse_from_rfc3339(expires).is_ok_and(|e| e > now)
}

/// Who a bearer token on `/mcp` speaks for, if anyone.
pub async fn check(token: &str) -> Option<Caller> {
    let hashed = hash(token);
    {
        let mut memory = memory();
        memory.access.retain(|_, live| live.born.elapsed() < ACCESS_LIFE);
        if let Some(live) = memory.access.get(&hashed) {
            return Some(live.caller.clone());
        }
    }
    if !token.starts_with(DEVICE_TOKEN) {
        return None;
    }
    let now = chrono::Utc::now();
    let held = |g: &Grant| g.token.as_deref() == Some(hashed.as_str()) && live(&g.expires, now);
    let grant = read_book().await.ok()?.grants.into_iter().find(held)?;
    let caller = Caller { grant: grant.id, access: grant.access, user: grant.user?.id };
    let stale = chrono::DateTime::parse_from_rfc3339(&grant.last_used)
        .is_ok_and(|at| at + chrono::Duration::hours(TOUCH_HOURS) < now);
    if stale {
        let _held = BOOK.lock().await;
        if let Ok(mut book) = read_book().await {
            if let Some(grant) = book.grants.iter_mut().find(|g| g.id == caller.grant) {
                grant.used();
                let _ = write_book(&book).await;
            }
        }
    }
    Some(caller)
}

pub fn resource_metadata(base: &str) -> Value {
    json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "resource_name": "Dray",
    })
}

pub fn server_metadata(base: &str) -> Value {
    json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "device_authorization_endpoint": format!("{base}/oauth/device_authorization"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token", device::GRANT],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
    })
}

/// `https:`, a loopback `http:`, or an app's own scheme — Grok Bot registers
/// `cursor://…`, and strict servers refusing it refuse the whole registration.
fn acceptable_redirect(uri: &str) -> bool {
    let Some((scheme, rest)) = uri.split_once(':') else { return false };
    match scheme.to_ascii_lowercase().as_str() {
        "https" => rest.starts_with("//"),
        "http" => loopback(uri).is_some(),
        "javascript" | "data" | "file" | "vbscript" | "blob" => false,
        s => s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)),
    }
}

/// A loopback `http:` URI with its port taken out, for RFC 8252's
/// port-agnostic match: a native client listens on whatever port is free.
fn loopback(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("http://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next()?
    } else {
        authority.split(':').next()?
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]").then(|| format!("http://{host}{path}"))
}

fn redirect_matches(registered: &[String], asked: &str) -> bool {
    registered.iter().any(|r| r == asked || loopback(r).is_some_and(|r| Some(r) == loopback(asked)))
}

/// `POST /oauth/register`, RFC 7591. Answers `(status, body)`.
pub async fn register(body: &[u8]) -> (u16, Value) {
    #[derive(Deserialize)]
    struct Ask {
        #[serde(default)]
        redirect_uris: Vec<String>,
        #[serde(default)]
        client_name: Option<String>,
    }
    let Ok(ask) = serde_json::from_slice::<Ask>(body) else {
        return (400, json!({ "error": "invalid_client_metadata", "error_description": "not a registration" }));
    };
    if ask.redirect_uris.is_empty()
        || ask.redirect_uris.len() > MAX_REDIRECTS
        || !ask.redirect_uris.iter().all(|u| u.len() <= MAX_REDIRECT_LEN && acceptable_redirect(u))
    {
        return (400, json!({ "error": "invalid_redirect_uri" }));
    }
    {
        let mut memory = memory();
        let window = Instant::now().checked_sub(Duration::from_secs(60));
        memory.registrations.retain(|at| window.is_none_or(|w| *at > w));
        if memory.registrations.len() >= REGISTRATIONS_PER_MINUTE {
            return (429, json!({ "error": "temporarily_unavailable", "error_description": "too many registrations; try again in a minute" }));
        }
        memory.registrations.push_back(Instant::now());
    }
    let client = Client {
        id: secret("dray-client-"),
        name: ask.client_name.map(|n| n.chars().take(80).collect()),
        redirect_uris: ask.redirect_uris,
        created: now(),
        signed_in: None,
    };
    let saved = async {
        let _held = BOOK.lock().await;
        let mut book = read_book().await?;
        let granted: std::collections::HashSet<String> = book.grants.iter().map(|g| g.client_id.clone()).collect();
        let now = chrono::Utc::now();
        book.clients.retain(|c| granted.contains(&c.id) || c.fresh(now));
        // Oldest first, as they were pushed: drop pending ones from the front.
        let waiting = |c: &Client| c.signed_in.is_none() && !granted.contains(&c.id);
        let mut pending = book.clients.iter().filter(|c| waiting(c)).count();
        book.clients.retain(|c| {
            let drop = pending >= MAX_PENDING && waiting(c);
            pending -= usize::from(drop);
            !drop
        });
        book.clients.push(client.clone());
        write_book(&book).await
    };
    if let Err(e) = saved.await {
        return (500, json!({ "error": "server_error", "error_description": format!("{e:#}") }));
    }
    (
        201,
        json!({
            "client_id": client.id,
            "client_id_issued_at": chrono::Utc::now().timestamp(),
            "client_name": client.name,
            "redirect_uris": client.redirect_uris,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
        }),
    )
}

/// What an authorization request carries, as the page and its form post it.
#[derive(Debug, Default, Clone)]
pub struct AuthorizeAsk {
    client_id: String,
    redirect_uri: String,
    state: Option<String>,
    challenge: String,
    method: String,
    response_type: String,
    /// Set where the sign-in is a device's ([`device`]), which redirects nowhere.
    user_code: String,
}

impl AuthorizeAsk {
    pub fn from_pairs<'a>(pairs: impl Iterator<Item = (std::borrow::Cow<'a, str>, std::borrow::Cow<'a, str>)>) -> (Self, Option<Typed>) {
        let mut ask = Self::default();
        let mut code = None;
        let mut via = false;
        for (key, value) in pairs {
            let value = value.into_owned();
            match &*key {
                "client_id" => ask.client_id = value,
                "redirect_uri" => ask.redirect_uri = value,
                "state" => ask.state = Some(value),
                "code_challenge" => ask.challenge = value,
                "code_challenge_method" => ask.method = value,
                "response_type" => ask.response_type = value,
                "user_code" => ask.user_code = normalize(&value),
                "pairing_code" => code = Some(value),
                "via" => via = value == "dray",
                _ => {}
            }
        }
        (ask, code.map(Typed::Code).or(via.then_some(Typed::Dray)))
    }
}

/// What the sign-in page's form posted: a pairing code, or Continue.
pub enum Typed {
    Code(String),
    Dray,
}

/// What the page says to the reader, or why it cannot be shown. An unknown
/// client or redirect is answered on the page and never redirected to, or this
/// would be an open redirect.
pub enum Page {
    /// `site` is where Continue goes, `drayhq.com` outside testing. `pairing`
    /// opens the pairing-code form, for an answer to a code typed there. `code`
    /// is what a device shows its user, for them to check.
    Ask { client: String, redirect_host: String, site: String, error: Option<String>, pairing: bool, code: Option<String> },
    /// The device page with no good code yet.
    TypeCode { error: Option<String> },
    /// Off to drayhq.com, remembering in this browser that it began here.
    ToSite { url: String, state: String },
    /// A device's sign-in is settled; its assistant hears by asking.
    Settled { client: String, connected: bool },
    /// Nothing signs in to a server not linked to an org.
    Unlinked,
    Refused(String),
    Redirect(String),
}

async fn vet(ask: &AuthorizeAsk) -> Result<Client, String> {
    if !ask.user_code.is_empty() {
        let name = device::waiting(&ask.user_code).ok_or(device::GONE)?;
        return Ok(Client { id: "device".into(), name: Some(name), redirect_uris: vec![], created: now(), signed_in: None });
    }
    let client = match client_doc::is_address(&ask.client_id) {
        true => {
            let doc = client_doc::fetch(&ask.client_id).await?;
            Client {
                id: ask.client_id.clone(),
                name: Some(doc.label()),
                redirect_uris: doc.redirect_uris.into_iter().filter(|u| acceptable_redirect(u)).collect(),
                created: now(),
                signed_in: None,
            }
        }
        false => read_book()
            .await
            .map_err(|e| format!("{e:#}"))?
            .clients
            .into_iter()
            .find(|c| c.id == ask.client_id)
            .ok_or("This assistant is not registered here. Remove the connector and add it again.")?,
    };
    if !redirect_matches(&client.redirect_uris, &ask.redirect_uri) {
        return Err("The address this sign-in returns to was not registered.".into());
    }
    if ask.response_type != "code" || ask.challenge.is_empty() || ask.method != "S256" {
        return Err("This sign-in request is not one Dray answers: it needs PKCE (S256).".into());
    }
    Ok(client)
}

fn redirect_host(uri: &str) -> String {
    let after = uri.split_once("://").map(|(_, r)| r).unwrap_or(uri);
    after.split(['/', '?', '#']).next().unwrap_or(after).to_string()
}

fn client_label(client: &Client) -> String {
    client.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "An assistant".into())
}

fn ask_page(client: &Client, ask: &AuthorizeAsk, site: &str, error: Option<String>, pairing: bool) -> Page {
    Page::Ask {
        client: client_label(client),
        redirect_host: redirect_host(&ask.redirect_uri),
        site: account::site_host(site),
        error,
        pairing,
        code: (!ask.user_code.is_empty()).then(|| show_code(&ask.user_code)),
    }
}

/// What a client that has registered here, or publishes a document, is called.
pub(super) async fn name_of(client_id: &str) -> Option<String> {
    if client_doc::is_address(client_id) {
        return client_doc::fetch(client_id).await.ok().map(|doc| doc.label());
    }
    read_book().await.ok()?.clients.into_iter().find(|c| c.id == client_id)?.name
}

/// `GET /oauth/authorize`.
pub async fn authorize_page(ask: &AuthorizeAsk, sink: &Sink) -> Page {
    let client = match vet(ask).await {
        Ok(client) => client,
        Err(why) => return Page::Refused(why),
    };
    match org_link::credential(sink).await {
        Some(cred) => ask_page(&client, ask, &cred.site, None, false),
        None => Page::Unlinked,
    }
}

/// `GET /oauth/device`: the page a waiting assistant's link opens.
pub async fn device_page(ask: &AuthorizeAsk, sink: &Sink) -> Page {
    if ask.user_code.is_empty() {
        return Page::TypeCode { error: None };
    }
    match authorize_page(ask, sink).await {
        Page::Refused(why) => Page::TypeCode { error: Some(why) },
        page => page,
    }
}

/// `POST /oauth/authorize`: Continue, which hands the reader to drayhq.com,
/// or a pairing code, which a right one turns into an authorization code at
/// once. `issuer` is the origin the page was reached at; `base` is where the
/// site may send the reader back to, none where that origin isn't this
/// server's own.
pub async fn authorize(ask: &AuthorizeAsk, typed: Typed, issuer: &str, base: Option<&str>, sink: &Sink) -> Page {
    let client = match vet(ask).await {
        Ok(client) => client,
        Err(why) => return Page::Refused(why),
    };
    let Some(cred) = org_link::credential(sink).await else { return Page::Unlinked };
    match typed {
        Typed::Dray => {
            let Some(base) = base else {
                let why = "Open this sign-in at the server's Remote access address.".to_string();
                return ask_page(&client, ask, &cred.site, Some(why), false);
            };
            // The site's page names the code too, since it is what the reader
            // checks and that page is the one with Allow on it.
            let (label, back_to) = match ask.user_code.is_empty() {
                true => (client_label(&client), redirect_host(&ask.redirect_uri)),
                false => (format!("{} (code {})", client_label(&client), show_code(&ask.user_code)), redirect_host(base)),
            };
            match account::begin(&cred, ask.clone(), base, &label, &back_to).await {
                Ok((url, state)) => Page::ToSite { url, state },
                Err(why) => ask_page(&client, ask, &cred.site, Some(why), false),
            }
        }
        Typed::Code(typed) => match redeem_for(&typed, sink).await {
            Ok((access, user)) => allow(&client, ask, access, user, issuer),
            Err(why) => ask_page(&client, ask, &cred.site, Some(why), true),
        },
    }
}

/// `GET /oauth/dray`: back from drayhq.com. An assertion that checks out
/// becomes an authorization code; a cancel goes back to the assistant as one.
/// `began` answers whether this browser is the one that started a sign-in, so
/// a link to its second half, sent to someone else, connects nothing.
pub async fn dray_return(query: &str, issuer: &str, began: impl Fn(&str) -> bool, sink: &Sink) -> Page {
    let Some(cred) = org_link::credential(sink).await else { return Page::Unlinked };
    let query: HashMap<String, String> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let (ask, outcome) = match account::finish(&cred, &query, began).await {
        Ok(account::Finished::Allowed { ask, access, user }) => (ask, Some((access, user))),
        Ok(account::Finished::Cancelled(ask)) => (ask, None),
        Err(why) => return Page::Refused(why.into()),
    };
    // Vetted again: the client may have been dropped while the reader was away.
    let client = match vet(&ask).await {
        Ok(client) => client,
        Err(why) => return Page::Refused(why),
    };
    match outcome {
        Some((access, user)) => allow(&client, &ask, access, user, issuer),
        None if !ask.user_code.is_empty() => {
            device::deny(&ask.user_code);
            Page::Settled { client: client_label(&client), connected: false }
        }
        None => send_back(&ask, &[("error", "access_denied")], issuer),
    }
}

/// Mints an authorization code and sends the browser back to the assistant,
/// or tells a waiting device yes.
fn allow(client: &Client, ask: &AuthorizeAsk, access: Access, user: DrayUser, issuer: &str) -> Page {
    if !ask.user_code.is_empty() {
        return match device::allow(&ask.user_code, access, user) {
            true => Page::Settled { client: client_label(client), connected: true },
            false => Page::Refused(device::GONE.into()),
        };
    }
    let code = secret("");
    {
        let mut memory = memory();
        memory.codes.retain(|_, c| c.born.elapsed() < CODE_LIFE);
        memory.codes.insert(
            hash(&code),
            Code {
                client_id: client.id.clone(),
                name: client_label(client),
                redirect_uri: ask.redirect_uri.clone(),
                challenge: ask.challenge.clone(),
                access,
                user,
                born: Instant::now(),
            },
        );
    }
    send_back(ask, &[("code", &code)], issuer)
}

/// The assistant's redirect with `params`, its own `state`, and `iss`, which
/// tells it which server answered (RFC 9207).
fn send_back(ask: &AuthorizeAsk, params: &[(&str, &str)], issuer: &str) -> Page {
    let mut target = ask.redirect_uri.clone();
    target.push(if target.contains('?') { '&' } else { '?' });
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.extend_pairs(params);
    if let Some(state) = &ask.state {
        query.append_pair("state", state);
    }
    query.append_pair("iss", issuer);
    target.push_str(&query.finish());
    Page::Redirect(target)
}

pub(super) fn token_error(error: &str, description: &str) -> (u16, Value) {
    (400, json!({ "error": error, "error_description": description }))
}

impl Grant {
    fn new(client_id: &str, name: String, access: Access, user: DrayUser) -> Self {
        let mut grant = Grant {
            id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
            client_id: client_id.into(),
            name,
            access,
            created: now(),
            last_used: String::new(),
            refresh: String::new(),
            expires: String::new(),
            user: Some(user),
            token: None,
        };
        grant.used();
        grant
    }

    fn used(&mut self) {
        self.last_used = now();
        self.expires = (chrono::Utc::now() + chrono::Duration::days(REFRESH_DAYS)).to_rfc3339();
    }
}

const DEVICE_TOKEN: &str = "dray_dt_";

/// A device's grant, and the one token it ever gets: what holds it is a line
/// in an assistant's own config, which nothing there would refresh.
pub(super) async fn grant_device(name: String, access: Access, user: DrayUser, sink: &Sink) -> Result<String> {
    let token = secret(DEVICE_TOKEN);
    let _held = BOOK.lock().await;
    let mut book = read_book().await?;
    let mut grant = Grant::new("device", name, access, user);
    grant.token = Some(hash(&token));
    book.grants.push(grant);
    write_book(&book).await?;
    let _ = sink.emit(CHANGED, ());
    crate::analytics::feature_used("mcp_assistant");
    Ok(token)
}

/// Mints an access token and a fresh refresh token for `grant`, which the
/// caller then saves.
fn issue(grant: &mut Grant) -> Value {
    let access = secret("dray_at_");
    let refresh = secret("dray_rt_");
    grant.refresh = hash(&refresh);
    grant.used();
    let user = grant.user.as_ref().map(|u| u.id.clone()).unwrap_or_default();
    let caller = Caller { grant: grant.id.clone(), access: grant.access, user };
    memory().access.insert(hash(&access), Live { caller, born: Instant::now() });
    json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": ACCESS_LIFE.as_secs(),
        "refresh_token": refresh,
    })
}

/// A posted form, or the JSON a model sends where it was shown a form.
pub(super) fn fields(body: &[u8]) -> HashMap<String, String> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => map.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect(),
        _ => form_urlencoded::parse(body).into_owned().collect(),
    }
}

/// `POST /oauth/token`: a code exchanged, or a refresh token rotated.
pub async fn token(body: &[u8], sink: &Sink) -> (u16, Value) {
    let form = fields(body);
    let field = |k: &str| -> String { form.get(k).cloned().unwrap_or_default() };
    match field("grant_type").as_str() {
        device::GRANT => device::poll(&field("device_code"), sink).await,
        "authorization_code" => {
            let Some(code) = memory().codes.remove(&hash(&field("code"))) else {
                return token_error("invalid_grant", "unknown or used code");
            };
            if code.born.elapsed() > CODE_LIFE
                || code.client_id != field("client_id")
                || code.redirect_uri != field("redirect_uri")
            {
                return token_error("invalid_grant", "code does not match this request");
            }
            let proof = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(sha2::Sha256::digest(field("code_verifier").as_bytes()));
            if proof != code.challenge {
                return token_error("invalid_grant", "PKCE verifier does not match");
            }
            let issued = async {
                let _held = BOOK.lock().await;
                let mut book = read_book().await?;
                if let Some(client) = book.clients.iter_mut().find(|c| c.id == code.client_id) {
                    client.signed_in = Some(now());
                }
                let mut grant = Grant::new(&code.client_id, code.name.clone(), code.access, code.user.clone());
                let answer = issue(&mut grant);
                book.grants.push(grant);
                write_book(&book).await?;
                anyhow::Ok(answer)
            };
            match issued.await {
                Ok(answer) => {
                    let _ = sink.emit(CHANGED, ());
                    crate::analytics::feature_used("mcp_assistant");
                    (200, answer)
                }
                Err(e) => (500, json!({ "error": "server_error", "error_description": format!("{e:#}") })),
            }
        }
        "refresh_token" => {
            let wanted = hash(&field("refresh_token"));
            // Asked before the lock, since it may wait on the site.
            let grant = match read_book().await {
                Ok(book) => book.grants.into_iter().find(|g| g.refresh == wanted),
                Err(e) => return (500, json!({ "error": "server_error", "error_description": format!("{e:#}") })),
            };
            let Some((id, user)) = grant.and_then(|g| Some((g.id, g.user?.id))) else {
                return token_error("invalid_grant", "unknown, expired or revoked refresh token");
            };
            match account::admit(sink, &user).await {
                Admit::Yes => {}
                Admit::Unlinked => return token_error("invalid_grant", "this server is not linked to a Dray account"),
                Admit::Unreachable => {
                    let why = "can't reach drayhq.com to check this account's access";
                    return (503, json!({ "error": "temporarily_unavailable", "error_description": why }));
                }
                Admit::Refused => {
                    forget(&id, sink).await;
                    return token_error("invalid_grant", "this account no longer has access to this server");
                }
            }
            let refreshed = async {
                let _held = BOOK.lock().await;
                let mut book = read_book().await?;
                let now = chrono::Utc::now();
                let Some(grant) = book.grants.iter_mut().find(|g| {
                    g.refresh == wanted && live(&g.expires, now) && (field("client_id").is_empty() || g.client_id == field("client_id"))
                }) else {
                    return anyhow::Ok(None);
                };
                let answer = issue(grant);
                write_book(&book).await?;
                Ok(Some(answer))
            };
            match refreshed.await {
                Ok(Some(answer)) => (200, answer),
                Ok(None) => token_error("invalid_grant", "unknown, expired or revoked refresh token"),
                Err(e) => (500, json!({ "error": "server_error", "error_description": format!("{e:#}") })),
            }
        }
        _ => token_error("unsupported_grant_type", "grant_type is authorization_code, refresh_token or a device code's, in a url-encoded body (curl -d)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_an_assistant_may_register() {
        assert!(acceptable_redirect("https://claude.ai/api/mcp/auth_callback"));
        assert!(acceptable_redirect("http://localhost:3118/callback"));
        assert!(acceptable_redirect("http://127.0.0.1/callback"));
        assert!(acceptable_redirect("cursor://anysphere.cursor-mcp/oauth/callback"));
        assert!(!acceptable_redirect("http://evil.test/callback"), "plain http off loopback");
        assert!(!acceptable_redirect("javascript:alert(1)"));
        assert!(!acceptable_redirect("not a uri"));
    }

    #[test]
    fn a_client_outlives_its_grant_long_enough_to_sign_in_again() {
        let now = chrono::Utc::now();
        let ago = |days| (now - chrono::Duration::days(days)).to_rfc3339();
        let client = |created: i64, signed_in: Option<i64>| Client {
            id: "c".into(),
            name: None,
            redirect_uris: vec![],
            created: ago(created),
            signed_in: signed_in.map(ago),
        };
        assert!(client(2, None).fresh(now), "added and not signed in yet");
        assert!(!client(31, None).fresh(now));
        assert!(client(300, Some(90)).fresh(now), "signed out, but its connector still holds this id");
        assert!(!client(300, Some(181)).fresh(now));
    }

    #[test]
    fn every_answer_names_the_server_it_came_from() {
        let ask = AuthorizeAsk { redirect_uri: "https://a.test/cb?x=1".into(), state: Some("s".into()), ..Default::default() };
        for params in [[("code", "c")], [("error", "access_denied")]] {
            let Page::Redirect(to) = send_back(&ask, &params, "https://b.test") else { panic!("not a redirect") };
            assert!(to.ends_with("&state=s&iss=https%3A%2F%2Fb.test"), "{to}");
        }
    }

    #[test]
    fn loopback_matches_on_any_port() {
        let registered = vec!["http://localhost/callback".to_string()];
        assert!(redirect_matches(&registered, "http://localhost:51234/callback"));
        assert!(!redirect_matches(&registered, "http://localhost:51234/other"));
        assert!(!redirect_matches(&["https://a.test/cb".to_string()], "https://a.test/cb2"));
    }

    fn paired(access: Access) -> Paired {
        let user = DrayUser { id: "u1".into(), email: "a@b.c".into(), name: "A".into() };
        Paired { access, user, born: Instant::now() }
    }

    #[test]
    fn a_code_works_once_reads_loosely_and_names_its_owner() {
        memory().pairings.insert("ABCDEFGH".into(), paired(Access::Read));
        let (access, user) = redeem("abcd-efgh").expect("a good code");
        assert_eq!((access, user.id.as_str()), (Access::Read, "u1"));
        assert!(redeem("ABCD-EFGH").is_none(), "a code is spent on use");
    }

    #[test]
    fn a_grant_from_before_codes_had_owners_still_reads() {
        let old = r#"{"id":"g","clientId":"c","name":"Claude","access":"full","created":"","lastUsed":"","refresh":"","expires":""}"#;
        let grant: Grant = serde_json::from_str(old).unwrap();
        assert!(grant.user.is_none() && grant.token.is_none(), "and admits nobody");
    }

    #[tokio::test]
    async fn registration_is_bounded_before_anything_is_written() {
        let many: Vec<String> = (0..=MAX_REDIRECTS).map(|i| format!("https://a.test/{i}")).collect();
        let (status, _) = register(&serde_json::to_vec(&json!({ "redirect_uris": many })).unwrap()).await;
        assert_eq!(status, 400, "too many redirects");
        let long = format!("https://a.test/{}", "x".repeat(MAX_REDIRECT_LEN));
        let (status, _) = register(&serde_json::to_vec(&json!({ "redirect_uris": [long] })).unwrap()).await;
        assert_eq!(status, 400, "a redirect too long");

        memory().registrations.extend(std::iter::repeat_n(Instant::now(), REGISTRATIONS_PER_MINUTE));
        let (status, _) = register(br#"{"redirect_uris":["https://a.test/cb"]}"#).await;
        assert_eq!(status, 429);
        memory().registrations.clear();
    }

    #[test]
    fn a_replaced_code_dies_at_once() {
        memory().pairings.insert("JKMNPQRS".into(), paired(Access::Full));
        memory().pairings.remove(&normalize("jkmn-pqrs"));
        assert!(redeem("JKMN-PQRS").is_none());
    }
}
