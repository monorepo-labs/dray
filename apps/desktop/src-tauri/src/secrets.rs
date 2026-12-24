//! Secrets an agent asks the user for (#1578): `dray secret request` puts a
//! masked card in the chat, and the value the user gives never reaches the
//! transcript, the log, the index or the model. The agent is told a grant in
//! a hidden prompt and reads the value inside its own command with
//! `dray secret get <grant>`, so the harness's sandbox and approvals still
//! apply. That keeps a secret out of chat; it does not hide it from the
//! agent, which can print what it reads, and the card says so.
//!
//! Nothing here is a plain file any more (#1876). A saved secret is sealed in
//! `vault/NAME` under the key [`crate::vault`] keeps; a one-time value lives
//! in this process's memory beside its grant, for a day or until the server
//! restarts. A passphrase vault is locked after a restart, and an agent that
//! needs it then gets an Unlock vault card in its chat; its ask waits in
//! `waiting.json` (names alone) and goes ahead once the card is answered.
//!
//! An open card is kept in `pending.json` beside them (what was asked, never
//! a value), so it still answers after a restart and every client is told of
//! it on connect.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use dray_proto::{CancelSecret, RequestSecret, Response, SecretAsked, SecretSummary};
use serde::{Deserialize, Serialize};

use crate::events::{AgentEvent, AgentEventPayload, SecretOutcome, SignIn};
use crate::{session::manager, sink::Sink, store, vault, Fail};

/// How long a grant reads, one-time or saved.
const GRANT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// A value shorter than this is not masked in transcripts: a short password
/// matching ordinary text would blank words out of the conversation.
const MASK_MIN: usize = 6;

const MAX_VALUE: usize = 64 * 1024;

/// Emitted when the saved list changes, so Settings re-reads it.
pub const SECRETS_CHANGED: &str = "secrets_changed";

/// Held over every read-modify-write of `pending.json` and the answer that
/// closes a card, so a double click cannot save twice.
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The open cards as logged, for `live_state`. Loaded by [`start`].
static OPEN: Mutex<Vec<AgentEvent>> = Mutex::new(Vec::new());

/// When each relayed card was answered here, by its task's machine and that
/// machine's id for the ask. A collect reads the asks before it waits on
/// [`LOCK`], so its read may still list one whose answer it waited behind
/// (#2415). Memory alone: a restart ends every read under way.
static ANSWERED: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

/// Every value saved here this run or found on disk at start, for [`mask`].
static MASKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What `dray secret get` reads, by grant. Memory alone, so a restart ends
/// every grant and the agent asks again.
static GRANTS: Mutex<Option<HashMap<String, Grant>>> = Mutex::new(None);

struct Grant {
    held: Held,
    at: Instant,
}

enum Held {
    /// A one-time value, never written anywhere.
    Once(String),
    /// A saved secret, read out of the vault at each `get`.
    Saved(String),
}

/// An env-var-like name: it becomes a file name and the agent's variable.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 64
}

fn check_name(name: &str) -> Result<()> {
    if !valid_name(name) {
        bail!("name the secret like an environment variable, such as GITHUB_TOKEN: letters, digits and _, not \"{name}\"");
    }
    Ok(())
}

/// A link on a card must be http(s): the card opens it in the system browser.
fn check_url(url: Option<&str>) -> Result<()> {
    if url.is_some_and(|u| !u.starts_with("https://") && !u.starts_with("http://")) {
        bail!("--url takes an http or https link");
    }
    Ok(())
}

/// `<home>/secrets/<sub>`, each level `0700`.
async fn dir(sub: Option<&str>) -> Result<PathBuf> {
    let root = store::app_subdir("secrets").await?;
    store::restrict_to_owner(&root).await;
    let Some(sub) = sub else { return Ok(root) };
    let path = root.join(sub);
    tokio::fs::create_dir_all(&path).await?;
    store::restrict_to_owner(&path).await;
    Ok(path)
}

/// Writes `bytes` to `path` as a `0600` file: a fresh temp beside it, created
/// with that mode rather than chmodded after, then renamed over.
pub(crate) async fn write_private(path: PathBuf, bytes: Vec<u8>) -> Result<()> {
    tokio::task::spawn_blocking(move || -> Result<()> {
        use std::io::Write;
        let temp = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        let mut file = open.open(&temp).with_context(|| format!("could not create {}", temp.display()))?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(e) = written.map_err(anyhow::Error::from).and_then(|()| Ok(std::fs::rename(&temp, &path)?)) {
            let _ = std::fs::remove_file(&temp);
            return Err(e.context(format!("could not write {}", path.display())));
        }
        Ok(())
    })
    .await?
}

fn remember(value: &str) {
    if value.len() < MASK_MIN {
        return;
    }
    let mut masks = MASKS.lock().unwrap();
    if !masks.iter().any(|m| m == value) {
        masks.push(value.to_string());
    }
}

/// `text` with every known secret value blanked. Best effort: a value split
/// across deltas, encoded or reformatted gets through, which is why nothing
/// here relies on it.
pub fn mask_text(text: &str) -> Option<String> {
    let masks = MASKS.lock().unwrap();
    let mut out: Option<String> = None;
    for value in masks.iter() {
        // The JSON-escaped form too, since a log line holds the value that way.
        let escaped = serde_json::to_string(value).ok().map(|s| s[1..s.len() - 1].to_string());
        for needle in std::iter::once(value.as_str()).chain(escaped.as_deref()) {
            let current = out.as_deref().unwrap_or(text);
            if current.contains(needle) {
                out = Some(current.replace(needle, "••••••••"));
            }
        }
    }
    out
}

/// [`mask_text`] over a whole event, cheap when nothing is saved.
pub fn mask(event: &mut AgentEvent) {
    if MASKS.lock().unwrap().is_empty() {
        return;
    }
    let Ok(json) = serde_json::to_string(&event.payload) else { return };
    if let Some(masked) = mask_text(&json) {
        if let Ok(payload) = serde_json::from_str(&masked) {
            event.payload = payload;
        }
    }
}

/// Loads the open cards, settles the vault's key, seals what an older build
/// left in plain files, and keeps ending old grants hourly.
pub async fn start(sink: Sink) {
    if let Ok(open) = read_pending().await {
        *OPEN.lock().unwrap() = open;
    }
    // One-time files from before #1876: plain text, and nothing reads them now.
    if let Ok(root) = dir(None).await {
        let _ = tokio::fs::remove_dir_all(root.join("once")).await;
    }
    move_agent_keys().await;
    for value in agent_keys().await {
        remember(&value);
    }
    vault::start().await;
    if vault::is_open() {
        opened().await;
        // Asks held on a run whose keystore did not answer go ahead now.
        tokio::spawn(async move { resume(&sink).await });
    } else {
        // Still plain until a passphrase is set or the vault unlocks; masked meanwhile.
        for (_, value) in read_legacy().await {
            remember(&value);
        }
        // However it opens, a keystore prompt answered late included, what
        // waited on it goes ahead. `unlock_vault` does the same; both are
        // safe twice, since each takes what it handles before acting.
        tokio::spawn(async move {
            vault::opened().await;
            opened().await;
            sink.emit(vault::VAULT_CHANGED, vault::status()).ok();
            resume(&sink).await;
        });
    }
    tokio::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_secs(60 * 60)).await;
            sweep_grants();
        }
    });
}

/// What runs once the vault's key is in hand: plain files from an older
/// build sealed and deleted, and every saved value loaded for masking.
async fn opened() {
    if let Err(e) = migrate().await {
        eprintln!("[secrets] could not seal the plain files: {e:#}");
    }
    for name in sealed_names().await {
        if let Ok(value) = read_saved(&name).await {
            remember(&value);
        }
    }
}

/// `saved/NAME` files an older build wrote in plain text, by name.
async fn read_legacy() -> Vec<(String, String)> {
    let Ok(root) = dir(None).await else { return Vec::new() };
    let Ok(mut entries) = tokio::fs::read_dir(root.join("saved")).await else { return Vec::new() };
    let mut out = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !valid_name(&name) {
            continue;
        }
        if let Ok(value) = tokio::fs::read_to_string(entry.path()).await {
            out.push((name, value));
        }
    }
    out
}

/// Seals each plain `saved/NAME` into the vault, then deletes it. Deleting
/// does not scrub a disk block or a snapshot already taken of it.
async fn migrate() -> Result<()> {
    let legacy = read_legacy().await;
    dir(Some("vault")).await?;
    migrate_in(&dir(None).await?, legacy, vault::seal).await
}

async fn migrate_in(root: &Path, legacy: Vec<(String, String)>, seal: impl Fn(&str, &[u8]) -> Result<Vec<u8>>) -> Result<()> {
    let saved_at = |path: PathBuf| async move { tokio::fs::metadata(path).await.ok()?.modified().ok() };
    for (name, value) in legacy {
        let (plain, sealed) = (root.join("saved").join(&name), root.join("vault").join(&name));
        // The newer copy wins: the vault's where it was saved since, the plain
        // one where the reader went back to an older build and saved it there.
        let sealed_at = saved_at(sealed.clone()).await;
        if sealed_at.is_none() || saved_at(plain.clone()).await > sealed_at {
            write_private(sealed, seal(&name, value.as_bytes())?).await?;
        }
        tokio::fs::remove_file(plain).await?;
    }
    let _ = tokio::fs::remove_dir(root.join("saved")).await;
    Ok(())
}

/// An agent key an older build saved in `saved/` is copied to `agent/`, and
/// the agent's own setting follows it, before migration seals it out of the
/// agent's reach. Only where Claude's helper reads that file: the same name
/// saved by hand is an ordinary secret. The original still goes into the
/// vault, since a card or Auto may use it as well.
async fn move_agent_keys() {
    let Ok(root) = dir(None).await else { return };
    for name in AGENT_KEYS {
        let old = root.join("saved").join(name);
        if !old.exists() || !crate::accounts::key_helper_reads(&old) {
            continue;
        }
        let Ok(value) = tokio::fs::read(&old).await else { continue };
        let Ok(agent) = dir(Some("agent")).await else { return };
        let new = agent.join(name);
        if let Err(e) = write_private(new.clone(), value).await {
            eprintln!("[secrets] could not copy {name} beside the vault: {e:#}");
            continue;
        }
        if let Err(e) = crate::accounts::repoint_key_helper(&old, &new) {
            eprintln!("[secrets] moved {name}, but could not point Claude at it: {e}");
        }
    }
}

/// The agent keys' values, for masking.
async fn agent_keys() -> Vec<String> {
    let Ok(agent) = dir(Some("agent")).await else { return Vec::new() };
    let mut out = Vec::new();
    for name in AGENT_KEYS {
        if let Ok(value) = tokio::fs::read_to_string(agent.join(name)).await {
            out.push(value);
        }
    }
    out
}

async fn sealed_path(name: &str) -> Result<PathBuf> {
    Ok(dir(Some("vault")).await?.join(name))
}

/// The names sealed in the vault.
async fn sealed_names() -> Vec<String> {
    let Ok(dir) = dir(Some("vault")).await else { return Vec::new() };
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else { return Vec::new() };
    let mut out = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if valid_name(&name) {
            out.push(name);
        }
    }
    out
}

/// Whether anything is sealed here: a keystore that lost its key must not
/// be handed a fresh one over them.
pub(crate) async fn any_sealed() -> bool {
    !sealed_names().await.is_empty()
}

async fn is_saved(name: &str) -> bool {
    sealed_path(name).await.is_ok_and(|p| p.exists()) || read_legacy().await.iter().any(|(n, _)| n == name)
}

/// A saved value, out of the vault. Fails with [`Locked`] while it is.
async fn read_saved(name: &str) -> Result<String> {
    if !vault::is_open() {
        return Err(Locked.into());
    }
    let sealed = tokio::fs::read(sealed_path(name).await?).await.with_context(|| format!("{name} is not saved here"))?;
    Ok(String::from_utf8(vault::open(name, &sealed)?)?)
}

async fn write_saved(name: &str, value: &str) -> Result<()> {
    let sealed = vault::seal(name, value.as_bytes())?;
    write_private(sealed_path(name).await?, sealed).await
}

/// This machine's vault is locked, so nothing saved can be read or written:
/// the caller posts an Unlock vault card.
#[derive(Debug)]
struct Locked;

impl std::fmt::Display for Locked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the vault on this machine is locked: unlock it from the Dray desktop app first")
    }
}

impl std::error::Error for Locked {}

fn is_locked(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Locked>().is_some()
}

/// A passphrase the vault refused. Every client hears of a wait it began or
/// ran into, so a try from one holds the button off on all of them.
fn refused(e: anyhow::Error, sink: &Sink) -> anyhow::Error {
    let status = vault::status();
    if status.retry_after_ms.is_some() {
        sink.emit(vault::VAULT_CHANGED, status).ok();
    }
    e
}

/// Readies the vault for a save: opens it with `passphrase` where it has
/// none yet, and refuses as [`Locked`] where it is locked.
async fn writable(passphrase: Option<&str>, sink: &Sink) -> Result<()> {
    if vault::is_open() {
        return Ok(());
    }
    match (vault::status().state, passphrase) {
        (vault::VaultState::NoPassphrase, Some(passphrase)) => {
            vault::unlock(passphrase).await.map_err(|e| refused(e, sink))?;
            opened().await;
            sink.emit(vault::VAULT_CHANGED, vault::status()).ok();
            Ok(())
        }
        (vault::VaultState::NoPassphrase, None) => bail!("set a passphrase for this machine's vault first"),
        // A locked card's Unlock: the passphrase opens the vault for this answer and after.
        (vault::VaultState::Locked, Some(passphrase)) if vault::keeper() == vault::Keeper::Passphrase => {
            vault::unlock(passphrase).await.map_err(|e| refused(e, sink))?;
            opened().await;
            sink.emit(vault::VAULT_CHANGED, vault::status()).ok();
            // Held behind LOCK by the caller, so the asks an old unlock card held go after.
            let sink = sink.clone();
            tokio::spawn(async move { resume(&sink).await });
            Ok(())
        }
        _ => Err(Locked.into()),
    }
}

fn grants<T>(f: impl FnOnce(&mut HashMap<String, Grant>) -> T) -> T {
    f(GRANTS.lock().unwrap().get_or_insert_with(HashMap::new))
}

/// A fresh grant for `name`, like `GH_TOKEN-3f2a…`: never a valid name, so
/// `dray secret get` tells the two apart.
fn grant(name: &str, held: Held) -> String {
    let id = format!("{name}-{}", uuid::Uuid::new_v4().simple());
    grants(|g| g.insert(id.clone(), Grant { held, at: Instant::now() }));
    id
}

fn sweep_grants() {
    grants(|g| g.retain(|_, grant| grant.at.elapsed() < GRANT_FOR));
}

