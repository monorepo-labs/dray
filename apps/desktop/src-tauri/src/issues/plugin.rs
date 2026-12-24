//! Issue tracker plugins (#1885, #300): a tracker the reader plugs in, on the
//! envelope sandbox plugins use ([`crate::byo_boat::plugin`]). The protocol is
//! in docs/tracker-plugins.md; this is Dray's side of it, answering what
//! `linear.rs` and `github.rs` answer.
//!
//! **A plugin is somebody else's program, so nothing here trusts one.** Each
//! call is its own process with a deadline and a cap on what it may print, a
//! few at once per plugin. A row that doesn't read costs that row, and a
//! plugin that hangs costs only its own list.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use ts_rs::TS;

use super::{
    markup, Issue, IssueComment, IssueDetail, IssueFilters, IssueGroup, IssueLabel, IssuePage, IssuePerson, IssuePriority, IssueQuery, IssueRef,
    IssueScope, IssueState, IssueStateKind, IssueTracker, IssueUnavailable, NewIssue, TrackerAccount,
};
use crate::byo_boat::plugin::{self as envelope, Field, Maker, Plugin, Stopped};

/// How long a read may take before Dray gives up on it, and a write.
pub const READ: Duration = Duration::from_secs(if cfg!(test) { 6 } else { 20 });
pub const WRITE: Duration = Duration::from_secs(30);
/// A tag's lookup as a prompt goes out: the send waits on it.
const TAG: Duration = Duration::from_secs(5);
/// More than this on stdout is refused unread.
pub const MAX_ANSWER: usize = 8 * 1024 * 1024;
/// Calls to one plugin at once. The rest wait inside their own deadlines.
const AT_ONCE: usize = 4;
/// Pages read for one list, where a tracker's pages are smaller than Dray's.
const MAX_PAGES: usize = 5;
const MAX_TEXT: usize = 256 * 1024;
const MAX_COMMENTS: usize = 200;
/// Rows remembered per plugin, so a tag picked off a list needs no read.
const MAX_SEEN: usize = 2000;

/// What a tracker may say it can do, past reading. Any other is ignored, so
/// a plugin written for a newer Dray still loads.
pub const COMMANDS: [&str; 6] = ["filters", "search", "create", "comment", "update", "priority"];

pub type Auth = BTreeMap<String, String>;

/// Why a call answered nothing to use.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub code: String,
    pub message: String,
}

impl Fault {
    fn new(code: &str, message: impl Into<String>) -> Fault {
        Fault { code: code.into(), message: message.into() }
    }

    /// A failure from before a write went out: its own words, and never the
    /// `unreachable` that says one may have landed.
    fn unsent(self) -> Fault {
        match self.code.as_str() {
            "unreachable" => Fault::new("unsent", self.message),
            _ => self,
        }
    }
}

impl From<Fault> for IssueUnavailable {
    fn from(f: Fault) -> IssueUnavailable {
        match f.code.as_str() {
            "not_connected" => IssueUnavailable::NotConnected,
            "bad_key" => IssueUnavailable::Unauthorized,
            "unreachable" => IssueUnavailable::Offline(f.message),
            _ => IssueUnavailable::Other(f.message),
        }
    }
}

/// `plane:WEB-12` as its tracker and key: how a plugin's issue is named
/// everywhere in Dray. No other tracker's spelling fits, since GitHub's and
/// GitLab's hold a `#` and Linear's no `:`, so the name alone routes it.
pub fn split_address(text: &str) -> Option<(&str, &str)> {
    let (id, key) = text.split_once(':')?;
    let id_ok = (2..=32).contains(&id.len()) && id.as_bytes()[0].is_ascii_lowercase() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    (id_ok && valid_key(key)).then_some((id, key))
}

/// Letters, digits, `.`, `_` and `-`, a letter or digit at each end, so a
/// sentence's full stop is never read into one.
pub fn valid_key(key: &str) -> bool {
    let end = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let bytes = key.as_bytes();
    key.len() <= 64 && end(bytes.first()) && end(bytes.last()) && bytes.iter().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b))
}

/// The address `text` opens with, where that plugin is installed here. The
/// install is asked since prose is full of `word:word`.
pub fn parse_address(text: &str) -> Option<String> {
    let (id, rest) = text.split_once(':')?;
    let id = id.to_ascii_lowercase();
    envelope::find_tracker(&id)?;
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "._-".contains(c))).unwrap_or(rest.len());
    let key = rest[..end].trim_end_matches(['.', '_', '-']);
    // `localhost:8929/group/project#12` is a path, not a key.
    if rest[end..].starts_with(['/', '#', ':', '@']) {
        return None;
    }
    valid_key(key).then(|| format!("{id}:{key}"))
}

// ── the account ──────────────────────────────────────────────────────────────

fn stored(id: &str) -> String {
    format!("tracker:{id}")
}

/// Who a tracker is connected as and which projects it holds. Its own file: an
/// older build rewriting `settings.json` would drop a field it can't spell.
const ACCOUNTS: &str = "trackers.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Held {
    login: String,
    org: String,
    /// Project keys, upper case: what a bare `#WEB-12` is matched on.
    keys: Vec<String>,
}

async fn held() -> BTreeMap<String, Held> {
    match crate::store::config_dir().await {
        Ok(dir) => crate::store::read_json(&dir.join(ACCOUNTS)).await.unwrap_or_default(),
        Err(_) => Default::default(),
    }
}

static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn hold(edit: impl FnOnce(&mut BTreeMap<String, Held>)) -> Result<(), String> {
    let _one = WRITING.lock().await;
    let _across = crate::store::lock_across_processes(ACCOUNTS).await;
    let mut all = held().await;
    let before = all.clone();
    edit(&mut all);
    if all == before {
        return Ok(());
    }
    let path = crate::store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(ACCOUNTS);
    let body = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
    crate::store::write_private_atomic(&path, body.as_bytes()).map_err(|e| format!("could not save the account: {e}"))
}

