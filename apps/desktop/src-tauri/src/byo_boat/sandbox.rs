//! The sandbox providers a reader brings their own account for, behind one
//! seam: Boat, Instabox, Agent37 and E2B. [`super`] runs the same flow on
//! each — a sign-ins sandbox, bases, a fresh sandbox per task, idle stops —
//! through [`Conn`], and nothing outside this file and the provider modules
//! knows whose API it is talking to. A new provider is a module answering
//! [`Conn`]'s calls and a variant here.

use crate::analytics::ConnectFailure;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use ts_rs::TS;

/// A built-in provider, or a plugin the reader installed (#2247), by its
/// id. Spelled on the wire as its id alone, so an older app reading a
/// plugin's id sees a provider it doesn't know rather than a parse failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, TS)]
#[ts(export, export_to = "events.ts", type = "string")]
pub enum Provider {
    Boat,
    Instabox,
    Agent37,
    E2b,
    Plugin(&'static str),
}

impl Serialize for Provider {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Provider {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let id = String::deserialize(d)?;
        Provider::named(&id).ok_or_else(|| serde::de::Error::custom(format!("{id} isn't a sandbox provider")))
    }
}

/// dray-serve's port on Dray's machine image, published on a public URL.
pub const PORT: u16 = 7317;
/// How long a provider keeps a machine up unasked, where it takes one:
/// [`super::watch`] moves it on while the machine is busy.
pub const AWAKE_TTL: u64 = 1800;
/// How long a machine is kept up while a turn runs on it. A sandbox can't move
/// its own timer, so this is what a turn gets with no server left to move it,
/// and the most one that finishes meanwhile is billed for nothing.
pub const WORK_TTL: u64 = 3 * 60 * 60;
pub const QUICK: Duration = Duration::from_secs(30);
/// A provider's refusal code where it can't change a sandbox's size.
pub const NO_RESIZE: &str = "resize_unsupported";

/// A size as a provider starts one: its id there, vCPUs and GB of memory.
pub type Size = (&'static str, u32, u32);

/// A size as `--size` and Dray Cloud spell it: `8cpu-16gb`.
pub fn spec_name(vcpu: u32, gb: u32) -> String {
    format!("{vcpu}cpu-{gb}gb")
}

impl Provider {
    pub const BUILT_IN: [Provider; 4] = [Provider::Boat, Provider::Instabox, Provider::Agent37, Provider::E2b];

    /// The built-in providers, then every plugin installed here.
    pub fn all() -> Vec<Provider> {
        let plugins = super::plugin::installed().into_iter().map(|a| Provider::Plugin(a.id));
        Provider::BUILT_IN.into_iter().chain(plugins).collect()
    }

    pub fn id(self) -> &'static str {
        match self {
            Provider::Boat => "boat",
            Provider::Instabox => "instabox",
            Provider::Agent37 => "agent37",
            Provider::E2b => "e2b",
            Provider::Plugin(id) => id,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Boat => "Boat",
            Provider::Instabox => "Instabox",
            Provider::Agent37 => "Agent37",
            Provider::E2b => "E2B",
            Provider::Plugin(id) => super::plugin::find(id).map_or(id, |a| a.label),
        }
    }

    /// The id analytics carries: a plugin's own id is the reader's to name,
    /// so it reads as `plugin` alone.
    pub fn metric(self) -> &'static str {
        match self {
            Provider::Plugin(_) => "plugin",
            p => p.id(),
        }
    }

    /// Settings' order: the built-ins as listed, then plugins by id.
    pub fn order(self) -> (usize, &'static str) {
        match self {
            Provider::Plugin(id) => (Provider::BUILT_IN.len(), id),
            p => (Provider::BUILT_IN.iter().position(|b| *b == p).unwrap_or(0), ""),
        }
    }

    /// A built-in, or a plugin installed here.
    pub fn parse(id: &str) -> Option<Provider> {
        Provider::BUILT_IN
            .into_iter()
            .find(|p| p.id() == id)
            .or_else(|| super::plugin::find(id).map(|a| Provider::Plugin(a.id)))
    }

    /// [`Provider::parse`], and any id a plugin could have where none is
    /// installed under it: a machine's mark or a saved file outlives its
    /// plugin, and read as Boat's it would send that box's id to Boat.
    pub fn named(id: &str) -> Option<Provider> {
        Provider::parse(id).or_else(|| super::plugin::valid_id(id).then(|| Provider::Plugin(super::plugin::intern(id))))
    }