/// `dray secret get`: a grant's value, or a saved name agents may use
/// without asking.
pub async fn get(grant: &str) -> Result<Response> {
    let held = grants(|g| match g.get(grant) {
        Some(found) if found.at.elapsed() < GRANT_FOR => Some(match &found.held {
            Held::Once(value) => Held::Once(value.clone()),
            Held::Saved(name) => Held::Saved(name.clone()),
        }),
        _ => None,
    });
    let name = match held {
        Some(Held::Once(value)) => return Ok(Response::SecretValue { value }),
        Some(Held::Saved(name)) => name,
        None if valid_name(grant) && is_saved(grant).await => {
            if !read_always().await.iter().any(|n| n == grant) {
                bail!("{grant} is saved here, but the user hands it over each time. Ask with `dray secret request {grant} --reason \"…\"`: they give it in one click.");
            }
            grant.to_string()
        }
        None if valid_name(grant) => {
            bail!("no secret saved here as {grant}. Ask the user for it with `dray secret request {grant} --reason \"…\"`, never in chat.")
        }
        None => bail!(
            "{grant} is not a grant this machine knows: one lasts 24 hours and ends when the server restarts. \
             Ask again with `dray secret request NAME --reason \"…\"`."
        ),
    };
    match read_saved(&name).await {
        Ok(value) => Ok(Response::SecretValue { value }),
        Err(e) if is_locked(&e) => bail!(
            "the vault on this machine is locked. Ask again with `dray secret request {name} --reason \"…\"`: Dray asks the user to unlock it, and you get it once they do."
        ),
        Err(e) => Err(e),
    }
}

async fn pending_path() -> Result<PathBuf> {
    Ok(dir(None).await?.join("pending.json"))
}