/// A test's sign-ins, so none is written to the real credentials.
#[cfg(test)]
static SIGNED_IN: Mutex<BTreeMap<String, Auth>> = Mutex::new(BTreeMap::new());

/// What the reader filled in to connect `id`, or `None` where it isn't.
pub async fn auth(id: &str) -> Option<Auth> {
    #[cfg(test)]
    if let Some(auth) = SIGNED_IN.lock().unwrap().get(id) {
        return Some(auth.clone());
    }
    serde_json::from_str(&super::credential(&stored(id)).await?).ok()
}

/// `given` against what the manifest asks for: trimmed, the unknown dropped,
/// a missing one named with where to find it.
pub fn filled(a: &Plugin, given: &Auth) -> Result<Auth, String> {
    let mut out = Auth::new();
    for f in &a.manifest.fields {
        match given.get(&f.id).map(|v| v.trim()).filter(|v| !v.is_empty()) {
            Some(v) if v.contains(['\n', '\r']) => return Err(format!("{} must be one line.", f.label)),
            Some(v) => {
                out.insert(f.id.clone(), v.to_string());
            }
            None if f.optional => {}
            None => {
                let at = field_url(f, given).map(|u| format!(" Find it at {u}")).unwrap_or_default();
                return Err(format!("{} needs its {}.{at}", a.label, f.label));
            }
        }
    }
    Ok(out)
}

/// A field's page, another field's answer put in where it names one. None
/// until that one is filled in.
pub fn field_url(f: &Field, given: &Auth) -> Option<String> {
    let mut url = f.url.clone()?;
    while let Some((before, rest)) = url.split_once('{') {
        let (name, after) = rest.split_once('}')?;
        let value = given.get(name).map(|v| v.trim().trim_end_matches('/')).filter(|v| !v.is_empty())?;
        // At the front it is an address; anywhere else it goes in a query.
        let value = match before.is_empty() {
            true if value.contains("://") => value.to_string(),
            true => format!("https://{value}"),
            false => encode(value),
        };
        url = format!("{before}{value}{after}");
    }
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

fn encode(value: &str) -> String {
    value.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Checks what the reader filled in with the tracker, then keeps it.
pub async fn connect(id: &str, given: Auth) -> Result<(), String> {
    let a = find(id).map_err(|f| f.message)?;
    let auth = filled(a, &given)?;
    // The plugin's own words, since it alone can say which value is the wrong one.
    let gate = gates().of(a);
    let who = ask(a, &auth, &gate, "whoami", json!({}), READ).await.map_err(|f| f.message)?;
    let body = serde_json::to_string(&auth).map_err(|e| e.to_string())?;
    super::set_credential(&stored(a.id), Some(&body)).await?;
    forget(a);
    let field = |name: &str| who.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    hold(|all| {
        all.insert(a.id.into(), Held { login: field("login"), org: field("org"), keys: Vec::new() });
    })
    .await?;
    crate::analytics::feature_used("tracker_plugin_connected");
    // Learns the project keys, which a bare `#WEB-12` needs before any page
    // has been opened. Nobody waits on it.
    tokio::spawn(async move {
        let _ = filters(a.id, None).await;
    });
    Ok(())
}

pub async fn disconnect(id: &str) -> Result<(), String> {
    super::set_credential(&stored(id), None).await?;
    if let Some(a) = envelope::find_tracker(id) {
        forget(a);
    }
    hold(|all| {
        all.remove(id);
    })
    .await
}

/// Drops what was read under the old account, the plugin's own cache too.
fn forget(a: &Plugin) {
    gates().remove(a.id);
    let _ = std::fs::remove_dir_all(a.dir.join(envelope::CACHE));
}

/// An installed tracker, as every client draws it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct TrackerPlugin {
    pub id: String,
    pub name: String,
    /// A `data:` URL of the plugin's own mark.
    pub icon: Option<String>,
    /// The commit it was installed at, where the marketplace listed it.
    pub listed: Option<String>,
    pub maker: Option<Maker>,
    /// `None` where it is installed and not connected.
    pub account: Option<TrackerAccount>,
    pub fields: Vec<Field>,
    pub scopes: Vec<IssueScope>,
    /// What it can do past reading: `create`, `comment`, `update`, `priority`.
    pub commands: Vec<String>,
}

const ICON_MAX: u64 = 100 * 1024;

fn icon(a: &Plugin) -> Option<String> {
    use base64::Engine;
    let name = a.manifest.icon.as_deref()?;
    let at = a.dir.join(name);
    if std::fs::metadata(&at).ok()?.len() > ICON_MAX {
        return None;
    }
    let mime = if name.ends_with(".svg") { "image/svg+xml" } else { "image/png" };
    let bytes = std::fs::read(at).ok()?;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

pub fn scopes(a: &Plugin) -> Vec<IssueScope> {
    let named: Vec<IssueScope> = a
        .manifest
        .scopes
        .iter()
        .filter_map(|s| match s.as_str() {
            "assigned" => Some(IssueScope::Assigned),
            "created" => Some(IssueScope::Created),
            "all" => Some(IssueScope::All),
            _ => None,
        })
        .collect();
    if named.is_empty() {
        vec![IssueScope::Assigned, IssueScope::All]
    } else {
        named
    }
}

/// A scope as the wire spells it.
pub fn scope_name(scope: IssueScope) -> &'static str {
    match scope {
        IssueScope::Created => "created",
        IssueScope::All => "all",
        _ => "assigned",
    }
}

/// Every tracker installed here. Runs no plugin: this is read as the app
/// opens, and a slow one must not hold up the others.
pub async fn installed() -> Vec<TrackerPlugin> {
    envelope::ensure_loaded().await;
    let held = held().await;
    let mut out = Vec::new();
    for a in envelope::trackers() {
        let connected = auth(a.id).await.is_some();
        let who = held.get(a.id).cloned().unwrap_or_default();
        out.push(TrackerPlugin {
            id: a.id.into(),
            name: a.label.into(),
            icon: icon(a),
            listed: a.listed.clone(),
            maker: a.maker.clone(),
            account: connected.then(|| TrackerAccount {
                tracker: IssueTracker::Plugin(a.id),
                user_id: String::new(),
                user_name: who.login,
                org_name: if who.org.is_empty() { a.label.into() } else { who.org },
            }),
            fields: a.manifest.fields.clone(),
            scopes: scopes(a),
            commands: a.manifest.commands.iter().filter(|c| COMMANDS.contains(&c.as_str())).cloned().collect(),
        });
    }
    out
}

/// The connected tracker holding a project keyed `key`, for a bare `WEB-12`.
pub async fn claiming(key: &str) -> Option<&'static str> {
    envelope::ensure_loaded().await;
    for (id, held) in held().await {
        if held.keys.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            if let Some(a) = envelope::find_tracker(&id) {
                if auth(a.id).await.is_some() {
                    return Some(a.id);
                }
            }
        }
    }
    None
}