    fn plugin(self) -> Option<&'static super::plugin::Plugin> {
        match self {
            Provider::Plugin(id) => super::plugin::find(id),
            _ => None,
        }
    }

    pub fn is_plugin(self) -> bool {
        matches!(self, Provider::Plugin(_))
    }

    /// Whether a sandbox on it can be copied: every built-in, a plugin
    /// that declares `fork`.
    pub fn forks(self) -> bool {
        !self.is_plugin() || self.plugin().is_some_and(|a| a.has("fork"))
    }

    /// Whether it saves snapshots at all. Where it doesn't, Dray's image is
    /// made on every new sandbox and a base is kept as a stopped sandbox.
    pub fn snapshots(self) -> bool {
        !self.is_plugin() || self.plugin().is_some_and(|a| a.has("snapshot"))
    }

    /// The provider and sandbox id a `byo` mark names.
    pub fn of_byo(mark: &str) -> (Provider, &str) {
        let (account, sandbox) = Account::of_byo(mark);
        (account.provider, sandbox)
    }

    /// Sizes it starts, smallest first.
    pub fn sizes(self) -> &'static [Size] {
        match self {
            Provider::Boat => super::boat_api::SIZES,
            Provider::Instabox => super::instabox::SIZES,
            Provider::Agent37 => super::agent37::SIZES,
            Provider::E2b => super::e2b::SIZES,
            Provider::Plugin(_) => self.plugin().map_or(&[], |a| a.sizes),
        }
    }

    /// The size Dray asks for where the reader picked none.
    pub fn default_size(self) -> &'static str {
        match self {
            Provider::Boat => "default",
            Provider::Plugin(_) => self.plugin().map_or("", |a| a.default_size),
            _ => "4cpu-8gb",
        }
    }

    /// Sizes every plan starts, for when the provider's limits can't be read.
    pub fn basic_sizes(self) -> &'static [&'static str] {
        match self {
            Provider::Boat => &["small", "default"],
            Provider::Instabox => &["4cpu-8gb"],
            Provider::Agent37 => &["2cpu-4gb", "4cpu-8gb"],
            Provider::E2b => &["4cpu-8gb"],
            Provider::Plugin(_) => self.plugin().map_or(&[], |a| std::slice::from_ref(&a.default_size)),
        }
    }

    pub fn rank(self, size: &str) -> Option<usize> {
        self.sizes().iter().position(|(id, ..)| *id == size)
    }

    pub fn size_spec(self, size: &str) -> Option<Size> {
        self.sizes().iter().find(|(id, ..)| *id == size).copied()
    }

    /// The size a spec like `8cpu-16gb` names here (Boat's `large`), or why
    /// there is none: the specs this provider does start.
    pub fn size_by_spec(self, spec: &str) -> Result<&'static str, String> {
        let wanted = spec.to_ascii_lowercase();
        if let Some((id, ..)) = self.sizes().iter().find(|&&(_, vcpu, gb)| wanted == spec_name(vcpu, gb)) {
            return Ok(id);
        }
        let specs: Vec<String> = self.sizes().iter().map(|&(_, vcpu, gb)| spec_name(vcpu, gb)).collect();
        let has = match specs.as_slice() {
            [one] => format!("{one} alone"),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            [] => "none".into(),
        };
        Err(format!("{} has no {spec} machine — its sizes are {has}", self.label()))
    }

    /// Boat may drop a stopped sandbox's disk after 14 days, so a kept base
    /// and the sign-ins sandbox are woken inside that. The others keep one.
    pub fn drops_stopped_disks(self) -> bool {
        self == Provider::Boat
    }

    /// Whether its proxy can't reach dray-serve on loopback, so the machine
    /// runs [relay.py] in front of it: Agent37's VM.
    pub fn relays(self) -> bool {
        self == Provider::Agent37
    }

    /// Whether a create takes the server's files with it. Where it doesn't,
    /// they are written once the sandbox runs and its server restarted.
    pub fn files_at_create(self) -> bool {
        self == Provider::Boat
    }

    /// The snapshot name one save of a repo's base goes under: the repo, then
    /// `tag`, minted fresh for each save. Names are the account's, shared by
    /// every server on it, so a name only the saving server knows is what
    /// keeps one server's rebuild or delete off another's base (#2078).
    pub fn snapshot_name(self, repo: &str, tag: &str) -> String {
        let name = self.untagged_name(repo);
        let room = match self {
            Provider::Boat => name.len(),
            // Agent37's template names are `^[a-z][a-z0-9-]{1,62}$`, the
            // tightest of the rest.
            _ => 63 - tag.len() - 1,
        };
        format!("{}-{tag}", name.chars().take(room).collect::<String>().trim_end_matches('-'))
    }

    /// The name every base for `repo` was saved under before names were
    /// tagged, the same on every server. Boat answers a save under a name it
    /// holds as done and keeps the first (measured 2026-12-12), so two servers'
    /// bases recorded it as theirs and nothing on Boat tells them apart.
    pub fn untagged_name(self, repo: &str) -> String {
        let flat: String =
            repo.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let name = format!("dray-base-{flat}");
        match self {
            Provider::Boat => name,
            _ => name.chars().take(63).collect::<String>().trim_end_matches('-').to_string(),
        }
    }

    /// A sandbox id as this provider spells them. Checked since one lands in
    /// a URL path.
    pub fn valid_id(self, id: &str) -> bool {
        let lower = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        match self {
            Provider::Boat => id.len() == 11 && id.starts_with("bx_") && lower(&id[3..]),
            Provider::Instabox => id.len() == 28 && id.starts_with("m_") && lower(&id[2..]),
            Provider::Agent37 => id.len() == 10 && lower(id),
            Provider::E2b => (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            // The plugin's to spell; held to what is safe in a mark, a file
            // name and a command's argument.
            Provider::Plugin(_) => {
                (1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) && !id.starts_with('.')
            }
        }
    }
}