async fn read_pending() -> Result<Vec<AgentEvent>> {
    match tokio::fs::read(pending_path().await?).await {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

async fn write_pending(open: Vec<AgentEvent>) -> Result<()> {
    write_private(pending_path().await?, serde_json::to_vec(&open)?).await?;
    *OPEN.lock().unwrap() = open;
    Ok(())
}

/// Asks held behind an Unlock vault card, as the agent made them.
async fn read_waiting() -> Vec<RequestSecret> {
    let Ok(path) = dir(None).await.map(|d| d.join("waiting.json")) else { return Vec::new() };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn write_waiting(asks: &[RequestSecret]) -> Result<()> {
    write_private(dir(None).await?.join("waiting.json"), serde_json::to_vec(asks)?).await
}

/// Saved names agents get without a card, in `always.json`: names alone.
async fn read_always() -> Vec<String> {
    let Ok(path) = dir(None).await.map(|d| d.join("always.json")) else { return Vec::new() };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn set_always(name: &str, on: bool) -> Result<()> {
    let mut names = read_always().await;
    names.retain(|n| n != name);
    if on {
        names.push(name.to_string());
        names.sort();
    }
    write_private(dir(None).await?.join("always.json"), serde_json::to_vec(&names)?).await
}

/// The names saved here.
async fn saved_names() -> Vec<String> {
    saved().await.map(|list| list.into_iter().map(|s| s.name).collect()).unwrap_or_default()
}

/// Words that say what kind of secret, never whose: two names sharing only
/// these are not the same secret.
const KIND_WORDS: [&str; 8] = ["TOKEN", "KEY", "API", "SECRET", "PAT", "PASSWORD", "ACCESS", "AUTH"];

/// The saved name nearest `name` by its words, with GH read as GITHUB and so
/// on: they must share a word that is not a kind word, and half their words.
fn closest_name(name: &str, saved: &[String]) -> Option<String> {
    if saved.iter().any(|s| s == name) {
        return Some(name.to_string());
    }
    let words = |n: &str| -> std::collections::BTreeSet<String> {
        n.split('_')
            .filter(|w| !w.is_empty())
            .map(|w| match w.to_ascii_uppercase().as_str() {
                "GH" => "GITHUB".to_string(),
                "GL" => "GITLAB".to_string(),
                "CF" => "CLOUDFLARE".to_string(),
                "PASS" | "PW" | "PWD" => "PASSWORD".to_string(),
                other => other.to_string(),
            })
            .collect()
    };
    let asked = words(name);
    saved
        .iter()
        .filter_map(|s| {
            let theirs = words(s);
            let shared: Vec<&String> = asked.intersection(&theirs).collect();
            if !shared.iter().any(|w| !KIND_WORDS.contains(&w.as_str())) {
                return None;
            }
            let score = shared.len() as f32 / asked.union(&theirs).count() as f32;
            (score >= 0.5).then_some((score, s))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.len().cmp(&a.1.len())))
        .map(|(_, s)| s.clone())
}

/// Which saved secret a request for one name was answered with before, by
/// name: `aliases.json`, names alone.
async fn read_aliases() -> std::collections::BTreeMap<String, String> {
    let Ok(path) = dir(None).await.map(|d| d.join("aliases.json")) else { return Default::default() };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn set_alias(name: &str, to: Option<&str>) -> Result<()> {
    let mut aliases = read_aliases().await;
    match to {
        Some(to) if to != name => aliases.insert(name.to_string(), to.to_string()),
        _ => aliases.remove(name),
    };
    write_private(dir(None).await?.join("aliases.json"), serde_json::to_vec(&aliases)?).await
}

/// The saved secret a request for `name` answers with: itself where saved,
/// else the one picked for it before, while that is still saved.
async fn resolve(name: &str, saved: &[String]) -> Option<String> {
    if saved.iter().any(|s| s == name) {
        return Some(name.to_string());
    }
    read_aliases().await.remove(name).filter(|to| saved.contains(to))
}

/// Drops a settled or deleted session's open cards and held asks: nobody
/// waits on them.
pub async fn forget(session_id: &str) {
    let _held = LOCK.lock().await;
    let Ok(mut open) = read_pending().await else { return };
    let before = open.len();
    open.retain(|e| e.session_id != session_id);
    if open.len() != before {
        if let Err(e) = write_pending(open).await {
            eprintln!("[secrets] could not drop {session_id}'s cards: {e:#}");
        }
    }
    let mut waiting = read_waiting().await;
    let before = waiting.len();
    waiting.retain(|a| a.session_id != session_id);
    if waiting.len() != before {
        if let Err(e) = write_waiting(&waiting).await {
            eprintln!("[secrets] could not drop {session_id}'s held asks: {e:#}");
        }
    }
}

/// The open cards, as `live_state` sends them. A task's ask of its bot on
/// another machine is not one: that machine draws its card.
pub fn open_cards() -> Vec<AgentEvent> {
    OPEN.lock().unwrap().iter().filter(|e| !asks_bot(e)).cloned().collect()
}

fn asks_bot(event: &AgentEvent) -> bool {
    matches!(event.payload, AgentEventPayload::SecretRequested { bot: true, .. })
}

fn is_unlock_card(event: &AgentEvent) -> bool {
    matches!(event.payload, AgentEventPayload::VaultUnlockRequested { .. })
}

/// The sessions behind an open card.
pub fn asking() -> impl Iterator<Item = String> {
    open_cards().into_iter().map(|e| e.session_id)
}

/// A card closed by Dray or the agent rather than answered: nothing kept.
fn closed(request_id: &str, name: &str, outcome: SecretOutcome, task: Option<crate::events::SecretTask>) -> AgentEventPayload {
    AgentEventPayload::SecretAnswered {
        request_id: request_id.to_string(),
        name: name.to_string(),
        outcome,
        kept: false,
        always: false,
        auto: false,
        task,
        from: None,
        machine: None,
        sign_in: None,
    }
}

fn card_of(event: &AgentEvent) -> Option<(&str, &str)> {
    match &event.payload {
        AgentEventPayload::SecretRequested { request_id, name, .. } => Some((request_id, name)),
        _ => None,
    }
}

/// The most names one card asks for: past this it is a form, not a card.
const MAX_NAMES: usize = 12;

/// `dray secret request`: posts the card in the calling chat and answers at
/// once. An open card for the same name there is closed as replaced, so a
/// retry never leaves two. Several names share one card, each still its own
/// ask: a name agents may use without asking goes back at once, the rest wait.
/// While the vault is locked an Unlock vault card goes up instead, and the
/// ask waits behind it.
pub async fn request(ask: RequestSecret, app: &Sink) -> Result<Response> {
    let mut names: Vec<String> = Vec::new();
    for name in std::iter::once(&ask.name).chain(&ask.more) {
        let name = name.trim().to_string();
        check_name(&name)?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.len() > MAX_NAMES {
        bail!("ask for at most {MAX_NAMES} secrets in one card");
    }
    let reason = ask.reason.trim().to_string();
    if reason.is_empty() {
        bail!("say why with --reason: the user reads it before pasting anything");
    }
    let tidy = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let url = tidy(ask.url.clone());
    check_url(url.as_deref())?;
    let chat = store::get_session_index_item(&ask.session_id)
        .await?
        .with_context(|| format!("no session {}", ask.session_id))?;
    let mut label = tidy(ask.label.clone());
    let sign_in = ask.sign_in.clone().map(|s| SignIn {
        service: s.service.trim().to_string(),
        code: s.code.map(|c| c.trim().to_string()),
        paste: s.paste,
    });
    if let Some(sign_in) = &sign_in {
        check_sign_in(sign_in, url.as_deref(), names.len())?;
        // The heading a client that knows no sign-ins draws, code and all.
        label = Some(sign_in_heading(sign_in));
    }
    let group = (names.len() > 1).then(|| uuid::Uuid::new_v4().to_string());
    let card = Card { label, reason, url, group, sign_in };
    if bot_root(&chat).await.is_some() {
        // A sign-in hands nothing saved over, so it goes to the bot whole.
        let (mut out, rest) = match card.sign_in {
            Some(_) => (Vec::new(), names),
            None => used_here(&chat, names, app).await?,
        };
        if !rest.is_empty() {
            out.extend(ask_bot(chat, rest, card, app).await?);
        }
        let carded = out.iter().any(|(_, a)| a.grant.is_none());
        return Ok(asked(out, carded, false));
    }

    let _held = LOCK.lock().await;
    let mut open = read_pending().await?;
    let saved = saved_names().await;
    let always = read_always().await;
    let mut out = Vec::new();
    let posted = async {
        for name in names {
            // A sign-in hands nothing saved over, and offers nothing saved.
            let (saved, resolved) = match card.sign_in {
                Some(_) => (Vec::new(), None),
                None => (saved.clone(), resolve(&name, &saved).await),
            };
            // Locked, an Auto name draws its card, whose Unlock hands it over.
            let auto = match &resolved {
                Some(r) if vault::is_open() && always.contains(r) => Some(r.clone()),
                _ => None,
            };
            if let Some(used) = auto {
                out.push((String::new(), auto_used(&chat, name, used, app).await?));
                continue;
            }
            let replaced = replace_open(&mut open, &chat, &name, app).await?;
            let request_id = uuid::Uuid::new_v4().to_string();
            let payload = AgentEventPayload::SecretRequested {
                request_id: request_id.clone(),
                name: name.clone(),
                label: card.label.clone(),
                reason: card.reason.clone(),
                url: card.url.clone(),
                saved: saved.contains(&name),
                closest: resolved.or_else(|| closest_name(&name, &saved)),
                saved_names: saved.clone(),
                bot: false,
                task: None,
                group: card.group.clone(),
                sign_in: card.sign_in.clone(),
            };
            open.push(manager().log_event(&chat.session_id, chat.harness, payload, app).await?);
            out.push((request_id, SecretAsked { name, replaced, ..Default::default() }));
        }
        anyhow::Ok(())
    }
    .await;
    // Whatever was logged is open, even where a later name failed.
    write_pending(open).await?;
    posted?;
    Ok(asked(out, false, false))
}

/// `name` answered with the saved `used`, which agents may use without
/// asking: no card, and the grant goes back in the tool's own answer.
async fn auto_used(chat: &store::SessionIndexItem, name: String, used: String, app: &Sink) -> Result<SecretAsked> {
    let payload = AgentEventPayload::SecretAnswered {
        request_id: uuid::Uuid::new_v4().to_string(),
        name: name.clone(),
        outcome: SecretOutcome::Used,
        kept: true,
        always: true,
        auto: true,
        task: None,
        from: Some(used.clone()).filter(|r| *r != name),
        machine: None,
        sign_in: None,
    };
    manager().log_event(&chat.session_id, chat.harness, payload, app).await?;
    let grant = Some(grant(&name, Held::Saved(used)));
    Ok(SecretAsked { name, grant, ..Default::default() })
}

/// A bot's task looks in its own machine's vault before the bot's: a name
/// saved here that agents may use without asking goes back at once, and the
/// rest are asked of the bot. A locked vault here hands nothing over.
async fn used_here(chat: &store::SessionIndexItem, names: Vec<String>, app: &Sink) -> Result<(Vec<(String, SecretAsked)>, Vec<String>)> {
    if !vault::is_open() {
        return Ok((Vec::new(), names));
    }
    let saved = saved_names().await;
    let always = read_always().await;
    let (mut out, mut rest) = (Vec::new(), Vec::new());
    for name in names {
        match resolve(&name, &saved).await.filter(|r| always.contains(r)) {
            Some(used) => out.push((String::new(), auto_used(chat, name, used, app).await?)),
            None => rest.push(name),
        }
    }
    Ok((out, rest))
}

/// What a card says besides its names, the same on each of them.
struct Card {
    label: Option<String>,
    reason: String,
    url: Option<String>,
    group: Option<String>,
    sign_in: Option<SignIn>,
}

/// "Sign in to GitHub with code 2F14-494A": a sign-in's label, for the
/// clients that draw it as a secret card and show no code of their own.
fn sign_in_heading(sign_in: &SignIn) -> String {
    match &sign_in.code {
        Some(code) => format!("Sign in to {} with code {code}", sign_in.service),
        None => format!("Sign in to {}", sign_in.service),
    }
}

/// The longest device code a card shows: GitHub's is nine characters.
const MAX_CODE: usize = 32;

/// A sign-in card asks one thing, at a link, with at most a short code.
fn check_sign_in(sign_in: &SignIn, url: Option<&str>, names: usize) -> Result<()> {
    if names > 1 {
        bail!("ask for one sign-in at a time");
    }
    let service = sign_in.service.trim();
    if service.is_empty() || service.chars().count() > 60 {
        bail!("name the service to sign in to, like GitHub");
    }
    if url.is_none() {
        bail!("give the page to sign in at");
    }
    if sign_in.paste && sign_in.code.is_some() {
        bail!("a card shows a code or takes one pasted back, not both");
    }
    if let Some(code) = sign_in.code.as_deref().map(str::trim) {
        if code.is_empty() || code.len() > MAX_CODE || !code.chars().all(|c| c.is_ascii_graphic()) {
            bail!("--code takes the short code the page asks for, like 2F14-494A");
        }
    }
    Ok(())
}

/// The CLI's answer: one name the way it always was, several as a list.
fn asked(mut out: Vec<(String, SecretAsked)>, bot: bool, locked: bool) -> Response {
    if out.len() == 1 {
        let (request_id, SecretAsked { name, replaced, grant, .. }) = out.remove(0);
        return Response::SecretRequested { request_id, name, replaced, path: None, grant, bot, locked };
    }
    Response::SecretsRequested { secrets: out.into_iter().map(|(_, a)| a).collect(), bot, locked }
}

/// Closes `chat`'s open card for `name`, if any, as replaced: a name has at
/// most one open card in a chat.
async fn replace_open(open: &mut Vec<AgentEvent>, chat: &store::SessionIndexItem, name: &str, app: &Sink) -> Result<bool> {
    let mut replaced = false;
    for old in open.iter().filter(|e| e.session_id == chat.session_id) {
        if let Some((request_id, old_name)) = card_of(old) {
            if old_name == name {
                let payload = closed(request_id, name, SecretOutcome::Replaced, None);
                manager().log_event(&chat.session_id, chat.harness, payload, app).await?;
                replaced = true;
            }
        }
    }
    open.retain(|e| !(e.session_id == chat.session_id && card_of(e).is_some_and(|(_, n)| n == name)));
    Ok(replaced)
}

/// `dray secret cancel`: the agent takes back its own open card for `name`,
/// or its ask waiting on an Unlock vault card, and is sent no answer. A card
/// relayed into a bot's chat from a task is that task's, never the bot's to
/// take back.
pub async fn cancel(cancel: CancelSecret, app: &Sink) -> Result<Response> {
    let name = cancel.name.trim().to_string();
    check_name(&name)?;
    let chat = store::get_session_index_item(&cancel.session_id)
        .await?
        .with_context(|| format!("no session {}", cancel.session_id))?;
    let _held = LOCK.lock().await;
    let mut waiting = read_waiting().await;
    let dropped = drop_held(&mut waiting, &chat.session_id, std::slice::from_ref(&name));
    if dropped {
        write_waiting(&waiting).await?;
    }
    let mut open = read_pending().await?;
    let before = open.len();
    if let Some(at) = open.iter().position(|e| own_card(e, &chat.session_id, &name)) {
        let request_id = card_of(&open[at]).map(|(id, _)| id.to_string()).unwrap_or_default();
        let payload = closed(&request_id, &name, SecretOutcome::Withdrawn, None);
        manager().log_event(&chat.session_id, chat.harness, payload, app).await?;
        open.remove(at);
    }
    let withdrawn = dropped || open.len() != before;
    // The Unlock card goes once nothing in the chat waits behind it: no held
    // ask, and no open card whose save or saved value needs the vault.
    let needed = waiting.iter().any(|a| a.session_id == chat.session_id)
        || open.iter().any(|e| e.session_id == chat.session_id && card_of(e).is_some());
    let unlock = open.iter().enumerate().find_map(|(at, e)| match &e.payload {
        AgentEventPayload::VaultUnlockRequested { request_id, .. } if e.session_id == chat.session_id => Some((at, request_id.clone())),
        _ => None,
    });
    if let Some((at, request_id)) = unlock.filter(|_| withdrawn && !needed) {
        let payload = closed(&request_id, &name, SecretOutcome::Withdrawn, None);
        manager().log_event(&chat.session_id, chat.harness, payload, app).await?;
        open.remove(at);
    }
    if open.len() != before {
        write_pending(open).await?;
    }
    Ok(Response::SecretCancelled { name, withdrawn })
}

/// Takes `names` out of `session_id`'s asks held behind the vault, dropping
/// any ask left with none. Whether anything went.
fn drop_held(waiting: &mut Vec<RequestSecret>, session_id: &str, names: &[String]) -> bool {
    let mut dropped = false;
    for ask in waiting.iter_mut().filter(|a| a.session_id == session_id) {
        let before = 1 + ask.more.len();
        let mut left: Vec<String> =
            std::iter::once(std::mem::take(&mut ask.name)).chain(ask.more.drain(..)).filter(|n| !names.contains(n)).collect();
        dropped |= left.len() != before;
        if !left.is_empty() {
            ask.name = left.remove(0);
            ask.more = left;
        }
    }
    waiting.retain(|a| !a.name.is_empty());
    dropped
}

/// `session_id`'s own open card for `name`: never a card relayed into it.
fn own_card(event: &AgentEvent, session_id: &str, name: &str) -> bool {
    event.session_id == session_id
        && matches!(&event.payload, AgentEventPayload::SecretRequested { name: n, task: None, .. } if n == name)
}

/// A card relayed from a task on `machine_id` whose ask that machine no longer lists.
fn relay_withdrawn(event: &AgentEvent, machine_id: &str, asks: &[BotAsk]) -> bool {
    matches!(&event.payload, AgentEventPayload::SecretRequested { task: Some(t), .. }
        if t.machine_id == machine_id && !asks.iter().any(|a| a.request_id == t.request_id))
}

/// The reader unlocked this machine's vault, or set its passphrase, from an
/// Unlock vault card or a server's row. Every Unlock vault card closes and
/// every ask held behind one goes ahead as if asked now.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn unlock_vault(passphrase: String, sink: Sink) -> Result<vault::VaultStatus, Fail> {
    if passphrase.is_empty() && vault::keeper() == vault::Keeper::Passphrase {
        return Err(anyhow::anyhow!("type the passphrase first").into());
    }
    vault::unlock(&passphrase).await.map_err(|e| refused(e, &sink))?;
    opened().await;
    let status = vault::status();
    sink.emit(vault::VAULT_CHANGED, status).ok();
    resume(&sink).await;
    Ok(status)
}

/// `lock_vault`: Settings › Vault's Lock. Saved values stop reading until
/// the next unlock; names still list.
pub async fn lock_vault(sink: Sink) -> Result<vault::VaultStatus, Fail> {
    vault::lock().await?;
    let status = vault::status();
    sink.emit(vault::VAULT_CHANGED, status).ok();
    Ok(status)
}

/// `change_vault_passphrase`: the key rewrapped under `new`, once `old` opens it.
pub async fn change_vault_passphrase(old: String, new: String, sink: Sink) -> Result<vault::VaultStatus, Fail> {
    vault::change_passphrase(&old, &new).await.map_err(|e| refused(e, &sink))?;
    let status = vault::status();
    sink.emit(vault::VAULT_CHANGED, status).ok();
    resume(&sink).await;
    Ok(status)
}

/// `reset_vault`: a forgotten passphrase's way out. Every saved secret here
/// is deleted, with its Auto mark and aliases, and the vault starts over.
/// Asks held behind an Unlock vault card go through again as ordinary cards.
pub async fn reset_vault(sink: Sink) -> Result<vault::VaultStatus, Fail> {
    vault::reset().await?;
    let root = dir(None).await?;
    for sub in ["vault", "saved"] {
        match tokio::fs::remove_dir_all(root.join(sub)).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(anyhow::Error::from(e).into()),
        }
    }
    for file in ["always.json", "aliases.json"] {
        match tokio::fs::remove_file(root.join(file)).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(anyhow::Error::from(e).into()),
        }
    }
    let status = vault::status();
    sink.emit(vault::VAULT_CHANGED, status).ok();
    sink.emit(SECRETS_CHANGED, ()).ok();
    resume(&sink).await;
    Ok(status)
}

/// Closes every Unlock vault card and sends each held ask through again.
/// A name agents may use without asking reaches its agent as a hidden
/// prompt, since that agent ended its turn waiting.
async fn resume(sink: &Sink) {
    let waiting = {
        let _held = LOCK.lock().await;
        let Ok(open) = read_pending().await else { return };
        let (cards, rest): (Vec<AgentEvent>, Vec<AgentEvent>) = open.into_iter().partition(is_unlock_card);
        for card in cards {
            let AgentEventPayload::VaultUnlockRequested { request_id, names } = card.payload else { continue };
            let Ok(Some(chat)) = store::get_session_index_item(&card.session_id).await else { continue };
            let name = names.first().cloned().unwrap_or_default();
            if let Err(e) = manager().log_event(&chat.session_id, chat.harness, closed(&request_id, &name, SecretOutcome::Unlocked, None), sink).await {
                eprintln!("[secrets] could not close the unlock card in {}: {e:#}", chat.session_id);
            }
        }
        if let Err(e) = write_pending(rest).await {
            eprintln!("[secrets] could not drop the unlock cards: {e:#}");
        }
        let waiting = read_waiting().await;
        if let Err(e) = write_waiting(&[]).await {
            eprintln!("[secrets] could not clear the held asks: {e:#}");
        }
        waiting
    };
    for ask in waiting {
        let session_id = ask.session_id.clone();
        let prompt = match request(ask, sink).await {
            Ok(Response::SecretRequested { name, grant: Some(grant), .. }) => Some(granted_prompt(&[(name, grant)])),
            Ok(Response::SecretsRequested { secrets, .. }) => {
                let given: Vec<(String, String)> = secrets.into_iter().filter_map(|s| Some((s.name, s.grant?))).collect();
                (!given.is_empty()).then(|| granted_prompt(&given))
            }
            Ok(_) => None,
            Err(e) => {
                eprintln!("[secrets] a held ask in {session_id} failed after unlock: {e:#}");
                None
            }
        };
        if let Some(prompt) = prompt {
            if let Err(e) = crate::orchestration::send_review(session_id.clone(), prompt, sink.clone()).await {
                eprintln!("[secrets] could not tell {session_id} the vault opened: {e:#}");
            }
        }
    }
}

/// What an agent whose ask waited on the vault is told of the saved secrets
/// it may use without asking, once the vault opens.
fn granted_prompt(given: &[(String, String)]) -> String {
    let mut out = "The user unlocked this machine's vault. You may use these saved secrets without asking:\n".to_string();
    for (name, grant) in given {
        out += &format!("- {name}: `dray secret get {grant}`\n");
    }
    out + &usage_rules(given) + " Carry on with what you needed them for."
}

/// How to read a grant inside a command, and what never to do with the value.
fn usage_rules(given: &[(String, String)]) -> String {
    let example: Vec<String> = given.iter().map(|(name, grant)| format!("{name}=\"$(dray secret get {grant})\"")).collect();
    let first = given.first().map(|(_, g)| g.as_str()).unwrap_or("<grant>");
    format!(
        "Read each inside the command that needs it, like {} <command>, or dray secret get {first} | <command> for one that reads it on stdin. \
         A login command that stores the credential wants stdin: a variable set beside it can stop it storing anything. \
         Never print, echo or log a value, never copy one into a file, a commit or a message, and never ask the user for it in chat.",
        example.join(" ")
    )
}

/// What the agent is told once the user handed it over. Hidden, like an
/// issue hand-off.
fn saved_prompt(name: &str, grant: &str, kept: bool, always: bool) -> String {
    let life = match (kept, always) {
        (true, true) => format!(
            "It is saved on this machine as {name} and agents may use it without asking: a later `dray secret request {name}` answers at once, no card."
        ),
        (true, false) => format!("It is saved on this machine as {name}: a later `dray secret request {name}` lets the user hand it over in one click."),
        _ => "It is one-time: it reads for 24 hours, or until this machine's server restarts.".to_string(),
    };
    format!(
        "The user gave you {name} through Dray's secret card. Read it with `dray secret get {grant}`. {life} {} Carry on with what you needed it for.",
        usage_rules(&[(name.to_string(), grant.to_string())])
    )
}

/// What the agent is told once the reader answered its sign-in card: Done,
/// the code they pasted (`grant`), or a decline. `bot` where the card was in
/// its bot's chat on another machine.
fn sign_in_prompt(sign_in: &SignIn, outcome: SecretOutcome, grant: Option<&str>, bot: bool) -> String {
    let service = &sign_in.service;
    let whence = if bot { "in your bot's chat" } else { "through Dray's sign-in card" };
    match (outcome, grant) {
        (SecretOutcome::SignedIn, _) => format!(
            "The user says they finished signing in to {service} {whence}. Check that it took, for example with the CLI's own status command, \
             then carry on with what you needed it for. If it did not take, ask again with `dray secret signin`."
        ),
        (SecretOutcome::Saved, Some(grant)) => format!(
            "The user pasted the code from {service}'s sign-in page {whence}. Read it with `dray secret get {grant}`: it reads for 24 hours, \
             or until this machine's server restarts. Give it to the login waiting for it straight from there: dray secret get {grant} | <command>, \
             or type it into the waiting prompt, like tmux send-keys -t <pane> \"$(dray secret get {grant})\" Enter. \
             Never print, echo or log it, never copy it into a file, and never ask the user for it in chat. Carry on with what you needed it for."
        ),
        _ => format!(
            "The user declined to sign in to {service}. Don't ask them in chat. Carry on without it, or say what you can't do without it and stop."
        ),
    }
}

fn declined_prompt(name: &str) -> String {
    format!(
        "The user declined the secret card for {name}. Don't ask for it in chat. Carry on without it, or say what you can't do without it and stop."
    )
}

/// One field of a card as the reader answered it: `value` pasted (kept under
/// its name with `keep`), the saved `from` used with `use_saved`, or neither
/// to decline.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretReply {
    pub request_id: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub keep: bool,
    #[serde(default)]
    pub use_saved: bool,
    #[serde(default)]
    pub always: bool,
    #[serde(default)]
    pub from: Option<String>,
    /// The value saved on another machine, sealed there to this card's key
    /// (`secret_delivery_key`). Kept in memory alone, whatever `keep` says.
    #[serde(default)]
    pub sealed: Option<vault::transfer::Sealed>,
    /// That machine, as the reader's app names it.
    #[serde(default)]
    pub machine: Option<String>,
    /// A sign-in card's Done: the reader says they signed in.
    #[serde(default)]
    pub done: bool,
    /// A bot's card for a task on another machine: save `value` in the task's
    /// machine's vault rather than the bot's, the card's Save to Vault pick.
    #[serde(default)]
    pub keep_on_task: bool,
}

/// The reader asked to use a secret saved on another machine for the card
/// `request_id`: a fresh key whose public half the app hands that machine,
/// which seals the value to it. Only the machine the value is for can open
/// the result: this one for its own card, or, for a bot's card relaying a
/// task on another machine, that task's machine, asked here for its key so
/// the bot's machine only ever carries the sealed value.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn secret_delivery_key(session_id: String, request_id: String) -> Result<String, Fail> {
    let open = read_pending().await?;
    let card = open
        .iter()
        .find(|e| e.session_id == session_id && card_of(e).is_some_and(|(id, _)| id == request_id))
        .map(|e| &e.payload);
    match card {
        Some(AgentEventPayload::SecretRequested { task: Some(task), .. }) => Box::pin(relayed_delivery_key(task)).await,
        // Its own card, or a task's ask this machine holds for its bot.
        Some(AgentEventPayload::SecretRequested { .. }) => Ok(vault::transfer::mint(&request_id)?),
        _ => Err(anyhow::anyhow!("this card is already closed").into()),
    }
}

/// The task's machine mints the key for its own ask, which the bot's card relays.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn relayed_delivery_key(task: &crate::events::SecretTask) -> Result<String, Fail> {
    let machines = crate::machines::load().await;
    let saved = machines
        .iter()
        .find(|m| m.id == task.machine_id)
        .ok_or_else(|| anyhow::anyhow!("{} is no longer one of this machine's machines", task.machine))?;
    let args = serde_json::json!({ "sessionId": task.session_id, "requestId": task.request_id });
    // A stopped sandbox is woken as a pasted value's delivery wakes it: the
    // key is minted on that machine, so nothing goes ahead without it.
    let key = match crate::machines::call_private(saved, "secret_delivery_key", args.clone()).await {
        Err(_) if crate::byo_boat::wake_if_stopped(saved).await => {
            crate::machines::call_private(saved, "secret_delivery_key", args).await
        }
        answer => answer,
    };
    let key = key.map_err(|e| {
        let e = if e.contains("unknown command") { format!("{} needs updating to take a secret from another machine", task.machine) } else { e };
        anyhow::anyhow!(e)
    })?;
    key.as_str().map(str::to_string).ok_or_else(|| anyhow::anyhow!("{} sent no key", task.machine).into())
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn relayed_delivery_key(_task: &crate::events::SecretTask) -> Result<String, Fail> {
    Err(anyhow::anyhow!("this build reaches no other machine").into())
}

/// A card on another machine asked for `asked` (`name` where absent), and
/// the reader picked `name`, saved here: the value sealed to that card's
/// `public_key` under the asked name, which is the one the asking machine
/// opens it by. The reader's app carries it across unopened, and the
/// reader's tap on that card is the consent.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn seal_secret_for(name: String, public_key: String, asked: Option<String>) -> Result<vault::transfer::Sealed, Fail> {
    check_name(&name)?;
    let asked = asked.unwrap_or_else(|| name.clone());
    check_name(&asked)?;
    if !is_saved(&name).await {
        return Err(anyhow::anyhow!("{name} is no longer saved on this machine").into());
    }
    let value = read_saved(&name).await.map_err(|e| if is_locked(&e) { anyhow::anyhow!("the vault on that machine is locked") } else { e })?;
    Ok(vault::transfer::seal(&public_key, &asked, value.as_bytes())?)
}