// ── calling one ──────────────────────────────────────────────────────────────

/// What Dray holds per connected account between calls. A call keeps the one
/// it started under, so what it learns after a reconnect is dropped with it.
pub struct Gate {
    running: Semaphore,
    /// This account's folder in the plugin's own cache.
    cache: PathBuf,
    /// Set by a rate limit: nothing is asked before then.
    until: Mutex<Option<Instant>>,
    seen: Mutex<VecDeque<IssueRef>>,
}

impl Gate {
    pub fn new(cache: PathBuf) -> Gate {
        Gate { running: Semaphore::new(AT_ONCE), cache, until: Mutex::new(None), seen: Mutex::new(VecDeque::new()) }
    }
}

/// The folder a plugin's account keeps its cache in, named in the cache so it
/// outlives a restart and goes when [`forget`] empties it.
fn cache_of(a: &Plugin) -> PathBuf {
    let cache = a.dir.join(envelope::CACHE);
    let named = cache.join("account");
    let name = std::fs::read_to_string(&named).ok().filter(|n| uuid::Uuid::parse_str(n).is_ok()).unwrap_or_else(|| {
        let name = uuid::Uuid::new_v4().simple().to_string();
        let _ = std::fs::create_dir(&cache);
        let _ = std::fs::write(&named, &name);
        name
    });
    cache.join(name)
}

static GATES: Mutex<Option<HashMap<&'static str, Arc<Gate>>>> = Mutex::new(None);

struct Gates<'a>(std::sync::MutexGuard<'a, Option<HashMap<&'static str, Arc<Gate>>>>);

fn gates() -> Gates<'static> {
    Gates(GATES.lock().unwrap_or_else(|e| e.into_inner()))
}

impl Gates<'_> {
    fn of(&mut self, a: &Plugin) -> Arc<Gate> {
        self.0.get_or_insert_default().entry(a.id).or_insert_with(|| Arc::new(Gate::new(cache_of(a)))).clone()
    }

    /// Whether `gate` is still the connected account's.
    fn holds(&self, id: &str, gate: &Arc<Gate>) -> bool {
        self.0.as_ref().and_then(|all| all.get(id)).is_some_and(|now| Arc::ptr_eq(now, gate))
    }

    fn remove(&mut self, id: &str) {
        if let Some(all) = self.0.as_mut() {
            all.remove(id);
        }
    }
}

fn find(id: &str) -> Result<&'static Plugin, Fault> {
    envelope::find_tracker(id).ok_or_else(|| Fault::new("not_installed", format!("The {id} plugin isn't installed on this server. `dray plugin add` installs it.")))
}

async fn connected(id: &str) -> Result<(&'static Plugin, Auth, Arc<Gate>), Fault> {
    envelope::ensure_loaded().await;
    let a = find(id)?;
    // Taken before the sign-in is read, or a call holding the old account's
    // could take the new one's gate.
    let gate = gates().of(a);
    let auth = auth(id).await.ok_or_else(|| Fault::new("not_connected", format!("{} isn't connected.", a.label)))?;
    Ok((a, auth, gate))
}

/// One command, and what the plugin printed for it.
pub struct Said {
    pub answer: Result<Value, Fault>,
    pub printed: String,
}

/// Runs `command` once under `gate`. `who` and every message carry the plugin's name, and
/// never a secret, even where the plugin echoed one.
pub async fn say(a: &Plugin, auth: &Auth, gate: &Gate, command: &str, args: Value, wait: Duration) -> Said {
    // One level at a time: making the plugin's own folder would bring back one
    // being replaced or taken out.
    if let Some(cache) = gate.cache.parent() {
        let _ = tokio::fs::create_dir(cache).await;
    }
    let _ = tokio::fs::create_dir(&gate.cache).await;
    let request = json!({ "protocol": envelope::PROTOCOL, "command": command, "auth": auth, "cache": gate.cache, "args": args });
    let ran = envelope::run(a, &request, wait, MAX_ANSWER).await;
    let who = a.label;
    let fail = |code: &str, message: String| Said { answer: Err(Fault::new(code, message)), printed: String::new() };
    let out = match ran {
        Ok(out) => out,
        Err(Stopped::Start(e)) => return fail("not_started", format!("The {who} plugin didn't start: {e}")),
        Err(Stopped::Failed(e)) => return fail("broken", format!("The {who} plugin failed: {e}")),
        Err(Stopped::Late) => return fail("unreachable", format!("{who} took longer than {} seconds to answer.", wait.as_secs())),
        Err(Stopped::TooMuch) => return fail("broken", format!("The {who} plugin answered more than {} MB.", MAX_ANSWER / 1024 / 1024)),
    };
    let printed = format!("{}\n{}", out.stdout, out.stderr);
    Said { answer: read_answer(a, auth, gate, &out.stdout, &out.stderr), printed }
}