/// One account connected on a provider: its key, sign-ins sandbox, bases and
/// machines. The first on each provider is slot 0 and spelled as the provider
/// itself, so every key, file and mark from before several were kept is that
/// account's; another has a random slot, so two servers adding one each
/// rarely pick the same id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Account {
    pub provider: Provider,
    pub slot: u32,
}

/// An account is its provider for everything but where it keeps its things.
impl std::ops::Deref for Account {
    type Target = Provider;
    fn deref(&self) -> &Provider {
        &self.provider
    }
}

impl Account {
    /// Slot 0, whose keys and files keep the names they had before several accounts.
    pub fn first(provider: Provider) -> Account {
        Account { provider, slot: 0 }
    }

    /// `boat`, or `boat-1a2b3c4d` for another Boat account.
    pub fn id(self) -> String {
        match self.slot {
            0 => self.provider.id().to_string(),
            slot => format!("{}-{slot:08x}", self.provider.id()),
        }
    }

    /// A bare provider id is its first account, `<provider>-<8 hex>` another;
    /// a zero slot in that form is refused, since the bare id already names it.
    pub fn parse(id: &str) -> Option<Account> {
        match id.split_once('-') {
            None => Provider::parse(id).map(Account::first),
            Some((p, slot)) if slot.len() == 8 && slot.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => {
                let slot = u32::from_str_radix(slot, 16).ok().filter(|s| *s != 0)?;
                Provider::parse(p).map(|provider| Account { provider, slot })
            }
            Some(_) => None,
        }
    }

    /// An account whose plugin isn't installed here: a mark outlives it.
    fn lenient(id: &str) -> Option<Account> {
        match id.split_once('-') {
            None => Provider::named(id).map(Account::first),
            Some((p, slot)) if slot.len() == 8 => {
                let slot = u32::from_str_radix(slot, 16).ok().filter(|s| *s != 0)?;
                Provider::named(p).map(|provider| Account { provider, slot })
            }
            Some(_) => None,
        }
    }

    /// A command's `provider` argument, which names an account: none is the
    /// first Boat one, as every app before the others sends.
    pub fn from_arg(arg: Option<String>) -> Result<Account, String> {
        match arg.as_deref() {
            None | Some("") => Ok(Account::first(Provider::Boat)),
            // Lenient, so a plugin's id reads before the plugins are
            // loaded; one that isn't installed answers so on its first call.
            Some(id) => Account::parse(id).or_else(|| Account::lenient(id)).ok_or_else(|| format!("{id} isn't a sandbox provider")),
        }
    }