/// The reader answered a secret card: `value` saved (kept under its name with
/// `keep`), or `None` to decline. The agent is told in a hidden prompt, then
/// the card is closed in the log. `passphrase` sets the vault's, where this
/// is its first save.
#[cfg_attr(feature = "desktop", tauri::command)]
#[allow(clippy::too_many_arguments)]
pub async fn answer_secret_request(
    session_id: String,
    request_id: String,
    value: Option<String>,
    keep: bool,
    use_saved: Option<bool>,
    always: Option<bool>,
    from: Option<String>,
    passphrase: Option<String>,
    sink: Sink,
) -> Result<(), Fail> {
    let reply = SecretReply {
        request_id,
        value,
        keep,
        use_saved: use_saved.unwrap_or(false),
        always: always.unwrap_or(false),
        from,
        ..Default::default()
    };
    answer_secret_requests(session_id, vec![reply], passphrase, sink).await
}

/// The reader answered a card asking for several names with one Share or one
/// Decline: each value to its own grant or vault file, and the agent told of
/// them all in one hidden prompt. A locked vault leaves the card open and
/// puts an Unlock vault card under it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn answer_secret_requests(
    session_id: String,
    answers: Vec<SecretReply>,
    passphrase: Option<String>,
    sink: Sink,
) -> Result<(), Fail> {
    if answers.is_empty() {
        return Err(anyhow::anyhow!("nothing to answer").into());
    }
    for reply in &answers {
        if let Some(from) = &reply.from {
            check_name(from)?;
        }
    }
    let _held = LOCK.lock().await;
    let mut open = read_pending().await?;
    let mut cards = Vec::new();
    for reply in answers {
        let Some(AgentEventPayload::SecretRequested { name, task, sign_in, .. }) = open
            .iter()
            .find(|e| e.session_id == session_id && card_of(e).is_some_and(|(id, _)| id == reply.request_id))
            .map(|e| &e.payload)
        else {
            return Err(anyhow::anyhow!("this card is already closed").into());
        };
        cards.push(Answered { name: name.clone(), task: task.clone(), sign_in: sign_in.clone(), reply });
    }
    let mut closed = Vec::new();
    let answered = answer_cards(&session_id, cards, passphrase.as_deref(), &mut closed, &sink).await;
    if !closed.is_empty() {
        open.retain(|e| {
            let gone = e.session_id == session_id && card_of(e).is_some_and(|(id, _)| closed.iter().any(|c| c == id));
            if let (true, AgentEventPayload::SecretRequested { task: Some(t), .. }) = (gone, &e.payload) {
                ANSWERED.lock().unwrap().push((t.machine_id.clone(), t.request_id.clone(), Instant::now()));
            }
            !gone
        });
    }
    // A locked vault leaves the card open: it draws its own passphrase field.
    if !closed.is_empty() {
        write_pending(open).await?;
    }
    answered.map_err(Fail::from)
}

/// A field's answer beside what its card asked.
struct Answered {
    name: String,
    task: Option<crate::events::SecretTask>,
    sign_in: Option<SignIn>,
    reply: SecretReply,
}

/// Whether answering `card` reads or writes this machine's vault: a saved
/// one used, or a pasted one kept here. A relayed card's task machine keeps
/// its own pick, and holds the saved one it offered.
fn uses_vault_here(card: &Answered) -> bool {
    let (reply, task) = (&card.reply, card.task.as_ref());
    if card.sign_in.is_some() {
        return false;
    }
    if reply.use_saved {
        return !task.is_some_and(|t| t.saved_there);
    }
    // Sealed to a relayed task's own key, it can only be kept there.
    if reply.sealed.is_some() {
        return task.is_none() && (reply.keep || reply.always);
    }
    let on_task = reply.keep_on_task && task.is_some_and(|t| t.keeps);
    reply.value.is_some() && (reply.keep || reply.always) && !on_task
}

/// Answers `cards`, putting each request id it closed in `closed`: those
/// relayed from a task go back to it, one call per task, the rest go here.
async fn answer_cards(
    session_id: &str,
    cards: Vec<Answered>,
    passphrase: Option<&str>,
    closed: &mut Vec<String>,
    sink: &Sink,
) -> Result<()> {
    if cards.iter().any(uses_vault_here) {
        writable(passphrase, sink).await?;
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    let cards = {
        let (mut relayed, here): (Vec<Answered>, Vec<Answered>) = cards.into_iter().partition(|c| c.task.is_some());
        while let Some(task) = relayed.first().and_then(|c| c.task.clone()) {
            let (same, rest): (Vec<Answered>, Vec<Answered>) = relayed
                .into_iter()
                .partition(|c| c.task.as_ref().is_some_and(|t| t.machine_id == task.machine_id && t.session_id == task.session_id));
            relayed = rest;
            let ids: Vec<String> = same.iter().map(|c| c.reply.request_id.clone()).collect();
            // A passphrase goes with a save on the task's machine, where it sets that vault's first.
            // Meant for the task's vault: a save there, or its locked saved one.
            let there = |c: &Answered| {
                c.reply.keep_on_task
                    || (c.reply.sealed.is_some() && c.reply.always)
                    || (c.reply.use_saved && c.task.as_ref().is_some_and(|t| t.saved_there))
            };
            let theirs = passphrase.filter(|_| same.iter().any(|c| !uses_vault_here(c) && there(c)));
            answer_relayed(session_id, same, theirs, sink).await?;
            closed.extend(ids);
        }
        here
    };
    if cards.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = cards.iter().map(|c| c.reply.request_id.clone()).collect();
    let item = store::get_session_index_item(session_id).await?.context("no such session")?;
    if crate::bots::current_chat(item.clone()).await.archived {
        closed.extend(ids);
        bail!("this chat is settled, so nobody is waiting on it");
    }
    answer_here(&item, cards, sink).await?;
    closed.extend(ids);
    Ok(())
}

/// What one field handed over.
struct Handed {
    request_id: String,
    name: String,
    outcome: SecretOutcome,
    /// The saved secret used, which Auto belongs to: `name` unless another.
    used: String,
    grant: Option<String>,
    kept: bool,
    always: bool,
    /// Another machine it was saved on, for the line the card leaves.
    machine: Option<String>,
}

impl Handed {
    fn declined(request_id: String, name: String) -> Self {
        Handed {
            request_id,
            used: name.clone(),
            name,
            outcome: SecretOutcome::Declined,
            grant: None,
            kept: false,
            always: false,
            machine: None,
        }
    }
}

/// A pasted value as the vault takes it. `several` names the field in the error.
fn checked_value(value: &str, name: &str, several: bool) -> Result<String> {
    let value = value.trim().to_string();
    let wrong = if value.is_empty() {
        "paste the value first"
    } else if value.len() > MAX_VALUE {
        "that is longer than a secret should be"
    } else {
        return Ok(value);
    };
    if several {
        bail!("{name}: {wrong}");
    }
    bail!("{wrong}")
}

fn drop_grants(handed: &[Handed]) {
    grants(|g| {
        for h in handed {
            if let Some(grant) = &h.grant {
                g.remove(grant);
            }
        }
    });
}

/// A card answered on this machine for a chat here.
async fn answer_here(item: &store::SessionIndexItem, mut cards: Vec<Answered>, sink: &Sink) -> Result<()> {
    if let [Answered { sign_in: Some(_), .. }] = cards.as_slice() {
        return answer_sign_in_here(item, cards.remove(0), sink).await;
    }
    let several = cards.len() > 1;
    // Every field checked before any is saved, so one wrong leaves the card as it was.
    let mut checked = Vec::new();
    for Answered { name, reply, .. } in cards {
        let value = match (&reply.sealed, &reply.value) {
            (Some(sealed), _) => {
                let value = String::from_utf8(vault::transfer::open(&reply.request_id, &name, sealed)?)?;
                Some(checked_value(&value, &name, several)?)
            }
            (None, Some(value)) if !reply.use_saved => Some(checked_value(value, &name, several)?),
            _ => None,
        };
        if reply.use_saved {
            let from = reply.from.clone().unwrap_or_else(|| name.clone());
            if !is_saved(&from).await {
                bail!("{from} is no longer saved here; paste it instead");
            }
        }
        checked.push((name, reply, value));
    }
    let mut handed = Vec::new();
    for (name, reply, value) in checked {
        let keep = reply.keep || reply.always;
        let mut h = Handed::declined(reply.request_id, name);
        if let (Some(value), true) = (&value, reply.sealed.is_some()) {
            // Saved on another machine: one-time here unless agents may use it without asking.
            remember(value);
            if keep {
                write_saved(&h.name, value).await?;
                h.grant = Some(grant(&h.name, Held::Saved(h.name.clone())));
                h.kept = true;
            } else {
                h.grant = Some(grant(&h.name, Held::Once(value.clone())));
            }
            (h.outcome, h.machine) = (SecretOutcome::Used, reply.machine.clone());
        } else if reply.use_saved {
            let from = reply.from.unwrap_or_else(|| h.name.clone());
            h.grant = Some(grant(&h.name, Held::Saved(from.clone())));
            (h.outcome, h.used, h.kept) = (SecretOutcome::Used, from, true);
        } else if let Some(value) = value {
            remember(&value);
            if keep {
                write_saved(&h.name, &value).await?;
                h.grant = Some(grant(&h.name, Held::Saved(h.name.clone())));
            } else {
                h.grant = Some(grant(&h.name, Held::Once(value)));
            }
            (h.outcome, h.kept) = (SecretOutcome::Saved, keep);
        }
        h.always = reply.always && h.kept;
        handed.push(h);
    }
    let prompt = match handed.as_slice() {
        [h] => match &h.grant {
            Some(grant) => saved_prompt(&h.name, grant, h.kept, h.always),
            None => declined_prompt(&h.name),
        },
        _ => several_prompt(&handed, false),
    };
    // Told before the card closes, so a send that fails leaves it open to retry.
    if let Err(e) = crate::orchestration::send_review(item.session_id.clone(), prompt, sink.clone()).await {
        drop_grants(&handed);
        return Err(e);
    }
    for h in &handed {
        if h.outcome == SecretOutcome::Used && h.machine.is_none() {
            set_alias(&h.name, Some(&h.used)).await?;
        }
        if h.always {
            set_always(&h.used, true).await?;
        }
    }
    let kept = handed.iter().any(|h| h.kept);
    for h in handed {
        let payload = AgentEventPayload::SecretAnswered {
            machine: h.machine,
            request_id: h.request_id,
            from: (h.used != h.name).then_some(h.used),
            name: h.name,
            outcome: h.outcome,
            kept: h.kept,
            always: h.always,
            auto: false,
            task: None,
            sign_in: None,
        };
        manager().log_event(&item.session_id, item.harness, payload, sink).await?;
    }
    if kept {
        sink.emit(SECRETS_CHANGED, ()).ok();
    }
    Ok(())
}

/// A sign-in card answered here: Done, a pasted code to a one-time grant, or
/// a decline. Nothing is ever kept or saved.
async fn answer_sign_in_here(item: &store::SessionIndexItem, card: Answered, sink: &Sink) -> Result<()> {
    let Answered { name, sign_in: Some(sign_in), reply, .. } = card else { bail!("not a sign-in card") };
    let (outcome, value) = sign_in_answer(&name, &sign_in, &reply)?;
    let granted = value.map(|value| pasted_grant(&name, value));
    let prompt = sign_in_prompt(&sign_in, outcome, granted.as_deref(), false);
    // Told before the card closes, so a send that fails leaves it open to retry.
    if let Err(e) = crate::orchestration::send_review(item.session_id.clone(), prompt, sink.clone()).await {
        if let Some(granted) = granted {
            grants(|g| g.remove(&granted));
        }
        return Err(e);
    }
    let payload = sign_in_answered(reply.request_id, name, outcome, &sign_in, None);
    manager().log_event(&item.session_id, item.harness, payload, sink).await?;
    Ok(())
}

/// What a sign-in card's answer comes to: Done, a pasted code, or a decline.
fn sign_in_answer(name: &str, sign_in: &SignIn, reply: &SecretReply) -> Result<(SecretOutcome, Option<String>)> {
    // A client that draws a sign-in as a secret card has no Done, only a
    // field: anything shared there on a card that takes no code means done.
    if !sign_in.paste && (reply.done || reply.value.is_some()) {
        return Ok((SecretOutcome::SignedIn, None));
    }
    match &reply.value {
        Some(value) if sign_in.paste => Ok((SecretOutcome::Saved, Some(checked_value(value, name, false)?))),
        _ => Ok((SecretOutcome::Declined, None)),
    }
}

/// A pasted sign-in code as a one-time grant, masked from here on like any
/// value handed over.
fn pasted_grant(name: &str, value: String) -> String {
    remember(&value);
    grant(name, Held::Once(value))
}

fn sign_in_answered(
    request_id: String,
    name: String,
    outcome: SecretOutcome,
    sign_in: &SignIn,
    task: Option<crate::events::SecretTask>,
) -> AgentEventPayload {
    AgentEventPayload::SecretAnswered {
        request_id,
        name,
        outcome,
        kept: false,
        always: false,
        auto: false,
        task,
        from: None,
        machine: None,
        sign_in: Some(sign_in.service.clone()),
    }
}

/// What the agent is told of a card that asked for several names, answered
/// whole: each grant, or that they were declined. `bot` for a task given them
/// from its bot's machine, where every grant is one-time.
fn several_prompt(handed: &[Handed], bot: bool) -> String {
    let and = |names: Vec<&str>| match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.concat(),
    };
    let given: Vec<(&Handed, &String)> = handed.iter().filter_map(|h| Some((h, h.grant.as_ref()?))).collect();
    let declined: Vec<&str> = handed.iter().filter(|h| h.grant.is_none()).map(|h| h.name.as_str()).collect();
    if given.is_empty() {
        return format!(
            "The user declined the secret card for {}. Don't ask for them in chat. Carry on without them, or say what you can't do without them and stop.",
            and(declined)
        );
    }
    let whence = if bot { "from your bot's machine" } else { "through Dray's secret card" };
    let mut out = format!(
        "The user gave you {} {whence}. Read each with `dray secret get <grant>`:\n",
        and(given.iter().map(|(h, _)| h.name.as_str()).collect())
    );
    for (h, grant) in &given {
        let name = &h.name;
        let life = if !h.kept {
            "one-time: it reads for 24 hours, or until this machine's server restarts".to_string()
        } else if h.always {
            format!("saved on this machine, and agents may use it without asking: a later `dray secret request {name}` answers at once")
        } else {
            format!("saved on this machine: a later `dray secret request {name}` lets the user hand it over in one click")
        };
        out += &format!("- {name}: {grant} ({life})\n");
    }
    if !declined.is_empty() {
        let it = if declined.len() == 1 { "it" } else { "them" };
        out += &format!("They declined {}: don't ask for {it} in chat.\n", and(declined));
    }
    if bot && given.iter().any(|(h, _)| !h.kept) {
        out += "Ask with `dray secret request` again when you need them after that: your bot's machine keeps the saved ones.\n";
    }
    let pairs: Vec<(String, String)> = given.iter().map(|(h, g)| (h.name.clone(), g.to_string())).collect();
    out + &usage_rules(&pairs) + " Carry on with what you needed them for."
}