fn read_answer(a: &Plugin, auth: &Auth, gate: &Gate, stdout: &str, stderr: &str) -> Result<Value, Fault> {
    let who = a.label;
    let parsed = envelope::last_json(stdout);
    if let Some(ok) = parsed.as_ref().and_then(|v| v.get("ok")) {
        return Ok(ok.clone());
    }
    let clean = |text: &str| secrets(a, auth).fold(text.to_string(), |t, s| envelope::redact(&t, s));
    if let Some(error) = parsed.as_ref().and_then(|v| v.get("error")) {
        let code = error.get("code").and_then(Value::as_str).unwrap_or_default();
        let said = clean(error.get("message").and_then(Value::as_str).filter(|m| !m.trim().is_empty()).unwrap_or("refused."));
        let said: String = said.chars().take(500).collect();
        if code == "rate_limited" {
            let wait = error.get("retryAfter").and_then(Value::as_f64).filter(|s| s.is_finite()).map_or(30, |s| s.clamp(1.0, 900.0).ceil() as u64);
            *gate.until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs(wait));
            return Err(limited(who, wait));
        }
        return Err(Fault::new(code, format!("{who}: {said}")));
    }
    // Cleaned before it is cut, or a key split by the cut would slip through.
    let words = error_line(&clean(stderr));
    let words = if words.is_empty() { ".".into() } else { format!(": {words}") };
    Err(Fault::new("broken", format!("The {who} plugin answered nothing Dray reads{words}")))
}

/// The line of a crash that names the error, without the traceback around it:
/// Python's comes last, Node's sits above its stack.
fn error_line(stderr: &str) -> String {
    let lines = || stderr.lines().rev().map(str::trim).filter(|l| !l.is_empty());
    let names = |l: &&str| l.split_once(':').is_some_and(|(kind, _)| !kind.contains(' ') && (kind.ends_with("Error") || kind.ends_with("Exception")));
    lines().find(names).or_else(|| lines().next()).unwrap_or_default().chars().take(300).collect()
}

fn limited(who: &str, seconds: u64) -> Fault {
    Fault::new("rate_limited", format!("{who} is limiting requests. Try again in {seconds}s."))
}

pub fn secrets<'a>(a: &'a Plugin, auth: &'a Auth) -> impl Iterator<Item = &'a str> {
    a.manifest.fields.iter().filter(|f| f.secret).filter_map(|f| auth.get(&f.id)).map(String::as_str)
}

/// [`say`] behind the plugin's gate: at most a few at once, none while the
/// tracker asked for quiet. The wait for a turn counts against `wait`.
async fn ask(a: &'static Plugin, auth: &Auth, gate: &Gate, command: &str, args: Value, wait: Duration) -> Result<Value, Fault> {
    let (_turn, left) = turn(a, gate, wait).await?;
    run(a, auth, gate, command, args, left).await
}

/// [`ask`] for a write a second try would do twice, `done` being what it may
/// have been where the plugin ran and gave no answer.
async fn write(a: &'static Plugin, auth: &Auth, gate: &Gate, command: &str, args: Value, done: &str) -> Result<Value, Fault> {
    let (_turn, left) = turn(a, gate, WRITE).await.map_err(Fault::unsent)?;
    run(a, auth, gate, command, args, left).await.map_err(|f| match f.code.as_str() {
        "broken" => Fault { message: format!("{}. This may have been {done}. Look in {} before you try again.", f.message.trim_end_matches('.'), a.label), ..f },
        _ => f,
    })
}

/// A place among the plugin's few calls at once, and what is left of `wait`.
async fn turn<'a>(a: &Plugin, gate: &'a Gate, wait: Duration) -> Result<(tokio::sync::SemaphorePermit<'a>, Duration), Fault> {
    let quiet = *gate.until.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(left) = quiet.and_then(|u| u.checked_duration_since(Instant::now())) {
        return Err(limited(a.label, left.as_secs() + 1));
    }
    let started = Instant::now();
    let late = || Fault::new("unreachable", format!("{} took longer than {} seconds to answer.", a.label, wait.as_secs()));
    let turn = tokio::time::timeout(wait, gate.running.acquire()).await.map_err(|_| late())?;
    let turn = turn.map_err(|_| late())?;
    let left = wait.checked_sub(started.elapsed()).filter(|l| !l.is_zero()).ok_or_else(late)?;
    Ok((turn, left))
}

async fn run(a: &Plugin, auth: &Auth, gate: &Gate, command: &str, args: Value, left: Duration) -> Result<Value, Fault> {
    let said = say(a, auth, gate, command, args, left).await.answer;
    // The plugin's own failures are worth a log line, not the tracker's.
    if let Err(f) = &said {
        if matches!(f.code.as_str(), "broken" | "not_started") {
            eprintln!("[plugin {}] {command}: {}", a.id, f.message);
        }
    }
    said
}

// ── reading an answer ────────────────────────────────────────────────────────

/// Reads fields off one answer, noting each that breaks the rules with its
/// path. Dray ignores the notes and keeps what reads; `dray plugin check`
/// prints them.
pub struct Reader<'a> {
    pub a: &'a Plugin,
    pub notes: Vec<String>,
}