    /// Where the reader's key is kept, beside every other credential here.
    pub fn key_name(self) -> String {
        format!("{}:api_key", self.id())
    }

    /// The account a credential name is the key of.
    pub fn of_key_name(name: &str) -> Option<Account> {
        name.strip_suffix(":api_key").and_then(Account::parse)
    }

    /// One of this account's files in the server's config dir: the first
    /// one's keep the names they had before several came.
    pub fn file(self, what: &str) -> String {
        format!("{}-{what}.json", self.id())
    }

    /// A task machine's `byo` mark on its saved row: the first Boat
    /// account's sandbox id bare, as rows from before the others carry it,
    /// else `<account>:<id>`.
    pub fn byo_mark(self, sandbox: &str) -> String {
        match (self.provider, self.slot) {
            (Provider::Boat, 0) => sandbox.to_string(),
            _ => format!("{}:{sandbox}", self.id()),
        }
    }

    /// The account and sandbox id a `byo` mark names.
    pub fn of_byo(mark: &str) -> (Account, &str) {
        match mark.split_once(':') {
            Some((a, id)) => Account::parse(a).or_else(|| Account::lenient(a)).map_or((Account::first(Provider::Boat), mark), |a| (a, id)),
            None => (Account::first(Provider::Boat), mark),
        }
    }
}

/// A provider saying no: its code, for a caller that acts on one, and its own words.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub who: &'static str,
    pub code: String,
    pub said: String,
    /// The request never got an answer: offline, or no answer in time.
    pub unreached: bool,
    /// It was sent, and only its answer is missing, so it may have been done.
    pub lost: bool,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.who, self.said)
    }
}

impl From<Refusal> for String {
    fn from(r: Refusal) -> String {
        r.to_string()
    }
}

impl Refusal {
    pub fn new(who: &'static str, said: &str) -> Refusal {
        Refusal { who, code: String::new(), said: said.into(), unreached: false, lost: false }
    }

    pub fn not_found(&self) -> bool {
        self.code == "not_found"
    }
}

/// One JSON call to a provider's API. `headers` carry its auth; the key is in
/// a header alone and never in an error. Every provider puts an error's code
/// at the top, under `error`, or as `error` itself, and its words beside it.
pub async fn http(
    who: &'static str,
    method: Method,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
    wait: Duration,
) -> Result<Value, Refusal> {
    let mut request = crate::http().request(method, url).timeout(wait);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if let Some(body) = body {
        request = request.json(body);
    }
    let answer = request.send().await.map_err(|e| {
        let said = if e.is_timeout() { "didn't answer in time." } else { "couldn't be reached." };
        Refusal { unreached: true, lost: !e.is_connect(), ..Refusal::new(who, said) }
    })?;
    let status = answer.status();
    let text = match answer.text().await {
        Err(_) if status.is_success() => {
            return Err(Refusal { unreached: true, lost: true, ..Refusal::new(who, "answered only in part.") });
        }
        text => text.unwrap_or_default(),
    };
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    Err(refusal_of(who, status.as_u16(), &body))
}

/// A refusal out of an error body, whichever provider's shape it has.
pub fn refusal_of(who: &'static str, status: u16, body: &Value) -> Refusal {
    // E2B's `code` is the HTTP status as a number, its own word `error_code`.
    let code = body
        .get("error_code")
        .or_else(|| body.get("code").filter(|c| c.is_string()))
        .or_else(|| body.pointer("/error/code"))
        .or_else(|| body.get("error").filter(|e| e.is_string()))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| match status {
            404 => "not_found".into(),
            409 => "conflict".into(),
            _ => String::new(),
        });
    let said = body
        .get("message")
        .or_else(|| body.pointer("/error/message"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("answered {status}"));
    // A gateway giving up on its own provider, which may still do it.
    let lost = matches!(status, 502 | 504) && code.is_empty();
    Refusal { who, code, said, unreached: false, lost }
}

/// Where a sandbox stands, in the words every provider's states map onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    /// Being made, started or woken.
    Starting,
    /// Stopped, paused or asleep: its disk kept, a resume brings it back.
    Stopped,
    Failed,
    Gone,
}

#[derive(Debug, Clone)]
pub struct Sandbox {
    pub id: String,
    pub state: State,
}

impl Sandbox {
    pub fn running(&self) -> bool {
        self.state == State::Running
    }