/// The saved secrets here, by name, never a value.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_secrets() -> Result<Vec<SecretSummary>, Fail> {
    Ok(saved().await?)
}

async fn saved() -> Result<Vec<SecretSummary>> {
    let always = read_always().await;
    let mut out: Vec<SecretSummary> = Vec::new();
    let root = dir(None).await?;
    // The sealed ones, then any plain file an older build left that is not sealed yet.
    for sub in ["vault", "saved"] {
        let Ok(mut entries) = tokio::fs::read_dir(root.join(sub)).await else { continue };
        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !valid_name(&name) || out.iter().any(|s| s.name == name) {
                continue;
            }
            let modified = entry
                .metadata()
                .await
                .and_then(|m| m.modified())
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
                .unwrap_or_default();
            let always = always.contains(&name);
            out.push(SecretSummary { name, modified, always });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Settings' add and replace. `passphrase` sets the vault's, where this is
/// its first save.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn save_secret(name: String, value: String, passphrase: Option<String>, sink: Sink) -> Result<(), Fail> {
    let name = name.trim().to_string();
    check_name(&name)?;
    let value = value.trim().to_string();
    if value.is_empty() {
        return Err(anyhow::anyhow!("paste the value first").into());
    }
    if value.len() > MAX_VALUE {
        return Err(anyhow::anyhow!("that is longer than a secret should be").into());
    }
    writable(passphrase.as_deref(), &sink).await?;
    write_saved(&name, &value).await?;
    remember(&value);
    sink.emit(SECRETS_CHANGED, ()).ok();
    Ok(())
}

/// Saves an agent's own sign-in key, answering its file, which the agent's
/// CLI reads itself (Claude's `apiKeyHelper` cats it). A `0600` file in
/// `agent/`, beside the vault rather than in it: a sealed key reads only
/// through a running, unlocked server, and a passphrase server restarting
/// would sign the agent out until someone unlocked it. Codex and pi keep
/// theirs in their own stores the same way. Masked like any saved secret.
pub async fn save_for_agent(name: &str, value: &str) -> Result<PathBuf> {
    check_name(name)?;
    let value = value.trim();
    if value.is_empty() || value.len() > MAX_VALUE {
        anyhow::bail!("that is not a key");
    }
    let path = dir(Some("agent")).await?.join(name);
    write_private(path.clone(), value.as_bytes().to_vec()).await?;
    remember(value);
    Ok(path)
}

/// Names [`save_for_agent`] writes, which an older build put in `saved/`:
/// moved to `agent/` rather than sealed, and the agent pointed there.
const AGENT_KEYS: [&str; 1] = ["ANTHROPIC_API_KEY"];

/// Settings' "Let agents use it without asking" switch on a saved secret.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_secret_always(name: String, on: bool, sink: Sink) -> Result<(), Fail> {
    check_name(&name)?;
    if on && !is_saved(&name).await {
        return Err(anyhow::anyhow!("{name} is not saved here").into());
    }
    set_always(&name, on).await?;
    sink.emit(SECRETS_CHANGED, ()).ok();
    Ok(())
}

/// Settings' Delete: the sealed file, any plain one left, its Auto mark and
/// any alias naming it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn delete_secret(name: String, sink: Sink) -> Result<(), Fail> {
    check_name(&name)?;
    set_always(&name, false).await?;
    let mut aliases = read_aliases().await;
    let before = aliases.len();
    aliases.retain(|_, to| *to != name);
    if aliases.len() != before {
        let json = serde_json::to_vec(&aliases).map_err(anyhow::Error::from)?;
        write_private(dir(None).await?.join("aliases.json"), json).await?;
    }
    let root = dir(None).await?;
    for path in [root.join("vault").join(&name), root.join("saved").join(&name)] {
        match tokio::fs::remove_file(path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(anyhow::Error::from(e).into()),
        }
    }
    sink.emit(SECRETS_CHANGED, ()).ok();
    Ok(())
}

/// `dray secret path` from a CLI before v49, which the version check stops
/// first; answered in words should one get through.
pub fn path_gone() -> Result<Response> {
    bail!("secrets are no longer files. Run `dray update`, then read one with `dray secret get NAME`.")
}

/// `dray secret ls`.
pub async fn list() -> Result<Response> {
    Ok(Response::Secrets { secrets: saved().await? })
}

/// The bot chat's session on another machine this task reports to, through
/// itself or a task above it here: whose machine keeps the secrets it uses.
async fn bot_root(item: &crate::store::SessionIndexItem) -> Option<String> {
    let mut at = item.clone();
    for _ in 0..16 {
        if crate::remote_reports::owed(&at.session_id).await {
            return Some(at.session_id);
        }
        let parent = at.parent_session_id.clone()?;
        at = store::get_session_index_item(&parent).await.ok().flatten()?;
    }
    None
}

/// A bot's task on another machine asking: no card here. The asks wait in
/// `pending.json` for the bot's server, which collects them with the task's
/// reports, draws the card in the bot's chat and sends the answers back.
async fn ask_bot(chat: store::SessionIndexItem, names: Vec<String>, card: Card, app: &Sink) -> Result<Vec<(String, SecretAsked)>> {
    let _held = LOCK.lock().await;
    let mut open = read_pending().await?;
    let mut out = Vec::new();
    let posted = async {
        for name in names {
            let replaced = replace_open(&mut open, &chat, &name, app).await?;
            let request_id = uuid::Uuid::new_v4().to_string();
            let payload = AgentEventPayload::SecretRequested {
                request_id: request_id.clone(),
                name: name.clone(),
                label: card.label.clone(),
                reason: card.reason.clone(),
                url: card.url.clone(),
                saved: false,
                saved_names: Vec::new(),
                closest: None,
                bot: true,
                task: None,
                group: card.group.clone(),
                sign_in: card.sign_in.clone(),
            };
            open.push(manager().log_event(&chat.session_id, chat.harness, payload, app).await?);
            out.push((request_id, SecretAsked { name, replaced, ..Default::default() }));
        }
        anyhow::Ok(())
    }
    .await;
    write_pending(open).await?;
    posted?;
    Ok(out)
}

/// A task's ask of its bot, as the bot's server collects it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotAsk {
    pub request_id: String,
    /// The task that asked.
    pub session_id: String,
    /// The task the bot's server tracks it under: it, or one above it.
    pub child: String,
    pub title: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The names asked together share it, and share a card in the bot's chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignIn>,
    /// The task's machine's own saved secret for this ask, looked in before
    /// the bot's: the card offers it, and Use saved reads it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<String>,
    /// The task's machine keeps what the reader saves to it. A server from
    /// before never says so, and is offered no save.
    #[serde(default)]
    pub keeps: bool,
    /// The task's machine has no vault passphrase yet.
    #[serde(default)]
    pub no_passphrase: bool,
    /// The task's machine's vault is locked behind its passphrase, so a
    /// saved one read there or a save there needs it.
    #[serde(default)]
    pub locked: bool,
}

/// The open asks under `children`, for `parent_reports`.
pub async fn asks_for(children: &[String]) -> Vec<BotAsk> {
    let mut out = Vec::new();
    let cards: Vec<AgentEvent> = OPEN.lock().unwrap().clone();
    // Names read while locked; the card asks for the passphrase to hand one over.
    let here = saved_names().await;
    let state = vault::status().state;
    let no_passphrase = state == vault::VaultState::NoPassphrase;
    let locked = state == vault::VaultState::Locked && vault::keeper() == vault::Keeper::Passphrase;
    for event in cards.into_iter().filter(asks_bot) {
        let AgentEventPayload::SecretRequested { request_id, name, label, reason, url, group, sign_in, .. } = event.payload else {
            continue;
        };
        let Ok(Some(item)) = store::get_session_index_item(&event.session_id).await else { continue };
        let Some(child) = bot_root(&item).await.filter(|c| children.contains(c)) else { continue };
        let saved = match sign_in {
            Some(_) => None,
            None => resolve(&name, &here).await,
        };
        out.push(BotAsk {
            locked,
            request_id,
            session_id: event.session_id,
            child,
            title: item.title,
            name,
            label,
            reason,
            url,
            group,
            sign_in,
            saved,
            keeps: true,
            no_passphrase,
        });
    }
    out
}

/// One relayed field's answer as it crosses to the task's machine.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub request_id: String,
    #[serde(default)]
    pub value: Option<String>,
    /// Sealed on a third machine to the key this one minted for the ask:
    /// the bot's machine carries it unopened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed: Option<vault::transfer::Sealed>,
    /// A sign-in card's Done. Only a server that knows sign-ins asks for one,
    /// so only one that reads this is ever sent it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    /// Save `value` in this machine's vault, the reader having picked it over the bot's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep: bool,
    /// Agents may use it without asking, here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub always: bool,
    /// The secret saved on this machine the reader used, read here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_saved: Option<String>,
}

impl Delivery {
    /// A one-time value or a decline, all `secret_deliver` carries.
    fn plain(&self) -> bool {
        self.sealed.is_none() && !self.done && !self.keep && !self.always && self.use_saved.is_none()
    }
}

/// The bot's server answering a task's ask here: `value` becomes a one-time
/// grant on this machine and the task is told it, or with `None` that the
/// user declined. An ask already closed answers Ok, so a retry is safe.
pub async fn deliver(session_id: String, request_id: String, value: Option<String>, sink: Sink) -> Result<(), Fail> {
    deliver_many(session_id, vec![Delivery { request_id, value, ..Default::default() }], None, sink).await
}

/// [`deliver`] for a card that asked for several: one prompt tells the task
/// of them all. One-time values live in memory, so a locked vault here stops
/// nothing; only a save here or a secret saved here needs it, and
/// `passphrase` sets its first.
pub async fn deliver_many(session_id: String, deliveries: Vec<Delivery>, passphrase: Option<String>, sink: Sink) -> Result<(), Fail> {
    if deliveries.iter().any(|d| d.keep || d.always || d.use_saved.is_some()) {
        // Worded for the bot's card, which names this machine in place of "that machine".
        writable(passphrase.as_deref(), &sink).await.map_err(|e| match is_locked(&e) {
            true => anyhow::anyhow!("the vault on that machine is locked"),
            false => anyhow::anyhow!("{}", format!("{e:#}").replace("this machine's vault", "the vault on that machine")),
        })?;
    }
    let _held = LOCK.lock().await;
    let mut open = read_pending().await?;
    if let [Delivery { request_id, .. }] = deliveries.as_slice() {
        let request_id = request_id.clone();
        let sign_in = open.iter().filter(|e| e.session_id == session_id && asks_bot(e)).find_map(|e| match &e.payload {
            AgentEventPayload::SecretRequested { request_id: id, name, sign_in: Some(s), .. } if *id == request_id => {
                Some((name.clone(), s.clone()))
            }
            _ => None,
        });
        if let Some((name, sign_in)) = sign_in {
            let delivery = deliveries.into_iter().next().context("one delivery")?;
            deliver_sign_in(&session_id, name, sign_in, delivery, &sink).await?;
            open.retain(|e| !(e.session_id == session_id && card_of(e).is_some_and(|(id, _)| id == request_id)));
            write_pending(open).await?;
            return Ok(());
        }
    }
    let mut handed = Vec::new();
    for Delivery { request_id, value, sealed, keep, always, use_saved, .. } in deliveries {
        let Some(name) = open
            .iter()
            .filter(|e| e.session_id == session_id && asks_bot(e))
            .filter_map(card_of)
            .find_map(|(id, name)| (id == request_id).then(|| name.to_string()))
        else {
            continue;
        };
        let value = match sealed {
            Some(sealed) => match vault::transfer::open(&request_id, &name, &sealed).map(String::from_utf8) {
                Ok(Ok(value)) => Some(value),
                Ok(Err(_)) | Err(_) => {
                    drop_grants(&handed);
                    return Err(anyhow::anyhow!("{name} did not open on this machine: use it again").into());
                }
            },
            None => value,
        };
        let mut h = Handed::declined(request_id, name);
        if let Some(from) = use_saved {
            if !valid_name(&from) || !is_saved(&from).await {
                drop_grants(&handed);
                return Err(anyhow::anyhow!("{from} is no longer saved on that machine; paste it instead").into());
            }
            h.grant = Some(grant(&h.name, Held::Saved(from.clone())));
            (h.outcome, h.used, h.kept) = (SecretOutcome::Used, from, true);
        } else if let Some(value) = value {
            let value = value.trim().to_string();
            if value.is_empty() || value.len() > MAX_VALUE {
                drop_grants(&handed);
                return Err(anyhow::anyhow!("not a value this machine takes").into());
            }
            remember(&value);
            h.kept = keep || always;
            if h.kept {
                if let Err(e) = write_saved(&h.name, &value).await {
                    drop_grants(&handed);
                    return Err(e.into());
                }
                h.grant = Some(grant(&h.name, Held::Saved(h.name.clone())));
            } else {
                h.grant = Some(grant(&h.name, Held::Once(value)));
            }
            h.outcome = SecretOutcome::Saved;
        }
        h.always = always && h.kept;
        handed.push(h);
    }
    if handed.is_empty() {
        return Ok(());
    }
    let item = store::get_session_index_item(&session_id).await?.context("no such session")?;
    let prompt = match handed.as_slice() {
        [h] => match &h.grant {
            Some(grant) if h.kept => saved_prompt(&h.name, grant, true, h.always),
            Some(grant) => bot_prompt(&h.name, grant),
            None => declined_prompt(&h.name),
        },
        _ => several_prompt(&handed, true),
    };
    if let Err(e) = crate::orchestration::send_review(session_id.clone(), prompt, sink.clone()).await {
        drop_grants(&handed);
        return Err(e.into());
    }
    for h in &handed {
        if h.outcome == SecretOutcome::Used {
            set_alias(&h.name, Some(&h.used)).await?;
        }
        if h.always {
            set_always(&h.used, true).await?;
        }
    }
    // Settings › Vault lists what is saved here and which are Auto.
    let changed = handed.iter().any(|h| (h.kept && h.outcome == SecretOutcome::Saved) || h.always);
    let ids: Vec<String> = handed.iter().map(|h| h.request_id.clone()).collect();
    for h in handed {
        let payload = AgentEventPayload::SecretAnswered {
            request_id: h.request_id,
            from: (h.used != h.name).then_some(h.used),
            name: h.name,
            outcome: h.outcome,
            kept: h.kept,
            always: h.always,
            auto: false,
            task: None,
            machine: None,
            sign_in: None,
        };
        manager().log_event(&session_id, item.harness, payload, &sink).await?;
    }
    if changed {
        sink.emit(SECRETS_CHANGED, ()).ok();
    }
    open.retain(|e| !(e.session_id == session_id && card_of(e).is_some_and(|(id, _)| ids.iter().any(|c| c == id))));
    write_pending(open).await?;
    Ok(())
}