const KINDS: [(&str, IssueStateKind); 7] = [
    ("triage", IssueStateKind::Triage),
    ("backlog", IssueStateKind::Backlog),
    ("unstarted", IssueStateKind::Unstarted),
    ("started", IssueStateKind::Started),
    ("completed", IssueStateKind::Completed),
    ("canceled", IssueStateKind::Canceled),
    ("other", IssueStateKind::Other),
];

const PRIORITIES: [(&str, IssuePriority); 5] = [
    ("urgent", IssuePriority::Urgent),
    ("high", IssuePriority::High),
    ("medium", IssuePriority::Medium),
    ("low", IssuePriority::Low),
    ("none", IssuePriority::None),
];

fn kind_color(kind: IssueStateKind) -> &'static str {
    match kind {
        IssueStateKind::Started => "#f2c94c",
        IssueStateKind::Completed => "#5e6ad2",
        IssueStateKind::Triage => "#fc7840",
        IssueStateKind::Unstarted => "#e2e2e2",
        _ => "#95a2b3",
    }
}

fn some<'v>(v: &'v Value, field: &str) -> Option<&'v Value> {
    v.get(field).filter(|v| !v.is_null())
}

impl Reader<'_> {
    pub fn new(a: &Plugin) -> Reader<'_> {
        Reader { a, notes: Vec::new() }
    }

    fn note(&mut self, said: String) {
        self.notes.push(said);
    }

    /// A string, or a number read as one; empty reads as absent.
    fn text(&mut self, v: &Value, field: &str, at: &str) -> Option<String> {
        match some(v, field)? {
            Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
            Value::Number(n) => Some(n.to_string()),
            other => {
                self.note(format!("{at}.{field} is {}, not text", shape(other)));
                None
            }
        }
    }

    fn must(&mut self, v: &Value, field: &str, at: &str) -> Option<String> {
        let read = self.text(v, field, at);
        if read.is_none() {
            self.note(format!("{at}.{field} is missing"));
        }
        read
    }

    /// Only an address a browser opens: the app hands these to the system.
    fn web(&mut self, v: &Value, field: &str, at: &str) -> Option<String> {
        let url = self.text(v, field, at)?;
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(url);
        }
        self.note(format!("{at}.{field} must start with https:// or http://"));
        None
    }

    fn color(&mut self, v: &Value, at: &str, or: &str) -> String {
        let Some(said) = self.text(v, "color", at) else { return or.into() };
        let hex = said.trim_start_matches('#');
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return format!("#{}", hex.to_ascii_lowercase());
        }
        self.note(format!("{at}.color is {said:?}, not a colour like #5e6ad2"));
        or.into()
    }

    fn time(&mut self, v: &Value, field: &str, at: &str) -> String {
        let Some(said) = self.text(v, field, at) else { return String::new() };
        if chrono::DateTime::parse_from_rfc3339(&said).is_ok() {
            return said;
        }
        self.note(format!("{at}.{field} is {said:?}, not a time like 2026-01-31T09:00:00Z"));
        String::new()
    }

    fn list<'v>(&mut self, v: &'v Value, field: &str, at: &str) -> &'v [Value] {
        match some(v, field) {
            Some(Value::Array(list)) => list,
            Some(other) => {
                self.note(format!("{at}.{field} is {}, not a list", shape(other)));
                &[]
            }
            None => &[],
        }
    }

    pub fn state(&mut self, v: &Value, at: &str) -> Option<IssueState> {
        let id = self.must(v, "id", at)?;
        let name = self.must(v, "name", at)?;
        let said = self.must(v, "kind", at).unwrap_or_default();
        let kind = KINDS.iter().find(|(k, _)| *k == said).map(|(_, kind)| *kind);
        if kind.is_none() && !said.is_empty() {
            self.note(format!("{at}.kind is {said:?}; it must be one of {}", KINDS.map(|(k, _)| k).join(", ")));
        }
        let kind = kind.unwrap_or(IssueStateKind::Other);
        Some(IssueState { id, name, kind, color: self.color(v, at, kind_color(kind)) })
    }

    pub fn states(&mut self, v: &Value, at: &str) -> Vec<IssueState> {
        let list = self.list(v, "states", at);
        let mut states: Vec<IssueState> = list.iter().enumerate().filter_map(|(i, s)| self.state(s, &format!("{at}.states[{i}]"))).collect();
        // The tracker's own order inside each kind.
        states.sort_by_key(|s| s.kind);
        states
    }

    fn person(&mut self, v: &Value, at: &str) -> Option<IssuePerson> {
        let name = self.must(v, "name", at)?;
        Some(IssuePerson { name, avatar: self.web(v, "avatar", at) })
    }

    fn label(&mut self, v: &Value, at: &str) -> Option<IssueLabel> {
        let name = self.must(v, "name", at)?;
        Some(IssueLabel { name, color: self.color(v, at, "#95a2b3") })
    }

    fn labels(&mut self, v: &Value, field: &str, at: &str) -> Vec<IssueLabel> {
        let list = self.list(v, field, at);
        list.iter().enumerate().filter_map(|(i, l)| self.label(l, &format!("{at}.{field}[{i}]"))).collect()
    }

    /// One row, or `None` where it can't be named or drawn.
    pub fn issue(&mut self, v: &Value, at: &str) -> Option<Issue> {
        if !v.is_object() {
            self.note(format!("{at} is {}, not an issue", shape(v)));
            return None;
        }
        let id = self.must(v, "id", at)?;
        let key = self.must(v, "key", at)?;
        if !valid_key(&key) {
            self.note(format!("{at}.key is {key:?}; it may hold letters, digits, `.`, `_` and `-`, up to 64, with a letter or digit at each end"));
            return None;
        }
        let title = self.must(v, "title", at).unwrap_or_else(|| key.clone());
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(500).collect();
        let url = self.web(v, "url", at);
        if url.is_none() && some(v, "url").is_none() {
            self.note(format!("{at}.url is missing"));
        }
        let state = match some(v, "state") {
            Some(s) => self.state(s, &format!("{at}.state")),
            None => {
                self.note(format!("{at}.state is missing"));
                None
            }
        }?;
        let priority = self.text(v, "priority", at).map(|said| {
            PRIORITIES.iter().find(|(p, _)| *p == said).map(|(_, p)| *p).unwrap_or_else(|| {
                self.note(format!("{at}.priority is {said:?}; it must be one of {}", PRIORITIES.map(|(p, _)| p).join(", ")));
                IssuePriority::None
            })
        });
        let assignee = self.list(v, "assignees", at).first().and_then(|p| self.person(p, &format!("{at}.assignees[0]")));
        let project = some(v, "project");
        let project_name = project.and_then(|p| self.must(p, "name", &format!("{at}.project")));
        let team = project.and_then(|p| self.text(p, "key", &format!("{at}.project"))).or_else(|| project_name.clone());
        Some(Issue {
            tracker: IssueTracker::Plugin(self.a.id),
            id,
            identifier: format!("{}:{key}", self.a.id),
            title,
            url: url.unwrap_or_default(),
            state,
            priority: priority.unwrap_or(IssuePriority::None),
            assignee,
            author: some(v, "author").and_then(|p| self.person(p, &format!("{at}.author"))),
            labels: self.labels(v, "labels", at),
            team,
            project: project_name,
            updated_at: self.time(v, "updated", at),
            created_at: self.time(v, "created", at),
            pull_requests: super::pr_numbers(self.list(v, "pullRequests", at).iter().filter_map(Value::as_u64).filter_map(|n| u32::try_from(n).ok())),
            issue_type: some(v, "type").and_then(|t| self.label(t, &format!("{at}.type"))),
        })
    }

    fn body(&mut self, v: &Value, field: &str, at: &str) -> Option<String> {
        let raw = self.text(v, field, at)?;
        let html = match self.text(v, "format", at).as_deref() {
            None | Some("markdown") => false,
            Some("html") => true,
            Some(other) => {
                self.note(format!("{at}.format is {other:?}; it must be markdown or html"));
                false
            }
        };
        let text = if html { markup::from_html(&raw) } else { raw };
        let cut = text.char_indices().map(|(i, _)| i).take_while(|i| *i <= MAX_TEXT).last().unwrap_or(0);
        let text = if text.len() > MAX_TEXT { format!("{}…", &text[..cut]) } else { text };
        Some(text).filter(|t| !t.trim().is_empty())
    }

    pub fn detail(&mut self, v: &Value, at: &str) -> Option<IssueDetail> {
        let issue = self.issue(v, at)?;
        let mut comments = Vec::new();
        let list = self.list(v, "comments", at);
        for (i, c) in list.iter().enumerate().skip(list.len().saturating_sub(MAX_COMMENTS)) {
            let at = format!("{at}.comments[{i}]");
            let Some(body) = self.body(c, "body", &at) else { continue };
            let author = some(c, "author").and_then(|p| self.person(p, &format!("{at}.author")));
            comments.push(IssueComment {
                author: author.unwrap_or(IssuePerson { name: "Someone".into(), avatar: None }),
                body,
                created_at: self.time(c, "created", &at),
                url: self.web(c, "url", &at),
            });
        }
        let states = self.states(v, at);
        Some(IssueDetail { description: self.body(v, "description", at), issue, comments, states })
    }

    /// One page: its rows and where the next begins.
    pub fn page(&mut self, v: &Value) -> (Vec<Issue>, Option<String>) {
        if !v.get("issues").is_some_and(Value::is_array) {
            self.note("ok.issues is missing, and must be a list even when empty".into());
        }
        let list = self.list(v, "issues", "ok");
        let rows = list.iter().enumerate().filter_map(|(i, r)| self.issue(r, &format!("issues[{i}]"))).collect();
        (rows, self.text(v, "next", "ok"))
    }

    /// The filter row's answer, and every project's key.
    pub fn filters(&mut self, v: &Value) -> (IssueFilters, Vec<String>) {
        let (mut projects, mut team_states, mut keys) = (Vec::new(), HashMap::new(), Vec::new());
        for (i, p) in self.list(v, "projects", "ok").iter().enumerate() {
            let at = format!("projects[{i}]");
            let (Some(id), Some(name)) = (self.must(p, "id", &at), self.must(p, "name", &at)) else { continue };
            let key = self.text(p, "key", &at);
            let states = self.states(p, &at);
            if !states.is_empty() {
                team_states.insert(key.clone().unwrap_or_else(|| name.clone()), states);
            }
            keys.extend(key.map(|k| k.to_ascii_uppercase()));
            projects.push(IssueGroup { id, name });
        }
        let filters = IssueFilters { teams: Vec::new(), projects, labels: self.labels(v, "labels", "ok"), issue_types: self.labels(v, "types", "ok"), team_states };
        (filters, keys)
    }
}

fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

fn unread(a: &Plugin, what: &str, notes: Vec<String>) -> Fault {
    let why = notes.into_iter().next().map(|n| format!(": {n}")).unwrap_or_default();
    Fault::new("broken", format!("The {} plugin answered {what} Dray can't read{why}. `dray plugin check` says more.", a.label))
}

// ── what the model asks ──────────────────────────────────────────────────────

fn settled(kind: IssueStateKind) -> bool {
    matches!(kind, IssueStateKind::Completed | IssueStateKind::Canceled)
}

/// Rows for `query`, newest first. A tracker whose pages are small is read a
/// few pages deep, so an answer can run past `limit`; one that fails after the
/// first leaves what came before, and `next` asks for it again.
pub async fn list(id: &str, query: &IssueQuery, after: Option<&str>, limit: usize) -> Result<IssuePage, Fault> {
    let (a, auth, gate) = connected(id).await?;
    let deadline = Instant::now() + READ;
    let words = query.text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let searches = words.is_some() && a.manifest.commands.iter().any(|c| c == "search");
    let offered = scopes(a);
    let wanted = if query.scope == IssueScope::Involved { IssueScope::Assigned } else { query.scope };
    let scope = if offered.contains(&wanted) { wanted } else { offered[0] };
    let mut args = json!({
        "scope": scope_name(scope),
        "state": if query.settled { "closed" } else { "open" },
        "limit": limit,
    });
    for (name, value) in [("project", &query.project_id), ("label", &query.label), ("type", &query.issue_type)] {
        if let Some(v) = value.as_deref().filter(|v| !v.is_empty()) {
            args[name] = v.into();
        }
    }
    if let (true, Some(words)) = (searches, words) {
        args["text"] = words.into();
    }
    let command = if searches { "search" } else { "list" };
    let (mut rows, mut cursors, mut ids) = (Vec::new(), HashSet::new(), HashSet::new());
    let mut at = after.map(str::to_string);
    cursors.extend(at.clone());
    for page in 0..MAX_PAGES {
        if let Some(at) = &at {
            args["cursor"] = at.as_str().into();
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let answer = match ask(a, &auth, &gate, command, args.clone(), left).await {
            Ok(answer) => answer,
            Err(e) if page == 0 => return Err(e),
            Err(_) => break,
        };
        let mut read = Reader::new(a);
        let (found, next) = read.page(&answer);
        let answered = answer.get("issues").and_then(Value::as_array).map_or(0, Vec::len);
        if page == 0 && found.is_empty() && !read.notes.is_empty() {
            return Err(unread(a, if answered == 0 { "a list" } else { "issues" }, read.notes));
        }
        if let Some(first) = read.notes.first() {
            eprintln!("[plugin {}] {command}: {first} ({} in all)", a.id, read.notes.len());
        }
        // One row per issue: two pages can overlap where one moved between them.
        rows.extend(found.into_iter().filter(|i| settled(i.state.kind) == query.settled && ids.insert(i.id.clone())));
        // A plugin that hands out one cursor twice would page forever.
        at = next.filter(|n| cursors.insert(n.clone()));
        // Without a search of its own, one page further down can still match.
        if at.is_none() || (rows.len() >= limit && (searches || words.is_none())) {
            break;
        }
    }
    if let (false, Some(words)) = (searches, words) {
        let needle = words.to_lowercase();
        rows.retain(|i| i.title.to_lowercase().contains(&needle) || i.identifier.to_lowercase().contains(&needle));
    }
    super::newest_first(&mut rows);
    remember(&gate, rows.iter());
    Ok(IssuePage { issues: rows, next: at, missing: Vec::new() })
}

fn remember<'a>(gate: &Gate, rows: impl Iterator<Item = &'a Issue>) {
    let mut seen = gate.seen.lock().unwrap_or_else(|e| e.into_inner());
    for row in rows {
        let row = row.to_ref();
        seen.retain(|s| s.id != row.id);
        seen.push_back(row);
    }
    while seen.len() > MAX_SEEN {
        seen.pop_front();
    }
}