    pub fn stopped(&self) -> bool {
        self.state == State::Stopped
    }

    pub fn failed(&self) -> bool {
        matches!(self.state, State::Failed | State::Gone)
    }
}

/// What a new sandbox starts from.
#[derive(Debug, Clone, Copy)]
pub enum Source<'a> {
    /// The provider's stock image or template, or Boat's shared image code.
    Image(&'a str),
    /// A snapshot saved in the reader's account, by the name Dray gave it.
    Snapshot(&'a str),
}

/// A command's end. `stdout` is what a script printed on purpose, never a log.
pub struct Ran {
    pub exit: i64,
    pub stdout: String,
}

/// Where a saved snapshot stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Snap {
    Ready,
    Saving,
    Failed(String),
    Missing,
}

/// Whose a key is, as far as its provider says.
#[derive(Debug, Clone, Default)]
pub struct Who {
    pub login: Option<String>,
    pub org: Option<String>,
}

/// A sandbox [`Conn::begin`] made, by id, perhaps not finished.
#[derive(Debug)]
pub struct Begun {
    pub id: String,
    rest: Option<super::instabox::Begun>,
}

impl Begun {
    /// One with nothing left to wait on.
    pub fn made(id: String) -> Begun {
        Begun { id, rest: None }
    }
}

/// The reader's key on one provider: every call Dray makes there.
#[derive(Debug, Clone)]
pub struct Conn {
    pub account: Account,
    pub key: String,
}

macro_rules! each {
    ($self:ident, $m:ident ( $($arg:expr),* )) => {
        match $self.account.provider {
            Provider::Boat => super::boat_api::$m(&$self.key, $($arg),*).await,
            Provider::Instabox => super::instabox::$m(&$self.key, $($arg),*).await,
            Provider::Agent37 => super::agent37::$m(&$self.key, $($arg),*).await,
            Provider::E2b => super::e2b::$m(&$self.key, $($arg),*).await,
            Provider::Plugin(id) => super::plugin::$m(id, &$self.key, $($arg),*).await,
        }
    };
}