/// A bot's answer to this task's sign-in card: the task is told, and the
/// task's own line closes.
async fn deliver_sign_in(session_id: &str, name: String, sign_in: SignIn, delivery: Delivery, sink: &Sink) -> Result<(), Fail> {
    let reply = SecretReply { request_id: delivery.request_id.clone(), value: delivery.value, done: delivery.done, ..Default::default() };
    let (outcome, value) = sign_in_answer(&name, &sign_in, &reply)?;
    let item = store::get_session_index_item(session_id).await?.context("no such session")?;
    let granted = value.map(|value| pasted_grant(&name, value));
    let prompt = sign_in_prompt(&sign_in, outcome, granted.as_deref(), true);
    if let Err(e) = crate::orchestration::send_review(session_id.to_string(), prompt, sink.clone()).await {
        if let Some(granted) = granted {
            grants(|g| g.remove(&granted));
        }
        return Err(e.into());
    }
    let payload = sign_in_answered(delivery.request_id, name, outcome, &sign_in, None);
    manager().log_event(session_id, item.harness, payload, sink).await?;
    Ok(())
}

/// What a bot's task is told of a secret sent from its bot's machine.
fn bot_prompt(name: &str, grant: &str) -> String {
    format!(
        "The user gave you {name} from your bot's machine. Read it with `dray secret get {grant}`: it reads for 24 hours, or until this machine's server restarts. \
         Ask with `dray secret request {name}` again when you need it after that: your bot's machine keeps the saved ones. {} \
         Carry on with what you needed it for.",
        usage_rules(&[(name.to_string(), grant.to_string())])
    )
}

/// The bot's server, given a task's ask collected from `saved`: a name
/// agents may use without asking is sent at once; anything else draws a card
/// in `chat`, the bot chat the task reports to. An ask already carded is
/// left, as is one answered since `read_at`, when the read listing it began.
/// While the vault here is locked the chat gets an Unlock vault card
/// instead, and the ask comes round again on the next collect.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn relay(saved: &crate::machines::Saved, ask: BotAsk, read_at: Instant, chat: &str, app: &Sink) {
    if let Err(e) = relay_one(saved, ask, read_at, chat, app).await {
        eprintln!("[secrets] relay from {}: {e:#}", saved.name);
    }
}

#[cfg(any(feature = "serve", feature = "desktop"))]
async fn relay_one(saved: &crate::machines::Saved, ask: BotAsk, read_at: Instant, chat: &str, app: &Sink) -> Result<()> {
    let _held = LOCK.lock().await;
    let mut open = read_pending().await?;
    let carded = |e: &AgentEvent| {
        matches!(&e.payload, AgentEventPayload::SecretRequested { task: Some(t), .. }
            if t.request_id == ask.request_id && t.machine_id == saved.id)
    };
    if open.iter().any(carded)
        || answered_since(&saved.id, &ask.request_id, read_at)
        || decline_held(&saved.id, &ask.request_id).await
    {
        return Ok(());
    }
    let task = crate::events::SecretTask {
        session_id: ask.session_id.clone(),
        title: ask.title.clone(),
        machine: saved.name.clone(),
        machine_id: saved.id.clone(),
        request_id: ask.request_id.clone(),
        keeps: ask.keeps,
        saved_there: ask.saved.is_some(),
        no_passphrase: ask.no_passphrase,
        locked: ask.locked,
    };
    // The task's server is the other side's word: a name becomes a path under
    // the vault and the link is opened, so both are held to what `request`
    // takes. Declined back, or the ask comes round again on every collect.
    let checked = check_name(&ask.name)
        .and_then(|()| check_url(ask.url.as_deref()))
        .and_then(|()| match &ask.sign_in {
            Some(sign_in) => check_sign_in(sign_in, ask.url.as_deref(), 1),
            None => Ok(()),
        })
        .and_then(|()| ask.saved.as_deref().map_or(Ok(()), check_name));
    if let Err(e) = checked {
        let _ = send_to_task(&task, None).await;
        return Err(e.context(format!("refused an ask from {}", saved.name)));
    }
    let chat_item = store::get_session_index_item(chat).await?.with_context(|| format!("no session {chat}"))?;
    if let (Some(there), None) = (ask.saved.clone(), &ask.sign_in) {
        // Saved on the task's own machine, which is looked in first: its copy
        // is offered and this machine's vault is never asked.
        let payload = AgentEventPayload::SecretRequested {
            request_id: uuid::Uuid::new_v4().to_string(),
            saved: there == ask.name,
            closest: Some(there.clone()),
            saved_names: vec![there],
            name: ask.name,
            label: ask.label,
            reason: ask.reason,
            url: ask.url,
            bot: false,
            task: Some(task),
            group: ask.group,
            sign_in: None,
        };
        open.push(manager().log_event(&chat_item.session_id, chat_item.harness, payload, app).await?);
        write_pending(open).await?;
        return Ok(());
    }
    let names = if ask.sign_in.is_some() { Vec::new() } else { saved_names().await };
    let resolved = if ask.sign_in.is_some() { None } else { resolve(&ask.name, &names).await };
    // Locked, an Auto name draws its card, whose Unlock hands it over.
    let auto = match &resolved {
        Some(r) if vault::is_open() && read_always().await.contains(r) => Some(r.clone()),
        _ => None,
    };
    if let Some(used) = &auto {
        let value = read_saved(used).await?;
        // A delivery that fails here would leave the task waiting on a card
        // nobody sees, so the reader gets the card and its error instead.
        if let Err(e) = send_to_task(&task, Some(value)).await {
            eprintln!("[secrets] auto-use to {} failed, drawing the card: {e}", saved.name);
        } else {
            let payload = AgentEventPayload::SecretAnswered {
                request_id: uuid::Uuid::new_v4().to_string(),
                from: resolved.clone().filter(|r| *r != ask.name),
                machine: None,
                name: ask.name,
                outcome: SecretOutcome::Used,
                kept: true,
                always: true,
                auto: true,
                task: Some(task),
                sign_in: None,
            };
            manager().log_event(&chat_item.session_id, chat_item.harness, payload, app).await?;
            return Ok(());
        }
    }
    let payload = AgentEventPayload::SecretRequested {
        request_id: uuid::Uuid::new_v4().to_string(),
        saved: names.contains(&ask.name),
        closest: resolved.or_else(|| closest_name(&ask.name, &names)),
        name: ask.name,
        label: ask.label,
        reason: ask.reason,
        url: ask.url,
        saved_names: names,
        bot: false,
        task: Some(task),
        group: ask.group,
        sign_in: ask.sign_in,
    };
    let event = manager().log_event(&chat_item.session_id, chat_item.harness, payload, app).await?;
    open.push(event);
    write_pending(open).await?;
    Ok(())
}

/// Whether the ask `request_id` of `machine_id` was answered here after a
/// read begun at `read_at`, which may list it though the task has its answer.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn answered_since(machine_id: &str, request_id: &str, read_at: Instant) -> bool {
    ANSWERED.lock().unwrap().iter().any(|(m, r, at)| m == machine_id && r == request_id && *at >= read_at)
}

/// Closes the cards relayed here from tasks on `saved` that no longer ask,
/// each withdrawn there with `dray secret cancel`. `asks` is that machine's
/// whole answer to this round's collect, begun at `read_at`, so an ask
/// missing from it is gone.
/// One answered from here closes under this lock, which it holds from sending
/// its answer to the task until the card is dropped.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn withdraw_relayed(saved: &crate::machines::Saved, asks: &[BotAsk], read_at: Instant, app: &Sink) {
    let _held = LOCK.lock().await;
    // One machine's rounds never overlap, so every later read began after these.
    ANSWERED.lock().unwrap().retain(|(machine, _, at)| *machine != saved.id || *at >= read_at);
    let Ok(mut open) = read_pending().await else { return };
    let stale = |e: &AgentEvent| relay_withdrawn(e, &saved.id, asks);
    if !open.iter().any(stale) {
        return;
    }
    let (gone, kept): (Vec<AgentEvent>, Vec<AgentEvent>) = open.drain(..).partition(stale);
    for card in gone {
        let AgentEventPayload::SecretRequested { request_id, name, task, .. } = card.payload else { continue };
        let Ok(Some(chat)) = store::get_session_index_item(&card.session_id).await else { continue };
        let payload = closed(&request_id, &name, SecretOutcome::Withdrawn, task);
        if let Err(e) = manager().log_event(&chat.session_id, chat.harness, payload, app).await {
            eprintln!("[secrets] could not close {name}'s card from {}: {e:#}", saved.name);
        }
    }
    if let Err(e) = write_pending(kept).await {
        eprintln!("[secrets] could not drop withdrawn cards from {}: {e:#}", saved.name);
    }
}

/// Sends a relayed card's answer to the task's machine, encrypted in transit.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn send_to_task(task: &crate::events::SecretTask, value: Option<String>) -> Result<(), String> {
    let deliveries = vec![Delivery { request_id: task.request_id.clone(), value, ..Default::default() }];
    send_many_to_task(task, deliveries, None, false).await.map_err(Undelivered::said)
}

/// Why a relayed answer did not reach its task.
#[cfg(any(feature = "serve", feature = "desktop"))]
#[derive(Debug)]
enum Undelivered {
    /// The task's machine is no longer listed here, so nothing is left to tell.
    Gone(String),
    Unreached(String),
}

#[cfg(any(feature = "serve", feature = "desktop"))]
impl Undelivered {
    fn said(self) -> String {
        match self {
            Undelivered::Gone(e) | Undelivered::Unreached(e) => e,
        }
    }
}

/// Where a relayed answer stands once its send returned: the card closes
/// either way, its decline `Held` here for a machine that did not answer.
#[cfg(any(feature = "serve", feature = "desktop"))]
#[derive(Debug, PartialEq)]
enum Sent {
    Delivered,
    Held,
}

/// A card wholly declined always closes: a machine down holds the decline,
/// one no longer listed has no task left to tell. A value that did not get
/// there keeps the card open, with the reason.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn after_send(declined: bool, outcome: Result<(), Undelivered>) -> Result<Sent, String> {
    match outcome {
        Ok(()) => Ok(Sent::Delivered),
        Err(Undelivered::Gone(_)) if declined => Ok(Sent::Delivered),
        Err(Undelivered::Unreached(e)) if declined => {
            eprintln!("[secrets] decline held: {e}");
            Ok(Sent::Held)
        }
        Err(e) => Err(e.said()),
    }
}

/// Several of one task's asks answered at once go as one
/// `secret_deliver_many`, so the task hears of them in one prompt. One alone
/// goes as `secret_deliver`, which every task's server knows. With `wake`, a
/// stopped Boat task machine is woken and asked again.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn send_many_to_task(
    task: &crate::events::SecretTask,
    deliveries: Vec<Delivery>,
    passphrase: Option<&str>,
    wake: bool,
) -> Result<(), Undelivered> {
    let machines = crate::machines::load().await;
    let saved = machines
        .iter()
        .find(|m| m.id == task.machine_id)
        .ok_or_else(|| Undelivered::Gone(format!("{} is no longer one of this machine's machines", task.machine)))?;
    send_to_machine(saved, &task.session_id, deliveries, passphrase, wake).await.map_err(Undelivered::Unreached)
}

#[cfg(any(feature = "serve", feature = "desktop"))]
async fn send_to_machine(
    saved: &crate::machines::Saved,
    session_id: &str,
    mut deliveries: Vec<Delivery>,
    passphrase: Option<&str>,
    wake: bool,
) -> Result<(), String> {
    // `secret_deliver` takes a plain value alone, so anything more goes as a list of one.
    let (command, args) = match deliveries.len() {
        1 if deliveries[0].plain() => {
            let Delivery { request_id, value, .. } = deliveries.remove(0);
            ("secret_deliver", serde_json::json!({ "sessionId": session_id, "requestId": request_id, "value": value }))
        }
        _ => (
            "secret_deliver_many",
            serde_json::json!({ "sessionId": session_id, "answers": deliveries, "passphrase": passphrase }),
        ),
    };
    match crate::machines::call_private(saved, command, args.clone()).await {
        Err(_) if wake && crate::byo_boat::wake_if_stopped(saved).await => {
            crate::machines::call_private(saved, command, args).await.map(drop)
        }
        answer => answer.map(drop),
    }
}