/// One issue, by the tracker's own id where a link holds one.
pub async fn get(id: &str, key: &str, issue_id: Option<&str>) -> Result<IssueDetail, Fault> {
    get_within(id, key, issue_id, READ).await
}

async fn get_within(id: &str, key: &str, issue_id: Option<&str>, wait: Duration) -> Result<IssueDetail, Fault> {
    let (a, auth, gate) = connected(id).await?;
    let answer = ask(a, &auth, &gate, "get", which(a, key, issue_id), wait).await?;
    let mut read = Reader::new(a);
    let detail = read.detail(&answer, "ok");
    let mut detail = detail.ok_or_else(|| unread(a, "an issue", read.notes))?;
    // A status menu is drawn off these, and picking from one would only fail.
    if !a.has("update") {
        detail.states.clear();
    }
    remember(&gate, std::iter::once(&detail.issue));
    Ok(detail)
}

/// How a request names an issue: its key as written, and the tracker's id
/// where a link holds it. A blind link carries its own address for an id.
fn which(a: &Plugin, key: &str, issue_id: Option<&str>) -> Value {
    let mut args = json!({ "key": key });
    if let Some(id) = issue_id.filter(|i| !i.is_empty() && *i != key && !i.starts_with(&format!("{}:", a.id))) {
        args["id"] = id.into();
    }
    args
}

/// A tag's issue as a prompt goes out: off a list already read where it can
/// be, since the send waits on this.
pub async fn resolve(id: &str, key: &str) -> Result<IssueRef, Fault> {
    let (a, _, gate) = connected(id).await?;
    let address = format!("{}:{key}", a.id);
    let held = {
        let seen = gate.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.iter().find(|r| r.identifier.eq_ignore_ascii_case(&address)).cloned()
    };
    match held {
        Some(held) => Ok(held),
        None => get_within(id, key, None, TAG).await.map(|d| d.issue.to_ref()),
    }
}

pub async fn filters(id: &str, project: Option<&str>) -> Result<IssueFilters, Fault> {
    let (a, auth, gate) = connected(id).await?;
    if !a.has("filters") {
        return Ok(IssueFilters { teams: Vec::new(), projects: Vec::new(), labels: Vec::new(), issue_types: Vec::new(), team_states: HashMap::new() });
    }
    let Some(project) = project.filter(|p| !p.is_empty()) else {
        return read_filters(a, &auth, &gate, json!({})).await;
    };
    let mut own = read_filters(a, &auth, &gate, json!({ "project": project })).await?;
    // Some trackers answer that project alone, which would leave a project
    // menu nothing else to pick.
    if own.projects.len() < 2 {
        if let Ok(all) = read_filters(a, &auth, &gate, json!({})).await {
            let named = std::mem::replace(&mut own.projects, all.projects);
            for p in named {
                if !own.projects.iter().any(|o| o.id == p.id) {
                    own.projects.push(p);
                }
            }
            own.team_states = all.team_states.into_iter().chain(own.team_states).collect();
        }
    }
    Ok(own)
}