impl Conn {
    pub fn label(&self) -> &'static str {
        self.account.label()
    }

    /// Whose key it is, where the provider says, after checking it may list
    /// sandboxes, which every machine call needs.
    pub async fn verify(&self) -> Result<Who, (ConnectFailure, String)> {
        let key = &self.key;
        let login = match self.account.provider {
            Provider::Boat => super::boat_api::verify(key).await?,
            Provider::Instabox => super::instabox::verify(key).await?,
            Provider::Agent37 => super::agent37::verify(key).await?,
            Provider::E2b => super::e2b::verify(key).await?,
            Provider::Plugin(id) => {
                let (login, org) = super::plugin::verify(id, key).await?;
                return Ok(Who { login, org });
            }
        };
        let org = match self.account.provider {
            Provider::Boat => super::boat_api::org(key).await,
            _ => None,
        };
        Ok(Who { login, org })
    }

    /// The sizes the reader's plan starts now, smallest first.
    pub async fn allowed_sizes(&self) -> Vec<&'static str> {
        each!(self, allowed_sizes())
    }

    /// A new sandbox, its serve port published. Answers its id once the
    /// provider has taken it; [`Conn::up`] waits for it to run. `files` ride
    /// the create where [`Provider::files_at_create`]. Asked again with one
    /// `key`, a provider answers the sandbox it already made; a plugin has no
    /// such key and never says its answer was lost.
    pub async fn create(&self, key: &str, from: Source<'_>, name: &str, size: &str, files: &[(&str, &str)]) -> Result<String, Refusal> {
        each!(self, create(key, from, name, size, files))
    }

    /// [`Conn::create`] in two: this answers as soon as the sandbox exists,
    /// so a caller can record it before [`Conn::finish`] waits for the rest.
    /// Only Instabox has a rest, the operation making it.
    pub async fn begin(&self, key: &str, from: Source<'_>, name: &str, size: &str, files: &[(&str, &str)]) -> Result<Begun, Refusal> {
        match self.account.provider {
            Provider::Instabox => super::instabox::begin(&self.key, key, from, name, size, files).await.map(|b| Begun { id: b.id.clone(), rest: Some(b) }),
            _ => self.create(key, from, name, size, files).await.map(Begun::made),
        }
    }

    pub async fn finish(&self, begun: Begun) -> Result<String, Refusal> {
        match begun.rest {
            Some(rest) => super::instabox::finish(&self.key, rest).await,
            None => Ok(begun.id),
        }
    }

    pub async fn get(&self, id: &str) -> Result<Sandbox, Refusal> {
        each!(self, get(id))
    }

    /// Publishes dray-serve's port on a running sandbox, again where the
    /// provider needs it after a start, and answers the URL it is reached at.
    pub async fn host(&self, id: &str) -> Result<String, Refusal> {
        each!(self, host(id))
    }

    /// Stops a sandbox, keeping its disk. Where the provider can keep its
    /// memory for the same price (a pause, a sleep), it does.
    pub async fn stop(&self, id: &str) -> Result<(), Refusal> {
        each!(self, stop(id))
    }

    pub async fn resume(&self, id: &str) -> Result<(), Refusal> {
        each!(self, resume(id))
    }

    /// Moves a sandbox to `size`, its disk kept and its processes not: Boat
    /// and Instabox stop and start it, Agent37 makes its container again.
    /// [`Conn::wait_running`] waits for it to be back. E2B refuses with
    /// [`NO_RESIZE`].
    pub async fn resize(&self, id: &str, size: &str) -> Result<(), Refusal> {
        each!(self, resize(id, size))
    }

    /// Deletes a sandbox. Already gone is what a delete asks for.
    pub async fn delete(&self, id: &str) -> Result<(), Refusal> {
        match each!(self, delete(id)) {
            Err(e) if e.not_found() => Ok(()),
            done => done,
        }
    }

    /// Runs `script` with bash as the sandbox's user in a login shell, `env`
    /// in its environment, and waits up to `wait` seconds.
    pub async fn exec(&self, id: &str, script: &str, env: &Value, wait: u64) -> Result<Ran, Refusal> {
        each!(self, exec(id, script, env, wait))
    }

    /// Starts `command` on the sandbox and returns at once.
    pub async fn exec_detached(&self, id: &str, command: &str, env: &Value) -> Result<(), Refusal> {
        each!(self, exec_detached(id, command, env))
    }

    /// A new sandbox forked from `source` at `size`, its disk and logins with
    /// it. `key` as in [`Conn::create`].
    pub async fn fork(&self, key: &str, source: &str, size: &str) -> Result<String, Refusal> {
        each!(self, fork(key, source, size))
    }

    /// Saves sandbox `id` as snapshot `name`. False where the reader's plan
    /// keeps none, which leaves the sandbox to be kept stopped instead.
    pub async fn save_snapshot(&self, id: &str, name: &str) -> Result<bool, Refusal> {
        each!(self, save_snapshot(id, name))
    }

    pub async fn snapshot_state(&self, name: &str) -> Result<Snap, Refusal> {
        each!(self, snapshot_state(name))
    }

    pub async fn delete_snapshot(&self, name: &str) -> Result<(), Refusal> {
        match each!(self, delete_snapshot(name)) {
            Err(e) if e.not_found() => Ok(()),
            done => done,
        }
    }

    /// Whether the reader's plan saves snapshots at all.
    pub async fn keeps_snapshots(&self) -> bool {
        each!(self, keeps_snapshots())
    }

    /// Moves the provider's own idle stop on, while a turn runs.
    pub async fn keep_awake(&self, id: &str) -> Result<(), Refusal> {
        each!(self, keep_awake(id))
    }

    /// Keeps a machine up while a turn runs on it, for [`WORK_TTL`] where the
    /// provider's timer goes that far: E2B's smallest plan stops at an hour.
    pub async fn hold_awake(&self, id: &str) -> Result<(), Refusal> {
        match self.account.provider {
            Provider::Boat => super::boat_api::hold_awake(&self.key, id).await,
            _ => self.keep_awake(id).await,
        }
    }

    /// Writes `text` to `path` under the sandbox user's home, owner-only.
    pub async fn put_file(&self, id: &str, path: &str, text: &str) -> Result<(), String> {
        let ran = each!(self, put_file(id, path, text));
        match ran {
            Ok(ran) if ran.exit == 0 => Ok(()),
            Ok(_) => Err(format!("Couldn't write {path} on {id}.")),
            Err(e) => Err(e.into()),
        }
    }

    /// Waits for a sandbox to run, up to `within`.
    pub async fn wait_running(&self, id: &str, within: Duration) -> Result<(), String> {
        let started = tokio::time::Instant::now();
        let deadline = started + within;
        loop {
            let sandbox = self.get(id).await?;
            if sandbox.running() {
                return Ok(());
            }
            if sandbox.failed() {
                return Err(format!("{} couldn't start {id}.", self.label()));
            }
            if tokio::time::Instant::now() > deadline {
                return Err(format!("{id} didn't start in time."));
            }
            tokio::time::sleep(look_again(started)).await;
        }
    }
}