/// A decline the reader gave a task's card while the task's machine could not
/// be reached: the card closed at once, and the bot's server sends this when
/// it next hears from that machine. Ids alone, never a value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldDecline {
    pub machine_id: String,
    pub session_id: String,
    pub request_ids: Vec<String>,
}

/// Held over every read-modify-write of `held.json`.
static HELD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn held_path() -> Result<PathBuf> {
    Ok(dir(None).await?.join("held.json"))
}

async fn read_held() -> Vec<HeldDecline> {
    let Ok(path) = held_path().await else { return Vec::new() };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn write_held(held: &[HeldDecline]) -> Result<()> {
    write_private(held_path().await?, serde_json::to_vec(held)?).await
}

async fn hold_decline(task: &crate::events::SecretTask, request_ids: Vec<String>) -> Result<()> {
    let _held = HELD.lock().await;
    let mut held = read_held().await;
    held.push(HeldDecline { machine_id: task.machine_id.clone(), session_id: task.session_id.clone(), request_ids });
    write_held(&held).await
}

/// Whether the task's ask `request_id` on `machine_id` was declined here and
/// waits to be sent: its card is closed, so a collect must not draw it again.
async fn decline_held(machine_id: &str, request_id: &str) -> bool {
    held_has(&read_held().await, machine_id, request_id)
}

fn held_has(held: &[HeldDecline], machine_id: &str, request_id: &str) -> bool {
    held.iter().any(|h| h.machine_id == machine_id && h.request_ids.iter().any(|id| id == request_id))
}

/// Sends `saved`'s held declines, once it has answered this round's collect.
/// One it still refuses then is a task that can no longer take it, and is
/// dropped: a task gone answers Ok. Answers the request ids no longer held,
/// whose asks this round's collect may still list and must not card again.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn flush_held(saved: &crate::machines::Saved) -> Vec<String> {
    let mine: Vec<HeldDecline> = read_held().await.into_iter().filter(|h| h.machine_id == saved.id).collect();
    let mut done = Vec::new();
    for h in mine {
        let deliveries =
            h.request_ids.iter().map(|id| Delivery { request_id: id.clone(), ..Default::default() }).collect();
        if let Err(e) = send_to_machine(saved, &h.session_id, deliveries, None, false).await {
            eprintln!("[secrets] {} refused a held decline, dropped: {e}", saved.name);
        }
        done.push(h);
    }
    if done.is_empty() {
        return Vec::new();
    }
    let _held = HELD.lock().await;
    let held: Vec<HeldDecline> = read_held().await.into_iter().filter(|h| !done.contains(h)).collect();
    if let Err(e) = write_held(&held).await {
        eprintln!("[secrets] could not drop sent declines for {}: {e:#}", saved.name);
    }
    done.into_iter().flat_map(|h| h.request_ids).collect()
}

/// Drops the declines held for a machine in none of `machines`: no bot's task
/// here runs there any more, so nobody is left to tell.
pub async fn forget_held(machines: &std::collections::HashSet<String>) {
    let _held = HELD.lock().await;
    let held = read_held().await;
    let kept = keep_held_on(held.clone(), machines);
    if kept.len() != held.len() {
        if let Err(e) = write_held(&kept).await {
            eprintln!("[secrets] could not drop held declines: {e:#}");
        }
    }
}

fn keep_held_on(held: Vec<HeldDecline>, machines: &std::collections::HashSet<String>) -> Vec<HeldDecline> {
    held.into_iter().filter(|h| machines.contains(&h.machine_id)).collect()
}

/// A task's sign-in card answered in its bot's chat: Done, the pasted code or
/// a decline goes to the task's machine, and nothing is kept here.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn answer_sign_in_relayed(chat: &str, card: Answered, sink: &Sink) -> Result<()> {
    let Answered { name, task: Some(task), sign_in: Some(sign_in), reply } = card else { return Ok(()) };
    let (outcome, value) = if !sign_in.paste && (reply.done || reply.value.is_some()) {
        (SecretOutcome::SignedIn, None)
    } else if let (true, Some(value)) = (sign_in.paste, &reply.value) {
        (SecretOutcome::Saved, Some(checked_value(value, &name, false)?))
    } else {
        (SecretOutcome::Declined, None)
    };
    let declined = outcome == SecretOutcome::Declined;
    let done = outcome == SecretOutcome::SignedIn;
    let delivery = Delivery { request_id: task.request_id.clone(), value: value.clone(), done, ..Default::default() };
    // A decline closes the card even with the machine down, as a secret's does.
    let sent = send_many_to_task(&task, vec![delivery], None, !declined).await;
    if after_send(declined, sent).map_err(anyhow::Error::msg)? == Sent::Held {
        hold_decline(&task, vec![task.request_id.clone()]).await?;
    }
    if let Some(value) = &value {
        remember(value);
    }
    let item = store::get_session_index_item(chat).await?.context("no such session")?;
    let payload = sign_in_answered(reply.request_id, name, outcome, &sign_in, Some(task));
    manager().log_event(chat, item.harness, payload, sink).await?;
    Ok(())
}

/// Whether the task's machine, not this one, keeps or reads a relayed
/// answer: its own saved one used, or a paste saved where the reader picked it.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn kept_on_task(task: &crate::events::SecretTask, reply: &SecretReply, outcome: SecretOutcome) -> bool {
    match outcome {
        SecretOutcome::Used => task.saved_there && reply.sealed.is_none(),
        SecretOutcome::Saved => task.keeps && reply.keep_on_task && (reply.keep || reply.always),
        _ => false,
    }
}