async fn read_filters(a: &'static Plugin, auth: &Auth, gate: &Arc<Gate>, args: Value) -> Result<IssueFilters, Fault> {
    let answer = ask(a, auth, gate, "filters", args, READ).await?;
    let mut read = Reader::new(a);
    let (filters, keys) = read.filters(&answer);
    if let Some(first) = read.notes.first() {
        eprintln!("[plugin {}] filters: {first} ({} in all)", a.id, read.notes.len());
    }
    // A read for one project names that one alone in some trackers, so keys
    // are only ever added; connecting again starts them over.
    let _ = hold(|all| {
        if let Some(held) = all.get_mut(a.id).filter(|_| gates().holds(a.id, gate)) {
            for key in keys {
                if !held.keys.contains(&key) {
                    held.keys.push(key);
                }
            }
        }
    })
    .await;
    Ok(filters)
}

fn may(a: &Plugin, command: &str, what: &str) -> Result<(), Fault> {
    if a.has(command) {
        return Ok(());
    }
    Err(Fault::new("unsupported", format!("The {} plugin can't {what}.", a.label)))
}

pub async fn update(id: &str, key: &str, issue_id: &str, state: Option<&str>, priority: Option<IssuePriority>) -> Result<(), Fault> {
    let (a, auth, gate) = connected(id).await?;
    may(a, "update", "change an issue")?;
    let mut args = which(a, key, Some(issue_id));
    if let Some(state) = state {
        args["state"] = state.into();
    }
    if let Some(priority) = priority {
        may(a, "priority", "change a priority")?;
        args["priority"] = serde_json::to_value(priority).unwrap_or_default();
    }
    ask(a, &auth, &gate, "update", args, WRITE).await.map(drop)
}

pub async fn comment(id: &str, key: &str, issue_id: Option<&str>, body: &str) -> Result<(), Fault> {
    let (a, auth, gate) = connected(id).await?;
    may(a, "comment", "comment")?;
    let mut args = which(a, key, issue_id);
    args["body"] = body.into();
    args["html"] = markup::to_html(body).into();
    write(a, &auth, &gate, "comment", args, "posted").await.map(drop)
}

pub fn create_args(new: &NewIssue) -> Value {
    let mut args = json!({ "title": new.title.trim() });
    if let Some(body) = new.body.as_deref().filter(|b| !b.trim().is_empty()) {
        args["body"] = body.into();
        args["html"] = markup::to_html(body).into();
    }
    for (name, value) in [("project", &new.project), ("type", &new.kind), ("priority", &new.priority)] {
        if let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            args[name] = v.into();
        }
    }
    if !new.labels.is_empty() {
        args["labels"] = json!(new.labels);
    }
    args
}

pub async fn create(id: &str, mut new: NewIssue) -> Result<Issue, Fault> {
    let (a, auth, gate) = connected(id).await?;
    may(a, "create", "make an issue")?;
    if new.title.trim().is_empty() {
        return Err(Fault::new("invalid", "Give the issue a title."));
    }
    let level = new.level().map_err(|e| Fault::new("invalid", e.to_string()))?;
    if level.is_some() {
        may(a, "priority", "set a priority")?;
    }
    new.priority = level.and_then(|l| serde_json::to_value(l).ok()?.as_str().map(str::to_string));
    new.project = new.project.or(new.team.take());
    // A person names a project by its name or key; the tracker wants its id.
    if let (Some(said), true) = (new.project.clone(), a.has("filters")) {
        let answer = ask(a, &auth, &gate, "filters", json!({}), READ).await.map_err(Fault::unsent)?;
        new.project = Some(project_id(&answer, &said).ok_or_else(|| {
            let names: Vec<String> = answer["projects"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).take(20).map(str::to_string).collect();
            Fault::new("not_found", format!("{} has no project {said:?}. It has: {}.", a.label, names.join(", ")))
        })?);
    }
    let answer = write(a, &auth, &gate, "create", create_args(&new), "created").await?;
    let mut read = Reader::new(a);
    let made = read.issue(&answer, "ok").ok_or_else(|| {
        // Said as made: asking again would make a second one.
        Fault::new("broken", format!("The issue was sent, but the {} plugin answered nothing Dray can read back. Look in {} before trying again.", a.label, a.label))
    })?;
    remember(&gate, std::iter::once(&made));
    Ok(made)
}

/// The id of the project `said` names, by name, key or id.
pub async fn project_named(id: &str, said: &str) -> Result<Option<String>, Fault> {
    let (a, auth, gate) = connected(id).await?;
    if !a.has("filters") {
        return Ok(None);
    }
    Ok(project_id(&ask(a, &auth, &gate, "filters", json!({}), READ).await?, said))
}

pub fn project_id(filters: &Value, said: &str) -> Option<String> {
    let all = filters.get("projects")?.as_array()?;
    let id = |p: &Value| match p.get("id") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let is = |p: &Value, field: &str| p.get(field).and_then(Value::as_str).is_some_and(|v| v.eq_ignore_ascii_case(said));
    all.iter().find(|p| id(p).as_deref() == Some(said)).or_else(|| all.iter().find(|p| is(p, "key"))).or_else(|| all.iter().find(|p| is(p, "name"))).and_then(id)
}

#[path = "plugin_check.rs"]
pub mod check;

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