/// How long to leave a machine waited on since `started` before looking again.
/// Most are up within seconds and a task waits on every one of them, so the
/// first looks come close together.
pub fn look_again(started: tokio::time::Instant) -> Duration {
    match started.elapsed().as_secs() {
        0..10 => Duration::from_millis(500),
        10..30 => Duration::from_secs(1),
        _ => Duration::from_secs(3),
    }
}

/// The script every provider's file write runs, `DRAY_PATH` named in its
/// environment and the text on stdin, or in `DRAY_TEXT` where there is none.
pub const PUT_SH: &str = r#"set -e; p="$HOME/$DRAY_PATH"; mkdir -p "$(dirname "$p")"; umask 077
if [ -n "${DRAY_TEXT+x}" ]; then printf %s "$DRAY_TEXT" > "$p.tmp"; else cat > "$p.tmp"; fi
mv "$p.tmp" "$p""#;

/// A script and its environment as one script, for a provider whose command
/// API takes neither stdin nor env: each value is exported first, base64
/// encoded so no quoting can break it.
pub fn with_env(script: &str, env: &Value) -> String {
    use base64::Engine;
    let mut out = String::new();
    if let Some(vars) = env.as_object() {
        for (name, value) in vars {
            if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                continue;
            }
            let value = value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string());
            let b64 = base64::engine::general_purpose::STANDARD.encode(value);
            out.push_str(&format!("export {name}=\"$(printf %s '{b64}' | base64 -d)\"\n"));
        }
    }
    out.push_str(script);
    out
}