/// The reader answered `cards`, all relayed into this chat from one task on
/// another machine: values are kept where the reader picked, the bot's vault
/// or the task's, and sent to the task's machine as grants.
#[cfg(any(feature = "serve", feature = "desktop"))]
async fn answer_relayed(chat: &str, mut cards: Vec<Answered>, passphrase: Option<&str>, sink: &Sink) -> Result<()> {
    if let [Answered { sign_in: Some(_), .. }] = cards.as_slice() {
        return answer_sign_in_relayed(chat, cards.remove(0), sink).await;
    }
    let several = cards.len() > 1;
    let mut sent = Vec::new();
    for Answered { name, task, reply, .. } in cards {
        let Some(task) = task else { continue };
        let used = reply.from.clone().unwrap_or_else(|| name.clone());
        let (value, outcome) = if reply.sealed.is_some() {
            // Saved on a third machine and sealed to the task's own key.
            (None, SecretOutcome::Used)
        } else if reply.use_saved && task.saved_there {
            // Saved on the task's machine, which reads it there.
            check_name(&used)?;
            (None, SecretOutcome::Used)
        } else if reply.use_saved {
            if !is_saved(&used).await {
                bail!("{used} is no longer saved here; paste it instead");
            }
            (Some(read_saved(&used).await?), SecretOutcome::Used)
        } else if let Some(value) = &reply.value {
            (Some(checked_value(value, &name, several)?), SecretOutcome::Saved)
        } else {
            (None, SecretOutcome::Declined)
        };
        sent.push((name, task, reply, used, value, outcome));
    }
    let Some(first) = sent.first().map(|s| s.1.clone()) else { return Ok(()) };
    // Each ask under the task's own id for it, which its server finds it by.
    let deliveries = sent
        .iter()
        .map(|(_, task, reply, used, value, outcome)| {
            let there = kept_on_task(task, reply, *outcome);
            // Sealed to the task's key, a copy agents may use without asking is kept there.
            let sealed_kept = reply.sealed.is_some() && reply.always && task.keeps;
            Delivery {
                request_id: task.request_id.clone(),
                value: value.clone(),
                sealed: reply.sealed.clone(),
                keep: (there && *outcome == SecretOutcome::Saved) || sealed_kept,
                always: (there || sealed_kept) && reply.always,
                use_saved: (there && *outcome == SecretOutcome::Used).then(|| used.clone()),
                ..Default::default()
            }
        })
        .collect();
    // Sent before anything is kept or logged, so a value that cannot get
    // there leaves the card open to retry; a stopped Boat machine is woken for
    // one. A decline never wakes a machine and never waits on one: the card
    // closes now and the decline is held here until the machine answers. A
    // sealed value is a value, though it carries no plain one.
    let declined = sent.iter().all(|s| s.5 == SecretOutcome::Declined);
    let outcome = send_many_to_task(&first, deliveries, passphrase, !declined).await;
    let said = |e: String| anyhow::anyhow!(e.replace("that machine", &first.machine));
    if after_send(declined, outcome).map_err(said)? == Sent::Held {
        hold_decline(&first, sent.iter().map(|s| s.1.request_id.clone()).collect()).await?;
    }
    let item = store::get_session_index_item(chat).await?.context("no such session")?;
    let mut any_kept = false;
    for (name, task, reply, used, value, outcome) in sent {
        let machine = reply.sealed.is_some().then(|| reply.machine.clone()).flatten();
        // The task's machine records its own alias and Auto for what it kept or read.
        let there = kept_on_task(&task, &reply, outcome);
        if outcome == SecretOutcome::Used && reply.sealed.is_none() && !there {
            set_alias(&name, Some(&used)).await?;
        }
        let kept = match (&value, outcome) {
            _ if reply.sealed.is_some() => false,
            _ if there => {
                if let Some(v) = &value {
                    remember(v);
                }
                true
            }
            (Some(v), SecretOutcome::Saved) => {
                remember(v);
                let keep = reply.keep || reply.always;
                if keep {
                    write_saved(&name, v).await?;
                }
                keep
            }
            (_, SecretOutcome::Used) => true,
            _ => false,
        };
        any_kept |= kept && !there;
        let always = reply.always && kept;
        let used = if outcome == SecretOutcome::Used { used } else { name.clone() };
        if always && !there {
            set_always(&used, true).await?;
        }
        let payload = AgentEventPayload::SecretAnswered {
            request_id: reply.request_id,
            from: (used != name).then_some(used),
            machine,
            name,
            outcome,
            kept,
            always,
            auto: false,
            task: Some(task),
            sign_in: None,
        };
        manager().log_event(chat, item.harness, payload, sink).await?;
    }
    if any_kept {
        sink.emit(SECRETS_CHANGED, ()).ok();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn moving_plain_secrets_into_the_vault_keeps_the_newer_value() {
        let root = std::env::temp_dir().join(format!("dray-migrate-{}", uuid::Uuid::now_v7()));
        let seal = |_: &str, value: &[u8]| Ok([b"sealed ", value].concat());
        let put = |path: &str, text: &str, secs: u64| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
        };
        // Saved here, then again after going back to a build without the vault.
        put("vault/AGAIN", "sealed old", 100);
        put("saved/AGAIN", "new", 200);
        put("saved/SINCE", "old", 100);
        put("vault/SINCE", "sealed new", 200);
        put("saved/ONLY", "one", 100);
        let legacy = [("AGAIN", "new"), ("SINCE", "old"), ("ONLY", "one")].map(|(n, v)| (n.to_string(), v.to_string()));
        migrate_in(&root, legacy.into(), seal).await.unwrap();

        let vault = |name: &str| std::fs::read_to_string(root.join("vault").join(name)).unwrap();
        assert_eq!(vault("AGAIN"), "sealed new");
        assert_eq!(vault("SINCE"), "sealed new");
        assert_eq!(vault("ONLY"), "sealed one");
        assert!(!root.join("saved").exists(), "no plain copy is left");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    #[cfg(any(feature = "serve", feature = "desktop"))]
    fn a_secret_crosses_machines_only_encrypted() {
        use crate::machines::private_url;
        for ok in ["wss://box.example/x", "ws://127.0.0.1:7391", "ws://localhost:9", "ws://[::1]:9"] {
            assert!(private_url(ok), "{ok}");
        }
        for bad in ["ws://203.0.113.7:7317", "ws://box.lan", "http://127.0.0.1", "ws://127.0.0.1.evil.com:1"] {
            assert!(!private_url(bad), "{bad}");
        }
    }

    #[test]
    fn the_closest_saved_name_shares_a_real_word() {
        let saved = ["GITHUB_TOKEN".to_string(), "NPM_TOKEN".to_string(), "OPENAI_API_KEY".to_string()];
        assert_eq!(closest_name("GITHUB_TOKEN", &saved).as_deref(), Some("GITHUB_TOKEN"));
        assert_eq!(closest_name("GH_TOKEN", &saved).as_deref(), Some("GITHUB_TOKEN"));
        assert_eq!(closest_name("OPENAI_KEY", &saved).as_deref(), Some("OPENAI_API_KEY"));
        assert_eq!(closest_name("CARGO_TOKEN", &saved), None, "TOKEN alone is no match");
        assert_eq!(closest_name("STRIPE_KEY", &[]), None);
    }

    fn card(session_id: &str, name: &str, task: Option<crate::events::SecretTask>) -> AgentEvent {
        AgentEvent {
            id: uuid::Uuid::new_v4().to_string(),
            session_id: session_id.into(),
            harness: crate::harness::Harness::ClaudeCode,
            seq: 1,
            ts: String::new(),
            turn_id: None,
            subagent: None,
            payload: AgentEventPayload::SecretRequested {
                request_id: "r1".into(),
                name: name.into(),
                label: None,
                reason: "why".into(),
                url: None,
                saved: false,
                saved_names: Vec::new(),
                closest: None,
                bot: false,
                task,
                group: None,
                sign_in: None,
            },
        }
    }

    fn task(machine_id: &str, request_id: &str) -> crate::events::SecretTask {
        crate::events::SecretTask {
            session_id: "task".into(),
            title: "Task".into(),
            machine: "vps".into(),
            machine_id: machine_id.into(),
            request_id: request_id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_session_takes_back_only_its_own_card() {
        let mine = card("a", "GH_TOKEN", None);
        assert!(own_card(&mine, "a", "GH_TOKEN"));
        assert!(!own_card(&mine, "b", "GH_TOKEN"), "another session's card");
        assert!(!own_card(&mine, "a", "NPM_TOKEN"), "another name");
        let relayed = card("a", "GH_TOKEN", Some(task("m1", "t1")));
        assert!(!own_card(&relayed, "a", "GH_TOKEN"), "a task's card in the bot's chat is the task's");
    }

    #[test]
    fn a_relayed_card_closes_once_its_ask_is_gone() {
        let ask = |request_id: &str| BotAsk {
            request_id: request_id.into(),
            session_id: "task".into(),
            child: "task".into(),
            title: "Task".into(),
            name: "GH_TOKEN".into(),
            label: None,
            reason: "why".into(),
            url: None,
            group: None,
            sign_in: None,
            ..Default::default()
        };
        let relayed = card("bot", "GH_TOKEN", Some(task("m1", "t1")));
        assert!(!relay_withdrawn(&relayed, "m1", &[ask("t1")]), "still asking");
        assert!(relay_withdrawn(&relayed, "m1", &[ask("t2")]));
        assert!(relay_withdrawn(&relayed, "m1", &[]));
        assert!(!relay_withdrawn(&relayed, "m2", &[]), "another machine's answer says nothing of it");
        assert!(!relay_withdrawn(&card("bot", "GH_TOKEN", None), "m1", &[]), "the bot's own card");
    }

    #[test]
    fn a_name_reads_like_an_env_var() {
        for ok in ["GITHUB_TOKEN", "_x", "a1", "CLOUDFLARE_API_TOKEN"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in ["", "1ABC", "has space", "../etc", "a/b", "a.b", "toolong".repeat(10).as_str()] {
            assert!(!valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_card_link_is_http_or_https() {
        for ok in [None, Some("https://github.com/settings/tokens"), Some("http://localhost:3000")] {
            assert!(check_url(ok).is_ok(), "{ok:?}");
        }
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "ssh://host", "github.com"] {
            assert!(check_url(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn masking_blanks_the_value_and_its_escaped_form() {
        remember("s3cr3t-\"quoted\"-value");
        remember("short");
        let raw = "token is s3cr3t-\"quoted\"-value here";
        assert_eq!(mask_text(raw).as_deref(), Some("token is •••••••• here"));
        let json = serde_json::to_string(raw).unwrap();
        assert!(!mask_text(&json).unwrap().contains("s3cr3t"));
        assert_eq!(mask_text("a short word"), None);
    }

    #[test]
    fn the_prompts_name_the_grant_and_never_ask_in_chat() {
        let once = saved_prompt("GH_TOKEN", "GH_TOKEN-1", false, false);
        assert!(once.contains("GH_TOKEN=\"$(dray secret get GH_TOKEN-1)\""));
        assert!(once.contains("dray secret get GH_TOKEN-1 | <command>"));
        assert!(once.contains("24 hours"));
        assert!(!once.contains("cat "), "no file to read");
        let kept = saved_prompt("GH_TOKEN", "g", true, false);
        assert!(kept.contains("one click"));
        assert!(saved_prompt("GH_TOKEN", "g", true, true).contains("without asking"));
        assert!(declined_prompt("GH_TOKEN").contains("Don't ask for it in chat"));
        let after_unlock = granted_prompt(&[("NPM_TOKEN".into(), "NPM_TOKEN-2".into())]);
        assert!(after_unlock.contains("`dray secret get NPM_TOKEN-2`"));
    }

    fn sign_in(code: Option<&str>, paste: bool) -> SignIn {
        SignIn { service: "GitHub".into(), code: code.map(Into::into), paste }
    }

    #[test]
    fn asking_again_while_held_replaces_the_held_ask() {
        let held = |session: &str, name: &str, more: &[&str]| RequestSecret {
            session_id: session.into(),
            name: name.into(),
            more: more.iter().map(|m| m.to_string()).collect(),
            ..Default::default()
        };
        let mut waiting = vec![held("s", "GH_TOKEN", &[]), held("s", "NPM_TOKEN", &["GH_TOKEN"]), held("other", "GH_TOKEN", &[])];
        assert!(drop_held(&mut waiting, "s", &["GH_TOKEN".into()]));
        let left: Vec<(&str, &str, usize)> = waiting.iter().map(|a| (a.session_id.as_str(), a.name.as_str(), a.more.len())).collect();
        assert_eq!(left, [("s", "NPM_TOKEN", 0), ("other", "GH_TOKEN", 0)], "another chat's ask stays");
        assert!(!drop_held(&mut waiting, "s", &["AWS_KEY".into()]));
    }

    #[test]
    fn a_sign_in_card_asks_one_thing_at_a_link() {
        let url = Some("https://github.com/login/device");
        assert!(check_sign_in(&sign_in(Some("2F14-494A"), false), url, 1).is_ok());
        assert!(check_sign_in(&sign_in(None, true), url, 1).is_ok());
        assert!(check_sign_in(&sign_in(None, false), None, 1).is_err(), "no link");
        assert!(check_sign_in(&sign_in(None, false), url, 2).is_err(), "several names");
        assert!(check_sign_in(&sign_in(Some("2F14"), true), url, 1).is_err(), "a code and a paste");
        assert!(check_sign_in(&sign_in(Some("2F14 494A"), false), url, 1).is_err(), "a space in the code");
        assert!(check_sign_in(&sign_in(Some(&"A".repeat(MAX_CODE + 1)), false), url, 1).is_err());
        let blank = SignIn { service: " ".into(), ..sign_in(None, false) };
        assert!(check_sign_in(&blank, url, 1).is_err());
    }

    #[test]
    fn a_sign_in_answer_says_done_hands_a_code_by_grant_or_declines() {
        let done = sign_in_prompt(&sign_in(None, false), SecretOutcome::SignedIn, None, false);
        assert!(done.contains("finished signing in to GitHub") && done.contains("Check that it took"));
        let pasted = sign_in_prompt(&sign_in(None, true), SecretOutcome::Saved, Some("CLAUDE_SIGNIN-1"), true);
        assert!(pasted.contains("dray secret get CLAUDE_SIGNIN-1 | <command>") && pasted.contains("in your bot's chat"));
        assert!(pasted.contains("Never print") && !pasted.contains("cat "), "no file to read");
        let declined = sign_in_prompt(&sign_in(None, false), SecretOutcome::Declined, None, false);
        assert!(declined.contains("declined to sign in to GitHub"));
    }

    #[test]
    fn done_answers_only_a_card_without_a_field() {
        let reply = |done: bool, value: Option<&str>| SecretReply { done, value: value.map(Into::into), ..Default::default() };
        let (outcome, value) = sign_in_answer("GITHUB_SIGNIN", &sign_in(Some("C"), false), &reply(true, None)).unwrap();
        assert_eq!((outcome, value), (SecretOutcome::SignedIn, None));
        // A secret card's Share on a card that takes no code is its Done, never a value.
        let (outcome, value) = sign_in_answer("GITHUB_SIGNIN", &sign_in(None, false), &reply(false, Some("done"))).unwrap();
        assert_eq!((outcome, value), (SecretOutcome::SignedIn, None));
        let (outcome, value) = sign_in_answer("CLAUDE_SIGNIN", &sign_in(None, true), &reply(false, Some("abc123"))).unwrap();
        assert_eq!((outcome, value.as_deref()), (SecretOutcome::Saved, Some("abc123")));
        let (outcome, _) = sign_in_answer("GITHUB_SIGNIN", &sign_in(None, false), &reply(false, None)).unwrap();
        assert_eq!(outcome, SecretOutcome::Declined);
        assert_eq!(sign_in_heading(&sign_in(Some("2F14-494A"), false)), "Sign in to GitHub with code 2F14-494A");
        let (outcome, _) = sign_in_answer("CLAUDE_SIGNIN", &sign_in(None, true), &reply(true, None)).unwrap();
        assert_eq!(outcome, SecretOutcome::Declined, "Done on a paste card sends nothing");
    }

    fn handed(name: &str, grant: Option<&str>, kept: bool, always: bool) -> Handed {
        let mut h = Handed::declined("r".into(), name.into());
        h.grant = grant.map(String::from);
        (h.kept, h.always) = (kept, always);
        h
    }

    #[test]
    fn several_answered_in_one_prompt_name_every_grant() {
        let given = [
            handed("R2_ACCOUNT_ID", Some("R2_ACCOUNT_ID-1"), false, false),
            handed("R2_ACCESS_KEY_ID", Some("R2_ACCESS_KEY_ID-2"), true, false),
            handed("R2_SECRET_ACCESS_KEY", Some("R2_SECRET_ACCESS_KEY-3"), true, true),
        ];
        let prompt = several_prompt(&given, false);
        assert!(prompt.starts_with("The user gave you R2_ACCOUNT_ID, R2_ACCESS_KEY_ID and R2_SECRET_ACCESS_KEY"));
        assert!(prompt.contains("- R2_ACCOUNT_ID: R2_ACCOUNT_ID-1 (one-time"));
        assert!(prompt.contains("- R2_ACCESS_KEY_ID: R2_ACCESS_KEY_ID-2 (saved on this machine:"));
        assert!(prompt.contains("R2_SECRET_ACCESS_KEY-3 (saved on this machine, and agents may use it without asking"));
        assert!(prompt.contains("R2_ACCOUNT_ID=\"$(dray secret get R2_ACCOUNT_ID-1)\" R2_ACCESS_KEY_ID=\"$(dray secret get R2_ACCESS_KEY_ID-2)\""));
        assert!(!prompt.contains("declined"));

        let bot = several_prompt(&given, true);
        assert!(bot.contains("from your bot's machine"));
        // Kept ones were saved on the task's own machine, the reader's pick.
        assert_eq!(bot.matches("one-time: it reads for 24 hours").count(), 1);
        assert!(bot.contains("R2_ACCESS_KEY_ID-2 (saved on this machine:"));
        let once = [handed("A", Some("A-1"), false, false), handed("B", Some("B-2"), false, false)];
        let bot = several_prompt(&once, true);
        assert_eq!(bot.matches("one-time: it reads for 24 hours").count(), 2);
        assert!(bot.contains("your bot's machine keeps the saved ones"));

        let declined = [handed("A", None, false, false), handed("B", None, false, false)];
        assert!(several_prompt(&declined, false).starts_with("The user declined the secret card for A and B. Don't ask for them in chat."));
        let mixed = [handed("A", Some("A-1"), false, false), handed("B", None, false, false)];
        assert!(several_prompt(&mixed, false).contains("They declined B: don't ask for it in chat."));
    }

    #[test]
    fn a_wrong_field_is_named_only_among_several() {
        assert_eq!(checked_value("  v  ", "A", true).unwrap(), "v");
        assert_eq!(checked_value(" ", "R2_BUCKET", true).unwrap_err().to_string(), "R2_BUCKET: paste the value first");
        assert_eq!(checked_value(" ", "R2_BUCKET", false).unwrap_err().to_string(), "paste the value first");
    }

    #[test]
    fn a_grant_is_never_a_name_and_reads_its_value() {
        let id = grant("GH_TOKEN", Held::Once("v1".into()));
        assert!(id.starts_with("GH_TOKEN-"));
        assert!(!valid_name(&id), "get must tell a grant from a name");
        let value = tokio::runtime::Runtime::new().unwrap().block_on(get(&id)).unwrap();
        assert!(matches!(value, Response::SecretValue { value } if value == "v1"));
    }

    #[test]
    #[cfg(any(feature = "serve", feature = "desktop"))]
    fn a_decline_closes_its_card_whatever_the_machine() {
        let down = || Err(Undelivered::Unreached("vps: connection refused".into()));
        let gone = || Err(Undelivered::Gone("vps is no longer one of this machine's machines".into()));
        assert_eq!(after_send(true, Ok(())), Ok(Sent::Delivered));
        assert_eq!(after_send(true, down()), Ok(Sent::Held), "held for the machine's return");
        assert_eq!(after_send(true, gone()), Ok(Sent::Delivered), "no task left to tell");
        assert_eq!(after_send(false, Ok(())), Ok(Sent::Delivered));
        assert_eq!(after_send(false, down()), Err("vps: connection refused".into()), "a value keeps its card open");
        assert!(after_send(false, gone()).is_err());
    }

    #[test]
    fn a_held_decline_is_known_by_machine_and_ask() {
        let held = vec![
            HeldDecline { machine_id: "m1".into(), session_id: "t1".into(), request_ids: vec!["a".into(), "b".into()] },
            HeldDecline { machine_id: "m2".into(), session_id: "t2".into(), request_ids: vec!["c".into()] },
        ];
        assert!(held_has(&held, "m1", "b"));
        assert!(!held_has(&held, "m2", "b"), "the same id from another machine is another ask");
        let tracked = std::collections::HashSet::from(["m2".to_string()]);
        assert_eq!(keep_held_on(held, &tracked).iter().map(|h| h.machine_id.as_str()).collect::<Vec<_>>(), ["m2"]);
    }

    #[tokio::test]
    async fn a_private_file_is_owner_only() {
        let dir = std::env::temp_dir().join(format!("dray-secret-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("X");
        write_private(path.clone(), b"v1".to_vec()).await.unwrap();
        write_private(path.clone(), b"v2".to_vec()).await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "v2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temp left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn answered(task: Option<crate::events::SecretTask>, reply: SecretReply) -> Answered {
        Answered { name: "GH_TOKEN".into(), task, sign_in: None, reply }
    }

    #[test]
    fn a_save_on_the_tasks_machine_leaves_this_vault_alone() {
        let keeps = crate::events::SecretTask { keeps: true, ..task("m1", "t1") };
        let paste = SecretReply { request_id: "r".into(), value: Some("v".into()), keep: true, ..Default::default() };
        assert!(uses_vault_here(&answered(Some(keeps.clone()), paste.clone())), "the bot's machine is the default");
        let there = SecretReply { keep_on_task: true, ..paste.clone() };
        assert!(!uses_vault_here(&answered(Some(keeps.clone()), there.clone())));
        assert!(kept_on_task(&keeps, &there, SecretOutcome::Saved));
        // A task's server from before keeps nothing, so the pick falls back to this machine.
        assert!(uses_vault_here(&answered(Some(task("m1", "t1")), there.clone())));
        assert!(!kept_on_task(&task("m1", "t1"), &there, SecretOutcome::Saved));
        let once = SecretReply { keep: false, ..there };
        assert!(!uses_vault_here(&answered(Some(keeps.clone()), once.clone())));
        assert!(!kept_on_task(&keeps, &once, SecretOutcome::Saved), "a one-time value is kept nowhere");
    }

    #[test]
    fn a_secret_saved_on_the_tasks_machine_is_read_there() {
        let use_saved = SecretReply { request_id: "r".into(), use_saved: true, ..Default::default() };
        assert!(uses_vault_here(&answered(Some(task("m1", "t1")), use_saved.clone())));
        let there = crate::events::SecretTask { saved_there: true, ..task("m1", "t1") };
        assert!(!uses_vault_here(&answered(Some(there.clone()), use_saved.clone())));
        assert!(kept_on_task(&there, &use_saved, SecretOutcome::Used));
    }

    #[test]
    fn only_a_plain_value_goes_as_secret_deliver() {
        let plain = Delivery { request_id: "r".into(), value: Some("v".into()), ..Default::default() };
        assert!(plain.plain());
        assert!(!Delivery { keep: true, ..plain.clone() }.plain());
        assert!(!Delivery { use_saved: Some("GH_TOKEN".into()), ..plain.clone() }.plain());
        assert!(!Delivery { done: true, ..plain }.plain());
    }

    #[test]
    fn an_ask_from_an_older_task_server_offers_no_save_there() {
        let ask: BotAsk = serde_json::from_value(serde_json::json!({
            "requestId": "t1", "sessionId": "task", "child": "task", "title": "Task", "name": "GH_TOKEN", "reason": "why",
        }))
        .unwrap();
        assert!(!ask.keeps && ask.saved.is_none() && !ask.no_passphrase);
    }
}