/// A shell line that runs `script` through `bash -l -s`, the script riding
/// the line base64 encoded, for a command API with no stdin.
pub fn piped(script: &str) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(script);
    format!("printf %s '{b64}' | base64 -d | bash -l -s")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byo_marks_keep_boat_bare_and_name_the_rest() {
        let boat = Account::first(Provider::Boat);
        assert_eq!(boat.byo_mark("bx_78wjsmzd"), "bx_78wjsmzd");
        assert_eq!(Account::of_byo("bx_78wjsmzd"), (boat, "bx_78wjsmzd"));
        let mark = Account::first(Provider::Instabox).byo_mark("m_abc");
        assert_eq!(mark, "instabox:m_abc");
        assert_eq!(Provider::of_byo(&mark), (Provider::Instabox, "m_abc"));
        assert_eq!(Provider::of_byo("agent37:ab12cd34ef"), (Provider::Agent37, "ab12cd34ef"));
        assert_eq!(Provider::of_byo("e2b:i1x2y3z4w5"), (Provider::E2b, "i1x2y3z4w5"));
    }

    #[test]
    fn a_second_account_keeps_its_own_key_files_and_marks() {
        let second = Account { provider: Provider::Boat, slot: 0x1a2b3c4d };
        assert_eq!(second.id(), "boat-1a2b3c4d");
        assert_eq!(Account::parse("boat-1a2b3c4d"), Some(second));
        assert_eq!(second.key_name(), "boat-1a2b3c4d:api_key");
        assert_eq!(Account::of_key_name("boat-1a2b3c4d:api_key"), Some(second));
        assert_eq!(Account::of_key_name("boat:api_key"), Some(Account::first(Provider::Boat)));
        assert_eq!(Account::of_key_name("boat:env:o/r"), None);
        assert_eq!(second.file("bases"), "boat-1a2b3c4d-bases.json");
        let mark = second.byo_mark("bx_78wjsmzd");
        assert_eq!(mark, "boat-1a2b3c4d:bx_78wjsmzd");
        assert_eq!(Account::of_byo(&mark), (second, "bx_78wjsmzd"));
        assert_eq!(Provider::of_byo(&mark), (Provider::Boat, "bx_78wjsmzd"));
        for wrong in ["boat-00000000", "boat-1A2B3C4D", "boat-1a2b3c", "vercel-1a2b3c4d", "boat-1a2b3c4d-x"] {
            assert_eq!(Account::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_missing_provider_argument_is_boat() {
        assert_eq!(Account::from_arg(None), Ok(Account::first(Provider::Boat)));
        assert_eq!(Account::from_arg(Some("agent37".into())), Ok(Account::first(Provider::Agent37)));
        assert!(Account::from_arg(Some("not a provider".into())).is_err());
        assert_eq!(Account::from_arg(Some("vercel".into())), Ok(Account::first(Provider::Plugin("vercel"))), "a plugin's id before it loads");
    }

    #[test]
    fn files_keep_boats_old_names() {
        assert_eq!(Account::first(Provider::Boat).file("bases"), "boat-bases.json");
        assert_eq!(Account::first(Provider::Instabox).file("home"), "instabox-home.json");
        assert_eq!(Account::first(Provider::Boat).key_name(), "boat:api_key");
    }

    #[test]
    fn snapshot_names_fit_every_provider() {
        assert_eq!(Provider::Boat.untagged_name("Monorepo-Labs/dray.app"), "dray-base-monorepo-labs-dray-app");
        assert_eq!(Provider::Boat.snapshot_name("Monorepo-Labs/dray.app", "1a2b3c4d"), "dray-base-monorepo-labs-dray-app-1a2b3c4d");
        let long = format!("owner/{}", "a".repeat(80));
        assert_eq!(Provider::Boat.snapshot_name(&long, "1a2b3c4d").len(), 10 + 6 + 80 + 9);
        for p in [Provider::Instabox, Provider::Agent37, Provider::E2b] {
            for name in [p.snapshot_name(&long, "1a2b3c4d"), p.snapshot_name("o/ab-", "1a2b3c4d"), p.untagged_name(&long)] {
                assert!(name.len() <= 63 && !name.ends_with('-') && !name.contains("--"), "{name}");
                assert!(name.starts_with("dray-base-"), "{name}");
            }
            assert!(p.snapshot_name(&long, "1a2b3c4d").ends_with("a-1a2b3c4d"));
        }
    }

    #[test]
    fn ids_are_checked_per_provider() {
        assert!(Provider::Boat.valid_id("bx_78wjsmzd"));
        assert!(!Provider::Boat.valid_id("bx_78wjsmz/"));
        assert!(Provider::Instabox.valid_id("m_abcdefghijklmnopqrstuvwxyz"));
        assert!(!Provider::Instabox.valid_id("m_abc/../x"));
        assert!(Provider::Agent37.valid_id("ab12cd34ef"));
        assert!(!Provider::Agent37.valid_id("ab12cd34e/"));
        assert!(Provider::E2b.valid_id("i1x2y3z4w5q6"));
        assert!(!Provider::E2b.valid_id("i1x2/y3z4w5"));
    }

    #[test]
    fn every_error_shape_reads_back() {
        let boat = serde_json::json!({ "code": "not_found", "message": "No such sandbox", "error": { "code": "not_found" } });
        let r = refusal_of("Boat", 404, &boat);
        assert_eq!((r.code.as_str(), r.said.as_str()), ("not_found", "No such sandbox"));
        let nested = serde_json::json!({ "error": { "code": "spec_not_allowed", "message": "no" } });
        assert_eq!(refusal_of("Instabox", 403, &nested).code, "spec_not_allowed");
        let flat = serde_json::json!({ "error": "container_unavailable" });
        assert_eq!(refusal_of("Agent37", 502, &flat).code, "container_unavailable");
        assert_eq!(refusal_of("E2B", 404, &Value::Null).code, "not_found");
        assert_eq!(refusal_of("E2B", 500, &Value::Null).said, "answered 500");
    }

    #[test]
    fn env_rides_a_script_without_quoting_trouble() {
        let script = with_env("echo \"$A\"", &serde_json::json!({ "A": "it's $HOME \"q\"", "bad name": "x" }));
        let out = std::process::Command::new("bash").args(["-c", &script]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "it's $HOME \"q\"\n");
        assert!(!script.contains("bad name"));
        let line = piped("echo hi; echo \"$0\" >/dev/null");
        let out = std::process::Command::new("sh").args(["-c", &line]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "hi\n");
    }
}
