//! Bring your own sandbox (#1861): every task gets a fresh sandbox on the
//! reader's own provider account, on their bill — Boat, Instabox, Agent37 or
//! E2B, each behind [`sandbox::Conn`]. This server makes, wakes, stops and
//! deletes those sandboxes with the reader's API key, which lives here alone,
//! in `credentials.json`: Dray's site never sees it or the machines.
//!
//! A project's base is a sandbox the reader signs in on once — Claude, Codex,
//! GitHub — saved as a snapshot in their account. Each task machine starts as
//! a copy of it, so their logins ride their own provider. The base is driven
//! through the provider's command API. A sign-in reads back only its link and
//! code ([login.sh]); a later one reaches built bases sealed, sandbox to
//! sandbox through this server ([`copy_logins`]), never Dray's site.
//!
//! A task machine is a [`machines::Saved`] marked `byo`, reached at its
//! published serve port with a token minted here, so forwarding, the sidebar
//! and `--machine` treat it as any server. [`watch`] keeps a busy one awake,
//! stops one idle ten minutes, and deletes one whose every session is
//! settled; a stopped one stays until then. The provider's own idle stop is
//! the backstop while this server is down.

#[path = "plugin.rs"]
pub mod plugin;
#[path = "market.rs"]
pub mod market;
#[path = "agent37.rs"]
mod agent37;
#[path = "boat_api.rs"]
mod boat_api;
#[path = "e2b.rs"]
mod e2b;
#[cfg(test)]
#[path = "fakes.rs"]
mod fakes;
#[path = "instabox.rs"]
mod instabox;
#[path = "key_check.rs"]
mod key_check;
#[path = "notes.rs"]
mod notes;
#[cfg(all(test, unix))]
#[path = "races.rs"]
mod races;
#[path = "sandbox.rs"]
pub mod sandbox;

use crate::analytics::{ConnectFailure, SandboxFailure, SandboxJob, SandboxPhase, SandboxStep};
use crate::harness::Harness;
use crate::machines::{self, Saved};
use crate::store;
use agents::BaseAgents;
use notes::{Ask, Note, Noted};
use sandbox::{Account, Begun, Conn, Provider, Ran, Refusal, Snap, Source};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use ts_rs::TS;

#[path = "agents.rs"]
pub mod agents;
#[path = "assist.rs"]
pub mod assist;
#[path = "sandbox_cli.rs"]
pub mod sandbox_cli;

/// Idle this long, a task machine is stopped.
const IDLE_STOP: u64 = 600;
const WATCH_EVERY: Duration = Duration::from_secs(60);
/// A create's wait for the machine and then for dray-serve on it.
const START: Duration = Duration::from_secs(6 * 60);
const LOGIN_SH: &str = include_str!("login.sh");
const RUN_SH: &str = include_str!("run.sh");
const SEAL_SH: &str = include_str!("seal.sh");
const PREPARE_SH: &str = include_str!("prepare.sh");
const RELAY_PY: &str = include_str!("relay.py");
/// Dray's machine image, made on a provider that shares none of its own.
const CLOUD_IMAGE_SH: &str = include_str!("../../../scripts/cloud-image.sh");
/// Clones a repo to `~/dray/<name>`, where `clone_github_repo` attaches it.
const CLONE_SH: &str = include_str!("clone.sh");
/// Sourced ahead of anything that needs GitHub's sign-in off the disk alone.
const GH_FILE_SH: &str = include_str!("gh_file.sh");
/// Starts the machine's server again onto files just written: systemd's unit
/// where the image has systemd, else the image's own start-up helper. The
/// old process is ended by name: with no serve-port `dray server stop`
/// answers success and stops nothing, and a server left up kept the old
/// token (E2B, measured 2026-12-11). Outside systemd nothing reads the
/// unit's `claude.env`, so the server is handed Claude's login here or every
/// turn answers "Not logged in" (Agent37).
const RESTART_SH: &str = r#"if [ -d /run/systemd/system ] && systemctl --user show-environment >/dev/null 2>&1; then systemctl --user restart dray
else
  f="$HOME/.config/dray/claude.env"; [ -f "$f" ] && { set -a; . "$f"; set +a; }
  pkill -x dray-serve
  for _ in $(seq 20); do pgrep -x dray-serve >/dev/null || break; sleep 0.5; done
  "$HOME/.local/bin/dray-cloud" boot 2>/dev/null || dray server start
fi"#;

/// Starts a woken machine's server where nothing else will: no systemd, and
/// no server answering.
/// Claude's login rides along, as in [`RESTART_SH`].
const ENSURE_SH: &str = r#"f="$HOME/.config/dray/claude.env"; [ -f "$f" ] && { set -a; . "$f"; set +a; }
dray server status >/dev/null 2>&1 || "$HOME/.local/bin/dray-cloud" boot >/dev/null 2>&1 </dev/null; true"#;

/// The snapshot Dray's image is saved under in the reader's account, on a
/// provider Dray shares no image on.
const IMAGE_NAME: &str = "dray-image";

/// The reader's key on `account`, or the sentence asking for one.
async fn conn(account: Account) -> Result<Conn, String> {
    plugin::ensure_loaded().await;
    crate::issues::credential(&account.key_name())
        .await
        .filter(|k| !k.is_empty())
        .map(|key| Conn { account, key })
        .ok_or_else(|| format!("Connect {} in Settings › Sandboxes first.", account.label()))
}

/// Every account this server holds a key for, in Settings' provider order,
/// each provider's first account first.
async fn conns() -> Vec<Conn> {
    plugin::ensure_loaded().await;
    let mut all: Vec<Conn> = crate::issues::credentials_named(|name| Account::of_key_name(name).is_some())
        .await
        .into_iter()
        .filter_map(|(name, key)| Some(Conn { account: Account::of_key_name(&name)?, key }))
        .collect();
    all.sort_by_key(|c| (c.account.provider.order(), c.account.slot != 0, c.account.slot));
    all
}

/// `account` where this server holds its key, else for a provider's first
/// account another this server holds on that provider: `--machine boat`
/// and a project's Bot tasks pick name a provider, not an account.
pub async fn held_account(account: Account) -> Account {
    if account.slot != 0 || conn(account).await.is_ok() {
        return account;
    }
    conns().await.into_iter().map(|c| c.account).find(|a| a.provider == account.provider).unwrap_or(account)
}

/// One `T` per account, made on first use: a lock or a sign-in's progress.
struct PerAccount<T>(std::sync::Mutex<Vec<(Account, std::sync::Arc<T>)>>);

impl<T: Default> PerAccount<T> {
    const fn new() -> Self {
        PerAccount(std::sync::Mutex::new(Vec::new()))
    }

    fn of(&self, account: Account) -> std::sync::Arc<T> {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, held)) = all.iter().find(|(a, _)| *a == account) {
            return held.clone();
        }
        let held = std::sync::Arc::new(T::default());
        all.push((account, held.clone()));
        held
    }
}

/// A size as the composer and Settings draw it, named by spec as Cloud's are.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatSize {
    pub id: String,
    pub name: String,
    pub vcpu: u32,
    pub memory_gb: u32,
}

/// The sizes the reader's plan starts, and the one new tasks get.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatSizes {
    pub sizes: Vec<BoatSize>,
    pub picked: String,
}

fn size_of(p: Provider, id: &str) -> Option<BoatSize> {
    p.size_spec(id).map(|(id, vcpu, memory_gb)| BoatSize {
        id: id.into(),
        name: format!("{vcpu} vCPU · {memory_gb} GB"),
        vcpu,
        memory_gb,
    })
}

/// The size new tasks get, as Settings or the composer last picked it.
async fn saved_size(p: Account) -> String {
    let settings = crate::settings::read().await;
    let saved = match (p.provider, p.slot) {
        (Provider::Boat, 0) => settings.boat_size,
        _ => settings.sandbox_sizes.get(&p.id()).cloned(),
    };
    saved.filter(|s| p.rank(s).is_some()).unwrap_or_else(|| p.default_size().into())
}

async fn set_saved_size(p: Account, size: &str) -> Result<(), String> {
    crate::settings::update(|s| match (p.provider, p.slot) {
        (Provider::Boat, 0) => s.boat_size = Some(size.into()),
        _ => {
            s.sandbox_sizes.insert(p.id(), size.into());
        }
    })
    .await
    .map(drop)
    .map_err(|e| format!("{e:#}"))
}

/// What a base is built at: the default, or the reader's size where that is
/// larger, since its install runs the same build the tasks will.
async fn base_size(p: Account) -> String {
    let picked = saved_size(p).await;
    if p.rank(&picked) > p.rank(p.default_size()) { picked } else { p.default_size().into() }
}

/// A provider refusing a size the plan doesn't start.
fn plan_refused(e: &Refusal) -> bool {
    matches!(e.code.as_str(), "machine_class_plan_required" | "plan_required" | "spec_not_allowed" | "tier_limit")
}

/// Turns a refusal into the reader's sentence. A size the plan doesn't start
/// moves the saved size to the largest one it does, so trying again works.
async fn size_refusal(c: &Conn, size: &str, e: Refusal) -> String {
    if !plan_refused(&e) {
        return e.into();
    }
    let p = c.account;
    let allowed = c.allowed_sizes().await;
    let largest = allowed.iter().rev().find(|s| **s != size).copied().unwrap_or(p.default_size());
    let _ = set_saved_size(p, largest).await;
    let name = |id: &str| size_name(p.provider, id);
    format!("Your {} plan doesn't start {}. Switched to {}; try again.", c.label(), name(size), name(largest))
}

/// The sizes the plan starts and the one new tasks get. A saved size the
/// plan no longer starts reads as the largest it does.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sizes(provider: Option<String>) -> Result<BoatSizes, String> {
    let c = conn(Account::from_arg(provider)?).await?;
    let p = c.account;
    let allowed = c.allowed_sizes().await;
    let saved = saved_size(p).await;
    let picked = if allowed.contains(&saved.as_str()) { saved } else { allowed.last().copied().unwrap_or(p.default_size()).into() };
    Ok(BoatSizes { sizes: allowed.iter().filter_map(|id| size_of(p.provider, id)).collect(), picked })
}

/// Saves the size new tasks get, from Settings or a pick in the composer.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_set_size(size: String, provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    if p.rank(&size).is_none() {
        return Err(format!("{size} isn't a {} size", p.label()));
    }
    set_saved_size(p, &size).await
}

/// A serve token as dray-serve keeps one: 64 hex characters, or it mints its
/// own over the one written.
fn mint_token() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// [`crate::cloud_machine::TASK_MACHINE_FILE`] under the sandbox's home.
const TASK_MARK: &str = ".dray/task-machine.json";

fn task_mark_body(p: Provider) -> String {
    format!(r#"{{"provider":"{}"}}"#, p.id())
}

/// The files a machine's server waits for: its token, and an empty
/// `cloud.json`, which names no control plane, so it heartbeats nowhere. A
/// `task` machine is marked one, so its tasks branch in its checkout.
fn server_files(p: Account, token: &str, task: bool) -> Vec<(&'static str, String)> {
    let mut files = vec![(".dray/serve-token", token.to_string()), (".dray/cloud.json", "{}".to_string())];
    if task {
        files.push((TASK_MARK, task_mark_body(p.provider)));
    }
    files
}

/// A new sandbox from `from`, with `token` as its server's where the create
/// takes files; [`seed`] writes them where it doesn't.
async fn create(c: &Conn, from: Source<'_>, name: &str, token: &str, size: &str, task: bool) -> Result<(String, Loose), Refusal> {
    let (begun, loose) = begin(c, from, name, token, size, task).await?;
    Ok((c.finish(begun).await?, loose))
}

/// [`create`], answering as soon as the sandbox exists: [`Conn::begin`].
async fn begin(c: &Conn, from: Source<'_>, name: &str, token: &str, size: &str, task: bool) -> Result<(Begun, Loose), Refusal> {
    let files = server_files(c.account, token, task);
    begin_with(c, from, name, size, files).await
}

async fn begin_with(c: &Conn, from: Source<'_>, name: &str, size: &str, files: Vec<(&'static str, String)>) -> Result<(Begun, Loose), Refusal> {
    let (image, from) = match from {
        Source::Image(at) => (true, at.to_string()),
        Source::Snapshot(at) => (false, at.to_string()),
    };
    let files = files.into_iter().map(|(p, t)| (p.to_string(), t)).collect();
    make(c, Ask::Create { image, from, name: name.into(), size: size.into(), files }).await
}

/// A copy of sandbox `source`, its disk and logins with it; `home` where it is
/// the sign-ins sandbox.
async fn fork(c: &Conn, source: &str, size: &str, home: bool) -> Result<(String, Loose), Refusal> {
    let made = make(c, Ask::Fork { source: source.into(), size: size.into(), home }).await;
    made.map(|(begun, loose)| (begun.id, loose))
}

/// Makes a sandbox by `ask`, in a task of its own: a caller cancelled
/// meanwhile can't take back what the provider was already asked for. Noted
/// before it is asked for, so a crash can't lose it either.
async fn make(c: &Conn, ask: Ask) -> Result<(Begun, Loose), Refusal> {
    let (tell, told) = tokio::sync::oneshot::channel();
    let c = c.clone();
    let who = c.label();
    tokio::spawn(async move {
        let _busy = Busy::start();
        match Note::new(c.account, Noted::Asked(ask.clone())).await {
            Ok(note) => ask_for(&c, &ask, note, Some(tell)).await,
            Err(e) => {
                eprintln!("[byo {}] couldn't note a new sandbox: {e}", c.account.id());
                let _ = tell.send(Err(Refusal::new(who, "wasn't asked for a sandbox: Dray couldn't write to its own folder.")));
            }
        }
    });
    told.await.unwrap_or_else(|_| Err(Refusal::new(who, "didn't make the sandbox.")))
}

type Tell = tokio::sync::oneshot::Sender<Result<(Begun, Loose), Refusal>>;

/// Asks for a sandbox until its answer comes. One that got lost is asked for
/// again under the same key, which answers the sandbox it made, and one found
/// once nobody waits for it is deleted. With no one to `tell`, an earlier
/// server asked.
async fn ask_for(c: &Conn, ask: &Ask, note: Note, mut tell: Option<Tell>) {
    let left = tell.is_none();
    // How the first ask went missing, which is what the caller is told.
    let mut missing: Option<Refusal> = None;
    for asked in 0..LOST_ASKS {
        let e = match ask.make(c, note.id()).await {
            Ok(begun) => {
                note.made(&begun.id).await;
                let thing = Thing::Sandbox(begun.id.clone());
                if left {
                    return let_go(c, thing, note).await;
                }
                let loose = Loose::noted(c, thing, Some(note));
                if let Some(tell) = tell.take() {
                    // Refused where nobody listens, and dropped with it.
                    let _ = tell.send(Ok((begun, loose)));
                }
                return;
            }
            Err(e) => e,
        };
        let still_making = e.code == "idempotency_in_progress";
        if !(left || e.lost || missing.is_some() && (e.unreached || still_making)) {
            // Refused outright, nothing was made. After an answer lost, it may
            // have been: the note stays for the minute's pass.
            if missing.is_none() {
                note.forget().await;
            }
            if let Some(tell) = tell.take() {
                let _ = tell.send(Err(e));
            }
            return;
        }
        eprintln!("[byo {}] a new sandbox's answer got lost (ask {}): {e}", c.account.id(), asked + 1);
        let first = missing.get_or_insert(e);
        if asked >= if still_making { 6 } else { 1 } {
            if let Some(tell) = tell.take() {
                let _ = tell.send(Err(first.clone()));
            }
        }
        tokio::time::sleep(Duration::from_secs(5 << asked.min(6))).await;
    }
}

/// Sees to each thing an earlier server, or a task here that gave up, left
/// noted on `c`'s account: what a file names by now is that file's, and the
/// rest is deleted.
async fn settle_notes(c: &Conn) {
    for (note, row) in notes::left(c.account).await {
        let c = c.clone();
        let age = row.age();
        tokio::spawn(async move {
            match row.noted {
                // A plugin has no key to ask again with, and one past its life
                // would only make another.
                Noted::Asked(_) if matches!(c.account.provider, Provider::Plugin(_)) || age > notes::KEY_LIFE => {
                    eprintln!("[byo {}] a sandbox asked for {}s ago can't be looked for any more", c.account.id(), age);
                    note.forget().await;
                }
                Noted::Asked(ask) => ask_for(&c, &ask, note, None).await,
                Noted::Sandbox(id) => let_go(&c, Thing::Sandbox(id), note).await,
                Noted::Snapshot(name) => let_go(&c, Thing::Snapshot(name), note).await,
                Noted::Image => keep_image(&c, note, age).await,
            }
        });
    }
}

/// Deletes a noted `thing` unless a file names it: a crash between the two
/// writes leaves both. Not knowing is no reason to delete a base.
async fn let_go(c: &Conn, thing: Thing, note: Note) {
    match named(c.account, &thing).await {
        Ok(true) => note.forget().await,
        Ok(false) => drop(Loose::noted(c, thing, Some(note))),
        Err(e) => eprintln!("[byo {}] can't tell whether {thing:?} is in use: {e}", c.account.id()),
    }
}

/// Whether a base, the sign-ins or a task machine's row names `thing`.
async fn named(p: Account, thing: &Thing) -> Result<bool, String> {
    let said = |e: anyhow::Error| format!("{e:#}");
    let bases: Vec<BoatBase> = store::read_json(&bases_path(p).await?).await.map_err(said)?;
    Ok(match thing {
        Thing::Snapshot(name) => bases.iter().any(|b| b.snapshot.as_ref() == Some(name)),
        Thing::Sandbox(id) => {
            let home: Home = store::read_json(&home_path(p).await?).await.map_err(said)?;
            let rows = machines::try_load().await.map_err(said)?;
            home.sandbox.as_ref() == Some(id)
                || bases.iter().any(|b| b.sandbox.as_ref() == Some(id) || b.kept.as_ref() == Some(id))
                || rows.iter().any(|s| s.byo.as_deref() == Some(p.byo_mark(id).as_str()))
        }
    })
}

/// Dray's own image, its save cut off: kept once it is there, since it was
/// sealed before and is made only once. One that never comes is forgotten.
async fn keep_image(c: &Conn, note: Note, age: i64) {
    let _one = PREPARING.of(c.account).lock_owned().await;
    let kept = match c.snapshot_state(IMAGE_NAME).await {
        Ok(Snap::Ready) => edit_home(c.account, |h| h.image = Some(IMAGE_NAME.into())).await.is_ok(),
        Ok(Snap::Failed(_)) => c.delete_snapshot(IMAGE_NAME).await.is_ok(),
        Ok(Snap::Missing) => age > 60 * 60,
        _ => false,
    };
    if kept {
        note.forget().await;
    }
}

/// How often a sandbox whose answer got lost is asked for: over an hour, well
/// inside the day every provider keeps a key.
const LOST_ASKS: u32 = 16;

/// A sandbox or snapshot made on the reader's account that no file here names
/// yet. Dropped before it is [`Loose::kept`], by a failure or a cancel, it is
/// deleted, or it would bill the reader with nothing here that knows of it.
/// [`Busy`] all along, so a restart can't land before either, and noted, so a
/// crash can.
#[derive(Debug)]
#[must_use = "dropped, what it names is deleted"]
struct Loose(Option<(Conn, Thing, Busy, Option<Note>)>);

#[derive(Debug)]
enum Thing {
    Sandbox(String),
    Snapshot(String),
}

impl Loose {
    fn noted(c: &Conn, thing: Thing, note: Option<Note>) -> Loose {
        Loose(Some((c.clone(), thing, Busy::start(), note)))
    }

    /// Something already made, noted where that can be written: it goes
    /// either way.
    async fn made(c: &Conn, thing: Thing) -> Loose {
        let busy = Busy::start();
        let noted = match &thing {
            Thing::Sandbox(id) => Noted::Sandbox(id.clone()),
            Thing::Snapshot(name) => Noted::Snapshot(name.clone()),
        };
        let note = Note::new(c.account, noted).await.inspect_err(|e| eprintln!("[byo {}] couldn't note {thing:?}: {e}", c.account.id()));
        Loose(Some((c.clone(), thing, busy, note.ok())))
    }

    /// Something names it now. Its note goes after, and one a crash leaves is
    /// told by that name ([`let_go`]).
    fn kept(mut self) {
        let note = self.0.take().and_then(|(.., note)| note);
        if let (Some(note), Ok(runtime)) = (note, tokio::runtime::Handle::try_current()) {
            runtime.spawn(note.forget());
        }
    }
}

impl Drop for Loose {
    fn drop(&mut self) {
        let Some((c, thing, busy, note)) = self.0.take() else { return };
        // None as the process exits, when nothing could be sent anyway.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            // A restart waits out the first round, never an outage.
            let mut busy = Some(busy);
            // A day of trying every five minutes.
            for round in 0..288 {
                let gone = match &thing {
                    Thing::Sandbox(id) => delete_soon(&c, id).await,
                    // For twenty minutes: a save cut off as it was asked for
                    // may land after the first.
                    Thing::Snapshot(name) => match c.delete_snapshot(name).await {
                        Ok(()) => round >= 4,
                        Err(e) => {
                            eprintln!("[byo {}] could not delete snapshot {name}: {e}", c.account.id());
                            false
                        }
                    },
                };
                if gone {
                    if let Some(note) = note {
                        note.forget().await;
                    }
                    return;
                }
                busy.take();
                tokio::time::sleep(Duration::from_secs(300)).await;
            }
        });
    }
}

static MAKING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Held while the provider makes or deletes something no file here names, so
/// a restart that can wait doesn't lose it.
#[derive(Debug)]
struct Busy;

impl Busy {
    fn start() -> Busy {
        MAKING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        MAKING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Whether a restart now would cut off a base job, a task's start, or a
/// sandbox being made.
pub fn busy() -> bool {
    MAKING.load(std::sync::atomic::Ordering::SeqCst) > 0
        || builds().iter().any(|(_, h)| !h.is_finished())
        || !STARTS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// Writes a running machine's server files and starts its server again onto
/// them: a fork, which takes no files and carries its source's sealed disk,
/// and a create on a provider that takes none. `.dray/cloud-machine` goes
/// last and names the sandbox, which Dray's image reads against the
/// provider's own word on which machine it is before it trusts the rest.
async fn seed(c: &Conn, id: &str, token: &str, task: bool) -> Result<(), String> {
    for (path, text) in server_files(c.account, token, task) {
        c.put_file(id, path, &text).await?;
    }
    c.put_file(id, ".dray/cloud-machine", id).await?;
    exec(c, id, RESTART_SH, json!({}), 120).await?;
    relay(c, id).await
}

/// Starts [relay.py] where the provider's proxy needs it and it isn't
/// running: after a create, and after a stop that dropped memory.
async fn relay(c: &Conn, id: &str) -> Result<(), String> {
    if !c.account.relays() {
        return Ok(());
    }
    c.put_file(id, ".cache/dray-relay.py", RELAY_PY).await?;
    // Anchored to python3: on Agent37 the shell running this carries the
    // text, the relay's own path included, and a bare pattern found it.
    exec_detached(c, id, "pgrep -f '^python3 .*/dray-relay[.]py' >/dev/null || exec python3 \"$HOME/.cache/dray-relay.py\"", json!({})).await
}

/// Waits for the sandbox to run, then publishes its serve port, and answers
/// the URL its server is reached at.
async fn up(c: &Conn, id: &str) -> Result<String, String> {
    c.wait_running(id, START).await?;
    Ok(c.host(id).await?)
}

/// Deletes a sandbox a build leaves behind, trying again a little later
/// where the provider refuses. False where it still stands: one forgotten on
/// the reader's bill is never seen again.
async fn delete_soon(c: &Conn, id: &str) -> bool {
    for attempt in 0..4 {
        match c.delete(id).await {
            Ok(()) => return true,
            Err(e) => {
                eprintln!("[byo {}] could not delete {id} (try {}): {e}", c.account.id(), attempt + 1);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
    false
}

async fn exec(c: &Conn, id: &str, script: &str, env: Value, wait: u64) -> Result<Ran, String> {
    Ok(c.exec(id, script, &env, wait).await?)
}

async fn exec_detached(c: &Conn, id: &str, command: &str, env: Value) -> Result<(), String> {
    Ok(c.exec_detached(id, command, &env).await?)
}

/// Starts `command` detached, what its last run left at `left` under the home
/// gone first. The script clears that too, but not before a slow machine has
/// it running: a look meanwhile took the last run's verdict for this one's.
async fn launch(c: &Conn, id: &str, left: &str, command: &str, env: Value) -> Result<(), String> {
    let cleared = exec(c, id, "rm -rf \"$HOME/${DRAY_LEFT:?}\"", json!({ "DRAY_LEFT": left }), 30).await?;
    if cleared.exit != 0 {
        return Err(format!("Couldn't clear {left} on {id}."));
    }
    exec_detached(c, id, command, env).await
}

// The account.

/// What Settings shows of this server's connection to a provider account.
/// Never the key.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatAccount {
    pub connected: bool,
    /// Who the provider says the key belongs to, where it says.
    pub login: Option<String>,
    /// The org the key acts in, where the provider names one.
    #[serde(default)]
    pub org: Option<String>,
    /// Why the saved key no longer works, where it doesn't.
    pub error: Option<String>,
}

impl BoatAccount {
    fn checked(who: Result<sandbox::Who, (ConnectFailure, String)>) -> BoatAccount {
        match who {
            Ok(who) => BoatAccount { connected: true, login: who.login, org: who.org, error: None },
            Err((_, e)) => BoatAccount { connected: true, error: Some(e), ..Default::default() },
        }
    }
}

/// One account this server holds a key for, as Settings lists it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SandboxAccount {
    /// What every `boat_*` command's `provider` argument takes to act on it.
    pub id: String,
    pub provider: Provider,
    pub account: BoatAccount,
}

const NOT_A_KEY: &str = "That isn't a Boat API key.";
/// Boat's own; the others say theirs ("Instabox didn't accept that key.").
pub const KEY_REFUSED: &str = "Boat didn't accept that key.";
pub const CANT_LIST: &str = "That key can't list sandboxes.";

fn not_a_key(p: Provider) -> String {
    match p {
        Provider::Boat => NOT_A_KEY.into(),
        _ => format!("That isn't an {} API key.", p.label()),
    }
}

/// Counts a connect or disconnect `cmd` the app asked another server for,
/// whose refusal reaches it as text alone; that server leaves the count to
/// the app. A failed disconnect is no event.
pub fn count_connection(cmd: &str, provider: Provider, answer: Result<(), &str>) {
    let step = match (cmd, answer) {
        ("boat_disconnect", Ok(())) => SandboxStep::Disconnected,
        ("boat_disconnect", Err(_)) => return,
        (_, Ok(())) => SandboxStep::Connected,
        (_, Err(e)) => SandboxStep::Failed(failure_of(e)),
    };
    crate::analytics::sandbox(step, provider.metric());
}

/// A connect's refusal, read back off [`boat_connect`]'s own sentences.
fn failure_of(message: &str) -> ConnectFailure {
    if message.ends_with("couldn't be reached.") || message.ends_with("didn't answer in time.") {
        ConnectFailure::Unreachable
    } else if message.starts_with("That isn't a") && message.ends_with("API key.") {
        ConnectFailure::Malformed
    } else if message.ends_with("didn't accept that key.") {
        ConnectFailure::Rejected
    } else if message.starts_with(CANT_LIST) {
        ConnectFailure::NoAccess
    } else {
        ConnectFailure::Other
    }
}

/// This server's connection to one account, checked with it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_account(provider: Option<String>) -> BoatAccount {
    let Ok(p) = Account::from_arg(provider) else { return BoatAccount::default() };
    let Ok(c) = conn(p).await else { return BoatAccount::default() };
    BoatAccount::checked(c.verify().await)
}

/// Every account this server holds a key for, each checked with its provider.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn sandbox_accounts() -> Vec<SandboxAccount> {
    let checks = conns().await.into_iter().map(|c| async move {
        SandboxAccount { id: c.account.id(), provider: c.account.provider, account: BoatAccount::checked(c.verify().await) }
    });
    futures_util::future::join_all(checks).await
}

/// The plugins installed on this server (#2247), which Settings offers
/// beside the built-in providers.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn sandbox_plugins() -> Vec<plugin::SandboxPlugin> {
    plugin::ensure_loaded().await;
    plugin::installed().into_iter().map(plugin::SandboxPlugin::from).collect()
}

/// Emitted when `dray plugin` adds or removes one, and when a sandbox account or
/// tracker is connected or disconnected, so every open window reads again.
pub const PLUGINS_CHANGED: &str = "plugins_changed";

/// The plugin marketplace (#2257), read again where `fresh`.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn plugin_listings(fresh: bool) -> Result<Vec<market::PluginListing>, String> {
    market::listings(fresh).await
}

/// Installs a plugin: a marketplace name (`name@<sha>` for the commit the
/// reader was shown), a git URL or a folder on this server.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn plugin_add(source: String) -> Result<plugin::SandboxPlugin, String> {
    plugin::ensure_loaded().await;
    plugin::add(&source).await
}

/// Takes a plugin out, refused while an account on it is connected.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn plugin_remove(id: String) -> Result<(), String> {
    plugin::ensure_loaded().await;
    let id = id.trim().to_ascii_lowercase();
    let connected = match plugin::find_tracker(&id) {
        Some(_) => crate::issues::plugin::auth(&id).await.is_some(),
        None => conns().await.iter().any(|c| c.account.provider.id() == id),
    };
    plugin::remove(&id, connected).await
}

/// Keeps `key` here once the provider accepts it, replacing any before.
/// `provider` names the account: one not held yet is a new one.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_connect(key: String, provider: Option<String>) -> Result<BoatAccount, String> {
    plugin::ensure_loaded().await;
    let p = Account::from_arg(provider)?;
    let connected = connect(Target::Account(p), key).await;
    // A remote reader's app counts it instead, as it does a session.
    if !crate::analytics::client_counts() {
        let step = match &connected {
            Ok(_) => SandboxStep::Connected,
            Err((why, _)) => SandboxStep::Failed(*why),
        };
        crate::analytics::sandbox(step, p.provider.metric());
    }
    connected.map(|(_, checked)| checked).map_err(|(_, e)| e)
}

/// Keeps `key` as a new account on `provider`, or as the one it was before
/// a remove, so its bases and machines come back with it. The server picks
/// the id: one picked by an app that had not read every account yet
/// replaced the key of one it had not seen.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn sandbox_add(key: String, provider: String) -> Result<SandboxAccount, String> {
    plugin::ensure_loaded().await;
    let p = Provider::parse(&provider).ok_or_else(|| format!("{provider} isn't a sandbox provider"))?;
    let added = connect(Target::Add(p), key).await;
    if !crate::analytics::client_counts() {
        let step = match &added {
            Ok(_) => SandboxStep::Connected,
            Err((why, _)) => SandboxStep::Failed(*why),
        };
        crate::analytics::sandbox(step, p.metric());
    }
    let (account, checked) = added.map_err(|(_, e)| e)?;
    Ok(SandboxAccount { id: account.id(), provider: p, account: checked })
}

pub const ALREADY_CONNECTED: &str = "That key is connected already.";

enum Target {
    Account(Account),
    Add(Provider),
}

/// Held from the duplicate check to the save, or two connects of one key
/// both pass the check while each waits on its provider.
static CONNECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn connect(to: Target, key: String) -> Result<(Account, BoatAccount), (ConnectFailure, String)> {
    let provider = match to {
        Target::Account(a) => a.provider,
        Target::Add(p) => p,
    };
    let key = key.trim().to_string();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return Err((ConnectFailure::Malformed, not_a_key(provider)));
    }
    let _one = CONNECTING.lock().await;
    let _across = store::lock_across_processes(KEYS_SEEN).await;
    let held = conns().await;
    let account = match to {
        Target::Account(a) => a,
        Target::Add(p) => pick(p, &key, &held).await,
    };
    // A second row for the same key would only make the same sandboxes twice.
    if held.iter().any(|c| c.account != account && c.key == key) {
        return Err((ConnectFailure::Other, ALREADY_CONNECTED.into()));
    }
    let c = Conn { account, key };
    let who = c.verify().await?;
    crate::issues::set_credential(&account.key_name(), Some(&c.key)).await.map_err(|e| (ConnectFailure::Save, e))?;
    remember(account, &c.key).await;
    Ok((account, BoatAccount::checked(Ok(who))))
}

/// Which key each account last held, as a hash, kept past a remove so the
/// same key added again finds its account.
const KEYS_SEEN: &str = "sandbox-keys";

async fn keys_seen() -> std::collections::BTreeMap<String, String> {
    match store::config_dir().await {
        Ok(dir) => store::read_json(&dir.join(format!("{KEYS_SEEN}.json"))).await.unwrap_or_default(),
        Err(_) => Default::default(),
    }
}

fn fingerprint(key: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(key.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Callers hold [`KEYS_SEEN`]'s lock.
async fn remember(account: Account, key: &str) {
    let mut seen = keys_seen().await;
    let print = fingerprint(key);
    if seen.get(&account.id()) == Some(&print) {
        return;
    }
    seen.insert(account.id(), print);
    let Ok(dir) = store::config_dir().await else { return };
    let Ok(body) = serde_json::to_vec_pretty(&seen) else { return };
    if let Err(e) = store::write_atomic(&dir.join(format!("{KEYS_SEEN}.json")), body).await {
        eprintln!("[byo_boat] could not save {KEYS_SEEN}.json: {e:#}");
    }
}

/// The account a new key on `provider` goes to: the one it held before, else
/// the provider's first while that is free and no other key's, else a new one.
async fn pick(provider: Provider, key: &str, held: &[Conn]) -> Account {
    let held: Vec<Account> = held.iter().map(|c| c.account).collect();
    pick_in(provider, &fingerprint(key), &held, &keys_seen().await)
}

fn pick_in(provider: Provider, print: &str, held: &[Account], seen: &std::collections::BTreeMap<String, String>) -> Account {
    let free = |a: Account| !held.contains(&a) && seen.get(&a.id()).is_none_or(|p| p == print);
    let before = seen.iter().filter(|(_, p)| *p == print).filter_map(|(id, _)| Account::parse(id));
    if let Some(a) = before.filter(|a| a.provider == provider).find(|a| free(*a)) {
        return a;
    }
    std::iter::once(0)
        .chain(std::iter::repeat_with(|| uuid::Uuid::new_v4().as_u128() as u32))
        .map(|slot| Account { provider, slot })
        .find(|a| free(*a))
        .expect("an endless supply of slots")
}

/// Forgets the key. Machines and bases already made stay in the account,
/// and come back when the same key is added again.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_disconnect(provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    let _one = CONNECTING.lock().await;
    let _across = store::lock_across_processes(KEYS_SEEN).await;
    if let Ok(c) = conn(p).await {
        remember(p, &c.key).await;
    }
    crate::issues::set_credential(&p.key_name(), None).await?;
    if !crate::analytics::client_counts() {
        crate::analytics::sandbox(SandboxStep::Disconnected, p.provider.metric());
    }
    Ok(())
}

// Sign-ins.

/// The reader's one sandbox for sign-ins: Claude, Codex and GitHub are signed
/// in on it once and it is kept stopped. Every base starts as a fork of it,
/// so the logins ride the reader's own provider, from one of their sandboxes
/// to the next; a sign-in after a base was built is copied in machine to
/// machine ([`copy_logins`]). One per provider.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Home {
    #[serde(default)]
    sandbox: Option<String>,
    /// When it was last stopped, for [`watch`]'s wake inside Boat's 14 days.
    #[serde(default)]
    kept_at: Option<String>,
    #[serde(default)]
    signed_in: SignIns,
    /// The Dray release on it, read when it was made or last updated.
    #[serde(default)]
    dray: Option<String>,
    /// The agents on it, read when it was made, one was installed there or its
    /// agents were last updated. None for one from before Dray read them.
    #[serde(default)]
    agents: Option<BaseAgents>,
    /// As [`BoatBase::dray_tried`].
    #[serde(default)]
    dray_tried: Option<String>,
    /// As [`BoatBase::agents_checked_at`].
    #[serde(default)]
    agents_checked_at: Option<String>,
    /// Dray's image, saved in the reader's account as [`IMAGE_NAME`] once
    /// made, on a provider Dray shares none on. Boat's is Dray's own.
    #[serde(default)]
    image: Option<String>,
    /// What each added ACP agent's sign-in changed under the home folder, by
    /// agent id: carried to every base with [`LOGIN_FILES`].
    #[serde(default)]
    acp_files: std::collections::BTreeMap<String, Vec<String>>,
}

/// What the home sandbox is signed in to, as each sign-in last finished there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignIns {
    #[serde(default)]
    pub claude: Option<SignedIn>,
    #[serde(default)]
    pub codex: Option<SignedIn>,
    #[serde(default)]
    pub github: Option<SignedIn>,
    #[serde(default)]
    pub grok: Option<SignedIn>,
    #[serde(default)]
    pub fx: Option<SignedIn>,
    #[serde(default)]
    pub pi: Option<SignedIn>,
    #[serde(default)]
    pub omp: Option<SignedIn>,
    #[serde(default)]
    pub opencode: Option<SignedIn>,
    #[serde(default)]
    pub antigravity: Option<SignedIn>,
    /// The agents beyond Claude, Codex and GitHub the reader added, by
    /// [`login.sh`]'s name for each, in the order added. Each is on the
    /// sandbox, installed there where Dray's image lacked it.
    #[serde(default)]
    pub added: Vec<String>,
    /// Added ACP agents signed in on the sandbox, by agent id.
    #[serde(default)]
    pub acp: std::collections::BTreeMap<String, SignedIn>,
}

impl SignIns {
    fn slot(&mut self, agent: &str) -> &mut Option<SignedIn> {
        match agent {
            "claude" => &mut self.claude,
            "codex" => &mut self.codex,
            "grok" => &mut self.grok,
            "fx" => &mut self.fx,
            "pi" => &mut self.pi,
            "omp" => &mut self.omp,
            "opencode" => &mut self.opencode,
            "antigravity" => &mut self.antigravity,
            _ => &mut self.github,
        }
    }

    /// Whether a base can be set up: GitHub to clone with, and an agent to
    /// run its tasks ("connect gh and at least one agent").
    fn ready_for_bases(&self) -> bool {
        let agent = [&self.claude, &self.codex, &self.grok, &self.fx, &self.pi, &self.omp, &self.opencode, &self.antigravity];
        self.github.is_some() && (agent.iter().any(|a| a.is_some()) || !self.acp.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignedIn {
    /// Who, as the agent's own CLI reports it: GitHub's user name, Codex's
    /// email. Claude's setup token carries no profile scope, so its CLI
    /// cannot say and this is none.
    #[serde(default)]
    pub who: Option<String>,
    /// The plan, as the CLI names it (`plus`, `pro`…). Codex's alone.
    #[serde(default)]
    pub plan: Option<String>,
    pub at: String,
    /// The method's label where it was a pasted key ("Anthropic API key"),
    /// none for the agent's own login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub method: Option<String>,
}

/// Codex's account as its own app-server reports it, `account/read` without
/// a refresh, so no token moves and none is read.
/// The server is held open until it answers, then killed; nothing of it may
/// keep Boat's output open, or the command waits out the `sleep`.
const CODEX_ACCOUNT_SH: &str = r#"f=$(mktemp)
{ printf '%s\n' '{"id":0,"method":"initialize","params":{"clientInfo":{"name":"dray","version":"0"}}}' '{"method":"initialized"}' '{"id":1,"method":"account/read","params":{"refreshToken":false}}'; sleep 30; } 2>/dev/null </dev/null | codex app-server >"$f" 2>/dev/null &
p=$!
for _ in $(seq 60); do grep -m1 '"id":1' "$f" && break; sleep 0.5; done
kill $p 2>/dev/null; rm -f "$f"; true"#;

/// Email and plan out of Codex's `account/read` answer, where it has them.
fn codex_account(line: &str) -> (Option<String>, Option<String>) {
    let account = serde_json::from_str::<Value>(line.trim()).ok().and_then(|v| v.pointer("/result/account").cloned());
    let field = |name: &str| {
        account.as_ref().and_then(|a| a.get(name)).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
    };
    (field("email"), field("planType").filter(|p| p != "unknown"))
}

/// Who `agent` is signed in as on sandbox `id`, asked of its own CLI.
async fn signed_in_as(c: &Conn, id: &str, agent: &str) -> (Option<String>, Option<String>) {
    let ask = |script: &'static str| async move { exec(c, id, script, json!({}), 40).await.ok().map(|r| r.stdout) };
    match agent {
        "gh" => {
            let who = ask("gh api user --jq .login 2>/dev/null").await.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            (who, None)
        }
        "codex" => ask(CODEX_ACCOUNT_SH).await.map(|s| codex_account(&s)).unwrap_or_default(),
        // The Google account agy's own sign-in file names, and nothing else
        // of the file.
        "antigravity" => {
            let script = "python3 -c 'import json,os; print(json.load(open(os.path.expanduser(\"~/.gemini/antigravity-cli/antigravity-oauth-token\"))).get(\"id_token_email\") or \"\")' 2>/dev/null";
            let who = ask(script).await.map(|s| s.trim().to_string()).filter(|s| s.contains('@'));
            (who, None)
        }
        _ => (None, None),
    }
}

static HOME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn home_path(p: Account) -> Result<std::path::PathBuf, String> {
    Ok(store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(p.file("home")))
}

async fn read_home(p: Account) -> Home {
    let Ok(path) = home_path(p).await else { return Home::default() };
    store::read_json(&path).await.unwrap_or_default()
}

async fn edit_home<T>(p: Account, change: impl FnOnce(&mut Home) -> T) -> Result<T, String> {
    let held = (HOME.lock().await, store::lock_across_processes(&p.file("home")).await);
    let mut home = read_home(p).await;
    let out = change(&mut home);
    let body = serde_json::to_string_pretty(&home).map_err(|e| e.to_string())?;
    store::write_durable(&home_path(p).await?, body, held).await.map_err(|e| format!("{e:#}"))?;
    Ok(out)
}

/// What the home sandbox is signed in to. Read off what Dray kept, so the
/// page never wakes a sandbox to draw itself.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_ins(provider: Option<String>) -> Result<SignIns, String> {
    Ok(read_home(Account::from_arg(provider)?).await.signed_in)
}

/// One per provider, held while Dray's image is made there, so two sign-ins
/// or builds never make it twice.
static PREPARING: PerAccount<tokio::sync::Mutex<()>> = PerAccount::new();

/// What a sandbox with no base starts from: Boat's shared image, else Dray's
/// image in the reader's own account, made the first time it is wanted.
async fn image(c: &Conn, step: &(impl Fn(&str) + Sync)) -> Result<String, String> {
    if c.account.provider == Provider::Boat {
        return Ok(boat_api::image());
    }
    // Saves no snapshots: each sandbox starts on the stock image and has
    // Dray installed on it ([`ready_stock`]).
    if !c.account.snapshots() {
        return Ok(stock(c.account.provider).to_string());
    }
    let _one = PREPARING.of(c.account).lock_owned().await;
    if let Some(name) = read_home(c.account).await.image {
        if c.snapshot_state(&name).await? == Snap::Ready {
            return Ok(name);
        }
    }
    step("Preparing sandbox");
    let note = prepare_image(c).await?;
    edit_home(c.account, |h| h.image = Some(IMAGE_NAME.into())).await?;
    note.forget().await;
    Ok(IMAGE_NAME.into())
}

/// Where a sandbox with no base starts: `image`, as the provider names it.
fn from_image(p: Provider, image: &str) -> Source<'_> {
    match p {
        Provider::Boat => Source::Image(image),
        _ if !p.snapshots() => Source::Image(image),
        _ => Source::Snapshot(image),
    }
}

/// The template a provider's stock sandbox starts from, where Dray's image
/// is made.
fn stock(p: Provider) -> &'static str {
    match p {
        Provider::Boat => "",
        Provider::Instabox => instabox::STOCK,
        Provider::Agent37 => agent37::STOCK,
        Provider::E2b => e2b::STOCK,
        Provider::Plugin(id) => plugin::find(id).map_or("", |a| a.manifest.image.as_str()),
    }
}

/// Makes Dray's image in the reader's account: a stock sandbox runs Dray's
/// own cloud-image.sh detached, ten minutes or more, then is sealed with no
/// login on it, saved as [`IMAGE_NAME`] and deleted.
async fn prepare_image(c: &Conn) -> Result<Note, String> {
    let size = c.account.default_size();
    let (begun, loose) = match begin_with(c, Source::Image(stock(c.account.provider)), "dray-image", size, Vec::new()).await {
        Ok(made) => made,
        Err(e) => return Err(Box::pin(size_refusal(c, size, e)).await),
    };
    let id = match c.finish(begun).await {
        Ok(id) => id,
        Err(e) => return Err(Box::pin(size_refusal(c, size, e)).await),
    };
    let made = async {
        c.wait_running(&id, START).await?;
        install_dray(c, &id).await?;
        let seal = format!("rm -rf \"$HOME/.cache/dray-prepare\"; \"$HOME/.local/bin/dray-cloud\" seal >/dev/null 2>&1\n{SEAL_SH}");
        if !exec(c, &id, &seal, json!({}), 300).await?.stdout.contains("sealed") {
            return Err("Couldn't ready Dray's image to save.".into());
        }
        c.delete_snapshot(IMAGE_NAME).await?;
        let note = Note::new(c.account, Noted::Image).await?;
        ask_to_save(c, &id, IMAGE_NAME).await?;
        saved_snapshot(c, IMAGE_NAME).await?;
        Ok(note)
    }
    .await;
    if delete_soon(c, &id).await {
        loose.kept();
    }
    made
}

/// Runs Dray's own cloud-image.sh on a stock sandbox and waits for it.
async fn install_dray(c: &Conn, id: &str) -> Result<(), String> {
    c.put_file(id, ".cache/dray-prepare/cloud-image.sh", CLOUD_IMAGE_SH).await?;
    c.put_file(id, ".cache/dray-prepare/prepare.sh", PREPARE_SH).await?;
    launch(c, id, ".cache/dray-prepare/status", "bash -l $HOME/.cache/dray-prepare/prepare.sh", json!({})).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(45 * 60);
    let read = "cat \"$HOME/.cache/dray-prepare/status\" 2>/dev/null || echo running";
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        match exec(c, id, read, json!({}), 30).await?.stdout.trim() {
            "done" => return Ok(()),
            "failed" => {
                let tail = "grep -v '^\\s*$' \"$HOME/.cache/dray-prepare/log\" | tail -n 3 | cut -c1-300";
                let said = exec(c, id, tail, json!({}), 30).await.map(|r| r.stdout).unwrap_or_default();
                return Err(format!("Couldn't make Dray's image on {}: {}", c.label(), said.trim()));
            }
            _ if tokio::time::Instant::now() > deadline => return Err("Making Dray's image took over 45 minutes.".into()),
            _ => {}
        }
    }
}

/// Installs Dray on a sandbox made from the stock image, where its plugin
/// saves no snapshots to keep Dray's image in. A no-op everywhere else.
async fn ready_stock(c: &Conn, id: &str) -> Result<(), String> {
    if c.account.snapshots() {
        return Ok(());
    }
    install_dray(c, id).await
}

/// The home sandbox, running: woken where it sleeps, made from Dray's image
/// where there is none or the provider has dropped it. `step` hears which it
/// is doing, for a sign-in to say so.
async fn home_up(c: &Conn, step: &(impl Fn(&str) + Sync)) -> Result<String, String> {
    let p = c.account;
    if let Some(id) = read_home(p).await.sandbox {
        match c.get(&id).await {
            Ok(sandbox) if !sandbox.failed() => {
                if !sandbox.running() {
                    step("Starting sandbox");
                    c.resume(&id).await?;
                }
                c.wait_running(&id, START).await?;
                return Ok(id);
            }
            Err(e) if !e.not_found() => return Err(e.into()),
            // Gone, and its sign-ins with it.
            _ => {}
        }
    }
    let from = image(c, step).await?;
    step("Creating sandbox");
    let token = mint_token();
    let (id, loose) = create(c, from_image(p.provider, &from), "Dray sign-ins", &token, p.default_size(), false).await?;
    let image = read_home(p).await.image;
    edit_home(p, |h| *h = Home { sandbox: Some(id.clone()), image, ..Default::default() }).await?;
    loose.kept();
    c.wait_running(&id, START).await?;
    ready_stock(c, &id).await?;
    if !p.files_at_create() {
        seed(c, &id, &token, false).await?;
    }
    let dray = dray_on(c, &id).await;
    edit_home(p, |h| h.dray = dray).await?;
    note_home_agents(c, &id).await;
    Ok(id)
}

/// A sign-in under way: the page to open, and the code to type there where
/// the login shows one.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseSignIn {
    pub url: String,
    pub code: Option<String>,
}

/// An agent Settings › Sandboxes signs in on Boat, as [login.sh] names it.
struct Agent {
    id: &'static str,
    label: &'static str,
    bin: &'static str,
    /// What installs it where the sandbox lacks it. GitHub's CLI has no
    /// installer here: Dray's image always carries it.
    harness: Option<Harness>,
    /// Whether its page hands back a code to paste into Dray: Claude's.
    paste: bool,
    /// Its login's command line as [login.sh] runs it, to end that one alone.
    login: &'static str,
}

const AGENTS: [Agent; 9] = [
    Agent { id: "claude", label: "Claude", bin: "claude", harness: Some(Harness::ClaudeCode), paste: true, login: "claude setup-token" },
    Agent { id: "codex", label: "Codex", bin: "codex", harness: Some(Harness::Codex), paste: false, login: "codex login --device-auth" },
    Agent { id: "gh", label: "GitHub", bin: "gh", harness: None, paste: false, login: "gh auth login -h github.com -p https --insecure-storage -w -s workflow" },
    Agent { id: "grok", label: "Grok", bin: "grok", harness: Some(Harness::Grok), paste: false, login: "grok login --device-auth" },
    Agent { id: "fx", label: "fx", bin: "fx", harness: Some(Harness::Fx), paste: false, login: "fx login vercel" },
    Agent { id: "pi", label: "pi", bin: "pi", harness: Some(Harness::Pi), paste: false, login: "pi auth login openai-codex" },
    Agent { id: "omp", label: "omp", bin: "omp", harness: Some(Harness::Omp), paste: false, login: "omp login openai-codex-device" },
    Agent { id: "opencode", label: "OpenCode", bin: "opencode", harness: Some(Harness::OpenCode), paste: false, login: "opencode auth login openai" },
    // Google's page hands back a code, as Claude's does. `agy` has no login
    // subcommand: run bare, it signs in first.
    Agent { id: "antigravity", label: "Antigravity", bin: "agy", harness: Some(Harness::Antigravity), paste: true, login: "agy" },
];

fn agent_of(id: &str) -> Result<&'static Agent, String> {
    AGENTS.iter().find(|a| a.id == id).ok_or_else(|| format!("Dray can't sign in {id} on a sandbox."))
}

/// Where each vendor's installer puts its binary, for a shell whose `PATH`
/// was read before the install.
const AGENT_DIRS: &str = "$HOME/.local/bin:$HOME/.opencode/bin:$HOME/.grok/bin:$HOME/.fx/bin:$HOME/.pi/bin";

/// Bun 1.4 or newer where the sandbox's is older or missing (#2296): omp asks
/// for it, and images saved before it carried Bun 1.3. Bun's own installer, to
/// `~/.bun`, linked ahead of a root-owned copy elsewhere on `PATH`.
const BUN_SH: &str = r#"export PATH="$HOME/.local/bin:$HOME/.bun/bin:$PATH"
case "$(bun --version 2>/dev/null)" in
  1.[4-9]* | 1.[1-9][0-9]* | [2-9]*) ;;
  *) curl -fsSL https://bun.sh/install | bash >/dev/null 2>&1 && mkdir -p "$HOME/.local/bin" && ln -sf "$HOME/.bun/bin/bun" "$HOME/.local/bin/bun" ;;
esac
bun --version"#;

/// Puts `agent` on the sandbox where it is missing, with the vendor's own
/// installer, and notes it added.
async fn ensure_installed(c: &Conn, id: &str, agent: &Agent, step: &(impl Fn(&str) + Sync)) -> Result<(), String> {
    install_missing(c, id, agent, step).await?;
    if !matches!(agent.id, "claude" | "codex" | "gh") {
        edit_home(c.account, |h| {
            if !h.signed_in.added.iter().any(|a| a == agent.id) {
                h.signed_in.added.push(agent.id.to_string());
            }
        })
        .await?;
    }
    if let (Some(harness), Some(agents)) = (agent.harness, read_home(c.account).await.agents) {
        if !agents.on.contains_key(&harness.wire_name()) {
            note_home_agents(c, id).await;
        }
    }
    Ok(())
}

/// Reads the sign-ins sandbox's agents into its record. Best effort: unread,
/// the next daily check reads them itself.
async fn note_home_agents(c: &Conn, id: &str) {
    let on = agents::read(c, id).await;
    let _ = edit_home(c.account, |h| match on {
        Ok(on) => h.agents.get_or_insert_default().read(on),
        Err(_) => h.agents = None,
    })
    .await;
}

/// Puts `agent` on the sandbox where it is missing, with the vendor's own
/// installer.
async fn install_missing(c: &Conn, id: &str, agent: &Agent, step: &(impl Fn(&str) + Sync)) -> Result<(), String> {
    let find = format!("PATH=\"{AGENT_DIRS}:$PATH\"; command -v \"$DRAY_BIN\" >/dev/null && echo found; true");
    let env = json!({ "DRAY_BIN": agent.bin });
    let found = exec(c, id, &find, env.clone(), 30).await?.stdout.contains("found");
    if !found {
        let harness = agent.harness.ok_or_else(|| format!("{} isn't on the sandbox.", agent.label))?;
        step(&format!("Installing {}", agent.label));
        // Its last line is the installer's reason, where it failed.
        let install = format!(
            "{} >/tmp/dray-install.log 2>&1\n{find}\ngrep -v '^\\s*$' /tmp/dray-install.log | tail -n1 | cut -c1-300",
            harness.unix_install_command()
        );
        let ran = exec(c, id, &install, env, 600).await?;
        if !ran.stdout.lines().any(|l| l == "found") {
            let said = ran.stdout.lines().filter(|l| *l != "found").next_back().unwrap_or_default().trim().to_string();
            return Err(if said.is_empty() { format!("Couldn't install {}.", agent.label) } else { said });
        }
    }
    if agent.id == "omp" {
        exec(c, id, BUN_SH, json!({}), 300).await?;
    }
    Ok(())
}

/// Held while a sign-in readies the home sandbox and starts its login, so two
/// at once never make two sandboxes, and a cancelled one has ended before the
/// next begins.
static OPENING: PerAccount<tokio::sync::Mutex<()>> = PerAccount::new();

/// What [`open_sign_in`] answers for a sign-in cancelled before its login.
const CANCELLED: &str = "Cancelled.";

/// Starts `agent`'s login on the home sandbox, making, waking and installing
/// as needed, and answers its link and code. `live` is asked once the sandbox
/// is ready: false, and no login starts. Hold [`OPENING`] around it.
async fn open_sign_in(
    c: &Conn,
    agent: &Agent,
    step: &(impl Fn(&str) + Sync),
    live: &(impl Fn() -> bool + Sync),
) -> Result<(String, BaseSignIn), String> {
    let id = home_up(c, step).await?;
    ensure_installed(c, &id, agent, step).await?;
    if !live() {
        return Err(CANCELLED.into());
    }
    // One already running counts down from its last resume, not from now.
    if let Err(e) = c.keep_awake(&id).await {
        eprintln!("[byo {}] couldn't keep the sign-ins sandbox up: {e}", c.account.id());
    }
    step("Starting sign-in");
    c.put_file(&id, ".cache/dray-login/login.sh", LOGIN_SH).await?;
    if agent.id == "omp" {
        c.put_file(&id, ".cache/dray-login/keyring.py", KEYRING_PY).await?;
        c.put_file(&id, ".cache/dray-login/keyring.sh", KEYRING_SH).await?;
    }
    let left = format!(".cache/dray-login/{}", agent.id);
    launch(c, &id, &left, &format!("bash -l $HOME/.cache/dray-login/login.sh {}", agent.id), json!({})).await?;
    // Only the files the script writes for this are read.
    let script = r#"
d="$HOME/.cache/dray-login/$DRAY_AGENT"
for _ in $(seq 100); do [ -s "$d/url" ] || [ -s "$d/status" ] && break; sleep 1; done
[ -s "$d/url" ] && printf 'url=%s\n' "$(cat "$d/url")"
[ -s "$d/code" ] && printf 'code=%s\n' "$(cat "$d/code")"
[ -s "$d/error" ] && printf 'error=%s\n' "$(head -c 300 "$d/error")"
true
"#;
    let ran = exec(c, &id, script, json!({ "DRAY_AGENT": agent.id }), 130).await?;
    let field = |name: &str| ran.stdout.lines().find_map(|l| l.strip_prefix(&format!("{name}=")).map(str::to_string));
    let Some(url) = field("url").filter(|u| u.starts_with("https://")) else {
        return Err(field("error").unwrap_or_else(|| "The sign-in didn't show a link.".into()));
    };
    Ok((id, BaseSignIn { url, code: field("code") }))
}

/// Starts `agent`'s own login on the home sandbox and answers its link and
/// code. The app since #1906 uses [`boat_sign_in_start`], which says each
/// step as it goes; this stays for an app before it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in(agent: String, provider: Option<String>) -> Result<BaseSignIn, String> {
    let p = Account::from_arg(provider)?;
    let agent = agent_of(&agent)?;
    let c = conn(p).await?;
    let _one = OPENING.of(p).lock_owned().await;
    Ok(open_sign_in(&c, agent, &|_: &str| {}, &|| true).await?.1)
}

async fn home_sandbox(p: Account) -> Result<String, String> {
    read_home(p).await.sandbox.ok_or_else(|| "Start the sign-in again.".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum SignInState {
    /// Making the sandbox ready and starting the login.
    Working,
    /// On the reader, at the login's page.
    Waiting,
    /// A pasted code on its way to the login.
    Checking,
    Done,
    Failed,
}

/// One sign-in as its dialog draws it, read with [`boat_sign_in_progress`].
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SignInProgress {
    pub agent: String,
    /// The step it is on, labelled for the dialog: "Creating sandbox".
    pub step: String,
    pub state: SignInState,
    pub url: Option<String>,
    pub code: Option<String>,
    /// Whether the page gives back a code to paste here.
    pub paste: bool,
    /// Why it failed: Boat's words, or the login's own.
    pub error: Option<String>,
    /// Failed because the reader took longer than the login waits, or its
    /// sandbox stopped under it: a fresh start gives a new link.
    pub expired: bool,
}

/// The sign-in under way here on each provider, one at a time, and its
/// generation: a new start or a cancel moves it on, and a step from an older
/// one is dropped.
static PROGRESS: PerAccount<std::sync::Mutex<(u64, Option<SignInProgress>)>> = PerAccount::new();
/// When a waiting sign-in last asked the sandbox, so polling stays cheap.
static ASKED: PerAccount<std::sync::Mutex<Option<std::time::Instant>>> = PerAccount::new();

fn progress(p: Account) -> Option<SignInProgress> {
    PROGRESS.of(p).lock().unwrap().1.clone()
}

/// Changes sign-in `generation`'s progress; false once a newer one took over.
fn advance(p: Account, generation: u64, change: impl FnOnce(&mut SignInProgress)) -> bool {
    let slot = PROGRESS.of(p);
    let mut held = slot.lock().unwrap();
    match (held.0 == generation, held.1.as_mut()) {
        (true, Some(now)) => {
            change(now);
            true
        }
        _ => false,
    }
}

fn live_generation(p: Account) -> u64 {
    PROGRESS.of(p).lock().unwrap().0
}

/// Starts `agent`'s sign-in and answers at once; the dialog follows it with
/// [`boat_sign_in_progress`]. One already under way for `agent` is answered
/// rather than started twice; one for another agent is left to the reader.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_start(agent: String, provider: Option<String>) -> Result<SignInProgress, String> {
    let p = Account::from_arg(provider)?;
    let found = agent_of(&agent)?;
    let c = conn(p).await?;
    if let Some(now) = progress(p).filter(|p| p.agent == agent && !matches!(p.state, SignInState::Done | SignInState::Failed)) {
        return Ok(now);
    }
    let first = SignInProgress {
        agent: agent.clone(),
        step: "Starting sign-in".into(),
        state: SignInState::Working,
        url: None,
        code: None,
        paste: found.paste,
        error: None,
        expired: false,
    };
    let generation = {
        let slot = PROGRESS.of(p);
        let mut held = slot.lock().unwrap();
        held.0 += 1;
        held.1 = Some(first.clone());
        held.0
    };
    *ASKED.of(p).lock().unwrap() = None;
    tokio::spawn(async move {
        let _one = OPENING.of(p).lock_owned().await;
        let step = |label: &str| {
            advance(p, generation, |p| p.step = label.to_string());
        };
        let live = || live_generation(p) == generation;
        let opened = open_sign_in(&c, found, &step, &live).await;
        let waiting = if found.paste { "Waiting for the code".to_string() } else { format!("Waiting for {}", found.label) };
        let rest = match opened {
            Ok((id, start)) => {
                let kept = advance(p, generation, |p| {
                    p.step = waiting;
                    p.state = SignInState::Waiting;
                    p.url = Some(start.url);
                    p.code = start.code;
                });
                // Cancelled while its login started: ended here instead.
                if kept {
                    tokio::spawn(keep_up(c.clone(), generation, id));
                } else {
                    stop_login(&c, &id, found).await;
                }
                !kept
            }
            // A newer sign-in, waiting on the lock, wants the sandbox up.
            Err(e) if e == CANCELLED => progress(p).is_none(),
            Err(e) => advance(p, generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(e);
            }),
        };
        if rest {
            if let Some(id) = read_home(p).await.sandbox {
                rest_home(&c, &id).await;
            }
        }
    });
    Ok(first)
}

/// Stores a pasted API key on the sign-ins sandbox where each agent reads one,
/// the key riding the environment alone, never a command line or the output:
/// Claude's in `claude.env` in place of a setup token, which the server's unit
/// reads; Codex's through `codex login --with-api-key` on stdin; pi's in its
/// own `auth.json`; omp's through `omp auth import -`, with the keyring its
/// store is sealed under. Exit 3 is the agent refusing it.
const KEY_SH: &str = r#"set -u
export PATH="$HOME/.local/bin:$HOME/.pi/bin:$PATH"
case $DRAY_AGENT in
  claude)
    mkdir -p "$HOME/.config/dray" "$HOME/.config/systemd/user/dray.service.d" || exit 1
    # Made anew, so it is owner-only whatever mode the old one had.
    rm -f "$HOME/.config/dray/claude.env"
    (umask 077; printf 'ANTHROPIC_API_KEY=%s\n' "$DRAY_KEY" >"$HOME/.config/dray/claude.env") || exit 1
    printf '[Service]\nEnvironmentFile=-%%h/.config/dray/claude.env\n' \
      >"$HOME/.config/systemd/user/dray.service.d/claude-login.conf" || exit 1 ;;
  codex)
    printf '%s' "$DRAY_KEY" | codex login --with-api-key >/dev/null 2>&1 || exit 3 ;;
  pi)
    mkdir -p "$HOME/.pi/agent" || exit 1
    python3 -c '
import json, os
p = os.path.expanduser("~/.pi/agent/auth.json")
try:
    auth = json.load(open(p))
except FileNotFoundError:
    auth = {}
auth[os.environ["DRAY_PROVIDER"]] = {"type": "api_key", "key": os.environ["DRAY_KEY"]}
t = p + ".dray"
with os.fdopen(os.open(t, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
    json.dump(auth, f, indent=2)
os.replace(t, p)' >/dev/null 2>&1 || exit 1 ;;
  omp)
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"
    # Opened here as login.sh does, for a sandbox on an image older than
    # dray-serve's own opening of it (#2296).
    sh -c "$DRAY_KEYRING_SH" >/dev/null 2>&1
    python3 -c '
import json, os
print(json.dumps({"version": 1, "credentials": [{"provider": os.environ["DRAY_PROVIDER"],
    "credential": {"type": "api_key", "key": os.environ["DRAY_KEY"]}}]}))' | omp auth import - >/dev/null 2>&1 || exit 3
    # As login.sh does after omp's own login: its store is sealed with a key
    # in the keyring, which goes with it.
    python3 -c 'import os, sqlite3; sqlite3.connect(os.path.expanduser("~/.omp/agent/agent.db")).execute("PRAGMA wal_checkpoint(TRUNCATE)")' 2>/dev/null
    mkdir -p "$HOME/.config/dray"
    python3 -c "$DRAY_KEYRING_PY" dump "$HOME/.config/dray/keyring.json" >/dev/null 2>&1 ;;
  *) exit 2 ;;
esac
echo stored"#;

/// Whether `key` can be handed to `agent` on a sandbox. Claude's lands in an
/// env file a shell sources, so it is held to what Anthropic's keys are made of.
fn key_shape_ok(agent: &str, key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 4096
        && if agent == "claude" {
            key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        } else {
            key.chars().all(|c| c.is_ascii_graphic())
        }
}

/// Signs `agent` in on the sign-ins sandbox with a pasted API key instead of
/// its own login. Answers at once like [`boat_sign_in_start`], and the dialog
/// follows it the same way. `auth` and `key_provider` must be what
/// [`crate::accounts::sign_in_choices`] offers.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_key(
    agent: String,
    auth: String,
    key_provider: Option<String>,
    key: String,
    provider: Option<String>,
) -> Result<SignInProgress, String> {
    let p = Account::from_arg(provider)?;
    let found = agent_of(&agent)?;
    let harness = found.harness.ok_or("GitHub takes no key here.")?;
    let choices = crate::accounts::sign_in_choices(harness);
    let option = choices
        .options
        .into_iter()
        .find(|o| o.needs_key && o.id == auth)
        .ok_or_else(|| format!("{} takes no key here.", found.label))?;
    let key_provider = key_provider.filter(|k| !k.is_empty());
    if !choices.providers.is_empty() && !key_provider.as_deref().is_some_and(|k| choices.providers.iter().any(|c| c.id == k)) {
        return Err("Pick a provider first.".into());
    }
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err("Paste a key first.".into());
    }
    if !key_shape_ok(found.id, &key) {
        return Err("That doesn't look like an API key.".into());
    }
    let c = conn(p).await?;
    let first = SignInProgress {
        agent: agent.clone(),
        step: "Checking key".into(),
        state: SignInState::Working,
        url: None,
        code: None,
        paste: false,
        error: None,
        expired: false,
    };
    let generation = {
        let slot = PROGRESS.of(p);
        let mut held = slot.lock().unwrap();
        held.0 += 1;
        held.1 = Some(first.clone());
        held.0
    };
    *ASKED.of(p).lock().unwrap() = None;
    tokio::spawn(async move {
        // Before anything wakes: a refused key leaves the sandbox, and a login
        // already on it, as they were.
        if let Err(e) = key_check::check((found.id, found.label), key_provider.as_deref(), &key).await {
            advance(p, generation, |p| {
                p.state = SignInState::Failed;
                p.error = Some(e);
            });
            return;
        }
        if live_generation(p) != generation {
            return;
        }
        let _one = OPENING.of(p).lock_owned().await;
        let step = |label: &str| {
            advance(p, generation, |p| p.step = label.to_string());
        };
        let live = || live_generation(p) == generation;
        let stored: Result<(), String> = async {
            let id = home_up(&c, &step).await?;
            ensure_installed(&c, &id, found, &step).await?;
            if !live() {
                return Err(CANCELLED.into());
            }
            step("Saving key");
            let mut env = json!({ "DRAY_AGENT": found.id, "DRAY_KEY": key, "DRAY_PROVIDER": key_provider.unwrap_or_default() });
            if found.id == "omp" {
                env["DRAY_KEYRING_PY"] = KEYRING_PY.into();
                env["DRAY_KEYRING_SH"] = KEYRING_SH.into();
            }
            let ran = exec(&c, &id, KEY_SH, env, 120).await?;
            if ran.exit == 3 {
                return Err(format!("{} refused the key.", found.label));
            }
            if !ran.stdout.contains("stored") {
                return Err("Couldn't save the key on the sandbox.".into());
            }
            let signed = SignedIn { who: None, plan: None, at: now_rfc3339(), method: Some(option.label) };
            note_signed_in(&c, found.id, signed).await
        }
        .await;
        match stored {
            Ok(()) => {
                advance(p, generation, |p| {
                    p.state = SignInState::Done;
                    p.step = "Signed in".into();
                });
            }
            Err(e) if e == CANCELLED => {}
            Err(e) => {
                advance(p, generation, |p| {
                    p.state = SignInState::Failed;
                    p.error = Some(e);
                });
            }
        }
        if let Some(id) = read_home(p).await.sandbox {
            rest_home(&c, &id).await;
        }
    });
    Ok(first)
}

/// The sign-in under way here, none where there is none. While it waits on
/// the reader, the sandbox is asked how it stands at most every 3 seconds.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_progress(provider: Option<String>) -> Result<Option<SignInProgress>, String> {
    let p = Account::from_arg(provider)?;
    let Some(now) = progress(p) else { return Ok(None) };
    if now.state != SignInState::Waiting {
        return Ok(Some(now));
    }
    {
        let slot = ASKED.of(p);
        let mut asked = slot.lock().unwrap();
        if asked.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            return Ok(Some(now));
        }
        *asked = Some(std::time::Instant::now());
    }
    check_waiting(p, &conn(p).await?).await?;
    Ok(progress(p))
}

/// Held while a sign-in's verdict is read and recorded, so the dialog's poll,
/// [`keep_up`] and a pasted code never note one sign-in twice.
static CHECKING: PerAccount<tokio::sync::Mutex<()>> = PerAccount::new();

/// Moves a sign-in waiting on the reader on to its login's verdict, where
/// the login has one.
async fn check_waiting(p: Account, c: &Conn) -> Result<(), String> {
    let _one = CHECKING.of(p).lock_owned().await;
    let generation = live_generation(p);
    let Some(now) = progress(p).filter(|n| n.state == SignInState::Waiting) else { return Ok(()) };
    let id = home_sandbox(p).await?;
    let settled = settle_waking(c, &id, &now.agent).await?;
    conclude(p, generation, &settled);
    Ok(())
}

/// Keeps the sign-ins sandbox up while sign-in `generation` waits on the
/// reader, however long they take at the page: Boat stops a sandbox a set
/// time after its last resume, busy or idle, and a login stopped under the
/// reader refused the code they came back with (#2103). Each minute it also
/// reads the login, so one that ended is said, and its sandbox stopped, with
/// no dialog open to ask.
async fn keep_up(c: Conn, generation: u64, id: String) {
    let p = c.account;
    for minute in 1u64.. {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let waiting = progress(p).is_some_and(|n| matches!(n.state, SignInState::Waiting | SignInState::Checking));
        if live_generation(p) != generation || !waiting {
            return;
        }
        // Well inside every provider's idle stop, which is 30 minutes.
        if minute % 5 == 0 {
            if let Err(e) = c.keep_awake(&id).await {
                eprintln!("[byo {}] couldn't keep the sign-ins sandbox up: {e}", p.id());
            }
        }
        if let Err(e) = check_waiting(p, &c).await {
            eprintln!("[byo {}] couldn't read the sign-in: {e}", p.id());
        }
    }
}

/// What a sign-in says once [`settle`] has its login's verdict. False once a
/// newer sign-in took over.
fn conclude(p: Account, generation: u64, settled: &Settled) -> bool {
    match settled {
        Settled::Waiting => true,
        Settled::Done => advance(p, generation, |p| {
            p.state = SignInState::Done;
            p.step = "Signed in".into();
        }),
        Settled::Failed(why) => advance(p, generation, |p| {
            p.state = SignInState::Failed;
            p.error = Some(why.clone());
        }),
        Settled::Expired => advance(p, generation, |p| {
            p.state = SignInState::Failed;
            p.step = "Sign-in expired".into();
            p.error = Some(EXPIRED.into());
            p.expired = true;
        }),
    }
}

/// Said for a sign-in whose login is gone with no verdict.
const EXPIRED: &str = "The sign-in expired before the code came back. Start it again for a new link.";

#[derive(Debug, PartialEq, Eq)]
enum Settled {
    Waiting,
    Done,
    Failed(String),
    /// The login timed out on the reader, or died with its sandbox.
    Expired,
}

/// Where a login stands. Whether its process lives is read before its
/// verdict, and login.sh writes the verdict before it drops `pid` and exits,
/// so a login gone with none is one that died, never one finishing.
const SETTLE_SH: &str = r#"d="$HOME/.cache/dray-login/$DRAY_AGENT"
pid=$(cat "$d/pid" 2>/dev/null) && grep -qa 'dray-login/login' "/proc/$pid/cmdline" 2>/dev/null && echo alive
echo "status=$(cat "$d/status" 2>/dev/null)"
[ -e "$d/expired" ] && echo expired
printf 'error=%s\n' "$(head -c 300 "$d/error" 2>/dev/null | tr '\n' ' ')"
true"#;

/// [`SETTLE_SH`]'s answer. One with no status line says nothing, and waits.
fn settled_of(out: &str) -> Settled {
    let field = |name: &str| out.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
    let has = |line: &str| out.lines().any(|l| l.trim() == line);
    let Some(status) = field("status=") else { return Settled::Waiting };
    match status {
        "done" => Settled::Done,
        "failed" if has("expired") => Settled::Expired,
        "failed" => Settled::Failed(field("error=").filter(|e| !e.is_empty()).unwrap_or("The sign-in didn't finish.").into()),
        _ if has("alive") => Settled::Waiting,
        _ => Settled::Expired,
    }
}

/// Where `agent`'s login on the home sandbox stands. A finished one is
/// noted, and the sandbox stopped once no sign-in is left running on it.
async fn settle(c: &Conn, id: &str, agent: &str) -> Result<Settled, String> {
    let ran = exec(c, id, SETTLE_SH, json!({ "DRAY_AGENT": agent }), 30).await?;
    let settled = settled_of(&ran.stdout);
    match settled {
        Settled::Waiting => return Ok(settled),
        Settled::Done => {
            let (who, plan) = signed_in_as(c, id, agent).await;
            note_signed_in(c, agent, SignedIn { who, plan, at: now_rfc3339(), method: None }).await?;
        }
        Settled::Failed(_) | Settled::Expired => {}
    }
    rest_home_later(c, id);
    Ok(settled)
}

/// [`settle`], waking the sandbox where it stopped under the login. Boat
/// keeps a stopped machine ten minutes, and a resume within them usually
/// finds the login still running, so the reader's code can still land.
async fn settle_waking(c: &Conn, id: &str, agent: &str) -> Result<Settled, String> {
    match settle(c, id, agent).await {
        Ok(settled) => Ok(settled),
        Err(e) => match wake_home(c, id).await {
            Ok(true) => settle(c, id, agent).await,
            Ok(false) => Ok(Settled::Expired),
            Err(_) => Err(e),
        },
    }
}

/// Brings the sign-ins sandbox back where it stopped. False where it is gone.
async fn wake_home(c: &Conn, id: &str) -> Result<bool, String> {
    match c.get(id).await {
        Ok(sandbox) if sandbox.failed() => Ok(false),
        Ok(sandbox) => {
            if sandbox.stopped() {
                c.resume(id).await?;
            }
            if !sandbox.running() {
                c.wait_running(id, START).await?;
            }
            Ok(true)
        }
        Err(e) if e.not_found() => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Records `agent` signed in on the sign-ins sandbox and has every base take
/// the login: a building one once its build ends.
async fn note_signed_in(c: &Conn, agent: &str, signed: SignedIn) -> Result<(), String> {
    edit_home(c.account, |h| *h.signed_in.slot(agent) = Some(signed)).await?;
    logins_changed(c).await
}

/// Has every base take the sign-ins sandbox's logins again: a building one
/// once its build ends.
async fn logins_changed(c: &Conn) -> Result<(), String> {
    let p = c.account;
    edit_bases(p, |bases| {
        for b in bases.iter_mut().filter(|b| b.ready() || b.status == BaseStatus::Building) {
            b.logins_due = true;
            logins_wait().insert(build_key(p, &b.repo), LoginsWait { asked: true, ..Default::default() });
        }
    })
    .await?;
    let c = c.clone();
    tokio::spawn(async move { copy_logins_due(&c).await });
    Ok(())
}

/// What this server knows of a base's due logins past `logins_due`.
#[derive(Clone, Copy, Default)]
struct LoginsWait {
    /// The reader signed in since: its job starts at once and shows its failure.
    asked: bool,
    /// How long the last job nobody asked for left the next one, and since when.
    held: Option<(tokio::time::Instant, Duration)>,
}

impl LoginsWait {
    /// After a failed job nobody asked for: each one starts a sandbox on the
    /// reader's bill, so the wait doubles, from ten minutes to a day.
    fn longer(self) -> LoginsWait {
        let wait = self.held.map_or(Duration::from_secs(10 * 60), |(_, last)| (last * 2).min(Duration::from_secs(24 * 60 * 60)));
        LoginsWait { asked: false, held: Some((tokio::time::Instant::now(), wait)) }
    }

    fn over(self) -> bool {
        self.held.is_none_or(|(since, wait)| since.elapsed() >= wait)
    }
}

/// Changed only within an edit of the bases, so it never parts from `logins_due`.
static LOGINS_WAIT: std::sync::Mutex<std::collections::BTreeMap<String, LoginsWait>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn logins_wait() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<String, LoginsWait>> {
    LOGINS_WAIT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every login file an agent or GitHub writes on the sign-ins sandbox, under
/// its home: what a base takes when a sign-in there changes.
const LOGIN_FILES: &str = ".config/dray/claude.env .config/systemd/user/dray.service.d/claude-login.conf \
.codex/auth.json .config/gh/hosts.yml .grok/auth.json .fx/auth.json .pi/agent/auth.json \
.local/share/opencode/auth.json .gemini/antigravity-cli/antigravity-oauth-token \
.omp/agent/agent.db .omp/agent/agent.db-wal .config/dray/keyring.json";

/// [`LOGIN_FILES`] and every file an added agent's sign-in wrote.
fn login_files(home: &Home) -> String {
    let mut files: Vec<&str> = LOGIN_FILES.split_whitespace().collect();
    for path in home.acp_files.values().flatten() {
        if !files.contains(&path.as_str()) {
            files.push(path);
        }
    }
    files.join(" ")
}

/// Packs the login files there are, sealed with `DRAY_SEAL`: a key minted for
/// this one copy, riding the environment alone, so the output a provider may
/// keep of a command is ciphertext. Read through once first: just after a wake
/// Boat still brings the disk in, and tar exits 1 on a file it calls changed
/// as it was read (#2822, measured). `tr`, not `-w0`, which a Mac's `base64` may
/// not take: the tests run this there.
const LOGINS_OUT_SH: &str = r#"set -o pipefail
cd "$HOME" || exit 1
set --
for f in $DRAY_FILES; do [ -f "$f" ] && set -- "$@" "$f"; done
[ $# -gt 0 ] || { echo none; exit 0; }
cat "$@" >/dev/null
echo; tar czf - "$@" | openssl enc -aes-256-cbc -pbkdf2 -pass env:DRAY_SEAL | base64 | tr -d '\n'"#;

/// Unpacks [`LOGINS_OUT_SH`]'s bundle over a base's own logins, and points
/// git at gh's again, as the sign-in did.
/// The sealed copy rides the script, which goes on stdin, where `@SEALED@`
/// stands: Boat refuses an env past 32KB, and an added agent's files pass it.
const LOGINS_IN_SH: &str = r#"set -o pipefail
cd "$HOME" || exit 1
base64 -d <<'DRAY_SEALED' | openssl enc -d -aes-256-cbc -pbkdf2 -pass env:DRAY_SEAL | tar xzf - || exit 1
@SEALED@
DRAY_SEALED
if [ -f .config/gh/hosts.yml ]; then gh auth setup-git >/dev/null 2>&1; fi
echo copied"#;

/// Tries at packing the logins, and the wait between two: a sandbox just woken
/// can fail the first.
const READ_TRIES: usize = 3;
const READ_AGAIN: Duration = Duration::from_secs(2);

/// Jobs waiting to read the sign-ins sandbox, so only the last one stops it.
static READING_HOME: PerAccount<std::sync::atomic::AtomicUsize> = PerAccount::new();

/// The logins on sign-ins sandbox `home`, sealed under `key`, for
/// [`copy_logins`]: woken to read them, and stopped again by the last reader.
/// `None` where it is gone or holds none.
async fn read_logins(c: Conn, home: String, key: String) -> Result<Option<String>, String> {
    let c = &c;
    let p = c.account;
    let reading = READING_HOME.of(p);
    reading.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let _one = OPENING.of(p).lock_owned().await;
    let read: Result<Option<String>, String> = async {
        match c.get(&home).await {
            Ok(sandbox) if sandbox.failed() => return Ok(None),
            Ok(sandbox) if !sandbox.running() => c.resume(&home).await?,
            Ok(_) => {}
            Err(e) if e.not_found() => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
        c.wait_running(&home, START).await?;
        let files = login_files(&read_home(p).await);
        for at in 1..=READ_TRIES {
            let ran = exec(c, &home, &format!("{GH_FILE_SH}\n{LOGINS_OUT_SH}"), json!({ "DRAY_FILES": files, "DRAY_SEAL": key }), 120).await?;
            let sealed = ran.stdout.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or_default().to_string();
            if ran.exit == 0 && !sealed.is_empty() {
                return Ok(Some(sealed).filter(|s| s != "none"));
            }
            // Never the output itself, here or in the error: it is the logins.
            let said = if sealed.is_empty() { "no output" } else { "some output" };
            eprintln!("[byo {}] reading the sign-ins, try {at} of {READ_TRIES}: exit {}, {said}", p.id(), ran.exit);
            if at < READ_TRIES {
                tokio::time::sleep(READ_AGAIN).await;
            }
        }
        Err(format!("Couldn't read the sign-ins on {}.", c.label()))
    }
    .await;
    if reading.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 1 {
        rest_home(c, &home).await;
    }
    read
}

/// Copies every login the sign-ins sandbox holds onto sandbox `id`, machine to
/// machine through this server's own provider calls: read there sealed under
/// a key minted here, which reaches each sandbox in its environment alone, and
/// never written to this server's disk or any log. Agents the reader added
/// are installed first where the base lacks them. False where there is no
/// sign-ins sandbox to copy from.
async fn copy_logins(c: &Conn, id: &str) -> Result<bool, String> {
    let p = c.account;
    let Some(home) = read_home(p).await.sandbox else { return Ok(false) };
    let key = mint_token();
    // On a task of its own: a build cancelled here must not leave the sandbox
    // it woke running, nor its count up, which would keep every later rest off.
    let read = tokio::spawn(read_logins(c.clone(), home, key.clone()));
    let Some(sealed) = read.await.map_err(|e| e.to_string())?? else { return Ok(false) };
    for agent in read_home(p).await.signed_in.added.iter().filter_map(|a| agent_of(a).ok()) {
        ensure_installed(c, id, agent, &|_: &str| {}).await?;
    }
    let ran = exec(c, id, &LOGINS_IN_SH.replace("@SEALED@", &sealed), json!({ "DRAY_SEAL": key }), 120).await?;
    if !ran.stdout.contains("copied") {
        return Err("Couldn't copy the sign-ins onto the base.".into());
    }
    Ok(true)
}

/// Starts a sign-ins job on every base a sign-in has changed since it took
/// its logins, and isn't running another job: after a sign-in, after each job
/// ends, and on [`watch`]'s minute, which picks them up after a restart. One
/// that failed with nobody asking is left for its [`LoginsWait`].
/// Boxed: a job's end calls it, and the cycle through [`start`] otherwise
/// leaves no future the compiler can prove `Send`.
fn copy_logins_due(c: &Conn) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
    Box::pin(async move {
        let p = c.account;
        let due: Vec<String> = read_bases(p)
            .await
            .into_iter()
            .filter(|b| b.logins_due && b.ready() && b.setup.is_some() && b.status != BaseStatus::Building)
            .filter(|b| logins_wait().get(&build_key(p, &b.repo)).is_none_or(|w| w.over()))
            .map(|b| b.repo)
            .collect();
        for repo in due {
            if let Err(e) = start(c.clone(), repo.clone(), BaseJob::SignIns, Work::SignIns).await {
                eprintln!("[byo {}] couldn't copy the sign-ins to {repo}'s base: {e}", p.id());
            }
        }
    })
}

/// Types the pasted code into the login whose page gave it — Claude's or
/// Antigravity's — through the login's own open pipe, `/proc/<pid>/fd/3`:
/// Boat can retire a new sandbox's home while the login runs, and the path
/// then names a copy nothing reads, so the write timed out. Then Enter on its
/// own: Claude's terminal reads a run with
/// a newline inside as text, and a newline is never Enter there, which left
/// every sign-in waiting out its 15 minutes (#1906).
/// Waits up to a minute for the login's verdict.
/// Every write is bounded, so a login that stopped reading fails here at
/// once (exit 4) rather than holding the command open, and one that drew
/// nothing after the code fails as exit 5: both read as Claude not answering
/// otherwise, a minute on.
const CODE_SH: &str = r#"d="$HOME/.cache/dray-login/$DRAY_AGENT"
pid=$(cat "$d/pid" 2>/dev/null) || exit 3
p=/proc/$pid/fd/3; log=/proc/$pid/fd/4
[ -p "$p" ] || exit 3
before=$(stat -L -c %s "$log" 2>/dev/null || echo 0)
timeout 5 sh -c 'printf "%s" "$DRAY_CODE" > "$1"' _ "$p" || exit 4
sleep 0.3
timeout 5 sh -c 'printf "\r" > "$1"' _ "$p" || exit 4
for _ in $(seq 60); do [ -s "$d/status" ] && break; sleep 1; done
[ -s "$d/status" ] || [ "$(stat -L -c %s "$log" 2>/dev/null || echo 0)" -gt "$before" ] || exit 5
true"#;

/// Hands Claude's sign-in the code its page showed, and waits for Claude's
/// answer: its refusal comes back in its own words.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_code(code: String, provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 2000 || code.chars().any(char::is_control) {
        return Err("Paste the code the page showed.".into());
    }
    let (c, id) = (conn(p).await?, home_sandbox(p).await?);
    // The sign-in under way names whose page gave the code; Claude's where an
    // older app sent one with none recorded.
    let agent = progress(p)
        .and_then(|p| AGENTS.iter().find(|a| a.id == p.agent && a.paste))
        .unwrap_or(&AGENTS[0]);
    // Past the dialog's poll and keep_up, which would read this login's
    // verdict too.
    let _one = CHECKING.of(p).lock_owned().await;
    let generation = live_generation(p);
    advance(p, generation, |p| {
        p.state = SignInState::Checking;
        p.step = "Checking code".into();
        p.error = None;
    });
    // A sandbox stopped under the login is woken first: its login may live.
    let sent = match wake_home(&c, &id).await {
        Ok(true) => exec(&c, &id, CODE_SH, json!({ "DRAY_CODE": code, "DRAY_AGENT": agent.id }), 90).await,
        Ok(false) => Ok(Ran { exit: 3, stdout: String::new() }),
        Err(e) => Err(e),
    };
    let outcome = match sent {
        // The login is gone: its verdict where it left one, else expired.
        Ok(ran) if ran.exit == 3 => match settle(&c, &id, agent.id).await {
            Ok(Settled::Waiting) => Settled::Failed("That sign-in has ended. Start it again.".into()),
            Ok(settled) => settled,
            Err(_) => Settled::Expired,
        },
        Ok(ran) if ran.exit == 4 || ran.exit == 5 => {
            Settled::Failed(format!("{}'s sign-in didn't take the code. Start it again.", agent.label))
        }
        Ok(_) => settle(&c, &id, agent.id).await?,
        Err(e) => Settled::Failed(e),
    };
    let outcome = match outcome {
        Settled::Waiting => {
            stop_login(&c, &id, agent).await;
            rest_home(&c, &id).await;
            Settled::Failed(format!("{} didn't answer. Start the sign-in again.", agent.label))
        }
        settled => settled,
    };
    conclude(p, generation, &outcome);
    match outcome {
        Settled::Done => Ok(()),
        Settled::Failed(why) => Err(why),
        _ => Err(EXPIRED.into()),
    }
}

/// Where `agent`'s sign-in stands: `waiting`, `done` or `failed`. The app
/// since #1906 reads [`boat_sign_in_progress`]; this stays for one before it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_state(agent: String, provider: Option<String>) -> Result<String, String> {
    let p = Account::from_arg(provider)?;
    agent_of(&agent)?;
    let (c, id) = (conn(p).await?, home_sandbox(p).await?);
    Ok(match settle(&c, &id, &agent).await? {
        Settled::Waiting => "waiting",
        Settled::Done => "done",
        Settled::Failed(_) | Settled::Expired => "failed",
    }
    .into())
}

/// [`rest_home`] behind whoever is on the sandbox now: checked and stopped
/// with no turn taken, it went under a sign-in that started in between.
fn rest_home_later(c: &Conn, id: &str) {
    let (c, id) = (c.clone(), id.to_string());
    tokio::spawn(async move {
        let _one = OPENING.of(c.account).lock_owned().await;
        rest_home(&c, &id).await;
    });
}

/// A job's use of the sign-ins sandbox, which nothing stops meanwhile. Taken
/// under [`OPENING`], or a stop already deciding would miss it.
struct UsingHome(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl UsingHome {
    fn start(p: Account) -> UsingHome {
        let using = READING_HOME.of(p);
        using.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        UsingHome(using)
    }
}

impl Drop for UsingHome {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Stops the home sandbox once no sign-in runs on it. Best effort: Boat's
/// own auto-stop catches one left running. Hold [`OPENING`] around it.
async fn rest_home(c: &Conn, id: &str) {
    let p = c.account;
    // Held open for a terminal, or a base still reading the logins off it.
    if HOME_OPEN.of(p).load(std::sync::atomic::Ordering::SeqCst) || READING_HOME.of(p).load(std::sync::atomic::Ordering::SeqCst) > 0 {
        return;
    }
    let busy = exec(c, id, "pgrep -f 'dray-login/login[.]sh' >/dev/null && echo busy || true", json!({}), 30).await;
    if busy.is_ok_and(|r| r.stdout.trim() == "busy") {
        return;
    }
    if c.stop(id).await.is_ok() {
        let _ = edit_home(p, |h| h.kept_at = Some(now_rfc3339())).await;
    }
}

/// Ends `agent`'s login on the home sandbox, leaving any other running.
async fn stop_login(c: &Conn, id: &str, agent: &Agent) {
    let kill = "pkill -f \"dray-login/login.sh $DRAY_AGENT\"; pkill -f \"$DRAY_LOGIN\"; true";
    let _ = exec(c, id, kill, json!({ "DRAY_AGENT": agent.id, "DRAY_LOGIN": agent.login }), 30).await;
}

/// Set while the reader signs an added agent in on the sign-ins sandbox
/// through its own terminal, so nothing stops the sandbox under them.
static HOME_OPEN: PerAccount<std::sync::atomic::AtomicBool> = PerAccount::new();

/// The sandbox's login keyring to a file and back ([keyring.py]).
const KEYRING_PY: &str = include_str!("../keyring.py");
/// Opens the login keyring where no dray-serve has ([keyring.sh]).
const KEYRING_SH: &str = include_str!("../keyring.sh");
/// Waits up to 30s for the machine's server, which starts after Boat's own
/// agent has reset the keyrings at boot: run before that, the fix is wiped.
const AFTER_SERVE_SH: &str = "for _ in $(seq 60); do pgrep -x dray-serve >/dev/null && break; sleep 0.5; done";

/// Opens a task machine's keyring with no prompt ([keyring.sh]) before any
/// agent runs there, which a dray-serve from before keyring.sh never does: a
/// base carries the one it was saved with, and omp, hung on the keyring's
/// prompt, never comes back even once it opens (#2351). Never fails the
/// start or wake, since every other agent runs without it.
async fn open_keyring(c: &Conn, id: &str) {
    let script = format!("{AFTER_SERVE_SH}\n{KEYRING_SH}");
    if let Err(e) = exec(c, id, &script, json!({ "DRAY_KEYRING_PY": KEYRING_PY }), 60).await {
        eprintln!("[byo {}] couldn't open {id}'s keyring: {e}", c.account.id());
    }
}

/// The home folder's files as `path<TAB>mtime<TAB>size`, sorted, short of
/// what no sign-in needs carried and what the machine itself writes
/// meanwhile: Dray's own state and checkout, the provider's (`.ascii` holds
/// the box's host token), browser profiles, shell files, caches, logs,
/// sessions, history, a process's run state, and anything a megabyte or
/// more. A path with a space is dropped, since [`LOGINS_OUT_SH`] splits its
/// list on them.
const ACP_LIST_SH: &str = r#"cd "$HOME" || exit 1
list() {
  find . -xdev \( -path ./dray -o -path ./.dray -o -path ./.config/dray -o -path ./.local/share/keyrings \
    -o -path ./.ascii -o -path ./.config/google-chrome -o -path ./.config/chromium -o -path ./.mozilla -o -path ./.pki \
    -o -path ./.local/bin -o -path ./.local/state -o -path ./.npm -o -path ./.bun -o -path ./.cargo -o -path ./.rustup \
    -o -name .cache -o -name cache -o -name logs -o -name log -o -name debug -o -name run -o -name sessions \
    -o -name terminal-sessions -o -name tmp -o -name node_modules -o -name .git \) -prune \
    -o -type f -size -1024k ! -name '*.lock' ! -name '*history' ! -name 'history.*' ! -name '.*rc' ! -name '.*profile' \
    ! -name .lesshst ! -name .viminfo ! -name '*.ready' ! -name '*.pid' ! -name '*.claim' ! -name '*-shm' \
    ! -name '*-journal' ! -name LOG ! -name 'LOG.old' ! -name 'stats.db*' \
    -printf '%P\t%T@\t%s\n' 2>/dev/null | grep -v '[[:space:]].*[[:space:]].*[[:space:]]' | LC_ALL=C sort
}
d="$HOME/.cache/dray-acp"; mkdir -p "$d" || exit 1"#;

/// Notes the home folder as it is before `DRAY_AGENT` signs in. A note left
/// by a sign-in closed early stands, or what that one wrote would be missed.
const ACP_BEFORE_SH: &str = r#"{ [ -f "$d/$DRAY_AGENT.before" ] || list >"$d/$DRAY_AGENT.before"; } && echo noted"#;

/// The files changed since [`ACP_BEFORE_SH`], one path a line, then the
/// login keyring written whole to `.config/dray/keyring.json`, which
/// keyring.sh puts back at a machine's start.
const ACP_AFTER_SH: &str = r#"[ -f "$d/$DRAY_AGENT.before" ] || { echo "no before" >&2; exit 3; }
list >"$d/$DRAY_AGENT.after" || exit 1
LC_ALL=C comm -13 "$d/$DRAY_AGENT.before" "$d/$DRAY_AGENT.after" | cut -f1 | LC_ALL=C sort -u
rm -f "$d/$DRAY_AGENT.before" "$d/$DRAY_AGENT.after"
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
export DBUS_SESSION_BUS_ADDRESS="${DBUS_SESSION_BUS_ADDRESS:-unix:path=$XDG_RUNTIME_DIR/bus}"
python3 -c "$DRAY_KEYRING_PY" dump "$HOME/.config/dray/keyring.json" >/dev/null 2>&1 && echo .config/dray/keyring.json
true"#;

/// An added agent's id as it may reach a shell: what `acp_agent` allows.
fn acp_id_ok(agent: &str) -> Result<(), String> {
    let ok = !agent.is_empty() && agent.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if ok { Ok(()) } else { Err(format!("{agent} isn't an added agent's id.")) }
}

/// The sign-ins sandbox as a server the app can open a terminal on, so an
/// added agent signs in there through its own command: hosted, given a token
/// minted here, and saved as a machine [`tend`] leaves alone. Answers its
/// machine id; one still answering is reused.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_connect(provider: Option<String>) -> Result<String, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let _one = OPENING.of(p).lock_owned().await;
    HOME_OPEN.of(p).store(true, std::sync::atomic::Ordering::SeqCst);
    let opened = async {
        let id = home_up(&c, &|_: &str| {}).await?;
        if let Err(e) = c.keep_awake(&id).await {
            eprintln!("[byo {}] couldn't keep the sign-ins sandbox up: {e}", p.id());
        }
        let mark = p.byo_mark(&id);
        let ask = |saved: Saved| async move { machines::call(&saved, "list_session_index_items", json!({ "archived": false })).await };
        for saved in byo_machines(p).await.into_iter().filter(|s| s.byo.as_deref() == Some(mark.as_str())) {
            if !saved.unfinished_byo() && ask(saved.clone()).await.is_ok() {
                return Ok(saved.id);
            }
            let _ = machines::remove(&saved.id).await;
        }
        let url = up(&c, &id).await?;
        let token = mint_token();
        seed(&c, &id, &token, false).await?;
        let row = machines::add_unfinished_byo(&mark, p.provider.id(), &token).await?;
        let saved = Saved { url: machines::normalize(&url)?, off: false, ..row.clone() };
        let started = tokio::time::Instant::now();
        let deadline = started + START;
        loop {
            match ask(saved.clone()).await {
                Ok(_) => break,
                Err(_) if !HOME_OPEN.of(p).load(std::sync::atomic::Ordering::SeqCst) => {
                    let _ = machines::remove(&row.id).await;
                    return Err("The sign-in was closed.".into());
                }
                Err(e) if tokio::time::Instant::now() > deadline => {
                    let _ = machines::remove(&row.id).await;
                    return Err(format!("The sign-ins sandbox started, but Dray never answered on it. Last try: {e}"));
                }
                Err(_) => tokio::time::sleep(sandbox::look_again(started)).await,
            }
        }
        machines::finish_byo(&row.id, &url).await.map(|s| s.id)
    }
    .await;
    if opened.is_err() {
        HOME_OPEN.of(p).store(false, std::sync::atomic::Ordering::SeqCst);
        if let Some(id) = read_home(p).await.sandbox {
            rest_home_later(&c, &id);
        }
    }
    opened
}

/// Takes the sign-ins sandbox's connection away and lets it stop, behind a
/// connect still waking it: that one would finish with nothing left to end it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_disconnect(provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    // Before the lock too: an open still waiting on its server gives up on it.
    HOME_OPEN.of(p).store(false, std::sync::atomic::Ordering::SeqCst);
    let _one = OPENING.of(p).lock_owned().await;
    HOME_OPEN.of(p).store(false, std::sync::atomic::Ordering::SeqCst);
    let Some(id) = read_home(p).await.sandbox else { return Ok(()) };
    let mark = p.byo_mark(&id);
    for saved in byo_machines(p).await.into_iter().filter(|s| s.byo.as_deref() == Some(mark.as_str())) {
        machines::remove(&saved.id).await?;
    }
    rest_home(&c, &id).await;
    Ok(())
}

/// Notes the sign-ins sandbox's home folder before added agent `agent` signs
/// in there, so [`boat_home_acp_finish`] can tell what the sign-in wrote.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_acp_begin(agent: String, provider: Option<String>) -> Result<(), String> {
    acp_id_ok(&agent)?;
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let id = home_sandbox(p).await?;
    let ran = exec(&c, &id, &format!("{ACP_LIST_SH}\n{ACP_BEFORE_SH}"), json!({ "DRAY_AGENT": agent }), 120).await?;
    if !ran.stdout.contains("noted") {
        return Err("Couldn't read the sign-ins sandbox before the sign-in.".into());
    }
    Ok(())
}

/// Records what added agent `agent`'s sign-in changed on the sign-ins
/// sandbox, with its login keyring, has every base take them as it takes
/// the built-in logins, and closes the sandbox's connection. Only the paths
/// leave the sandbox here; the files go sealed, by [`copy_logins`].
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_acp_finish(agent: String, provider: Option<String>) -> Result<SignIns, String> {
    acp_id_ok(&agent)?;
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let id = home_sandbox(p).await?;
    let script = format!("{ACP_LIST_SH}\n{ACP_AFTER_SH}");
    let ran = exec(&c, &id, &script, json!({ "DRAY_AGENT": agent, "DRAY_KEYRING_PY": KEYRING_PY }), 120).await?;
    if ran.exit != 0 {
        return Err("Couldn't read what the sign-in changed. Start it again.".into());
    }
    let changed: Vec<String> = ran.stdout.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    if changed.len() > 200 {
        return Err(format!("The sign-in changed {} files, too many to carry to every task.", changed.len()));
    }
    let signed = SignedIn { who: None, plan: None, at: now_rfc3339(), method: None };
    let signed_in = edit_home(p, |h| {
        let kept = h.acp_files.entry(agent.clone()).or_default();
        for path in changed {
            if !kept.contains(&path) {
                kept.push(path);
            }
        }
        h.signed_in.acp.insert(agent.clone(), signed);
        h.signed_in.clone()
    })
    .await?;
    logins_changed(&c).await?;
    boat_home_disconnect(Some(p.id())).await?;
    Ok(signed_in)
}

/// Ends a sign-in the reader closed before it finished. One still making
/// its sandbox is left to finish that, and ends itself before its login.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_sign_in_cancel(provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    let was = {
        let slot = PROGRESS.of(p);
        let mut held = slot.lock().unwrap();
        held.0 += 1;
        held.1.take()
    };
    // One still opening ends itself, holding the lock the next one waits on.
    let Some(was) = was.filter(|p| p.state != SignInState::Working) else { return Ok(()) };
    // Behind any key save that started meanwhile, so the sandbox is never
    // stopped under it.
    let _one = OPENING.of(p).lock_owned().await;
    let (c, id) = (conn(p).await?, home_sandbox(p).await?);
    if let Ok(agent) = agent_of(&was.agent) {
        stop_login(&c, &id, agent).await;
    }
    rest_home(&c, &id).await;
    Ok(())
}

/// Every repository the GitHub account signed in on the sign-ins sandbox can
/// reach, newest push first: the account a base clones with. Read there,
/// waking the sandbox, and kept ten minutes.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_github_repos(provider: Option<String>) -> Result<Vec<crate::projects::GithubRepo>, String> {
    let p = Account::from_arg(provider)?;
    static READ: PerAccount<std::sync::Mutex<Option<(std::time::Instant, Vec<crate::projects::GithubRepo>)>>> = PerAccount::new();
    if read_home(p).await.signed_in.github.is_none() {
        return Err("Sign in to GitHub first.".into());
    }
    if let Some((at, repos)) = READ.of(p).lock().unwrap().as_ref() {
        if at.elapsed() < Duration::from_secs(600) {
            return Ok(repos.clone());
        }
    }
    let c = conn(p).await?;
    let (id, using) = {
        let _one = OPENING.of(p).lock_owned().await;
        (home_up(&c, &|_: &str| {}).await?, UsingHome::start(p))
    };
    let list = "gh api --paginate 'user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member' --jq '.[] | {slug: .full_name, description}'";
    let ran = exec(&c, &id, &format!("{GH_FILE_SH}\n{list}"), json!({}), 120).await;
    drop(using);
    rest_home_later(&c, &id);
    let ran = ran?;
    if ran.exit != 0 {
        return Err("GitHub didn't list the repos. Sign in to GitHub again.".into());
    }
    let repos: Vec<crate::projects::GithubRepo> =
        ran.stdout.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| serde_json::from_str(l).ok()).collect();
    *READ.of(p).lock().unwrap() = Some((std::time::Instant::now(), repos.clone()));
    Ok(repos)
}

/// The sign-ins sandbox's Dray, for Settings to offer an update: every new
/// base starts as a fork of it, so a base is born on whatever it runs.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatHome {
    /// None where there is no sandbox yet, or one from before Dray read it.
    pub dray: Option<String>,
    pub agents: Option<BaseAgents>,
    pub exists: bool,
    pub updating: bool,
    /// Why the last update failed.
    pub error: Option<String>,
}

/// Whether an update of the sign-ins sandbox runs, and how the last one ended.
static HOME_UPDATE: PerAccount<std::sync::Mutex<(bool, Option<String>)>> = PerAccount::new();

/// The sign-ins sandbox's Dray release and how its last update ended.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home(provider: Option<String>) -> Result<BoatHome, String> {
    Ok(home_state(Account::from_arg(provider)?).await)
}

async fn home_state(p: Account) -> BoatHome {
    let home = read_home(p).await;
    let (updating, error) = HOME_UPDATE.of(p).lock().unwrap_or_else(|e| e.into_inner()).clone();
    BoatHome { dray: home.dray, agents: home.agents, exists: home.sandbox.is_some(), updating, error }
}

/// Updates Dray on the sign-ins sandbox in the background, as on a base:
/// woken, `dray update`, its server restarted and checked, stopped again.
/// Its logins stay where they are.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_update_dray(channel: String, at_least: Option<String>, provider: Option<String>) -> Result<BoatHome, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let channel = valid_channel(channel)?;
    if read_home(p).await.sandbox.is_none() {
        return Err(format!("Sign in on {} first.", p.label()));
    }
    if !take_home(p) {
        return Ok(home_state(p).await);
    }
    tokio::spawn(async move {
        let done = async {
            let (id, using) = {
                let _one = OPENING.of(p).lock_owned().await;
                (home_up(&c, &|_: &str| {}).await?, UsingHome::start(p))
            };
            let ran = update_dray_on(&c, &id, &channel, at_least.as_deref()).await;
            drop(using);
            rest_home_later(&c, &id);
            let version = ran?;
            edit_home(p, |h| (h.dray, h.dray_tried) = (Some(version), None)).await
        }
        .await;
        *HOME_UPDATE.of(p).lock().unwrap_or_else(|e| e.into_inner()) = (false, done.err());
    });
    Ok(home_state(p).await)
}

/// Marks an update of the sign-ins sandbox running. False where one already is.
fn take_home(p: Account) -> bool {
    let slot = HOME_UPDATE.of(p);
    let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
    if held.0 {
        return false;
    }
    *held = (true, None);
    true
}

fn home_updating(p: Account) -> bool {
    HOME_UPDATE.of(p).lock().unwrap_or_else(|e| e.into_inner()).0
}

/// Updates the agents on the sign-ins sandbox in the background, asking each
/// vendor now. An agent its updater broke is put back there, since this one
/// is no copy: new bases fork from it and it holds the logins.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_home_update_agents(provider: Option<String>) -> Result<BoatHome, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    if read_home(p).await.sandbox.is_none() {
        return Err(format!("Sign in on {} first.", p.label()));
    }
    update_home_agents(c, true, None);
    Ok(home_state(p).await)
}

/// Runs [`boat_home_update_agents`]'s work, or the daily check's, which takes
/// Dray to `dray` first and whose failure is logged and drawn nowhere: nobody
/// asked for it.
fn update_home_agents(c: Conn, asked: bool, dray: Option<DrayDue>) {
    let p = c.account;
    if !take_home(p) {
        return;
    }
    tokio::spawn(async move {
        let done = async {
            let (id, using) = {
                let _one = OPENING.of(p).lock_owned().await;
                (home_up(&c, &|_: &str| {}).await?, UsingHome::start(p))
            };
            if let Some(due) = &dray {
                if let Err(e) = home_dray_on(&c, &id, due).await {
                    eprintln!("[byo {}] the sign-ins sandbox's Dray: {e}", p.id());
                }
            }
            let ran = home_agents_on(&c, &id, asked).await;
            drop(using);
            rest_home_later(&c, &id);
            ran
        }
        .await;
        if let Err(e) = &done {
            eprintln!("[byo {}] the sign-ins sandbox's agents: {e}", p.id());
        }
        *HOME_UPDATE.of(p).lock().unwrap_or_else(|e| e.into_inner()) = (false, done.err().filter(|_| asked));
    });
}

/// Takes Dray on the running sign-ins sandbox to the release `due` names.
async fn home_dray_on(c: &Conn, id: &str, due: &DrayDue) -> Result<(), String> {
    let p = c.account;
    let _awake = Awake::keep(c, id);
    edit_home(p, |h| h.dray_tried = Some(due.want.clone())).await?;
    match bring_dray_to(c, id, due).await? {
        DrayRan::Current(version) | DrayRan::Moved(version) => {
            edit_home(p, |h| (h.dray, h.dray_tried) = (Some(version), None)).await
        }
        DrayRan::Failed(why) => Err(why),
    }
}

async fn home_agents_on(c: &Conn, id: &str, asked: bool) -> Result<(), String> {
    let p = c.account;
    let awake = Awake::keep(c, id);
    let known = read_home(p).await.agents.unwrap_or_default();
    let mut agents = measured(c, id, known).await?;
    let due = agents.due(asked);
    agents.trying(&due);
    edit_home(p, |h| h.agents = Some(agents.clone())).await?;
    if due.is_empty() {
        return Ok(());
    }
    let done = agents::update_all(c, id, &agents, &due).await?;
    awake.end().await;
    agents.read(done.after.clone());
    edit_home(p, |h| h.agents = Some(agents)).await?;
    match done.failed.is_empty() {
        true => Ok(()),
        false => Err(done.summary()),
    }
}

/// The agents on running sandbox `id` as they are now, against each vendor's
/// newest as it is now. `known` is their record, for what was tried.
async fn measured(c: &Conn, id: &str, known: BaseAgents) -> Result<BaseAgents, String> {
    let mut agents = known;
    agents.read(agents::read(c, id).await?);
    let latest = agents::vendors(&agents).await;
    agents.heard(&latest);
    Ok(agents)
}

// Bases.

/// One app of a project, as the setup page lists it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseApp {
    pub name: String,
    pub path: String,
    pub enabled: bool,
    #[serde(default)]
    pub build: String,
    #[serde(default)]
    pub test: String,
}

/// A project's base setup as saved: the fields of Cloud's, env by name alone.
/// The values live in this server's credentials, never beside the setup.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BaseSetup {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub apps: Vec<BaseApp>,
    #[serde(default)]
    pub env: Vec<String>,
}

/// One env var as the setup page saves it: `value` none keeps what is saved.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct EnvSave {
    pub name: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SetupSave {
    pub branch: String,
    pub runtime: String,
    pub install: String,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub apps: Vec<BaseApp>,
    #[serde(default)]
    pub env: Vec<EnvSave>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BuildStep {
    pub name: String,
    /// What the step is working from; once it failed, why it did.
    #[serde(default)]
    pub detail: Option<String>,
    pub state: StepState,
    /// A failed step's full output, by its key for [`boat_base_log`].
    #[serde(default)]
    pub log: Option<String>,
}

/// A project's base as Settings shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BoatBase {
    /// `owner/name` on GitHub.
    pub repo: String,
    pub status: BaseStatus,
    #[serde(default)]
    pub setup: Option<BaseSetup>,
    /// The build's steps, the latest build's once it has ended.
    #[serde(default)]
    pub steps: Vec<BuildStep>,
    /// The sandbox a build runs on, while it does.
    #[serde(default)]
    pub sandbox: Option<String>,
    /// The saved snapshot task machines start from, where the plan keeps them.
    #[serde(default)]
    pub snapshot: Option<String>,
    /// The stopped sandbox each task is forked from, where the reader's plan
    /// keeps no saved snapshots ($100 and up since December 2026).
    #[serde(default)]
    pub kept: Option<String>,
    /// When [`Self::kept`] was last stopped. Boat may drop a stopped
    /// sandbox's disk after 14 days, so [`watch`] wakes it well before.
    #[serde(default)]
    pub kept_at: Option<String>,
    /// When the base task machines start from was saved.
    #[serde(default)]
    pub built_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// The Dray release on the saved base, read at its save. None for a base
    /// saved before Dray read it, which the app takes for behind.
    #[serde(default)]
    pub dray: Option<String>,
    /// The agents on the saved base, read at its save. None for a base saved
    /// before Dray read them.
    #[serde(default)]
    pub agents: Option<BaseAgents>,
    /// The Dray release an update was last tried at, as [`BaseAgents::tried`]
    /// is for an agent: one that failed waits for the next release.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub dray_tried: Option<String>,
    /// When the daily check last measured its agents and Dray ([`agents_due`]).
    /// An update by hand leaves it, or one a day would put the check off for good.
    #[serde(default)]
    #[ts(skip)]
    pub agents_checked_at: Option<String>,
    /// What runs on it now, while `status` is building.
    #[serde(default)]
    pub job: Option<BaseJob>,
    /// When [`watch`] rebuilds it on its own, none for never ("I
    /// might even want to rebuild it every day. At a certain time").
    #[serde(default)]
    pub auto: Option<AutoRebuild>,
    /// When an auto rebuild last started, or the schedule was set: only a
    /// slot after it is due, so setting one never rebuilds at once.
    #[serde(default)]
    pub auto_from: Option<String>,
    /// Apps whose build failed in the last build. One app failing leaves the
    /// rest of the base worth saving, so it is marked here, not the build.
    #[serde(default)]
    pub failed_apps: Vec<AppFailure>,
    /// When the last build was called off, none once another job starts. A
    /// cancel puts the base back as it was, which read as nothing happening.
    #[serde(default)]
    pub cancelled_at: Option<String>,
    /// A sign-in finished on the sign-ins sandbox since this base last took
    /// its logins: [`copy_logins_due`] copies them in and saves it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub logins_due: bool,
    /// The size a build moved up to once a step ran out of memory: every
    /// build after starts there, or at the reader's size where larger.
    #[serde(default)]
    pub size: Option<String>,
}

/// An app whose build failed, by its path in the setup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AppFailure {
    pub path: String,
    /// The lines of its output that say why.
    pub error: String,
    /// Its full output's key for [`boat_base_log`], where it was kept.
    #[serde(default)]
    pub log: Option<String>,
}

/// What a base's sandbox is doing: a build, or Dray or the sign-ins alone
/// updated on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum BaseJob {
    Build,
    Auto,
    UpdateDray,
    /// The sign-ins sandbox's logins copied in, the project left as built.
    SignIns,
    /// Each agent CLI behind updated, the project left as built (#2378).
    UpdateAgents,
}

/// A base's rebuild schedule, in UTC: the app turns the reader's local day
/// and time into these and back, since the server may sit in any zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct AutoRebuild {
    pub every: Every,
    /// Monday 0 to Sunday 6, read for a weekly one alone.
    pub day: u8,
    /// Minutes after midnight.
    pub minute: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum Every {
    Daily,
    Weekly,
}

impl AutoRebuild {
    /// The newest slot at or before `now`.
    fn last_slot(&self, now: chrono::DateTime<chrono::Utc>) -> chrono::DateTime<chrono::Utc> {
        use chrono::{Datelike, Duration as D, Timelike};
        let midnight = now - D::seconds(i64::from(now.num_seconds_from_midnight())) - D::nanoseconds(i64::from(now.nanosecond()));
        let mut slot = midnight + D::minutes(i64::from(self.minute));
        let period = match self.every {
            Every::Daily => D::days(1),
            Every::Weekly => {
                slot -= D::days(i64::from(now.weekday().num_days_from_monday()) - i64::from(self.day));
                D::days(7)
            }
        };
        while slot > now {
            slot -= period;
        }
        while slot + period <= now {
            slot += period;
        }
        slot
    }
}

impl BoatBase {
    /// Whether there is a base for tasks to start from, whatever a later build did.
    fn ready(&self) -> bool {
        self.snapshot.is_some() || self.kept.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum BaseStatus {
    /// A setup is saved and no base built from it yet.
    Setup,
    Building,
    /// Built: new tasks start from it.
    Ready,
    Failed,
}

/// One writer of the bases file at a time, here and across processes.
static BASES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn bases_path(p: Account) -> Result<std::path::PathBuf, String> {
    Ok(store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(p.file("bases")))
}

async fn read_bases(p: Account) -> Vec<BoatBase> {
    let Ok(path) = bases_path(p).await else { return Vec::new() };
    store::read_json(&path).await.unwrap_or_default()
}

/// Reads the bases, lets `change` edit them, and writes them back.
async fn edit_bases<T>(p: Account, change: impl FnOnce(&mut Vec<BoatBase>) -> T) -> Result<T, String> {
    let held = (BASES.lock().await, store::lock_across_processes(&p.file("bases")).await);
    let mut bases = read_bases(p).await;
    let out = change(&mut bases);
    let body = serde_json::to_string_pretty(&bases).map_err(|e| e.to_string())?;
    store::write_durable(&bases_path(p).await?, body, held).await.map_err(|e| format!("{e:#}"))?;
    if let Some(sink) = SINK.get() {
        let _ = sink.emit(BASES_CHANGED, ());
    }
    Ok(out)
}

/// Said on every write of the bases file, so a Sandboxes page follows a build
/// it did not start: one from the CLI, an agent's, an auto rebuild. The page
/// polled only a build it had already seen running.
pub const BASES_CHANGED: &str = "boat_bases_changed";
/// Where [`BASES_CHANGED`] goes: this server's clients, set by [`watch`].
static SINK: std::sync::OnceLock<crate::sink::Sink> = std::sync::OnceLock::new();

/// Edits `repo`'s base in place. One deleted meanwhile stays deleted: a job or
/// a cancel answering late must not bring its row back.
async fn edit_base(p: Account, repo: &str, change: impl FnOnce(&mut BoatBase)) -> Result<BoatBase, String> {
    edit_bases(p, |bases| {
        let base = bases.iter_mut().find(|b| b.repo.eq_ignore_ascii_case(repo)).ok_or("That project has no base.")?;
        change(base);
        Ok(base.clone())
    })
    .await?
}

/// Saves `repo`'s setup on its base, making one where there is none.
async fn save_setup(p: Account, repo: &str, setup: BaseSetup) -> Result<BoatBase, String> {
    edit_bases(p, |bases| {
        if let Some(base) = bases.iter_mut().find(|b| b.repo.eq_ignore_ascii_case(repo)) {
            base.setup = Some(setup);
            return base.clone();
        }
        let base = BoatBase {
            repo: repo.to_string(),
            status: BaseStatus::Setup,
            setup: Some(setup),
            steps: Vec::new(),
            sandbox: None,
            snapshot: None,
            kept: None,
            kept_at: None,
            built_at: None,
            error: None,
            dray: None,
            agents: None,
            dray_tried: None,
            agents_checked_at: None,
            job: None,
            auto: None,
            auto_from: None,
            failed_apps: Vec::new(),
            cancelled_at: None,
            logins_due: false,
            size: None,
        };
        bases.push(base.clone());
        bases.sort_by(|a, b| a.repo.cmp(&b.repo));
        base
    })
    .await
}

fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |p: Option<&str>| {
        p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))
    };
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

fn base_of<'a>(bases: &'a [BoatBase], repo: &str) -> Option<&'a BoatBase> {
    bases.iter().find(|b| b.repo.eq_ignore_ascii_case(repo))
}

/// Builds running in this server, by repo, so one can be cancelled and a
/// build this server no longer runs, cut off by a restart, read as failed.
static BUILDS: std::sync::Mutex<Vec<(String, tokio::task::AbortHandle)>> = std::sync::Mutex::new(Vec::new());

fn builds() -> std::sync::MutexGuard<'static, Vec<(String, tokio::task::AbortHandle)>> {
    BUILDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A build's key in [`BUILDS`]: a repo may have a base on each provider.
fn build_key(p: Account, repo: &str) -> String {
    format!("{}:{repo}", p.id())
}

fn building_here(p: Account, repo: &str) -> bool {
    builds().iter().any(|(r, h)| r.eq_ignore_ascii_case(&build_key(p, repo)) && !h.is_finished())
}

/// Every base. A build this server no longer runs reads as failed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_bases(provider: Option<String>) -> Result<Vec<BoatBase>, String> {
    let p = Account::from_arg(provider)?;
    let bases = read_bases(p).await;
    let orphan = |b: &BoatBase| b.status == BaseStatus::Building && !building_here(p, &b.repo);
    if !bases.iter().any(orphan) {
        return Ok(bases);
    }
    if let Ok(c) = conn(p).await {
        drop_cut_off_upkeep(&c).await;
    }
    fail_cut_off(p).await?;
    Ok(read_bases(p).await)
}

/// Marks each build this server no longer runs failed. Its sandbox stays on
/// the row, for [`drop_left`].
async fn fail_cut_off(p: Account) -> Result<(), String> {
    let orphan = |b: &BoatBase| b.status == BaseStatus::Building && !building_here(p, &b.repo);
    // A job starting says building before its handle is in `builds`: judged
    // without this, a read landing between the two called it dead.
    let _one = STARTING.lock().await;
    let orphans: Vec<String> = read_bases(p).await.into_iter().filter(orphan).map(|b| b.repo).collect();
    for repo in orphans {
        edit_base(p, &repo, |b| {
            b.status = BaseStatus::Failed;
            b.job = None;
            b.error = Some("The build stopped with its server.".into());
            for step in &mut b.steps {
                if step.state == StepState::Running {
                    step.state = StepState::Failed;
                    step.detail = b.error.clone();
                }
            }
        })
        .await?;
    }
    Ok(())
}

fn env_key(p: Account, repo: &str) -> String {
    format!("{}:env:{}", p.id(), repo.to_ascii_lowercase())
}

async fn read_env(p: Account, repo: &str) -> std::collections::BTreeMap<String, String> {
    crate::issues::credential(&env_key(p, repo)).await.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Saves `repo`'s setup. Env values go to this server's credentials, owner
/// only; a variable sent with no value keeps the one saved.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_save_setup(repo: String, setup: SetupSave, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let saved = read_env(p, &repo).await;
    let mut env = std::collections::BTreeMap::new();
    let mut names = Vec::new();
    for var in setup.env {
        let name = var.name.trim().to_string();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') || names.contains(&name) {
            continue;
        }
        let value = var.value.or_else(|| saved.get(&name).cloned()).unwrap_or_default();
        env.insert(name.clone(), value);
        names.push(name);
    }
    let body = serde_json::to_string(&env).map_err(|e| e.to_string())?;
    crate::issues::set_credential(&env_key(p, &repo), (!env.is_empty()).then_some(body.as_str())).await?;
    let next = BaseSetup {
        branch: setup.branch,
        runtime: setup.runtime,
        install: setup.install,
        workspace: setup.workspace,
        apps: setup.apps,
        env: names,
    };
    save_setup(p, &repo, next).await
}

/// `repo`'s env values, for the setup page's eye. They never leave this
/// server otherwise but for a build's sandbox.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_reveal(repo: String, provider: Option<String>) -> Result<std::collections::BTreeMap<String, String>, String> {
    let p = Account::from_arg(provider)?;
    Ok(read_env(p, &repo).await)
}

/// Steps before the apps' builds: Sandbox, Clone, Sign-ins, Install.
const FIRST_APP_STEP: usize = 4;

/// The apps a build builds: switched on and naming a build.
fn buildable(setup: &BaseSetup) -> Vec<&BaseApp> {
    setup.apps.iter().filter(|a| a.enabled && !a.build.trim().is_empty()).collect()
}

/// The steps a build shows, in order: one per app built, its path beside it.
fn plan(repo: &str, setup: &BaseSetup) -> Vec<BuildStep> {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    let step = |name: String, detail: Option<String>| BuildStep { name, detail, state: StepState::Waiting, log: None };
    let mut steps = vec![
        step("Sandbox".into(), None),
        step(format!("Clone {name}"), None),
        step("Sign-ins".into(), None),
        step("Install".into(), Some(setup.install.clone()).filter(|s| !s.is_empty())),
    ];
    for app in buildable(setup) {
        steps.push(step(format!("Build {}", app.name), Some(app.path.clone()).filter(|p| p != ".")));
    }
    steps.push(step("Save base".into(), None));
    steps
}

/// Starts building `repo`'s base from its saved setup and answers at once;
/// [`boat_bases`] reads it on. `current` builds on the base there is, else
/// fresh from the reader's sign-ins.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_build(repo: String, current: bool, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    if !read_home(p).await.signed_in.ready_for_bases() {
        return Err("Sign in to GitHub and an agent first.".into());
    }
    if !p.snapshots() && !p.forks() {
        return Err(format!("{} can't keep a base: its plugin declares neither snapshot nor fork.", p.label()));
    }
    start(c, repo, BaseJob::Build, Work::Build { current }).await
}

/// Updates Dray alone on `repo`'s base and saves it again, the project left
/// as it was built. `channel` is the app's; `at_least` the release it saw
/// out there, which the update must reach.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_update_dray(repo: String, channel: String, at_least: Option<String>, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    start(c, repo, BaseJob::UpdateDray, Work::Dray { channel: valid_channel(channel)?, at_least }).await
}

/// Updates the agents on `repo`'s base, asking each vendor now. Where every
/// agent recorded there is current no job starts, and the base comes back
/// ready. A version that failed before is tried again, since it was asked for.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_update_agents(repo: String, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let base = base_of(&read_bases(p).await, &repo).cloned().ok_or("That project has no base.")?;
    if let (Some(agents), false) = (&base.agents, building_here(p, &repo)) {
        let latest = agents::vendors(agents).await;
        let base = edit_base(p, &repo, |b| heard_vendors(b, &latest)).await?;
        if base.agents.as_ref().is_some_and(|a| a.behind.is_empty()) {
            let unheard: Vec<&str> = agents.on.keys().filter(|a| !latest.contains_key(*a)).map(|a| agents::label(a)).collect();
            return match latest.is_empty() {
                true => Err(format!("Couldn't check {} for updates.", unheard.join(", "))),
                false => Ok(base),
            };
        }
    }
    start(c, repo, BaseJob::UpdateAgents, Work::Agents { asked: true, dray: None }).await
}

/// Notes the vendors' answers on a base.
fn heard_vendors(base: &mut BoatBase, latest: &agents::Versions) {
    if let Some(agents) = &mut base.agents {
        agents.heard(latest);
    }
}

/// Sets `repo`'s auto rebuild, or turns it off with none. Only slots from
/// now on count, so a time already past today waits for the next one.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_set_auto(repo: String, auto: Option<AutoRebuild>, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    if base_of(&read_bases(p).await, &repo).is_none() {
        return Err("That project has no base.".into());
    }
    if auto.is_some_and(|a| a.day > 6 || a.minute >= 24 * 60) {
        return Err("That isn't a time of the week.".into());
    }
    let now = now_rfc3339();
    edit_base(p, &repo, |b| {
        b.auto = auto;
        b.auto_from = Some(now);
    })
    .await
}

fn valid_channel(channel: String) -> Result<String, String> {
    match channel.as_str() {
        "stable" | "beta" => Ok(channel),
        _ => Err(format!("{channel} isn't a Dray channel")),
    }
}

/// Where a base job is, for its report when it fails (#2240): the job, its
/// phase, and why where the failing site knew better than the sentence.
#[derive(Clone, Copy)]
struct Track {
    job: SandboxJob,
    phase: SandboxPhase,
    reason: Option<SandboxFailure>,
}

tokio::task_local! {
    static TRACK: std::cell::Cell<Track>;
}

/// Notes the phase a base job is entering.
fn phase(phase: SandboxPhase) {
    let _ = TRACK.try_with(|t| t.set(Track { phase, reason: None, ..t.get() }));
}

/// Notes why the phase failed, ahead of the sentence the reader gets.
fn because(reason: SandboxFailure) {
    let _ = TRACK.try_with(|t| t.set(Track { reason: Some(reason), ..t.get() }));
}

/// Reports `reason` at the base job's current phase, for a failure the job
/// goes on past: an app that didn't build, a step moved up a size.
fn report_here(c: &Conn, reason: SandboxFailure) {
    if let Ok(t) = TRACK.try_with(|t| t.get()) {
        crate::analytics::sandbox_failed(c.account.provider.metric(), t.job, t.phase, reason);
    }
}

/// Why a provider refused, as a closed word.
fn refusal_reason(e: &Refusal) -> SandboxFailure {
    if e.unreached {
        SandboxFailure::Unreachable
    } else if plan_refused(e) {
        SandboxFailure::PlanRefused
    } else if e.code == "snapshot_data_expired" {
        SandboxFailure::Expired
    } else {
        SandboxFailure::ProviderRefused
    }
}

/// Why a sandbox job failed, read off Dray's own sentence for it, which
/// stays here. A provider's own words match nothing and read `other`.
fn reason_of(said: &str) -> SandboxFailure {
    use SandboxFailure::*;
    if said.ends_with("couldn't be reached.") || said.ends_with("didn't answer in time.") {
        Unreachable
    } else if said.contains(" plan doesn't start ") {
        PlanRefused
    } else if said.ends_with("has expired. Build it again in Settings › Sandboxes.") {
        Expired
    } else if said.ends_with("didn't start in time.") || said.contains(" couldn't start ") {
        NotStarted
    } else if said.starts_with("The machine started, but Dray never answered") {
        NotAnswering
    } else if said.starts_with("Took over 30 minutes.") {
        TimedOut
    } else if said.starts_with("Ran out of memory on ") {
        OutOfMemory
    } else if said.starts_with("Connect ") && said.ends_with(" in Settings › Sandboxes first.") {
        NotConnected
    } else {
        Other
    }
}

enum Work {
    Build { current: bool },
    Dray { channel: String, at_least: Option<String> },
    SignIns,
    /// The daily check's where not `asked`: it takes no version that failed
    /// before, Dray's to `dray` with the agents, and however it ends the row
    /// reads as it did.
    Agents { asked: bool, dray: Option<DrayDue> },
}

/// Held from the check that no job runs on a base to that job's handle
/// landing in [`BUILDS`], so two starts can't both pass it.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Starts `work` on `repo`'s base in the background, one job per base.
async fn start(c: Conn, repo: String, job: BaseJob, work: Work) -> Result<BoatBase, String> {
    let p = c.account;
    let _one = STARTING.lock().await;
    if building_here(p, &repo) {
        return Err("That base is building already.".into());
    }
    let base = base_of(&read_bases(p).await, &repo).cloned().ok_or("Save the setup first.")?;
    let setup = base.setup.clone().ok_or("Save the setup first.")?;
    // A cheap model helps where this server has one: before a base's first
    // build, and once after a build some app failed.
    let helper = match &work {
        Work::Build { .. } => assist::assistant().await,
        Work::Dray { .. } | Work::SignIns | Work::Agents { .. } => None,
    };
    let precheck = helper.is_some() && base.built_at.is_none();
    let steps = match &work {
        Work::Build { .. } if precheck => {
            let mut steps = vec![BuildStep { name: "Precheck".into(), detail: None, state: StepState::Waiting, log: None }];
            steps.extend(plan(&repo, &setup));
            steps
        }
        Work::Build { .. } => plan(&repo, &setup),
        Work::Dray { .. } if base.ready() => dray_plan(),
        Work::SignIns if base.ready() => sign_ins_plan(),
        Work::Agents { dray, .. } if base.ready() => agents_plan(dray.is_some()),
        Work::Dray { .. } | Work::SignIns | Work::Agents { .. } => return Err("Build the base first.".into()),
    };
    let fresh = matches!(work, Work::Build { .. });
    // A build takes the sign-ins as they are when it reaches them, so one
    // finishing after this is copied in after the build.
    let takes_logins = matches!(work, Work::Build { .. } | Work::SignIns);
    if fresh {
        clear_logs(p, &repo).await;
    }
    // One an earlier job left goes now, not on the next minute.
    let last = match &base.sandbox {
        Some(id) => Some(Loose::made(&c, Thing::Sandbox(id.clone())).await),
        None => None,
    };
    let mut waited = LoginsWait::default();
    let started = edit_base(p, &repo, |b| {
        b.status = BaseStatus::Building;
        b.job = Some(job);
        b.steps = steps;
        b.sandbox.take_if(|id| base.sandbox.as_ref() == Some(id));
        b.error = None;
        b.cancelled_at = None;
        if fresh {
            b.failed_apps.clear();
        }
        if takes_logins {
            b.logins_due = false;
            waited = logins_wait().remove(&build_key(p, &b.repo)).unwrap_or_default();
        }
    })
    .await?;
    drop(last);
    let track = match &work {
        Work::Build { .. } => Track { job: SandboxJob::Build, phase: SandboxPhase::Sandbox, reason: None },
        Work::Dray { .. } => Track { job: SandboxJob::UpdateDray, phase: SandboxPhase::Sandbox, reason: None },
        Work::SignIns => Track { job: SandboxJob::SignIns, phase: SandboxPhase::Sandbox, reason: None },
        Work::Agents { .. } => Track { job: SandboxJob::UpdateAgents, phase: SandboxPhase::Sandbox, reason: None },
    };
    let task = tokio::spawn({
        let repo = repo.clone();
        let was = base.clone();
        async move {
            let job = async {
                let done = match &work {
                    Work::Build { current } => assisted(&c, &repo, setup, *current && base.ready(), helper, precheck).await,
                    Work::Dray { channel, at_least } => update_base_dray(&c, &repo, channel, at_least.as_deref()).await,
                    Work::SignIns => base_sign_ins(&c, &repo).await,
                    Work::Agents { asked, dray } => update_base_agents(&c, &repo, *asked, dray.as_ref()).await,
                };
                (done, TRACK.with(|t| t.get()))
            };
            let (done, at) = TRACK.scope(std::cell::Cell::new(track), job).await;
            if let Err(e) = &done {
                let reason = at.reason.unwrap_or_else(|| reason_of(e));
                crate::analytics::sandbox_failed(p.provider.metric(), at.job, at.phase, reason);
            }
            // One that won't go stays on the row, for `drop_left`.
            if done.is_err() {
                drop_sandbox_of(&c, &repo).await;
            }
            // The daily check's job leaves the row as it found it, and an asked
            // one that worked leaves a failed build's error standing: neither
            // touched what the last build did. So does a sign-ins job that
            // failed with nobody asking, its logins still due.
            let (agents, quiet) = match work {
                Work::Agents { asked, .. } => (true, !asked),
                Work::SignIns => (false, !waited.asked && done.is_err()),
                _ => (false, false),
            };
            if let (Err(e), true) = (&done, quiet) {
                eprintln!("[byo {}] {repo}'s {}: {e}", p.id(), if agents { "agents" } else { "sign-ins" });
            }
            let _ = edit_base(p, &repo, |b| {
                b.job = None;
                if quiet && !agents {
                    b.logins_due = true;
                    // One the reader finished meanwhile goes at once.
                    logins_wait().entry(build_key(p, &b.repo)).or_insert(waited.longer());
                }
                if quiet || agents && done.is_ok() {
                    b.status = was.status;
                    b.error = was.error;
                    b.cancelled_at = was.cancelled_at;
                    if quiet || was.status == BaseStatus::Failed {
                        b.steps = was.steps;
                    }
                    return;
                }
                let Err(e) = done else { return };
                b.status = BaseStatus::Failed;
                // The step it failed on says why; Install's own did already.
                for step in &mut b.steps {
                    if step.state == StepState::Running {
                        step.state = StepState::Failed;
                        step.detail = Some(e.clone());
                    }
                }
                b.error = Some(e);
            })
            .await;
            // A sign-in that finished while this ran, once this job is off the list.
            tokio::spawn(async move {
                for _ in 0..40 {
                    if !building_here(p, &repo) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                copy_logins_due(&c).await;
            });
        }
    });
    builds().push((build_key(p, &repo), task.abort_handle()));
    Ok(started)
}

/// Moves step `at` of `repo`'s build to `state`, and the one before it done.
async fn step_to(p: Account, repo: &str, at: usize, state: StepState, detail: Option<String>) -> Result<(), String> {
    edit_base(p, repo, |b| {
        if let Some(step) = b.steps.get_mut(at) {
            step.state = state;
            if detail.is_some() {
                step.detail = detail;
            }
        }
    })
    .await
    .map(drop)
}

/// [`base_sandbox`]'s word for a sandbox made from the base there is.
const FROM_BASE: &str = "From base";
/// A base sandbox made from Dray's image, before its logins are copied in.
const FROM_IMAGE: &str = "From image";

/// The size `base` builds at: the one a build last moved up to for memory,
/// or [`base_size`] where that is larger.
async fn build_size(p: Account, base: &BoatBase) -> String {
    let size = base_size(p).await;
    match base.size.as_deref() {
        Some(grown) if p.rank(grown) > p.rank(&size) => grown.to_string(),
        _ => size,
    }
}

/// How often a base job renews its sandbox's awake timer: well inside
/// [`sandbox::AWAKE_TTL`], so one renewal failing still leaves time for the next.
const BUILD_AWAKE_EVERY: Duration = Duration::from_secs(sandbox::AWAKE_TTL / 6);

/// Keeps a base job's sandbox awake for as long as the job runs: the
/// provider stops one left [`sandbox::AWAKE_TTL`] unrenewed, and a clone,
/// install and app builds can together run longer. Dropped, as a failed or
/// cancelled job drops it, it stops renewing.
struct Awake(tokio::task::JoinHandle<()>);

impl Awake {
    fn keep(c: &Conn, id: &str) -> Awake {
        let (c, id) = (c.clone(), id.to_string());
        Awake::every(BUILD_AWAKE_EVERY, move || {
            let (c, id) = (c.clone(), id.clone());
            async move {
                if let Err(e) = c.keep_awake(&id).await {
                    eprintln!("[byo {}] keeping base sandbox {id} awake: {e}", c.account.id());
                }
            }
        })
    }

    /// Calls `renew` once per `period`, the first a period from now, until
    /// ended or dropped. A failed renewal only waits for the next.
    fn every<F, R>(period: Duration, mut renew: F) -> Awake
    where
        F: FnMut() -> R + Send + 'static,
        R: std::future::Future<Output = ()> + Send,
    {
        Awake(tokio::spawn(async move {
            loop {
                tokio::time::sleep(period).await;
                renew().await;
            }
        }))
    }

    /// Stops renewing, and waits for the task to go, before the stop or
    /// delete that follows: a renewal after a stop would wake Agent37's.
    async fn end(mut self) {
        self.0.abort();
        let _ = (&mut self.0).await;
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A running sandbox to build `repo`'s base on, kept awake while the job
/// holds it, where it came from, and its size: the base there is where
/// `current`, else the reader's sign-ins, else Dray's bare image. Noted on the
/// base, so a failure deletes it.
async fn base_sandbox(c: &Conn, repo: &str, base: &BoatBase, current: bool) -> Result<Made, String> {
    let p = c.account;
    let home = read_home(p).await.sandbox;
    let size = build_size(p, base).await;
    let name = format!("{repo} base");
    let from_home = format!("From {}", c.label());
    let made = if current && base.kept.is_some() {
        fork(c, base.kept.as_deref().unwrap_or_default(), &size, false).await.map(|made| (made, FROM_BASE.to_string()))
    } else if current && base.snapshot.is_some() {
        let snapshot = base.snapshot.as_deref().unwrap_or_default();
        create(c, Source::Snapshot(snapshot), &name, &mint_token(), &size, false).await.map(|made| (made, FROM_BASE.to_string()))
    } else if let Some(home) = home.as_ref().filter(|_| p.forks()) {
        // Its agents may be half written while they update in place.
        for _ in 0..600 {
            if !home_updating(p) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        // Where a fork needs its source up, the provider's module wakes it and
        // stops it again after. A sign-in starting meanwhile waits for that, or
        // it would lose the sandbox under it.
        fork(c, home, &size, true).await.map(|made| (made, from_home.clone()))
    } else {
        let image = image(c, &|_: &str| {}).await?;
        create(c, from_image(p.provider, &image), &name, &mint_token(), &size, false).await.map(|made| (made, FROM_IMAGE.to_string()))
    };
    let ((id, loose), from) = match made {
        Ok(made) => made,
        Err(e) => {
            because(refusal_reason(&e));
            // A grown size the plan no longer starts goes too, or it would
            // outrank the saved size the refusal lowers and every retry ask again.
            if plan_refused(&e) {
                edit_base(p, repo, |b| b.size = None).await?;
            }
            return Err(Box::pin(size_refusal(c, &size, e)).await);
        }
    };
    let last = match base_of(&read_bases(p).await, repo).and_then(|b| b.sandbox.clone()) {
        Some(id) => Some(Loose::made(c, Thing::Sandbox(id)).await),
        None => None,
    };
    edit_base(p, repo, |b| b.sandbox = Some(id.clone())).await?;
    loose.kept();
    drop(last);
    let awake = Awake::keep(c, &id);
    c.wait_running(&id, START).await?;
    if from == FROM_IMAGE || from == FROM_BASE && !current {
        ready_stock(c, &id).await?;
    }
    // With a sign-ins sandbox it can't copy, the logins are copied in before
    // the clone, which a private repo needs them for.
    let from = if from != FROM_IMAGE {
        from
    } else if home.is_none() {
        "None".to_string()
    } else {
        match copy_logins(c, &id).await {
            Ok(true) => from_home,
            Ok(false) => "None".to_string(),
            Err(e) => {
                eprintln!("[byo {}] couldn't copy the sign-ins to {repo}'s base: {e}", p.id());
                edit_base(p, repo, |b| b.logins_due = true).await?;
                "None".to_string()
            }
        }
    };
    // A base or sign-ins sandbox from an image before omp lacks it, and a
    // task picking it there has nothing to run (#2351). Not the build's failure.
    if let Err(e) = install_missing(c, &id, agent_of("omp")?, &|_: &str| {}).await {
        eprintln!("[byo {}] couldn't install omp on {repo}'s base: {e}", p.id());
    }
    Ok(Made { id, from, size, awake })
}

/// A build with a cheap model's help where `helper` names one: the precheck
/// first where asked, then the build, then — where an app failed — one auto
/// fix and one rebuild on the base just saved. Either step failing costs only
/// its help: the build goes on, and a failed app keeps its Fix button.
async fn assisted(
    c: &Conn,
    repo: &str,
    mut setup: BaseSetup,
    current: bool,
    helper: Option<crate::session::Harness>,
    precheck: bool,
) -> Result<(), String> {
    let p = c.account;
    let mut lead = 0;
    if let Some(harness) = helper.filter(|_| precheck) {
        step_to(p, repo, 0, StepState::Running, None).await?;
        let said = match assist::precheck(harness, repo, &setup).await {
            Ok(Some((next, said))) => {
                edit_base(p, repo, |b| b.setup = Some(next.clone())).await?;
                setup = next;
                said
            }
            Ok(None) => "Nothing to add".into(),
            Err(e) => {
                eprintln!("[byo {}] precheck of {repo}: {e}", p.id());
                "Skipped".into()
            }
        };
        step_to(p, repo, 0, StepState::Done, Some(said)).await?;
        lead = 1;
    }
    build(c, repo, &setup, current, lead).await?;

    let Some(harness) = helper else { return Ok(()) };
    let failures = base_of(&read_bases(p).await, repo).map(|b| b.failed_apps.clone()).unwrap_or_default();
    if failures.is_empty() {
        return Ok(());
    }
    // A quiet step at the foot of the list while the model reads the errors.
    edit_base(p, repo, |b| {
        b.status = BaseStatus::Building;
        b.steps.push(BuildStep { name: "Auto fix".into(), detail: None, state: StepState::Running, log: None });
    })
    .await?;
    let fixed = assist::auto_fix(harness, repo, &setup, &failures).await;
    let (next, said) = match fixed {
        Ok(Some(found)) => found,
        outcome => {
            if let Err(e) = outcome {
                eprintln!("[byo {}] auto fix of {repo}: {e}", p.id());
            }
            // Nothing to try: the base stays as saved, its failed apps on Fix.
            return edit_base(p, repo, |b| {
                b.status = BaseStatus::Ready;
                if let Some(step) = b.steps.last_mut() {
                    step.state = StepState::Done;
                    step.detail = Some("No fix found".into());
                }
            })
            .await
            .map(drop);
        }
    };
    // One rebuild, on the base just saved, led by the fix it tries.
    edit_base(p, repo, |b| {
        b.setup = Some(next.clone());
        b.failed_apps.clear();
        b.steps = std::iter::once(BuildStep { name: "Auto fix".into(), detail: Some(said), state: StepState::Done, log: None })
            .chain(plan(repo, &next))
            .collect();
    })
    .await?;
    build(c, repo, &next, true, 1).await
}

/// Runs `setup`'s build on `repo`'s base, its steps `lead` places down the
/// list where a precheck or an auto fix heads it, and one further down for
/// each Resize a step running out of memory puts in.
async fn build(c: &Conn, repo: &str, setup: &BaseSetup, current: bool, lead: usize) -> Result<(), String> {
    let p = c.account;
    let base = base_of(&read_bases(p).await, repo).cloned().ok_or("That base is gone.")?;
    let early = |at: usize, state: StepState, detail: Option<String>| step_to(p, repo, lead + at, state, detail);

    early(0, StepState::Running, None).await?;
    let Made { id, from, size, awake } = base_sandbox(c, repo, &base, current).await?;
    let mut machine = Machine { lead, size, awake: Some(awake) };
    early(0, StepState::Done, None).await?;

    early(1, StepState::Running, None).await?;
    phase(SandboxPhase::Clone);
    if from != "None" {
        // A sign-in from before login.sh kept it off the keyring.
        exec(c, &id, GH_FILE_SH, json!({}), 120).await?;
    }
    if let Err(CloneFailure { why, output }) = clone_onto(c, &id, repo, setup.branch.trim(), 30 * 60).await? {
        because(why.reason());
        let who = read_home(p).await.signed_in.github.and_then(|s| s.who);
        let error = why.on_a_base(repo, who.as_deref());
        let log = kept_log(p, repo, "clone", &output).await;
        fail_step(p, repo, lead + 1, &StepFailure { error: error.clone(), log, oom: false, reason: why.reason() }).await?;
        return Err(error);
    }
    early(1, StepState::Done, None).await?;

    // A base's own logins may be dead since; the sign-ins sandbox's are current.
    let from = if from == FROM_BASE {
        early(2, StepState::Running, None).await?;
        match copy_logins(c, &id).await {
            Ok(true) => format!("From {}", c.label()),
            Ok(false) => from,
            // The build goes on; a sign-ins job after it tries again.
            Err(e) => {
                eprintln!("[byo {}] couldn't copy the sign-ins to {repo}'s base: {e}", p.id());
                edit_base(p, repo, |b| b.logins_due = true).await?;
                from
            }
        }
    } else {
        from
    };
    early(2, StepState::Done, Some(from)).await?;

    early(3, StepState::Running, None).await?;
    phase(SandboxPhase::Install);
    if !setup.install.trim().is_empty() {
        if let Err(failure) = run_growing(c, &id, repo, "install", &setup.install, 3, &mut machine).await? {
            because(failure.reason);
            fail_step(p, repo, machine.lead + 3, &failure).await?;
            return Err(failure.error);
        }
    }
    step_to(p, repo, machine.lead + 3, StepState::Done, None).await?;

    // An app that fails to build is marked and passed over: the install and
    // every other app still make a base worth starting tasks from.
    let apps = buildable(setup);
    for (i, app) in apps.iter().enumerate() {
        let at = FIRST_APP_STEP + i;
        step_to(p, repo, machine.lead + at, StepState::Running, None).await?;
        phase(SandboxPhase::AppBuild);
        match run_growing(c, &id, repo, &format!("build-{i}"), &app.build, at, &mut machine).await? {
            Ok(()) => step_to(p, repo, machine.lead + at, StepState::Done, None).await?,
            Err(failure) => {
                report_here(c, failure.reason);
                fail_step(p, repo, machine.lead + at, &failure).await?;
                let failed = AppFailure { path: app.path.clone(), error: failure.error, log: failure.log };
                edit_base(p, repo, |b| b.failed_apps.push(failed)).await?;
            }
        }
    }

    step_to(p, repo, machine.lead + FIRST_APP_STEP + apps.len(), StepState::Running, None).await?;
    phase(SandboxPhase::Save);
    let awake = machine.awake.take().unwrap_or_else(|| Awake::keep(c, &id));
    save(c, repo, &base, &id, awake).await
}

/// A sandbox [`base_sandbox`] made for a base job.
struct Made {
    id: String,
    from: String,
    size: String,
    awake: Awake,
}

/// A build's sandbox as it grows: its size now, where its steps start in the
/// list once each Resize has gone in above the step it reran, and its awake
/// renewals, which stop while it resizes.
struct Machine {
    lead: usize,
    size: String,
    awake: Option<Awake>,
}

/// [`run_step`], and each time the step runs out of memory, the sandbox
/// moved up one size its plan starts and the step run again on the same
/// disk, so what built before it stays built. The size is saved on the base
/// at once, so the next build starts there. With no larger size, the step
/// fails saying so and nothing else. A resize that fails otherwise leaves the
/// sandbox in no state to build on, so it fails the build (the outer error).
async fn run_growing(
    c: &Conn,
    id: &str,
    repo: &str,
    step: &str,
    command: &str,
    at: usize,
    machine: &mut Machine,
) -> Result<Result<(), StepFailure>, String> {
    let p = c.account;
    loop {
        let failure = match run_step(c, id, repo, step, command).await {
            Err(failure) if failure.oom => failure,
            done => return Ok(done),
        };
        let error = format!("Ran out of memory on {}.", size_name(p.provider, &machine.size));
        let out_of_memory = StepFailure { error, reason: SandboxFailure::OutOfMemory, ..failure };
        let Some(next) = larger_size(c, &machine.size).await else { return Ok(Err(out_of_memory)) };
        // The Resize step goes in just above the step it reruns.
        let resize_at = machine.lead + at;
        let name = format!("Resize to {}", size_name(p.provider, next));
        edit_base(p, repo, |b| {
            let row = BuildStep { name, detail: None, state: StepState::Running, log: None };
            b.steps.insert(resize_at.min(b.steps.len()), row);
        })
        .await?;
        machine.lead += 1;
        // A renewal must never reach a stopped sandbox: on Agent37 it wakes one.
        if let Some(awake) = machine.awake.take() {
            awake.end().await;
        }
        let was = TRACK.try_with(|t| t.get().phase).ok();
        phase(SandboxPhase::Resize);
        let resized = resize(c, id, next).await;
        machine.awake = Some(Awake::keep(c, id));
        let back = || {
            if let Some(was) = was {
                phase(was);
            }
        };
        match resized {
            Ok(()) => {
                back();
                report_here(c, SandboxFailure::Resized);
            }
            // The plan changed since its sizes were read: back at the old size, the step fails as at the largest.
            Err(e) if plan_refused(&e) || e.code == sandbox::NO_RESIZE => {
                back();
                eprintln!("[byo {}] couldn't resize {repo}'s build to {next}: {e}", p.id());
                if !c.get(id).await.is_ok_and(|s| s.running()) {
                    c.resume(id).await?;
                    c.wait_running(id, START).await?;
                }
                edit_base(p, repo, |b| {
                    if resize_at < b.steps.len() {
                        b.steps.remove(resize_at);
                    }
                })
                .await?;
                machine.lead -= 1;
                return Ok(Err(out_of_memory));
            }
            // The build's failure marks the Resize step with why; the step
            // it would have rerun never ran again.
            Err(e) => {
                because(refusal_reason(&e));
                step_to(p, repo, machine.lead + at, StepState::Waiting, None).await?;
                return Err(e.into());
            }
        }
        machine.size = next.to_string();
        edit_base(p, repo, |b| b.size = Some(next.to_string())).await?;
        step_to(p, repo, resize_at, StepState::Done, None).await?;
    }
}

/// The next size up `size` that the reader's plan starts, if any.
async fn larger_size(c: &Conn, size: &str) -> Option<&'static str> {
    let rank = c.account.rank(size)?;
    let allowed = c.allowed_sizes().await;
    c.account.sizes()[rank + 1..].iter().map(|(id, ..)| *id).find(|id| allowed.contains(id))
}

/// Moves a build's sandbox to `size` and waits for it to run again.
async fn resize(c: &Conn, id: &str, size: &str) -> Result<(), Refusal> {
    c.resize(id, size).await?;
    c.wait_running(id, START).await.map_err(|said| Refusal::new(c.label(), &said))
}

/// A size as the app names it, `8 vCPU · 16 GB`, else its provider's id.
fn size_name(p: Provider, id: &str) -> String {
    size_of(p, id).map_or_else(|| id.to_string(), |z| z.name)
}

/// The steps an Update Dray shows, in order.
fn dray_plan() -> Vec<BuildStep> {
    let step = |name: &str| BuildStep { name: name.into(), detail: None, state: StepState::Waiting, log: None };
    vec![step("Sandbox"), step("Update Dray"), step("Save base")]
}

/// The steps a sign-ins job shows, in order.
fn sign_ins_plan() -> Vec<BuildStep> {
    let step = |name: &str| BuildStep { name: name.into(), detail: None, state: StepState::Waiting, log: None };
    vec![step("Sandbox"), step("Sign-ins"), step("Save base")]
}

/// Copies the sign-ins sandbox's logins onto a copy of `repo`'s base and saves
/// that as the base, with no clone, install or build: a login signed in again
/// reaches every base without rebuilding it.
async fn base_sign_ins(c: &Conn, repo: &str) -> Result<(), String> {
    let p = c.account;
    let base = base_of(&read_bases(p).await, repo).cloned().ok_or("That base is gone.")?;
    step_to(p, repo, 0, StepState::Running, None).await?;
    let Made { id, from, awake, .. } = base_sandbox(c, repo, &base, true).await?;
    step_to(p, repo, 0, StepState::Done, Some(from)).await?;

    step_to(p, repo, 1, StepState::Running, None).await?;
    phase(SandboxPhase::SignIns);
    if !copy_logins(c, &id).await? {
        return Err(format!("There are no sign-ins on {} to copy.", c.label()));
    }
    step_to(p, repo, 1, StepState::Done, Some(format!("From {}", c.label()))).await?;

    step_to(p, repo, 2, StepState::Running, None).await?;
    phase(SandboxPhase::Save);
    save(c, repo, &base, &id, awake).await
}

/// The steps an agents job shows, in order, the daily one's Dray first where
/// it is behind.
fn agents_plan(dray: bool) -> Vec<BuildStep> {
    let step = |name: &str| BuildStep { name: name.into(), detail: None, state: StepState::Waiting, log: None };
    let mut steps = vec![step("Sandbox"), step("Update agents"), step("Save base")];
    if dray {
        steps.insert(1, step("Update Dray"));
    }
    steps
}

/// Updates each agent behind on a copy of `repo`'s base with its own updater,
/// and Dray first where `dray` says it is due, and saves that as the base.
/// Saved only where one of them moved and none was lost, so the base is never
/// worse for it; a copy with nothing to update or save is deleted.
async fn update_base_agents(c: &Conn, repo: &str, asked: bool, dray: Option<&DrayDue>) -> Result<(), String> {
    let p = c.account;
    let base = base_of(&read_bases(p).await, repo).cloned().ok_or("That base is gone.")?;
    step_to(p, repo, 0, StepState::Running, None).await?;
    let Made { id, from, awake, .. } = base_sandbox(c, repo, &base, true).await?;
    step_to(p, repo, 0, StepState::Done, Some(from)).await?;

    let mut failed = Vec::new();
    let mut dray_moved = false;
    if let Some(due) = dray {
        step_to(p, repo, 1, StepState::Running, None).await?;
        phase(SandboxPhase::UpdateDray);
        // Noted before it runs, as an agent's try is below.
        edit_base(p, repo, |b| b.dray_tried = Some(due.want.clone())).await?;
        wake_server(c, &id).await?;
        let said = match bring_dray_to(c, &id, due).await? {
            DrayRan::Moved(version) => {
                dray_moved = true;
                version
            }
            DrayRan::Current(version) => {
                edit_base(p, repo, |b| (b.dray, b.dray_tried) = (Some(version.clone()), None)).await?;
                version
            }
            DrayRan::Failed(why) => {
                eprintln!("[byo {}] {repo}'s Dray: {why}", p.id());
                failed.push(why.clone());
                why
            }
        };
        step_to(p, repo, 1, StepState::Done, Some(said)).await?;
    }

    let at = 1 + usize::from(dray.is_some());
    step_to(p, repo, at, StepState::Running, None).await?;
    phase(SandboxPhase::UpdateAgents);
    let done = match agents_on_copy(c, repo, &id, &base, asked).await {
        Ok(done) => done,
        // Dray was fine: it goes again at the next check, without what broke.
        Err(e) if dray_moved => {
            forget_tries(p, repo, true, &[]).await?;
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    if !done.failed.is_empty() {
        failed.push(done.summary());
    }
    if done.moved.is_empty() && !dray_moved {
        if !failed.is_empty() {
            return Err(failed.join(" "));
        }
        step_to(p, repo, at, StepState::Done, Some("Up to date".into())).await?;
        drop_sandbox_of(c, repo).await;
        return edit_base(p, repo, |b| b.steps.truncate(at + 1)).await.map(drop);
    }
    if !done.failed.is_empty() {
        eprintln!("[byo {}] {repo}'s agents: {}", p.id(), done.summary());
    }
    let said = Some(done.summary()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Up to date".into());
    step_to(p, repo, at, StepState::Done, Some(said)).await?;

    step_to(p, repo, at + 1, StepState::Running, None).await?;
    phase(SandboxPhase::Save);
    let saved = save(c, repo, &base, &id, awake).await;
    if saved.is_err() {
        // Nothing failed but the save, so tomorrow's check takes them again.
        forget_tries(p, repo, dray_moved, &done.moved).await?;
    }
    saved
}

/// Forgets that `agents`, and Dray where `dray`, were tried on `repo`'s base:
/// each updated fine on a copy that was then not saved.
async fn forget_tries(p: Account, repo: &str, dray: bool, agents: &[String]) -> Result<(), String> {
    edit_base(p, repo, |b| {
        if dray {
            b.dray_tried = None;
        }
        if let Some(on) = &mut b.agents {
            on.tried.retain(|a, _| !agents.contains(a));
        }
    })
    .await
    .map(drop)
}

/// Updates the agents behind on `id`, a copy of `repo`'s base. `Err` where one
/// that ran before was lost, so the copy must not be saved.
async fn agents_on_copy(c: &Conn, repo: &str, id: &str, base: &BoatBase, asked: bool) -> Result<agents::Updated, String> {
    let p = c.account;
    let mut agents = measured(c, id, base.agents.clone().unwrap_or_default()).await?;
    let due = agents.due(asked);
    // Noted before they run, so a server stopped halfway through one doesn't
    // come back to it every day.
    agents.trying(&due);
    edit_base(p, repo, |b| b.agents = Some(agents.clone())).await?;
    let done = agents::update_all(c, id, &agents, &due).await?;
    if done.broken.is_empty() {
        return Ok(done);
    }
    // Only what broke is held back: the rest go again at the next check.
    forget_tries(p, repo, false, &done.moved).await?;
    let lost: Vec<&str> = done.broken.iter().map(|a| agents::label(a)).collect();
    Err(format!("{} stopped running, so the base was left as it was.", lost.join(", ")))
}

/// Updates Dray on a copy of `repo`'s base and saves that as the base, with
/// no clone or install: the project stays as it was built.
async fn update_base_dray(c: &Conn, repo: &str, channel: &str, at_least: Option<&str>) -> Result<(), String> {
    let p = c.account;
    let base = base_of(&read_bases(p).await, repo).cloned().ok_or("That base is gone.")?;
    step_to(p, repo, 0, StepState::Running, None).await?;
    let Made { id, from, awake, .. } = base_sandbox(c, repo, &base, true).await?;
    step_to(p, repo, 0, StepState::Done, Some(from)).await?;

    step_to(p, repo, 1, StepState::Running, None).await?;
    phase(SandboxPhase::UpdateDray);
    wake_server(c, &id).await?;
    let version = update_dray_on(c, &id, channel, at_least).await?;
    step_to(p, repo, 1, StepState::Done, Some(version)).await?;

    step_to(p, repo, 2, StepState::Running, None).await?;
    phase(SandboxPhase::Save);
    save(c, repo, &base, &id, awake).await
}

/// Lets the server start on `id`, a copy of a base. A fork of a kept base
/// carries the sealed disk with no serve token, and the image's server waits
/// for one before it starts. Seal takes it again.
async fn wake_server(c: &Conn, id: &str) -> Result<(), String> {
    c.put_file(id, ".dray/serve-token", &mint_token()).await?;
    c.put_file(id, ".dray/cloud.json", "{}").await?;
    Ok(())
}

/// The release the daily check takes a sandbox's Dray to.
struct DrayDue {
    channel: &'static str,
    want: String,
}

impl DrayDue {
    /// `latest` on `channel` where the app's Update chip would offer it over
    /// `have`, short of a release already tried. A sandbox that says none is
    /// behind, as the chip has it.
    fn of(have: Option<&str>, tried: Option<&str>, latest: Option<&str>, channel: &'static str) -> Option<DrayDue> {
        let want = latest.filter(|want| have.is_none_or(|have| behind(have, want)) && tried != Some(want))?;
        Some(DrayDue { channel, want: want.into() })
    }
}

/// What [`bring_dray_to`] did.
enum DrayRan {
    /// There already: the row was read before it moved.
    Current(String),
    Moved(String),
    /// Why, with the Dray that was there still on it.
    Failed(String),
}

/// Takes Dray on sandbox `id` to the release `due` names, never down one.
/// `Err` where what is there now is neither that nor what was.
async fn bring_dray_to(c: &Conn, id: &str, due: &DrayDue) -> Result<DrayRan, String> {
    let had = dray_on(c, id).await;
    if let Some(had) = had.as_ref().filter(|had| !behind(had, &due.want)) {
        return Ok(DrayRan::Current(had.clone()));
    }
    match update_dray_on(c, id, due.channel, Some(&due.want)).await {
        Ok(version) => Ok(DrayRan::Moved(version)),
        Err(why) if had.is_some() && dray_on(c, id).await == had => Ok(DrayRan::Failed(why)),
        Err(why) => Err(why),
    }
}

/// Runs `dray update` on a sandbox, restarts its server onto the new binary
/// and waits for it, then prints the release now there. A server writes
/// `serve-port` once it listens, so its coming back is the check that the
/// new one started. `@RESTART@` is [`RESTART_SH`]: an old server left up
/// holds the port and fails a good release. Where it doesn't start, the binaries there before are put back:
/// on the sign-ins sandbox this is no copy.
const UPDATE_SH: &str = r#"export PATH="$HOME/.local/bin:$PATH"
bin="$HOME/.local/bin"; mkdir -p "$HOME/.cache"
log=$(mktemp); was=$(mktemp -d "$HOME/.cache/dray-was.XXXXXX")
cp -a "$bin/dray" "$bin/dray-serve" "$was/" 2>/dev/null
done_with() { rm -rf "$log" "$was"; exit "$1"; }
restart() {
  rm -f "$HOME/.dray/serve-port"
  systemctl --user daemon-reload 2>/dev/null
  { @RESTART@
  } >/dev/null 2>&1
}
put_back() {
  for f in dray dray-serve; do [ -e "$was/$f" ] && mv -f "$was/$f" "$bin/$f"; done
  dray skill install >/dev/null 2>&1
}
dray update --channel "$DRAY_CHANNEL" >"$log" 2>&1 || { tail -n 3 "$log"; put_back; done_with 1; }
restart
for _ in $(seq 90); do [ -s "$HOME/.dray/serve-port" ] && break; sleep 1; done
[ -s "$HOME/.dray/serve-port" ] || { echo "Dray's server didn't start after the update."; put_back; restart; done_with 2; }
dray-serve --version
done_with 0"#;

/// Updates Dray on sandbox `id` on `channel` and answers the release it
/// landed, which must reach `at_least` where one is named.
async fn update_dray_on(c: &Conn, id: &str, channel: &str, at_least: Option<&str>) -> Result<String, String> {
    let script = UPDATE_SH.replace("@RESTART@", RESTART_SH);
    let ran = exec(c, id, &script, json!({ "DRAY_CHANNEL": channel }), 420).await?;
    let said = ran.stdout.trim();
    if ran.exit != 0 {
        return Err(if said.is_empty() { "Couldn't update Dray.".into() } else { format!("Couldn't update Dray: {said}") });
    }
    let version = said.lines().last().and_then(release_of).ok_or("Dray's server didn't say its version.")?;
    if let Some(want) = at_least.filter(|want| behind(&version, want)) {
        return Err(format!("Dray is still {version} after the update, not {want}."));
    }
    Ok(version)
}

/// The release out of `dray-serve --version`'s line. A local build says
/// `dev`, which is no release.
fn release_of(line: &str) -> Option<String> {
    let version = line.trim().strip_prefix("dray-serve ")?.trim();
    semver::Version::parse(version).ok().map(|_| version.to_string())
}

/// Whether release `have` is older than `want`. Unreadable reads as not.
fn behind(have: &str, want: &str) -> bool {
    match (semver::Version::parse(have), semver::Version::parse(want)) {
        (Ok(have), Ok(want)) => have < want,
        _ => false,
    }
}

/// The Dray release on sandbox `id`, where it says one.
async fn dray_on(c: &Conn, id: &str) -> Option<String> {
    let ran = exec(c, id, "\"$HOME/.local/bin/dray-serve\" --version 2>/dev/null", json!({}), 30).await.ok()?;
    ran.stdout.lines().last().and_then(release_of)
}

/// The `dray-cloud` helper as this build's cloud-image.sh writes it, its
/// desktop size left as `__SCREEN__`.
fn cloud_helper() -> &'static str {
    let body = CLOUD_IMAGE_SH.split_once("<<'HELPER'\n").map_or("", |(_, rest)| rest);
    body.split_once("\nHELPER\n").map_or("", |(helper, _)| helper)
}

/// Swaps the image's helper for [`cloud_helper`], keeping the machine's
/// desktop size. A move, never a write in place: bash reads a running script
/// as it goes, and `dray-cloud desktop` runs for the machine's life.
const HELPER_SH: &str = r#"h="$HOME/.local/bin/dray-cloud"; new="$HOME/.cache/dray-cloud.new"
if [ -f "$h" ] && [ -s "$new" ]; then
  screen=$(sed -n 's/^SCREEN="\([0-9x]*\)"$/\1/p' "$h")
  sed "s/__SCREEN__/${screen:-1920x1080}/" "$new" >"$h.tmp" && chmod 755 "$h.tmp" && mv "$h.tmp" "$h"
fi
rm -f "$new""#;

/// Brings the image's `dray-cloud` helper on sandbox `id` up to this build's,
/// so a base gets a fix to it (#2096) at its next save rather than waiting on
/// a re-save of Dray's shared image. Nothing to do where the disk is not
/// Dray's image.
async fn refresh_helper(c: &Conn, id: &str) -> Result<(), String> {
    c.put_file(id, ".cache/dray-cloud.new", &format!("{}\n", cloud_helper())).await?;
    exec(c, id, HELPER_SH, json!({}), 30).await?;
    Ok(())
}

/// Seals sandbox `id` and saves it as `repo`'s base: a saved snapshot where
/// the plan keeps them, else the sandbox itself, stopped. The base before it
/// goes once the new one is recorded, so a cancel at any point leaves one that
/// is there. Recorded only while the row still names `id`: a cancel takes the
/// row first, then deletes what it named.
async fn save(c: &Conn, repo: &str, base: &BoatBase, id: &str, awake: Awake) -> Result<(), String> {
    let p = c.account;
    let dray = dray_on(c, id).await;
    // Unread, the next daily check reads them itself.
    let on = agents::read(c, id).await.ok();
    refresh_helper(c, id).await?;
    // Long enough to flush a large project's disk, as the image's own seal gets.
    let sealed = exec(c, id, SEAL_SH, json!({}), 300).await?;
    if !sealed.stdout.contains("sealed") {
        return Err("Couldn't ready the base to save.".into());
    }
    let mut snapshot = None;
    let mut loose = None;
    if c.keeps_snapshots().await {
        let name = p.snapshot_name(repo, &snapshot_tag());
        let note = Note::new(p, Noted::Snapshot(name.clone())).await?;
        let saving = Loose::noted(c, Thing::Snapshot(name.clone()), Some(note));
        if ask_to_save(c, id, &name).await.inspect_err(|e| because(refusal_reason(e)))? {
            saved_snapshot(c, &name).await?;
            snapshot = Some(name);
            loose = Some(saving);
        } else {
            saving.kept();
        }
    }
    let mut old_kept = base.kept.clone().filter(|old| old != id);
    awake.end().await;
    match &snapshot {
        // The base is saved: a provider slow to let go of the sandbox is no
        // reason to lose it.
        Some(_) => {
            if !delete_soon(c, id).await {
                // The row names one: a second is this server's to delete.
                match old_kept {
                    Some(_) => drop(Loose::made(c, Thing::Sandbox(id.into())).await),
                    None => old_kept = Some(id.to_string()),
                }
            }
        }
        None => c.stop(id).await?,
    }
    // In a task of its own: a cancel cutting this off halfway would lose what
    // it had yet to delete.
    let (c, repo, id) = (c.clone(), repo.to_string(), id.to_string());
    tokio::spawn(async move { record_save(&c, &repo, &id, snapshot, loose, old_kept, dray, on).await })
        .await
        .map_err(|e| e.to_string())?
}

/// Records sandbox `id`, or `snapshot` made from it, as `repo`'s base and lets
/// the last one go. `left` is a sandbox to delete, named on the row until it
/// is gone.
#[allow(clippy::too_many_arguments)]
async fn record_save(
    c: &Conn,
    repo: &str,
    id: &str,
    snapshot: Option<String>,
    loose: Option<Loose>,
    left: Option<String>,
    dray: Option<String>,
    on: Option<agents::On>,
) -> Result<(), String> {
    let p = c.account;
    let now = now_rfc3339();
    let old = base_of(&read_bases(p).await, repo).and_then(|b| b.snapshot.clone()).filter(|name| snapshot.as_ref() != Some(name));
    // Before the row stops naming it. A note alone, never a `Loose`: should
    // the row not be written, the last save is still the base.
    let note = match &old {
        Some(name) if *name != p.untagged_name(repo) => Note::new(p, Noted::Snapshot(name.clone())).await.ok(),
        _ => None,
    };
    let mut recorded = false;
    edit_base(p, repo, |b| {
        if b.sandbox.as_deref() != Some(id) || b.status != BaseStatus::Building {
            return;
        }
        recorded = true;
        b.status = BaseStatus::Ready;
        b.sandbox = left.clone();
        b.kept = snapshot.is_none().then(|| id.to_string());
        b.kept_at = snapshot.is_none().then(|| now.clone());
        b.snapshot = snapshot.clone();
        // A rebuild by hand may have mended what an update failed on. An auto
        // one is no such thing, and would bring a failed version back daily.
        if b.job == Some(BaseJob::Build) {
            b.dray_tried = None;
            if let Some(agents) = &mut b.agents {
                agents.tried.clear();
            }
        }
        match on {
            Some(on) => b.agents.get_or_insert_default().read(on),
            None => b.agents = None,
        }
        // A day's agent updates are no build: counted as one, they would take
        // an auto rebuild's slot (`auto_due`) and move the row's date.
        if b.job != Some(BaseJob::UpdateAgents) || b.built_at.is_none() {
            b.built_at = Some(now.clone());
        }
        b.error = None;
        if let Some(dray) = &dray {
            // One that landed is forgotten, as an agent's is.
            b.dray_tried.take_if(|tried| !behind(dray, tried));
            b.dray = Some(dray.clone());
        }
        // An app's failed build stays failed on a saved base.
        for step in b.steps.iter_mut().filter(|s| s.state != StepState::Failed) {
            step.state = StepState::Done;
        }
    })
    .await?;
    if !recorded {
        if let Some(note) = note {
            note.forget().await;
        }
        return Err(CANCELLED.into());
    }
    if let Some(loose) = loose {
        loose.kept();
    }
    if let Some(left) = left {
        let (c, repo) = (c.clone(), repo.to_string());
        tokio::spawn(async move { drop_sandbox(&c, &repo, &left).await });
    }
    // The last save goes only once the new one is recorded, so a failed save
    // leaves the base as it was. Failing to delete it costs storage, not the base.
    if let Some(name) = old {
        if let Err(e) = drop_snapshot(c, repo, &name).await {
            eprintln!("[byo {}] couldn't delete {repo}'s last base {name}, will try again: {e}", c.account.id());
            drop(Loose::noted(c, Thing::Snapshot(name), note));
        } else if let Some(note) = note {
            note.forget().await;
        }
    }
    Ok(())
}

/// Deletes the sandbox `repo`'s row names, and takes it off the row once it
/// is gone. The row is what remembers one the provider won't let go of yet,
/// across a restart too.
async fn drop_sandbox_of(c: &Conn, repo: &str) {
    if let Some(id) = base_of(&read_bases(c.account).await, repo).and_then(|b| b.sandbox.clone()) {
        drop_sandbox(c, repo, &id).await;
    }
}

/// [`drop_sandbox_of`] once its job may be over: by then the row could name
/// the next job's sandbox, so the caller says which.
async fn drop_sandbox(c: &Conn, repo: &str, id: &str) {
    if delete_soon(c, id).await {
        forget_sandbox(c.account, repo, id).await;
    }
}

async fn forget_sandbox(p: Account, repo: &str, id: &str) {
    let _ = edit_base(p, repo, |b| {
        b.sandbox.take_if(|s| s == id);
    })
    .await;
}

/// Deletes each sandbox a base job left on its row: the job was cut off with
/// its server, or the provider wouldn't delete it. Never where another server
/// writes the same file, as dev builds share one: its jobs aren't in `builds`.
async fn drop_left(c: &Conn) {
    let p = c.account;
    if !store::owns_config().await {
        return;
    }
    let left = read_bases(p).await.into_iter().filter(|b| b.status != BaseStatus::Building && !building_here(p, &b.repo));
    for (repo, id) in left.filter_map(|b| Some((b.repo, b.sandbox?))) {
        match c.delete(&id).await {
            Ok(()) => forget_sandbox(p, &repo, &id).await,
            Err(e) => eprintln!("[byo {}] could not delete {id}, left by {repo}'s base: {e}", p.id()),
        }
    }
}

/// A fresh tag for a snapshot name, so no other server can name it.
fn snapshot_tag() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

/// Deletes snapshot `name`, which this server recorded for `repo`'s base.
/// A tagged name is this server's alone. An untagged one, from before tags,
/// may be another server's base too, with nothing to tell which, so it is
/// left: a snapshot kept costs storage, one deleted costs a base.
async fn drop_snapshot(c: &Conn, repo: &str, name: &str) -> Result<(), String> {
    if name == c.account.untagged_name(repo) {
        eprintln!("[byo {}] left {name}: another server's base may start from it", c.account.id());
        return Ok(());
    }
    c.delete_snapshot(name).await.map_err(String::from)
}

/// How often a save left unanswered is looked for, and how many times.
const SAVE_LOOK: (Duration, usize) = (Duration::from_secs(5), 24);

/// Asks for sandbox `id` to be saved as `name`. An ask that got no answer may
/// have been taken all the same, a large disk outlasting the wait, so the
/// snapshot is looked for before it is asked for again: a build once failed
/// here with its base saved, and left it on the reader's bill (#2413). `name`
/// is this save's alone, so one found under it is this one.
async fn ask_to_save(c: &Conn, id: &str, name: &str) -> Result<bool, Refusal> {
    let mut asked = 0;
    loop {
        asked += 1;
        let e = match c.save_snapshot(id, name).await {
            Err(e) if e.unreached => e,
            answered => return answered,
        };
        eprintln!("[byo {}] saving {name} got no answer, looking for it: {e}", c.account.id());
        for _ in 0..SAVE_LOOK.1 {
            tokio::time::sleep(SAVE_LOOK.0).await;
            if c.snapshot_state(name).await.is_ok_and(|s| s != Snap::Missing) {
                return Ok(true);
            }
        }
        if asked == 3 {
            // One that lands after this belongs to no base.
            let _ = c.delete_snapshot(name).await;
            return Err(e);
        }
    }
}

/// Waits for the provider to finish saving snapshot `name`, up to 20 minutes.
async fn saved_snapshot(c: &Conn, name: &str) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20 * 60);
    loop {
        match c.snapshot_state(name).await {
            Ok(Snap::Ready) => return Ok(()),
            Ok(Snap::Failed(why)) => return Err(why),
            _ => {}
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("{} took too long to save it.", c.label()));
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// A step that failed: the lines saying why, and the key its full log is
/// kept under where it could be read off the sandbox.
struct StepFailure {
    error: String,
    log: Option<String>,
    /// It ran out of memory: a larger sandbox may get it through.
    oom: bool,
    /// Why, as the report says it.
    reason: SandboxFailure,
}

/// How much of a failed step's output is kept: its last megabyte, which
/// holds the error, since build tools print why they stopped at the end.
const LOG_MAX: usize = 1_000_000;

/// Runs `command` on a build's sandbox in the project's clone, with the
/// project's env vars, and waits for it, up to 30 minutes. Values ride the
/// command's environment, which Boat keeps out of its history. A failure
/// keeps the step's output on this server, each value masked, since the
/// sandbox is deleted, and answers the lines that say why.
async fn run_step(c: &Conn, id: &str, repo: &str, step: &str, command: &str) -> Result<(), StepFailure> {
    let p = c.account;
    let env = read_env(p, repo).await;
    c.put_file(id, ".cache/dray-base/run.sh", RUN_SH).await?;
    let mut vars = serde_json::Map::new();
    for (name, value) in &env {
        vars.insert(name.clone(), Value::String(value.clone()));
    }
    vars.insert("DRAY_REPO".into(), Value::String(repo.to_string()));
    vars.insert("DRAY_CMD".into(), Value::String(command.to_string()));
    let left = format!(".cache/dray-base/{step}.status");
    launch(c, id, &left, &format!("bash -l $HOME/.cache/dray-base/run.sh {step}"), Value::Object(vars)).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30 * 60);
    let read = format!("cat \"$HOME/.cache/dray-base/{step}.status\" 2>/dev/null || echo running");
    let (timed_out, oom) = loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        match exec(c, id, &read, json!({}), 30).await?.stdout.trim() {
            "done" => return Ok(()),
            "failed" => break (false, false),
            "oom" => break (false, true),
            _ if tokio::time::Instant::now() > deadline => break (true, false),
            _ => {}
        }
    };
    let mut output = step_output(c, id, step).await;
    for value in env.values().filter(|v| v.len() >= 4) {
        output = output.replace(value, "••••");
    }
    let log = kept_log(p, repo, step, &output).await;
    let said = error_lines(&output);
    let error = match (timed_out, said.is_empty()) {
        (true, true) => "Took over 30 minutes.".to_string(),
        (true, false) => format!("Took over 30 minutes.\n{said}"),
        (false, true) => "Failed with no output.".to_string(),
        (false, false) => said,
    };
    let reason = match (timed_out, oom) {
        (true, _) => SandboxFailure::TimedOut,
        (_, true) => SandboxFailure::OutOfMemory,
        _ => SandboxFailure::CommandFailed,
    };
    Err(StepFailure { error, log, oom, reason })
}

/// The end of a step's output on the sandbox, empty where it can't be read.
async fn step_output(c: &Conn, id: &str, step: &str) -> String {
    let read = format!("tail -c {LOG_MAX} \"$HOME/.cache/dray-base/{step}.log\" 2>/dev/null");
    exec(c, id, &read, json!({}), 60).await.map(|r| r.stdout).unwrap_or_default()
}

/// Keeps a failed step's output, and answers the key it is read back by.
async fn kept_log(p: Account, repo: &str, step: &str, output: &str) -> Option<String> {
    match keep_log(p, repo, step, output).await {
        Ok(()) => Some(step.to_string()),
        Err(e) => {
            eprintln!("[byo {}] keeping {repo}'s {step} log: {e}", p.id());
            None
        }
    }
}

/// Clones `repo` onto sandbox `id`, or brings a base's clone up to date, on
/// `branch` or its default, and waits up to `within` seconds. Detached, since
/// a large repo outlasts the longest command a provider waits on. The outer
/// error is the provider's.
async fn clone_onto(c: &Conn, id: &str, repo: &str, branch: &str, within: u64) -> Result<Result<(), CloneFailure>, String> {
    c.put_file(id, ".cache/dray-base/clone.sh", CLONE_SH).await?;
    let env = json!({ "DRAY_REPO": repo, "DRAY_BRANCH": branch });
    launch(c, id, ".cache/dray-base/clone.status", &format!("bash -l $HOME/.cache/dray-base/clone.sh {within}"), env).await?;
    let started = tokio::time::Instant::now();
    let late = loop {
        tokio::time::sleep(sandbox::look_again(started)).await;
        let read = "cat \"$HOME/.cache/dray-base/clone.status\" 2>/dev/null || echo running";
        match exec(c, id, read, json!({}), 30).await?.stdout.trim() {
            "done" => return Ok(Ok(())),
            "failed" => break false,
            "late" => break true,
            // The script ends itself; this is for one that died with its machine.
            _ if started.elapsed().as_secs() > within + 60 => break true,
            _ => {}
        }
    };
    let output = step_output(c, id, "clone").await;
    let why = if late { CloneRefusal::Late(within / 60) } else { CloneRefusal::read(&output, branch) };
    Ok(Err(CloneFailure { why, output }))
}

struct CloneFailure {
    why: CloneRefusal,
    output: String,
}

/// Why a clone failed, read off what git and gh said.
#[derive(Debug, PartialEq)]
enum CloneRefusal {
    /// GitHub won't show the repo to whoever asked, `signed_in` or nobody. It
    /// answers a private repo and one that doesn't exist the same way.
    Unreadable { signed_in: bool },
    /// The org wants its single sign-on done for this login.
    Sso,
    /// GitHub no longer takes the login.
    DeadLogin,
    NoBranch(String),
    DiskFull,
    Late(u64),
    Other(String),
}

impl CloneRefusal {
    fn read(output: &str, branch: &str) -> CloneRefusal {
        let said = output.to_ascii_lowercase();
        let signed_in = !said.contains("dray: no github sign-in here");
        if said.contains("no space left on device") {
            CloneRefusal::DiskFull
        } else if said.contains("dray: no branch ") {
            CloneRefusal::NoBranch(branch.to_string())
        } else if said.contains("saml") {
            CloneRefusal::Sso
        } else if crate::github::dead_login(&said) {
            CloneRefusal::DeadLogin
        } else if crate::github::unreadable(&said) {
            CloneRefusal::Unreadable { signed_in }
        } else {
            CloneRefusal::Other(error_lines(output))
        }
    }

    fn reason(&self) -> SandboxFailure {
        match self {
            CloneRefusal::Unreadable { .. } | CloneRefusal::Sso | CloneRefusal::DeadLogin => SandboxFailure::RepoAccess,
            CloneRefusal::Late(_) => SandboxFailure::TimedOut,
            CloneRefusal::DiskFull => SandboxFailure::DiskFull,
            CloneRefusal::NoBranch(_) | CloneRefusal::Other(_) => SandboxFailure::CommandFailed,
        }
    }

    /// The sentence for a base's build. `who` is the GitHub account signed in
    /// there, where its CLI said.
    fn on_a_base(&self, repo: &str, who: Option<&str>) -> String {
        const AGAIN: &str = "Sign in to GitHub again in Settings › Sandboxes.";
        let owner = repo.split('/').next().unwrap_or(repo);
        match self {
            CloneRefusal::Unreadable { signed_in: true } => {
                let account = who.map_or("The GitHub account signed in here".to_string(), |who| format!("GitHub account {who}"));
                format!("{account} can't read {repo}. Give it access on GitHub, or sign in to one that has it in Settings › Sandboxes.")
            }
            CloneRefusal::Unreadable { signed_in: false } => {
                format!("{repo} is private or doesn't exist, and this sandbox has no GitHub sign-in. {AGAIN}")
            }
            CloneRefusal::Sso => format!("{owner} needs single sign-on before its repos can be read. {AGAIN}"),
            CloneRefusal::DeadLogin => format!("GitHub no longer accepts this sign-in. {AGAIN}"),
            CloneRefusal::NoBranch(branch) => format!("{repo} has no branch {branch}."),
            CloneRefusal::DiskFull => format!("{repo} doesn't fit on the sandbox's disk."),
            CloneRefusal::Late(minutes) => format!("Cloning {repo} took over {minutes} minutes."),
            CloneRefusal::Other(said) if said.is_empty() => format!("Couldn't clone {repo}."),
            CloneRefusal::Other(said) => format!("Couldn't clone {repo}.\n{said}"),
        }
    }
}

impl From<String> for StepFailure {
    fn from(error: String) -> Self {
        let reason = reason_of(&error);
        StepFailure { error, log: None, oom: false, reason }
    }
}

/// Where a base's last build keeps each failed step's full output: its
/// sandbox is deleted on a failure, and the output with it.
async fn logs_dir(p: Account, repo: &str) -> Result<std::path::PathBuf, String> {
    // A checked repo holds one `/` and no other separator.
    let flat = repo.to_ascii_lowercase().replace('/', "--");
    Ok(store::config_dir().await.map_err(|e| format!("{e:#}"))?.join(format!("{}-logs", p.id())).join(flat))
}

/// A log's key is its step's on the sandbox: `install`, `build-0`.
fn valid_log_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

async fn keep_log(p: Account, repo: &str, step: &str, output: &str) -> Result<(), String> {
    if !valid_repo(repo) || !valid_log_key(step) {
        return Err("not a log's name".into());
    }
    let dir = logs_dir(p, repo).await?;
    tokio::fs::create_dir_all(&dir).await.map_err(|e| e.to_string())?;
    store::write_atomic(&dir.join(format!("{step}.log")), output.to_string()).await.map_err(|e| format!("{e:#}"))
}

/// Drops the logs a build before kept: only the last build's are any use.
async fn clear_logs(p: Account, repo: &str) {
    if let Ok(dir) = logs_dir(p, repo).await {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
}

/// The full output of a step `repo`'s last build failed on, by its log key
/// (a step's or failed app's `log`); none names the first failed step's.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_log(repo: String, step: Option<String>, provider: Option<String>) -> Result<String, String> {
    let p = Account::from_arg(provider)?;
    let base = base_of(&read_bases(p).await, &repo).cloned().ok_or("That project has no base.")?;
    let key = match step {
        Some(key) => key,
        None => base.steps.iter().find_map(|s| s.log.clone()).ok_or("The last build kept no log: no step of it failed.")?,
    };
    if !valid_repo(&repo) || !valid_log_key(&key) {
        return Err(format!("{key} isn't a step's log."));
    }
    let path = logs_dir(p, &repo).await?.join(format!("{key}.log"));
    tokio::fs::read_to_string(&path).await.map_err(|_| format!("No log of {key} from the last build."))
}

/// Gradle's own advice after a failure, which says nothing of the failure.
fn footer(line: &str) -> bool {
    let l = line.trim();
    l.starts_with("* Try:")
        || l.starts_with("* Get more help")
        || l.starts_with("> Run with --")
        || l.starts_with("> Get more help")
        || l.starts_with("BUILD FAILED in")
        || l.starts_with("FAILURE: Build failed")
        || l.starts_with("Deprecated Gradle features")
        || l.starts_with("You can use '--warning-mode")
        || l.starts_with("For more on this, please refer to")
        || l.contains("actionable tasks:")
}

/// Whether a line of output names an error, as compilers and package
/// managers print one: `error:`, `ERR_PNPM_…`, `npm ERR!`, Kotlin's `e: `.
fn names_error(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let word = |w: &str| {
        lower.match_indices(w).any(|(at, _)| at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphabetic())
    };
    // "Found 0 errors" says none; "10 errors" says ten.
    let none = lower.match_indices("0 errors").any(|(at, _)| at == 0 || !lower.as_bytes()[at - 1].is_ascii_digit());
    (word("error") && !none)
        || word("err_")
        || lower.contains("err!")
        || lower.starts_with("e: ")
        || lower.starts_with("fatal:")
        || lower.contains("panicked at")
}

/// A line as the terminal would have left it: colour codes out, and only
/// what follows a carriage return, which progress bars redraw over.
fn plain_line(line: &str) -> String {
    let line = line.rsplit('\r').next().unwrap_or(line);
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // CSI: ESC [ … final byte in @..~.
            if chars.clone().next() == Some('[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The lines of a failed step's output that say why: Gradle's "What went
/// wrong" block, then lines naming an error, else the last lines before a
/// tool's closing advice. The tail alone was Gradle's "* Try:" footer and
/// pnpm's stack frames, with the cause above both.
fn error_lines(output: &str) -> String {
    const WIDTH: usize = 300;
    let lines: Vec<String> = output.lines().map(plain_line).filter(|l| !l.trim().is_empty()).collect();
    let mut out: Vec<String> = Vec::new();
    let add = |out: &mut Vec<String>, line: &str| {
        let line: String = line.trim_end().chars().take(WIDTH).collect();
        if !out.contains(&line) {
            out.push(line);
        }
    };
    let frame = |l: &str| l.trim_start().starts_with("at ") && l.starts_with(char::is_whitespace);
    if let Some(at) = lines.iter().position(|l| l.trim() == "* What went wrong:") {
        for line in lines[at + 1..].iter().take_while(|l| !l.starts_with("* ")).take(6) {
            add(&mut out, line);
        }
    }
    let named: Vec<&String> = lines.iter().filter(|l| names_error(l) && !frame(l) && !footer(l)).take(6).collect();
    for line in named {
        add(&mut out, line);
    }
    if out.is_empty() {
        let tail: Vec<&String> = lines.iter().filter(|l| !footer(l) && !frame(l)).collect();
        for line in &tail[tail.len().saturating_sub(8)..] {
            add(&mut out, line);
        }
    }
    out.join("\n")
}

/// Marks step `at` of `repo`'s build failed with `failure`'s error and log.
async fn fail_step(p: Account, repo: &str, at: usize, failure: &StepFailure) -> Result<(), String> {
    edit_base(p, repo, |b| {
        if let Some(step) = b.steps.get_mut(at) {
            step.state = StepState::Failed;
            step.detail = Some(failure.error.clone());
            step.log = failure.log.clone();
        }
    })
    .await
    .map(drop)
}

/// Stops a build of `repo` this server runs, and deletes its sandbox.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_cancel(repo: String, provider: Option<String>) -> Result<BoatBase, String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let base = {
        let _one = STARTING.lock().await;
        take_back(p, &repo).await?
    };
    // Not held for this: a build started meanwhile has a sandbox of its own.
    if let Some(id) = &base.sandbox {
        c.delete(id).await?;
        forget_sandbox(p, &repo, id).await;
    }
    base_of(&read_bases(p).await, &repo).cloned().ok_or("That project has no base.".into())
}

/// Stops `repo`'s build and marks its row as not building, answering the row as
/// it then is. Hold [`STARTING`] around it, so no job starts under it. The row
/// goes first, its sandbox after: a save landing in between would record a base
/// just deleted, and a delete refused leaves the row naming what [`drop_left`]
/// deletes.
async fn take_back(p: Account, repo: &str) -> Result<BoatBase, String> {
    let key = build_key(p, repo);
    builds().retain(|(r, handle)| {
        let this = r.eq_ignore_ascii_case(&key);
        if this {
            handle.abort();
        }
        !this
    });
    edit_base(p, repo, |b| {
        b.status = if b.ready() { BaseStatus::Ready } else { BaseStatus::Setup };
        b.job = None;
        b.steps.clear();
        b.error = None;
        b.cancelled_at = Some(now_rfc3339());
    })
    .await
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Deletes a base: a build under way, its kept sandbox, its saved snapshot
/// and its env values.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_base_delete(repo: String, provider: Option<String>) -> Result<(), String> {
    let p = Account::from_arg(provider)?;
    let c = conn(p).await?;
    let _one = STARTING.lock().await;
    let Some(base) = base_of(&read_bases(p).await, &repo).cloned() else { return Ok(()) };
    // As the cancel leaves it: the build may have saved a new one first.
    let base = match base.status {
        BaseStatus::Building => take_back(p, &repo).await?,
        _ => base,
    };
    if let Some(id) = &base.sandbox {
        c.delete(id).await?;
    }
    if let Some(id) = &base.kept {
        c.delete(id).await?;
    }
    if let Some(name) = &base.snapshot {
        drop_snapshot(&c, &repo, name).await?;
    }
    crate::issues::set_credential(&env_key(p, &repo), None).await?;
    clear_logs(p, &repo).await;
    edit_bases(p, |bases| bases.retain(|b| !b.repo.eq_ignore_ascii_case(&repo))).await
}

// Task machines.

/// A new machine for one task in `repo`, from the project's base where it
/// has a ready one, else Dray's image. Answers its machine id once its server
/// answers, so the task can clone onto it straight away. A machine that never
/// answers is deleted, so a retry starts clean.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_start_machine(repo: String, size: Option<String>, provider: Option<String>) -> Result<String, String> {
    let p = Account::from_arg(provider)?;
    let size = match size {
        Some(size) if p.rank(&size).is_none() => return Err(format!("{size} isn't a {} size", p.label())),
        Some(size) => size,
        None => saved_size(p).await,
    };
    start_machine(repo, p, size, false).await
}

/// A task machine at the size `dray session new --size` names by spec
/// (`8cpu-16gb`), else the provider's default, never the app's saved pick:
/// the agent starting the task chooses each time. A plan refusing it says
/// so and leaves the saved size alone.
pub async fn start_sized_machine(repo: String, p: Account, spec: Option<&str>) -> Result<String, String> {
    start_machine(repo, p, task_size(p.provider, spec)?.to_string(), true).await
}

/// The size a `--size` spec names on `p`, else its default. Takes no saved
/// size, so the app's pick can never reach a CLI task.
fn task_size(p: Provider, spec: Option<&str>) -> Result<&'static str, String> {
    match spec {
        Some(spec) => p.size_by_spec(spec),
        None => Ok(p.default_size()),
    }
}

/// A size asked for one task that the plan doesn't start, and the ones it does.
async fn pinned_refusal(c: &Conn, size: &str, e: Refusal) -> String {
    if !plan_refused(&e) {
        return e.into();
    }
    let p = c.account.provider;
    let spec = |id: &str| p.size_spec(id).map_or_else(|| id.to_string(), |(_, vcpu, gb)| sandbox::spec_name(vcpu, gb));
    let allowed: Vec<String> = c.allowed_sizes().await.iter().map(|id| spec(id)).collect();
    format!("Your {} plan doesn't start {}. It starts {}.", c.label(), spec(size), allowed.join(", "))
}

/// What a task on `repo` starts from: its base's kept sandbox, else its
/// snapshot, else neither.
async fn saved_base(p: Account, repo: &str) -> (Option<String>, Option<String>) {
    match base_of(&read_bases(p).await, repo).filter(|b| b.ready()) {
        Some(BoatBase { snapshot: Some(name), .. }) => (None, Some(name.clone())),
        Some(base) => (base.kept.clone(), None),
        None => (None, None),
    }
}

async fn start_machine(repo: String, p: Account, size: String, pinned: bool) -> Result<String, String> {
    if !valid_repo(&repo) {
        return Err("That isn't a GitHub repo.".into());
    }
    let failed = |phase: SandboxPhase, reason: SandboxFailure| {
        crate::analytics::sandbox_failed(p.provider.metric(), SandboxJob::Task, phase, reason);
    };
    let c = conn(p).await.inspect_err(|_| failed(SandboxPhase::Start, SandboxFailure::NotConnected))?;
    let token = mint_token();
    let mut from = saved_base(p, &repo).await;
    let made = loop {
        let made = match &from {
            (Some(kept), _) => fork(&c, kept, &size, false).await.map(|(id, loose)| (Begun::made(id), loose)),
            (None, Some(snapshot)) => begin(&c, Source::Snapshot(snapshot), &format!("{repo} task"), &token, &size, true).await,
            (None, None) => {
                let image = image(&c, &|_: &str| {}).await.inspect_err(|e| failed(SandboxPhase::Start, reason_of(e)))?;
                begin(&c, from_image(p.provider, &image), &format!("{repo} task"), &token, &size, true).await
            }
        };
        if made.is_ok() {
            break made;
        }
        // A rebuild landing meanwhile deleted the base this read, having
        // recorded the new one first.
        let now = saved_base(p, &repo).await;
        if now == from {
            break made;
        }
        from = now;
    };
    let (kept, snapshot) = from;
    let bare = kept.is_none() && snapshot.is_none();
    let refused = async |e: Refusal| match e.code.as_str() {
        "snapshot_data_expired" => expired(p, &repo).await,
        _ if pinned => Box::pin(pinned_refusal(&c, &size, e)).await,
        _ => Box::pin(size_refusal(&c, &size, e)).await,
    };
    let (begun, loose) = match made {
        Ok(made) => made,
        Err(e) => {
            failed(SandboxPhase::Start, refusal_reason(&e));
            return Err(refused(e).await);
        }
    };
    let id = begun.id.clone();
    let mark = p.byo_mark(&id);
    // Held from here until the start ends: `tend` deletes an unfinished row
    // only once no start here still holds its sandbox.
    let _starting = Hold::on(&STARTS, &id);
    let row = match machines::add_unfinished_byo(&mark, p.provider.id(), &token).await {
        Ok(row) => row,
        Err(e) => {
            failed(SandboxPhase::Start, SandboxFailure::Other);
            return Err(e);
        }
    };
    loose.kept();
    // The refusal's code says more than its sentence, so a finish failing
    // carries its reason out beside it.
    let mut refusal = None;
    let mut told = false;
    let started = async {
        if let Err(e) = c.finish(begun).await {
            refusal = Some(refusal_reason(&e));
            return Err(refused(e).await);
        }
        c.wait_running(&id, START).await?;
        if bare {
            ready_stock(&c, &id).await?;
        }
        // A fork takes no files and carries the base's disk, sealed with no
        // serve token, and some providers take none at create: this
        // machine's own are written now, and its server restarted onto them,
        // since one up first may have minted its own. Before the port is
        // hosted: a plugin with no port of its own is reached through the
        // server's relay address, which needs the server up on its token.
        if kept.is_some() || !p.files_at_create() {
            seed(&c, &id, &token, true).await?;
        }
        let url = c.host(&id).await?;
        // A base holds the clone already. A bare machine has no GitHub login,
        // and a released server clones through `gh` alone, which refuses
        // without one, so a public repo is cloned here over plain git; the
        // caller's clone then attaches it. One GitHub won't show fails the
        // start here: the caller's would fail the same, in git's own words.
        // Any other failure is left for the caller's clone to try again.
        if bare {
            match clone_onto(&c, &id, &repo, "", 300).await {
                Ok(Err(e)) => {
                    failed(SandboxPhase::Clone, e.why.reason());
                    if matches!(e.why, CloneRefusal::Unreadable { .. }) {
                        told = true;
                        return Err(format!(
                            "{repo} is private or doesn't exist, and only a base carries your GitHub sign-in to a task. Build its base in Settings › Sandboxes, then try again."
                        ));
                    }
                }
                Err(e) => failed(SandboxPhase::Clone, reason_of(&e)),
                Ok(Ok(())) => {}
            }
        }
        // Asked at its address before the row gets it, so a start cut off
        // here still leaves the row unfinished for `tend` to delete.
        answers(&c, &id, &Saved { url: machines::normalize(&url)?, off: false, ..row.clone() }, &token).await?;
        open_keyring(&c, &id).await;
        machines::finish_byo(&row.id, &url).await.map(|saved| saved.id)
    };
    match started.await {
        Ok(id) => {
            crate::analytics::track("feature_used", json!({ "feature": "byo_boat_machine_started", "provider": p.provider.metric() }));
            Ok(id)
        }
        Err(e) => {
            if !told {
                failed(SandboxPhase::Start, refusal.unwrap_or_else(|| reason_of(&e)));
            }
            drop(_starting);
            abandon(&c, &row).await;
            Err(e)
        }
    }
}

type Held = std::sync::Mutex<Vec<String>>;

/// Sandboxes a start in this process is still making, by id.
static STARTS: Held = std::sync::Mutex::new(Vec::new());

/// Sandboxes a wake in this process is still bringing back, by id.
static WAKES: Held = std::sync::Mutex::new(Vec::new());

fn holds(set: &'static Held, sandbox: &str) -> bool {
    set.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|s| s == sandbox)
}

/// One start's or wake's hold on its sandbox, let go however it ends: an
/// aborted one drops it too. Two holds on one sandbox are two entries.
#[derive(Debug)]
struct Hold(&'static Held, String);

impl Hold {
    fn on(set: &'static Held, sandbox: &str) -> Hold {
        set.lock().unwrap_or_else(|e| e.into_inner()).push(sandbox.to_string());
        Hold(set, sandbox.to_string())
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = all.iter().position(|s| *s == self.1) {
            all.swap_remove(at);
        }
    }
}

/// Deletes the sandbox of a start that failed or was cut off, and its row
/// once the provider confirms. A delete the provider refuses or never hears
/// keeps the row, so the next `tend` tries again rather than the sandbox
/// staying on the reader's bill with nothing here that knows of it.
async fn abandon(c: &Conn, row: &Saved) {
    let Some(mark) = row.byo.as_deref() else { return };
    let sandbox = Account::of_byo(mark).1;
    match c.delete(sandbox).await {
        Ok(()) => {
            if let Err(e) = machines::remove(&row.id).await {
                eprintln!("[byo {}] deleted {sandbox}, but could not forget it: {e}", c.account.id());
            }
        }
        Err(e) => eprintln!("[byo {}] could not delete {sandbox}, will try again: {e}", c.account.id()),
    }
}

/// A base Boat has dropped for age is marked failed, and says so rather than
/// leaving a failed fork unexplained.
async fn expired(p: Account, repo: &str) -> String {
    let _ = edit_base(p, repo, |b| {
        b.status = BaseStatus::Failed;
        b.kept = None;
        b.kept_at = None;
        b.error = Some("Boat dropped this base after 14 days stopped. Build it again.".into());
    })
    .await;
    format!("{repo}'s base on Boat has expired. Build it again in Settings › Sandboxes.")
}

/// How long a kept base may sit stopped before [`watch`] wakes it: well
/// inside Boat's 14 days, so a missed day or two still lands in time.
const KEPT_REFRESH: chrono::TimeDelta = chrono::TimeDelta::days(10);

/// Whether a base kept since `kept_at` is due a wake. An unreadable time is due.
fn refresh_due(kept_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    kept_at
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .is_none_or(|at| now - at.with_timezone(&chrono::Utc) >= KEPT_REFRESH)
}

/// Wakes a stopped sandbox and stops it again, which leaves a new snapshot as
/// its newest and so restarts Boat's 14 days.
async fn wake_and_rest(c: &Conn, id: &str) -> Result<(), String> {
    if !c.get(id).await?.running() {
        c.resume(id).await?;
    }
    c.wait_running(id, START).await?;
    Ok(c.stop(id).await?)
}

/// Wakes each kept base, and the home sandbox, due a refresh. A base being
/// built on is left alone. Boat's alone: the others keep a stopped disk.
async fn refresh_bases(c: &Conn) {
    let p = c.account;
    if !p.drops_stopped_disks() {
        return;
    }
    let now = chrono::Utc::now();
    let due: Vec<BoatBase> = read_bases(p)
        .await
        .into_iter()
        .filter(|b| b.status != BaseStatus::Building && b.kept.is_some() && refresh_due(b.kept_at.as_deref(), now))
        .collect();
    for base in due {
        let Some(id) = base.kept.clone() else { continue };
        match wake_and_rest(c, &id).await {
            Ok(()) => {
                let _ = edit_base(p, &base.repo, |b| b.kept_at = Some(now_rfc3339())).await;
            }
            Err(e) => eprintln!("[byo {}] could not wake {}'s base: {e}", p.id(), base.repo),
        }
    }
    let home = read_home(p).await;
    if let Some(id) = home.sandbox.filter(|_| refresh_due(home.kept_at.as_deref(), now)) {
        // Running means in use, a sign-in most likely, and its own stop
        // leaves the fresh snapshot. `rest_home` stops nothing a sign-in
        // started while this woke it, and notes the stop.
        let woken = match c.get(&id).await {
            Ok(sandbox) if sandbox.running() => Ok(false),
            Ok(_) => async {
                c.resume(&id).await?;
                c.wait_running(&id, START).await
            }
            .await
            .map(|()| true),
            Err(e) => Err(e.to_string()),
        };
        match woken {
            Ok(true) => rest_home_later(c, &id),
            Ok(false) => {}
            Err(e) => eprintln!("[byo {}] could not wake the sign-ins sandbox: {e}", p.id()),
        }
    }
}

/// Whether a base's auto rebuild is due: its newest slot came after the
/// schedule was set, the last auto run started and the last build saved, so
/// a rebuild by hand since the slot counts as that slot's. A slot missed
/// while the server was down runs once it is back, and only once.
fn auto_due(base: &BoatBase, now: chrono::DateTime<chrono::Utc>) -> bool {
    let Some(auto) = base.auto else { return false };
    let at = |s: &Option<String>| s.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
    let since = [at(&base.auto_from), at(&base.built_at)].into_iter().flatten().max();
    since.is_none_or(|since| auto.last_slot(now) > since.with_timezone(&chrono::Utc))
}

/// Whether a turn runs on a task machine cloned from `repo`, read off its
/// sessions' project folder, `~/dray/<name>`. A machine stopped or not
/// answering runs none.
async fn task_running(c: &Conn, repo: &str) -> bool {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    for (saved, sandbox) in byo_sandboxes(c.account).await {
        if !c.get(&sandbox).await.is_ok_and(|s| s.running()) {
            continue;
        }
        let Some(live) = rows(&saved, false).await else { continue };
        let busy = live.iter().any(|row| {
            let project = row.get("projectPath").and_then(Value::as_str).unwrap_or_default();
            row.get("status").and_then(Value::as_str) == Some("in_progress")
                && project.trim_end_matches('/').rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case(name))
        });
        if busy {
            return true;
        }
    }
    false
}

/// Starts the first auto rebuild due, if no job runs on any base here and
/// no task from that base is mid-turn. One at a time: the next pass after
/// it ends takes the next.
async fn rebuild_due(c: &Conn) {
    let p = c.account;
    if builds().iter().any(|(_, h)| !h.is_finished()) || !read_home(p).await.signed_in.ready_for_bases() {
        return;
    }
    let now = chrono::Utc::now();
    let due: Vec<BoatBase> = read_bases(p)
        .await
        .into_iter()
        .filter(|b| b.status != BaseStatus::Building && b.ready() && b.setup.is_some() && auto_due(b, now))
        .collect();
    for base in due {
        if task_running(c, &base.repo).await {
            continue;
        }
        // Taken before the start, so a run cut off by a restart waits for
        // the next slot rather than starting again every minute.
        let _ = edit_base(p, &base.repo, |b| b.auto_from = Some(now_rfc3339())).await;
        match start(c.clone(), base.repo.clone(), BaseJob::Auto, Work::Build { current: true }).await {
            Ok(_) => return,
            Err(e) => eprintln!("[byo {}] could not start {}'s auto rebuild: {e}", p.id(), base.repo),
        }
    }
}

/// How often a base's agents and Dray are measured.
fn check_due(checked_at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> bool {
    checked_at
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .is_none_or(|at| now - at.with_timezone(&chrono::Utc) >= chrono::Duration::days(1))
}

/// Once a day, measures each base's agents, and the sign-ins sandbox's,
/// against their vendors, and its Dray against the newest release on the
/// app's channel, with no sandbox started. Starts one update where anything
/// is behind, for all of it at once, so a base is saved once. One whose agents
/// nobody has read yet is read by its job, once. With the switch off it only
/// measures, for the row's chip. Never beside another job on this server.
async fn agents_due(c: &Conn) {
    let p = c.account;
    if builds().iter().any(|(_, h)| !h.is_finished()) || home_updating(p) {
        return;
    }
    let now = chrono::Utc::now();
    let auto = crate::agent_upkeep::auto_on().await;
    let beta = crate::settings::read().await.dray_beta;
    let channel = if beta { "beta" } else { "stable" };
    let wants = |agents: &Option<BaseAgents>| agents.as_ref().is_none_or(|a| !a.due(false).is_empty());
    let due = read_bases(p)
        .await
        .into_iter()
        .filter(|b| b.status != BaseStatus::Building && b.ready() && b.setup.is_some() && check_due(b.agents_checked_at.as_deref(), now));
    for base in due {
        let latest = match &base.agents {
            Some(agents) => agents::vendors(agents).await,
            None => Default::default(),
        };
        let latest_dray = crate::servers::latest_dray(beta).await;
        let heard = edit_base(p, &base.repo, |b| {
            b.agents_checked_at = Some(now_rfc3339());
            heard_vendors(b, &latest);
        });
        let Ok(base) = heard.await else { continue };
        let dray = DrayDue::of(base.dray.as_deref(), base.dray_tried.as_deref(), latest_dray.as_deref(), channel);
        if !auto || !wants(&base.agents) && dray.is_none() {
            continue;
        }
        match start(c.clone(), base.repo.clone(), BaseJob::UpdateAgents, Work::Agents { asked: false, dray }).await {
            Ok(_) => return,
            Err(e) => eprintln!("[byo {}] couldn't update {}'s agents: {e}", p.id(), base.repo),
        }
    }
    let home = read_home(p).await;
    let Some(id) = home.sandbox.filter(|_| check_due(home.agents_checked_at.as_deref(), now)) else { return };
    // Running, a sign-in is using it: asked again next minute. Gone, a
    // sign-in makes it anew, never this.
    if !c.get(&id).await.is_ok_and(|s| !s.running() && !s.failed()) {
        return;
    }
    let latest = match &home.agents {
        Some(agents) => agents::vendors(agents).await,
        None => Default::default(),
    };
    let latest_dray = crate::servers::latest_dray(beta).await;
    let heard = edit_home(p, |h| {
        h.agents_checked_at = Some(now_rfc3339());
        if let Some(agents) = &mut h.agents {
            agents.heard(&latest);
        }
        h.clone()
    });
    let Ok(home) = heard.await else { return };
    let dray = DrayDue::of(home.dray.as_deref(), home.dray_tried.as_deref(), latest_dray.as_deref(), channel);
    if auto && (wants(&home.agents) || dray.is_some()) {
        update_home_agents(c.clone(), false, dray);
    }
}

/// Puts back each base whose agents were updating, or whose sign-ins were
/// being copied, when this server last stopped: the base itself was never
/// touched, so it must not read as a build that failed. The sign-ins stay due.
async fn drop_cut_off_upkeep(c: &Conn) {
    let p = c.account;
    let _one = STARTING.lock().await;
    let cut_off = read_bases(p)
        .await
        .into_iter()
        .filter(|b| b.status == BaseStatus::Building && matches!(b.job, Some(BaseJob::UpdateAgents | BaseJob::SignIns)) && !building_here(p, &b.repo));
    for base in cut_off {
        let _ = edit_base(p, &base.repo, |b| {
            b.status = BaseStatus::Ready;
            b.logins_due |= b.job == Some(BaseJob::SignIns);
            b.job = None;
            b.steps.clear();
        })
        .await;
        // Its retries must hold up neither a read nor a job starting.
        if let Some(id) = base.sandbox {
            let c = c.clone();
            tokio::spawn(async move { drop_sandbox(&c, &base.repo, &id).await });
        }
    }
}

/// Waits for dray-serve on a new or woken machine to take its token. The
/// image's server waits up to a minute for the files a create writes. Asked
/// something every released server knows: the image's is often older than
/// `machine_idle`.
///
/// A server that started before `token` landed minted its own and keeps it
/// for life, while the file can still end up holding ours (#2081): Boat
/// restores a base onto a machine already up and starts its units around
/// writing the files. Waiting never cures that, so the token is written
/// again and the server restarted onto it.
async fn answers(c: &Conn, sandbox: &str, saved: &Saved, token: &str) -> Result<(), String> {
    let started = tokio::time::Instant::now();
    let deadline = started + START;
    let ask = || machines::call(saved, "list_session_index_items", json!({ "archived": false }));
    let mut reseated = None;
    loop {
        match ask().await {
            Ok(_) => return Ok(()),
            Err(e) if tokio::time::Instant::now() > deadline => {
                return Err(format!("The machine started, but Dray never answered on it. Last try: {e}"))
            }
            Err(e) if !token.is_empty() && reseat_due(&e, reseated, tokio::time::Instant::now()) => {
                reseated = Some(tokio::time::Instant::now());
                // Two waits on one machine both see the refusal, and a second
                // restart would cut off whoever the first one let through. So
                // one puts the token back, and the other asks again after it.
                let _one = reseat_lock(sandbox).await;
                match ask().await {
                    Ok(_) => return Ok(()),
                    Err(e) if refuses_token(&e) => {
                        eprintln!("[byo {}] {sandbox}'s server holds another token; writing ours again", c.account.id());
                        if let Err(why) = seed(c, sandbox, token, true).await {
                            eprintln!("[byo {}] could not put {sandbox}'s token back: {why}", c.account.id());
                        }
                    }
                    Err(_) => {}
                }
            }
            Err(_) => tokio::time::sleep(sandbox::look_again(started)).await,
        }
    }
}

type Locks = std::sync::Mutex<Vec<(String, std::sync::Arc<tokio::sync::Mutex<()>>)>>;

/// One machine's hold on putting its token back, shared by every wait on it.
async fn reseat_lock(sandbox: &str) -> tokio::sync::OwnedMutexGuard<()> {
    static LOCKS: Locks = std::sync::Mutex::new(Vec::new());
    lock_of(&LOCKS, sandbox).lock_owned().await
}

/// One machine's hold on being woken or stopped for idleness: a stop going out
/// as a wake begins left the wake waiting on a stopped machine. Shared by every
/// caller too, so two sends waking one machine ask the provider once.
fn power_lock(sandbox: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCKS: Locks = std::sync::Mutex::new(Vec::new());
    lock_of(&LOCKS, sandbox)
}

fn lock_of(locks: &'static Locks, sandbox: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    {
        let mut all = locks.lock().unwrap_or_else(|e| e.into_inner());
        // An entry only this list still holds is a machine nobody waits on.
        all.retain(|(_, lock)| std::sync::Arc::strong_count(lock) > 1);
        match all.iter().find(|(id, _)| id == sandbox) {
            Some((_, lock)) => lock.clone(),
            None => {
                let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
                all.push((sandbox.to_string(), lock.clone()));
                lock
            }
        }
    }
}

/// [`answers`] for a saved task machine, with the token this server holds for it.
async fn answers_saved(saved: &Saved) -> Result<(), String> {
    let mark = saved.byo.as_deref().ok_or("That isn't one of your sandbox machines.")?;
    let (p, sandbox) = Account::of_byo(mark);
    let c = conn(p).await?;
    let token = crate::issues::credential(&machines::credential_name(&saved.id)).await.unwrap_or_default();
    answers(&c, sandbox, saved, &token).await
}

/// How long a token put back gets before it is put back again: the restart
/// takes seconds, but one cut short is worth another try inside [`START`].
const RESEAT_GAP: Duration = Duration::from_secs(30);

/// Whether `e`, a call's failure, is the machine's server refusing our token,
/// and the last time it was put back, if ever, is long enough ago.
fn reseat_due(e: &str, last: Option<tokio::time::Instant>, now: tokio::time::Instant) -> bool {
    refuses_token(e) && last.is_none_or(|at| now.duration_since(at) >= RESEAT_GAP)
}

/// Whether `e`, a call's failure, is the machine's server refusing our token.
fn refuses_token(e: &str) -> bool {
    e.ends_with(&format!("{}{}", machines::REFUSED, crate::serve::WRONG_TOKEN))
}

/// This server's task machines on `p`.
async fn byo_machines(p: Account) -> Vec<Saved> {
    machines::load().await.into_iter().filter(|s| s.byo.as_deref().is_some_and(|m| Account::of_byo(m).0 == p)).collect()
}

/// [`byo_machines`] with each one's sandbox id on its provider.
async fn byo_sandboxes(p: Account) -> Vec<(Saved, String)> {
    byo_machines(p)
        .await
        .into_iter()
        .filter_map(|s| {
            let sandbox = Account::of_byo(s.byo.as_deref()?).1.to_string();
            Some((s, sandbox))
        })
        .collect()
}

/// The provider and sandbox machine `id` (a machine id) is.
async fn sandbox_for(id: &str) -> Result<(Account, String), String> {
    machines::load()
        .await
        .into_iter()
        .find(|s| s.id == id)
        .and_then(|s| s.byo)
        .map(|mark| {
            let (p, sandbox) = Account::of_byo(&mark);
            (p, sandbox.to_string())
        })
        .ok_or_else(|| "That isn't one of your sandbox machines.".into())
}

/// Whether a task machine's sandbox is stopped, by its `byo` mark, for a
/// client that could not reach it. `None` where the provider could not say.
pub async fn stopped(mark: &str) -> Option<bool> {
    let (p, sandbox) = Account::of_byo(mark);
    let c = conn(p).await.ok()?;
    c.get(sandbox).await.ok().map(|s| s.stopped())
}

/// Whether task machine `mark`'s sandbox is deleted or being deleted. Not
/// knowing — no key, the provider unreached — is not gone.
pub async fn gone(mark: &str) -> bool {
    let (p, id) = Account::of_byo(mark);
    let Ok(c) = conn(p).await else { return false };
    match c.get(id).await {
        Ok(s) => s.state == sandbox::State::Gone,
        Err(e) => e.not_found(),
    }
}

/// Resumes a stopped task machine by its `byo` mark and answers once the
/// provider runs it again; its token stays, and an address the provider
/// changed is saved.
pub async fn resume(mark: &str) -> Result<(), String> {
    let (p, sandbox) = Account::of_byo(mark);
    let _waking = Hold::on(&WAKES, sandbox);
    let _one = power_lock(sandbox).lock_owned().await;
    let c = conn(p).await?;
    if !c.get(sandbox).await?.running() {
        c.resume(sandbox).await?;
        forget_quiet(sandbox);
    }
    let url = up(&c, sandbox).await?;
    machines::move_byo(mark, &url).await?;
    // With no systemd (Agent37's VM) nothing starts the server after a stop
    // that dropped memory, so it is started here where it isn't running.
    if p.provider != Provider::Boat {
        exec(&c, sandbox, ENSURE_SH, json!({}), 120).await?;
        relay(&c, sandbox).await?;
        // These keep the server's memory across a stop, so its idle report
        // still counts from before it: told, it counts from now, for every
        // server's `tend` and not only this one's. One from before
        // `note_woken` refuses it.
        if let Some(saved) = machines::load().await.into_iter().find(|s| s.byo.as_deref() == Some(mark) && !s.off) {
            let note = machines::call(&saved, "note_woken", json!({ "brief": false }));
            let _ = tokio::time::timeout(Duration::from_secs(10), note).await;
        }
    }
    // Boat's agent resets the keyrings on every wake from a stop.
    open_keyring(&c, sandbox).await;
    Ok(())
}

/// How busy a machine is, as [`tend`] acts on it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Load {
    /// A turn or a subagent runs, which a stop would cut off.
    Working,
    /// Up for something else: a card waiting on the reader, a dev server, a
    /// terminal. Nothing worth the longer hold.
    Held,
    /// Nothing runs, for this many seconds.
    Idle(u64),
}

/// A machine's load as `tend` acts on it: held while a wake here still brings
/// it back, whatever its server says. A `tend` tick inside the wake reads the
/// report from before the stop where memory was kept, stops it again, and
/// leaves the wake polling to its six-minute limit.
fn unless_waking(sandbox: &str, load: Load) -> Load {
    match load {
        Load::Idle(_) if holds(&WAKES, sandbox) => Load::Held,
        load => load,
    }
}

/// Deletes a task machine's sandbox by its `byo` mark, for the app dropping
/// one whose task settled.
pub async fn delete(mark: &str) -> Result<(), String> {
    let (p, sandbox) = Account::of_byo(mark);
    Ok(conn(p).await?.delete(sandbox).await?)
}

/// Wakes `saved` where it is a task machine its provider says is stopped,
/// and answers whether it is up again, so a request that found it down can
/// retry.
pub async fn wake_if_stopped(saved: &Saved) -> bool {
    let Some(mark) = saved.byo.as_deref() else { return false };
    if stopped(mark).await != Some(true) {
        return false;
    }
    let _waking = Hold::on(&WAKES, Account::of_byo(mark).1);
    resume(mark).await.is_ok() && answers_saved(saved).await.is_ok()
}

/// Wakes task machine `id` (a machine id), answering once its server does.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_wake(id: String) -> Result<(), String> {
    let (p, sandbox) = sandbox_for(&id).await?;
    let _waking = Hold::on(&WAKES, &sandbox);
    resume(&p.byo_mark(&sandbox)).await?;
    // Not `machines::on`: the app turns a row back on as it asks for the
    // wake, and its save can land after this reads the file.
    let saved = machines::load().await.into_iter().find(|s| s.id == id && !s.unfinished_byo());
    answers_saved(&saved.ok_or("That machine never finished starting.")?).await
}

/// Deletes task machine `id` (a machine id) and forgets it here.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn boat_drop(id: String) -> Result<(), String> {
    let (p, sandbox) = sandbox_for(&id).await?;
    conn(p).await?.delete(&sandbox).await?;
    crate::analytics::track("feature_used", json!({ "feature": "byo_boat_machine_dropped", "provider": p.provider.metric() }));
    machines::remove(&id).await.map(drop)
}

/// What [`watch`] does to one machine, read off its idle report and sessions.
#[derive(Debug, PartialEq)]
enum Step {
    /// A turn runs: the provider's own stop moved hours out, so it outlasts
    /// this server losing the machine or going down itself.
    Hold,
    /// Busy: the provider's own idle stop moved on.
    KeepAwake,
    /// Quiet, not yet for long: the long hold a turn left is taken back.
    Rest,
    Stop,
    /// Every session it held is settled.
    Delete,
}

/// `live` and `settled` count its sessions. One that never got a task — its
/// placement failed or was cut off — holds nothing to keep, so it goes at the
/// idle mark rather than stopping for good.
fn step(load: Load, live: usize, settled: usize) -> Step {
    let idle_out = matches!(load, Load::Idle(s) if s >= IDLE_STOP);
    if live == 0 && (settled > 0 || idle_out) {
        return Step::Delete;
    }
    match load {
        Load::Working => Step::Hold,
        Load::Held => Step::KeepAwake,
        Load::Idle(_) if idle_out => Step::Stop,
        Load::Idle(_) => Step::Rest,
    }
}

async fn rows(saved: &Saved, archived: bool) -> Option<Vec<Value>> {
    match machines::call(saved, "list_session_index_items", json!({ "archived": archived })).await.ok()? {
        Value::Array(rows) => Some(rows),
        _ => None,
    }
}

/// When each machine whose server has no idle report of its own was first
/// seen with no turn running, by sandbox.
static QUIET_SINCE: std::sync::Mutex<Vec<(String, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

fn quiet() -> std::sync::MutexGuard<'static, Vec<(String, std::time::Instant)>> {
    QUIET_SINCE.lock().unwrap_or_else(|e| e.into_inner())
}

fn forget_quiet(sandbox: &str) {
    quiet().retain(|(s, _)| s != sandbox);
}

/// A machine's load off its own idle report. A turn held by a card waits on
/// the reader, and a shell left behind by a finished turn is mostly a dev
/// server, so neither counts as work.
fn load_of(report: &Value) -> Load {
    if report.get("idle").and_then(Value::as_bool) == Some(true) {
        return Load::Idle(report.get("idleSeconds").and_then(Value::as_u64).unwrap_or(0));
    }
    let works = |b: &Value| match b.get("kind").and_then(Value::as_str) {
        Some("turn") => b.get("waiting").and_then(Value::as_bool) != Some(true),
        Some("task") => !b.get("taskType").and_then(Value::as_str).is_some_and(crate::session::is_shell_task),
        _ => false,
    };
    match report.get("busy").and_then(Value::as_array).is_some_and(|busy| busy.iter().any(works)) {
        true => Load::Working,
        false => Load::Held,
    }
}

fn in_progress(row: &Value) -> bool {
    row.get("status").and_then(Value::as_str) == Some("in_progress")
}

/// What a machine's server says of itself.
#[derive(Deserialize)]
struct Told {
    live: Vec<Value>,
    settled: usize,
    /// `machine_idle`'s answer. None from a server older than it.
    report: Option<Value>,
}

/// Asks a machine's server at its address. None where any answer is missing:
/// a session's status alone hides a subagent running past its turn, and calls
/// a turn waiting on the reader work.
async fn told_there(saved: &Saved) -> Option<Told> {
    let live = rows(saved, false).await?;
    let settled = rows(saved, true).await?.len();
    let report = match machines::call(saved, "machine_idle", Value::Null).await {
        Ok(report) => Some(report),
        Err(e) if e.contains("unknown command") => None,
        Err(_) => return None,
    };
    Some(Told { live, settled, report })
}

const LOAD_PY: &str = include_str!("load.py");

/// Asks the same from inside the machine, through the provider's exec, which
/// often answers where the address doesn't. None where its server doesn't
/// answer there either.
async fn told_inside(c: &Conn, sandbox: &str, port: u16) -> Result<Option<Told>, Refusal> {
    let env = json!({ "DRAY_LOAD_PY": LOAD_PY, "DRAY_PORT": port.to_string(), "DRAY_PROTOCOL": crate::serve::PROTOCOL.to_string() });
    let ran = c.exec(sandbox, r#"timeout 25 python3 -I -c "$DRAY_LOAD_PY" 2>/dev/null"#, &env, 30).await?;
    Ok(serde_json::from_str(ran.stdout.trim()).ok())
}

/// A machine's load: its own report where its server has one, else read off
/// the sessions there — a turn running is work — and timed here.
fn load(sandbox: &str, told: &Told) -> Load {
    if let Some(report) = &told.report {
        return unless_waking(sandbox, load_of(report));
    }
    let mut quiet = quiet();
    if told.live.iter().any(in_progress) {
        quiet.retain(|(s, _)| s != sandbox);
        return Load::Working;
    }
    let since = match quiet.iter().find(|(s, _)| s == sandbox) {
        Some((_, at)) => *at,
        None => {
            quiet.push((sandbox.to_string(), std::time::Instant::now()));
            std::time::Instant::now()
        }
    };
    unless_waking(sandbox, Load::Idle(since.elapsed().as_secs()))
}

/// Sandboxes whose long hold was taken back since a turn last ran there.
static RESTED: Held = std::sync::Mutex::new(Vec::new());

fn forget(set: &'static Held, sandbox: &str) {
    set.lock().unwrap_or_else(|e| e.into_inner()).retain(|s| s != sandbox);
}

fn note(set: &'static Held, sandbox: &str) {
    if !holds(set, sandbox) {
        set.lock().unwrap_or_else(|e| e.into_inner()).push(sandbox.to_string());
    }
}

/// Takes back a long hold, once: a second push would only move the stop on.
async fn rest(c: &Conn, sandbox: &str) -> Result<(), Refusal> {
    if holds(&RESTED, sandbox) {
        return Ok(());
    }
    c.keep_awake(sandbox).await.inspect(|()| note(&RESTED, sandbox))
}

async fn hold(c: &Conn, sandbox: &str) -> Result<(), Refusal> {
    forget(&RESTED, sandbox);
    c.hold_awake(sandbox).await
}

/// Wakes tried for one stop before the bot is told it won't come back.
const WAKE_TRIES: usize = 3;

/// Wakes a machine that stopped while a task was last seen working on it,
/// once per stop. Only its own disk knows how the turn ended: its server
/// closes a turn cut off and reports it, or hands over the report of one that
/// finished unreached, and with nothing sent it idles out again. One that
/// won't wake can't speak for itself, so the bot is told from here.
async fn rescue(c: &Conn, saved: &Saved, sandbox: &str) {
    static TRIED: Held = std::sync::Mutex::new(Vec::new());
    let tasks = crate::stalls::last_working(&saved.id).await;
    let Some(newest) = tasks.iter().map(|t| t.modified.as_str()).max() else { return };
    let mark = format!("{}:cut:{newest}", saved.id);
    if holds(&WAKES, sandbox) || !crate::stalls::claim_nudge(&mark).await {
        return;
    }
    let (saved, label) = (saved.clone(), c.label());
    crate::spawn(async move {
        let Err(e) = boat_wake(saved.id.clone()).await else {
            return crate::stalls::note_nudged(mark).await;
        };
        eprintln!("[byo] {} stopped mid-turn and didn't wake: {e}", saved.name);
        let tries = {
            let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
            tried.push(mark.clone());
            tried.iter().filter(|m| **m == mark).count()
        };
        if tries < WAKE_TRIES {
            return crate::stalls::release_nudge(&mark).await;
        }
        if let Some(sink) = SINK.get() {
            for task in &tasks {
                let text = crate::session::unwoken_report(label, &e);
                crate::remote_reports::tell(task, &saved.name, text, sink).await;
            }
        }
        crate::stalls::note_nudged(mark).await;
    });
}

/// One pass over this server's task machines on `c`'s provider.
async fn tend(c: &Conn) {
    let home = read_home(c.account).await.sandbox;
    for (saved, sandbox) in byo_sandboxes(c.account).await {
        // Connected while an added agent signs in there, and never a task's.
        if home.as_deref() == Some(sandbox.as_str()) {
            continue;
        }
        if let Err(e) = tend_one(c, &saved, &sandbox).await {
            eprintln!("[byo {}] {}: {e}", c.account.id(), saved.name);
        }
    }
}

async fn tend_one(c: &Conn, saved: &Saved, sandbox: &str) -> Result<(), Refusal> {
    // A start that failed, or this server stopping mid-start, left it.
    if saved.unfinished_byo() {
        // The list was read before this pass's earlier calls, so a start
        // may have finished since. Read again once no start holds it: a
        // start lets go only after finishing its row or abandoning it.
        if !holds(&STARTS, sandbox) {
            if let Some(now) = machines::load().await.into_iter().find(|s| s.id == saved.id && s.unfinished_byo()) {
                abandon(c, &now).await;
            }
        }
        return Ok(());
    }
    // A stopped one is left alone until a send wakes it or its task settles,
    // bar one stopped under a turn, and its quiet clock starts again once it
    // is woken.
    let at = c.get(sandbox).await;
    if !at.as_ref().is_ok_and(|s| s.running()) {
        forget_quiet(sandbox);
        if at.is_ok_and(|s| s.stopped()) {
            forget(&RESTED, sandbox);
            rescue(c, saved, sandbox).await;
        }
        return Ok(());
    }
    // Skipped where the address didn't answer, its timer ran out under a
    // working turn (#2396). With no answer inside either, the hold it already
    // has is left to run down.
    let told = match told_there(saved).await {
        Some(told) => told,
        None => match told_inside(c, sandbox, sandbox::PORT).await? {
            Some(told) => told,
            None => return Ok(()),
        },
    };
    follow(c, saved, sandbox, &told).await
}

/// Does what [`step`] says of a machine that `told` its state.
async fn follow(c: &Conn, saved: &Saved, sandbox: &str, told: &Told) -> Result<(), Refusal> {
    match step(load(sandbox, told), told.live.len(), told.settled) {
        Step::Hold => hold(c, sandbox).await,
        Step::KeepAwake => c.keep_awake(sandbox).await,
        Step::Rest => rest(c, sandbox).await,
        // Its quiet clock goes with it, or a wake before the next pass
        // sees it stopped would bring it back already ten minutes idle.
        Step::Stop => {
            // A wake asked for since the report was read wants it up.
            let Ok(_one) = power_lock(sandbox).try_lock_owned() else { return Ok(()) };
            if holds(&WAKES, sandbox) {
                return Ok(());
            }
            c.stop(sandbox).await.inspect(|()| forget_quiet(sandbox))
        }
        Step::Delete => {
            c.delete(sandbox).await?;
            machines::remove(&saved.id).await.map(drop).map_err(|e| Refusal::new(c.label(), &e))
        }
    }
}

/// Tends this server's task machines every minute, on each provider it holds
/// a key for.
pub async fn watch(sink: crate::sink::Sink) {
    let _ = SINK.set(sink);
    plugin::ensure_loaded().await;
    let mut every = tokio::time::interval(WATCH_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let alone = store::owns_config().await;
    for c in conns().await {
        drop_cut_off_upkeep(&c).await;
        if alone {
            let _ = fail_cut_off(c.account).await;
        }
    }
    loop {
        every.tick().await;
        for c in conns().await {
            settle_notes(&c).await;
            tend(&c).await;
            drop_left(&c).await;
            refresh_bases(&c).await;
            copy_logins_due(&c).await;
            rebuild_due(&c).await;
            // Last: a rebuild due now goes first.
            agents_due(&c).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_added_key_gets_its_old_account_back_and_never_takes_another() {
        let boat = Account::first(Provider::Boat);
        let second = Account::parse("boat-1a2b3c4d").unwrap();
        let (a, b) = (fingerprint("key-a"), fingerprint("key-b"));
        let seen = |all: &[(Account, &str)]| all.iter().map(|(acc, p)| (acc.id(), p.to_string())).collect();

        // Nothing here yet: the provider's first account.
        assert_eq!(pick_in(Provider::Boat, &a, &[], &seen(&[])), boat);
        // Removed and added again: its own account, bases and machines with it.
        assert_eq!(pick_in(Provider::Boat, &b, &[boat], &seen(&[(boat, &a), (second, &b)])), second);
        // The first is held, or another key's: a new one, never either.
        let new = pick_in(Provider::Boat, &b, &[boat], &seen(&[(boat, &a)]));
        assert!(new.slot != 0 && new.provider == Provider::Boat);
        let new = pick_in(Provider::Boat, &b, &[], &seen(&[(boat, &a)]));
        assert!(new != boat && new.provider == Provider::Boat);
        // Its old account on another provider is no answer here.
        assert_eq!(pick_in(Provider::E2b, &b, &[], &seen(&[(second, &b)])), Account::first(Provider::E2b));
    }

    /// Each switched-on app with a build gets its own step between Install
    /// and Save, which is where `build` counts its steps from.
    #[test]
    fn a_build_plans_one_step_per_app_it_builds() {
        let app = |name: &str, path: &str, enabled: bool, build: &str| BaseApp {
            name: name.into(),
            path: path.into(),
            enabled,
            build: build.into(),
            test: String::new(),
        };
        let setup = BaseSetup {
            install: "pnpm install".into(),
            apps: vec![
                app("web", "apps/web", true, "pnpm --filter web build"),
                app("off", "apps/off", false, "cargo build"),
                app("nobuild", "apps/x", true, " "),
                app("dray", "apps/desktop/src-tauri", true, "cargo build --manifest-path apps/desktop/src-tauri/Cargo.toml"),
            ],
            ..Default::default()
        };
        let steps = plan("o/r", &setup);
        let names: Vec<&str> = steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Sandbox", "Clone r", "Sign-ins", "Install", "Build web", "Build dray", "Save base"]);
        assert_eq!(steps[FIRST_APP_STEP].name, "Build web");
        assert_eq!(steps[FIRST_APP_STEP + 1].detail.as_deref(), Some("apps/desktop/src-tauri"));
    }

    /// The app reads a remote connect's failure off its sentence alone, so
    /// each of `boat_connect`'s own refusals must read back as its kind.
    #[test]
    fn a_connect_refusal_reads_back_as_its_kind() {
        let refused = |said: &str| Refusal::new("Boat", said);
        for p in Provider::BUILT_IN {
            assert_eq!(failure_of(&not_a_key(p)), ConnectFailure::Malformed, "{}", p.id());
        }
        assert_eq!(failure_of(KEY_REFUSED), ConnectFailure::Rejected);
        assert_eq!(failure_of("Agent37 didn't accept that key."), ConnectFailure::Rejected);
        let cant_list = format!("{CANT_LIST} {}", refused("answered 403 Forbidden"));
        assert_eq!(failure_of(&cant_list), ConnectFailure::NoAccess);
        let offline = format!("{CANT_LIST} {}", refused("couldn't be reached."));
        assert_eq!(failure_of(&offline), ConnectFailure::Unreachable);
        assert_eq!(failure_of("unknown command boat_connect"), ConnectFailure::Other);
    }

    #[test]
    fn codex_account_reads_email_and_plan_off_account_read() {
        let line = r#"{"id":1,"result":{"account":{"type":"chatgpt","email":"a@b.dev","planType":"plus"},"requiresOpenaiAuth":true}}"#;
        assert_eq!(codex_account(line), (Some("a@b.dev".into()), Some("plus".into())));
        // Signed out, an API key, or an unknown plan say nothing.
        let none = r#"{"id":1,"result":{"account":null,"requiresOpenaiAuth":true}}"#;
        assert_eq!(codex_account(none), (None, None));
        assert_eq!(codex_account(r#"{"id":1,"result":{"account":{"type":"apiKey"}}}"#), (None, None));
        let unknown = r#"{"id":1,"result":{"account":{"type":"chatgpt","email":null,"planType":"unknown"}}}"#;
        assert_eq!(codex_account(unknown), (None, None));
        assert_eq!(codex_account(""), (None, None));
    }

    #[test]
    fn a_sandbox_just_woken_is_not_idle_whatever_its_server_says() {
        // Instabox, Agent37 and E2B keep memory across a stop, so a woken
        // server still reports the idle time it had before it (#2127).
        let reported = Load::Idle(IDLE_STOP + 100);
        let waking = Hold::on(&WAKES, "sb_woken_test");
        let again = Hold::on(&WAKES, "sb_woken_test");
        assert_eq!(step(unless_waking("sb_woken_test", reported), 1, 0), Step::KeepAwake);
        assert_eq!(step(unless_waking("sb_other_test", reported), 1, 0), Step::Stop);
        drop(again);
        assert_eq!(step(unless_waking("sb_woken_test", reported), 1, 0), Step::KeepAwake, "one wake still holds it");
        drop(waking);
        assert_eq!(step(unless_waking("sb_woken_test", reported), 1, 0), Step::Stop, "woken, it is judged as before");
    }

    #[test]
    fn steps_follow_idle_and_settled_sessions() {
        assert_eq!(step(Load::Working, 1, 0), Step::Hold);
        assert_eq!(step(Load::Held, 1, 0), Step::KeepAwake);
        assert_eq!(step(Load::Idle(30), 1, 0), Step::Rest);
        assert_eq!(step(Load::Idle(IDLE_STOP), 1, 0), Step::Stop);
        // A machine still being set up holds nothing yet, and is no settled one.
        assert_eq!(step(Load::Idle(IDLE_STOP - 1), 0, 0), Step::Rest);
        assert_eq!(step(Load::Held, 0, 0), Step::KeepAwake);
        // One that never got a task goes at the idle mark.
        assert_eq!(step(Load::Idle(IDLE_STOP), 0, 0), Step::Delete);
        assert_eq!(step(Load::Working, 0, 2), Step::Delete);
        assert_eq!(step(Load::Idle(5), 0, 1), Step::Delete);
    }

    /// Only work earns the hold of hours: a card waiting on the reader and a
    /// dev server a finished turn left would be billed for it.
    #[test]
    fn only_a_turn_or_a_subagent_reads_as_working() {
        let report = |busy: Value| load_of(&json!({ "idle": false, "idleSeconds": 0, "busy": busy }));
        assert_eq!(report(json!([{ "kind": "turn", "sessionId": "a", "waiting": false }])), Load::Working);
        assert_eq!(report(json!([{ "kind": "turn", "sessionId": "a", "waiting": true }])), Load::Held);
        assert_eq!(report(json!([{ "kind": "task", "sessionId": "a", "taskId": "t", "taskType": "local_bash" }])), Load::Held);
        assert_eq!(report(json!([{ "kind": "task", "sessionId": "a", "taskId": "t", "taskType": "local_agent" }])), Load::Working);
        assert_eq!(report(json!([{ "kind": "terminal", "tty": "pts/0", "command": "vim" }])), Load::Held);
        assert_eq!(load_of(&json!({ "idle": true, "idleSeconds": 42, "busy": [] })), Load::Idle(42));
    }

    #[test]
    fn a_kept_base_is_woken_inside_fourteen_days() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-20T00:00:00Z").unwrap().with_timezone(&chrono::Utc);
        assert!(!refresh_due(Some("2026-12-11T00:00:00Z"), now), "nine days");
        assert!(refresh_due(Some("2026-12-10T00:00:00Z"), now), "ten days");
        assert!(refresh_due(None, now), "never stopped here is due");
        assert!(refresh_due(Some("yesterday"), now), "an unreadable time is due");
    }

    #[test]
    fn a_base_waits_on_github_and_one_agent() {
        let signed = || Some(SignedIn { who: None, plan: None, at: "2026-12-08T00:00:00Z".into(), method: None });
        let mut s = SignIns::default();
        assert!(!s.ready_for_bases());
        s.github = signed();
        assert!(!s.ready_for_bases(), "GitHub alone runs no task");
        *s.slot("grok") = signed();
        assert!(s.ready_for_bases(), "any agent will do");
        s.github = None;
        assert!(!s.ready_for_bases(), "no GitHub, no clone");
    }

    /// An added agent's sign-in naming a file the built-in logins carry, as
    /// an added omp's does, sends it once.
    #[test]
    fn a_login_file_goes_once() {
        let mut home = Home::default();
        home.acp_files.insert("omp".into(), vec![".omp/agent/agent.db".into(), ".omp/extra".into()]);
        let files = login_files(&home);
        assert_eq!(files.split(' ').filter(|f| *f == ".omp/agent/agent.db").count(), 1);
        assert!(files.ends_with(" .omp/extra"));
    }

    #[test]
    fn every_agent_has_its_own_slot_and_a_linux_installer() {
        for agent in &AGENTS {
            let mut s = SignIns::default();
            *s.slot(agent.id) = Some(SignedIn { who: None, plan: None, at: String::new(), method: None });
            let filled = [&s.claude, &s.codex, &s.github, &s.grok, &s.fx, &s.pi, &s.omp, &s.opencode, &s.antigravity]
                .iter()
                .filter(|a| a.is_some())
                .count();
            assert_eq!(filled, 1, "{} lands in one slot", agent.id);
            if let Some(h) = agent.harness {
                assert!(h.unix_install_command().starts_with("curl -fsSL https://"), "{} installs on Linux", agent.id);
            }
            assert!(LOGIN_SH.contains(&format!("\n  {}) cmd=", agent.id)), "login.sh signs in {}", agent.id);
        }
        assert!(agent_of("gemini").is_err());
    }

    /// `stop_login` ends a login by its command line, so each must be the
    /// one login.sh runs; gh's asks for `workflow`, or an agent's push to CI
    /// files is refused.
    #[test]
    fn each_login_is_the_one_login_sh_runs_and_gh_asks_for_workflow() {
        for agent in &AGENTS {
            assert!(LOGIN_SH.contains(&format!("\n  {}) cmd='{}", agent.id, agent.login)), "login.sh runs {}", agent.login);
        }
        let gh = agent_of("gh").unwrap().login;
        assert!(gh.ends_with(" -w -s workflow"), "{gh}");
        assert!(gh.contains(" --insecure-storage "), "a keyring's token doesn't reach a fork (#2413)");
    }

    /// Claude's terminal reads Enter as a carriage return, and draws the
    /// spaces in its retry prompt as cursor moves: a code sent with `\n`, or a
    /// refusal grepped for plain spaces, hung the sign-in (#1906).
    #[test]
    fn claudes_code_ends_in_enter_and_its_refusal_is_read() {
        assert!(CODE_SH.contains(r#"printf "%s" "$DRAY_CODE" > "$1"' _ "$p" || exit 4
sleep 0.3
timeout 5 sh -c 'printf "\r" > "$1"' _ "$p""#));
        assert!(LOGIN_SH.contains(r"'s/\x1b\[[0-9]*[CG]/ /g'"));
        assert!(LOGIN_SH.contains("Press +Enter +to +retry"));
    }

    /// login.sh's own lines run over `claude setup-token`'s success screen, as
    /// 2.1.332 draws it: the token on its line, Ink's colours around it, and
    /// "Store this token securely" on the next. Reading the lines joined took
    /// that sentence in as token, and every task answered 401 (#1941). GNU
    /// sed's `\x1b` is why it runs on Linux alone, as login.sh does.
    #[cfg(target_os = "linux")]
    #[test]
    fn claudes_token_is_read_off_its_own_line() {
        let line = |start: &str| LOGIN_SH.lines().map(str::trim).find(|l| l.starts_with(start)).unwrap();
        let token = "sk-ant-oat01-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcdefAA";
        let screen = format!(
            "\x1b[32m✓\x1b[39m Long-lived authentication token created\r\n\r\n\
             Your OAuth token (valid for 1 year):\r\n\r\n\x1b[33m{token}\x1b[39m\r\n\r\n\
             \x1b[2mStore this token securely. You won't be able to see it again.\x1b[22m\r\n\r\n\
             \x1b[2mUse this token by setting: export CLAUDE_CODE_OAUTH_TOKEN=<token>\x1b[22m\r\n"
        );
        let dir = std::env::temp_dir().join(format!("dray-login-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        std::fs::write(&log, screen).unwrap();
        let script = format!("log=$1\n{}\n{}\nprintf %s \"$token\"", line("plain() {"), line("token=$(plain"));
        let out = std::process::Command::new("bash").args(["-c", &script, "_"]).arg(&log).output().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), token);
    }

    /// A login is waiting only while its process lives; one gone with no
    /// verdict died with its sandbox, and one that timed out on the reader
    /// is expired, not failed, so the dialog offers a fresh link (#2103).
    #[test]
    fn a_login_gone_or_timed_out_reads_expired() {
        assert_eq!(settled_of("alive\nstatus=\nerror=\n"), Settled::Waiting);
        assert_eq!(settled_of("status=\nerror=\n"), Settled::Expired);
        assert_eq!(settled_of("status=failed\nexpired\nerror=The sign-in timed out.\n"), Settled::Expired);
        assert_eq!(settled_of("status=failed\nerror=That code wasn't accepted.\n"), Settled::Failed("That code wasn't accepted.".into()));
        assert_eq!(settled_of("status=failed\nerror=\n"), Settled::Failed("The sign-in didn't finish.".into()));
        assert_eq!(settled_of("status=done\nerror=\n"), Settled::Done);
        assert_eq!(settled_of(""), Settled::Waiting, "an answer saying nothing never ends a sign-in");
    }

    /// A finishing login must never read as a dead one: login.sh writes its
    /// verdict before it drops the `pid` [`SETTLE_SH`] reads it alive by.
    #[test]
    fn login_sh_writes_its_verdict_before_dropping_its_pid() {
        let at = |needle: &str| LOGIN_SH.find(needle).unwrap_or_else(|| panic!("login.sh has {needle}"));
        assert!(at(r#"echo done >"$dir/status""#) < at(r#"rm -f "$dir/pid""#));
        assert!(!LOGIN_SH.contains(r#""$dir/in" "$dir/pid""#), "pid goes on its own, after the verdict");
    }

    /// [`SETTLE_SH`] against the files login.sh leaves, its pid a live process
    /// run as login.sh is, then one that has exited.
    #[cfg(target_os = "linux")]
    #[test]
    fn settle_sh_reads_the_login_as_login_sh_leaves_it() {
        let home = std::env::temp_dir().join(format!("dray-settle-test-{}", std::process::id()));
        let dir = home.join(".cache/dray-login/claude");
        std::fs::create_dir_all(&dir).unwrap();
        let read = || {
            let out = std::process::Command::new("bash")
                .args(["-c", SETTLE_SH])
                .env("HOME", &home)
                .env("DRAY_AGENT", "claude")
                .output()
                .unwrap();
            settled_of(&String::from_utf8_lossy(&out.stdout))
        };
        let script = dir.join("login.sh").display().to_string().replace(".cache/dray-login/claude/", ".cache/dray-login/");
        // Its pid written by itself, as login.sh does: right after a spawn a
        // process can still have no command line to know it by.
        let pid = dir.join("pid");
        let mut login = std::process::Command::new("bash")
            .args(["-c", r#"printf %s "$$" >"$1"; sleep 30; true"#, &script])
            .arg(&pid)
            .spawn()
            .unwrap();
        while std::fs::read_to_string(&pid).unwrap_or_default().is_empty() {
            assert!(login.try_wait().unwrap().is_none(), "the login ended early");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(read(), Settled::Waiting, "its login runs");
        login.kill().unwrap();
        login.wait().unwrap();
        assert_eq!(read(), Settled::Expired, "its login died with no verdict");
        std::fs::write(dir.join("status"), "failed\n").unwrap();
        std::fs::write(dir.join("error"), "The sign-in timed out.").unwrap();
        std::fs::write(dir.join("expired"), "").unwrap();
        assert_eq!(read(), Settled::Expired, "it timed out on the reader");
        std::fs::remove_file(dir.join("expired")).unwrap();
        std::fs::write(dir.join("error"), "That code wasn't accepted.").unwrap();
        assert_eq!(read(), Settled::Failed("That code wasn't accepted.".into()));
        std::fs::write(dir.join("status"), "done\n").unwrap();
        assert_eq!(read(), Settled::Done);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// An added agent's sign-in carries what it wrote, never what the box
    /// wrote meanwhile: the provider's host token, a browser profile, run state.
    /// Linux only: the list runs in a sandbox and uses GNU `find -printf`.
    #[cfg(target_os = "linux")]
    #[test]
    fn acp_sign_in_lists_the_agents_files_alone() {
        let home = std::env::temp_dir().join(format!("dray-acp-{}", uuid::Uuid::new_v4().simple()));
        let write = |f: &str| {
            let path = home.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        let run = |script: &str| {
            let out = std::process::Command::new("bash")
                .arg("-c")
                .arg(script)
                .env("HOME", &home)
                .env("DRAY_AGENT", "omp")
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        write(".bashrc");
        assert!(run(&format!("{ACP_LIST_SH}\n{ACP_BEFORE_SH}")).contains("noted"));
        for f in [
            ".omp/agent/agent.db",
            ".omp/agent/agent.db-wal",
            ".omp/agent/agent.db-shm",
            ".omp/debug/1.ready",
            ".omp/run/daemon/token",
            ".ascii/host-token",
            ".config/google-chrome/Default/Cookies",
            ".bashrc",
            "with space/x",
        ] {
            write(f);
        }
        let after = format!("{ACP_LIST_SH}\n{}", ACP_AFTER_SH.split("\nexport").next().unwrap());
        let changed: Vec<String> = run(&after).lines().map(str::to_string).collect();
        assert_eq!(changed, [".omp/agent/agent.db", ".omp/agent/agent.db-wal"]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The sign-ins sandbox's logins reach a base whole, over the base's own,
    /// and only under the key minted for the copy: the bundle is ciphertext.
    #[test]
    fn logins_copy_from_one_home_to_another_under_their_key() {
        let run = |home: &std::path::Path, script: &str, env: &[(&str, &str)]| {
            let mut cmd = std::process::Command::new("bash");
            cmd.arg("-s").env("HOME", home).current_dir(home).envs(env.iter().copied());
            cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
            let mut child = cmd.spawn().unwrap();
            use std::io::Write;
            child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).trim().to_string())
        };
        let root = std::env::temp_dir().join(format!("dray-logins-{}", uuid::Uuid::new_v4().simple()));
        let (from, to) = (root.join("home"), root.join("base"));
        for (dir, file, text) in [
            (&from, ".config/dray/claude.env", "CLAUDE_CODE_OAUTH_TOKEN=new\n"),
            (&from, ".codex/auth.json", "{\"new\":1}"),
            (&to, ".config/dray/claude.env", "CLAUDE_CODE_OAUTH_TOKEN=dead\n"),
            (&to, "keep.txt", "the base's own"),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let key = mint_token();
        let (exit, sealed) = run(&from, LOGINS_OUT_SH, &[("DRAY_FILES", LOGIN_FILES), ("DRAY_SEAL", &key)]);
        assert_eq!(exit, 0);
        let sealed = sealed.lines().last().unwrap().to_string();
        assert!(!sealed.contains("CLAUDE") && !sealed.is_empty());
        let script = LOGINS_IN_SH.replace("@SEALED@", &sealed);
        let (_, wrong) = run(&to, &script, &[("DRAY_SEAL", &mint_token())]);
        assert!(!wrong.contains("copied"), "another key opens nothing");
        let (_, said) = run(&to, &script, &[("DRAY_SEAL", &key)]);
        assert!(said.contains("copied"));
        let read = |f: &str| std::fs::read_to_string(to.join(f)).unwrap();
        assert_eq!(read(".config/dray/claude.env"), "CLAUDE_CODE_OAUTH_TOKEN=new\n");
        assert_eq!(read(".codex/auth.json"), "{\"new\":1}");
        assert_eq!(read("keep.txt"), "the base's own");
        // A sign-ins sandbox with no login says so rather than sending nothing.
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(run(&empty, LOGINS_OUT_SH, &[("DRAY_FILES", LOGIN_FILES), ("DRAY_SEAL", &key)]), (0, "none".into()));
        let _ = std::fs::remove_dir_all(root);
    }

    /// A pasted key lands where the agent reads it and is never printed:
    /// Claude's in place of a setup token, pi's beside the logins it already
    /// holds, both owner-only.
    #[cfg(unix)]
    #[test]
    fn a_pasted_key_lands_where_each_agent_reads_it() {
        use std::os::unix::fs::PermissionsExt;
        let home = std::env::temp_dir().join(format!("dray-key-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(home.join(".config/dray")).unwrap();
        std::fs::create_dir_all(home.join(".pi/agent")).unwrap();
        std::fs::write(home.join(".config/dray/claude.env"), "CLAUDE_CODE_OAUTH_TOKEN=old\n").unwrap();
        std::fs::write(home.join(".pi/agent/auth.json"), r#"{"openai-codex":{"type":"oauth"}}"#).unwrap();
        let run = |env: &[(&str, &str)]| {
            let out = std::process::Command::new("bash")
                .args(["-c", KEY_SH])
                .env("HOME", &home)
                .envs(env.iter().copied())
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let said = run(&[("DRAY_AGENT", "claude"), ("DRAY_KEY", "sk-ant-api03-abc_DEF-1"), ("DRAY_PROVIDER", "")]);
        assert_eq!(said, "stored");
        let env = home.join(".config/dray/claude.env");
        assert_eq!(std::fs::read_to_string(&env).unwrap(), "ANTHROPIC_API_KEY=sk-ant-api03-abc_DEF-1\n");
        assert_eq!(std::fs::metadata(&env).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(home.join(".config/systemd/user/dray.service.d/claude-login.conf").exists());

        let said = run(&[("DRAY_AGENT", "pi"), ("DRAY_KEY", "sk-or-xyz"), ("DRAY_PROVIDER", "openrouter")]);
        assert_eq!(said, "stored");
        let auth = home.join(".pi/agent/auth.json");
        let held: Value = serde_json::from_str(&std::fs::read_to_string(&auth).unwrap()).unwrap();
        assert_eq!(held["openrouter"], json!({ "type": "api_key", "key": "sk-or-xyz" }));
        assert_eq!(held["openai-codex"]["type"], "oauth");
        assert_eq!(std::fs::metadata(&auth).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(home);
    }

    /// Claude's key is sourced by a shell, so only what Anthropic's keys are
    /// made of gets through.
    #[test]
    fn a_key_is_held_to_its_agents_shape() {
        assert!(key_shape_ok("claude", "sk-ant-api03-abc_DEF-1"));
        assert!(!key_shape_ok("claude", "sk-ant $(rm -rf ~)"));
        assert!(!key_shape_ok("claude", "a\nb"));
        assert!(key_shape_ok("pi", "key:with/slashes+="));
        assert!(!key_shape_ok("codex", "two words"));
        assert!(!key_shape_ok("codex", ""));
    }

    /// Counts an [`Awake`]'s renewals, each taking `takes` on the clock.
    fn counted(period: Duration, takes: Duration) -> (Awake, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let n = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = n.clone();
        let awake = Awake::every(period, move || {
            let counter = counter.clone();
            async move {
                tokio::time::sleep(takes).await;
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        (awake, n)
    }

    async fn after(d: Duration) {
        tokio::time::sleep(d).await;
        tokio::task::yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_build_renews_its_sandbox_every_period_until_it_ends() {
        use std::sync::atomic::Ordering;
        let period = BUILD_AWAKE_EVERY;
        assert!(period.as_secs() * 3 <= sandbox::AWAKE_TTL, "two renewals can fail inside the timer");
        let (awake, n) = counted(period, Duration::ZERO);
        after(period / 2).await;
        assert_eq!(n.load(Ordering::SeqCst), 0, "the create set the timer; no renewal before a period");
        after(period * 3).await;
        assert_eq!(n.load(Ordering::SeqCst), 3, "a renewal every period, the build still running");
        awake.end().await;
        after(period * 4).await;
        assert_eq!(n.load(Ordering::SeqCst), 3, "none after the build ends, ahead of its stop or delete");
    }

    #[tokio::test(start_paused = true)]
    async fn a_renewal_in_flight_when_the_build_ends_is_called_off() {
        use std::sync::atomic::Ordering;
        let period = Duration::from_secs(60);
        // A renewal still in flight when the build ends is called off, not finished.
        let (awake, n) = counted(period, Duration::from_secs(10));
        after(period + Duration::from_secs(5)).await;
        awake.end().await;
        after(period * 3).await;
        assert_eq!(n.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_or_cancelled_build_stops_renewing_when_it_drops_the_guard() {
        use std::sync::atomic::Ordering;
        let period = Duration::from_secs(60);
        let (awake, n) = counted(period, Duration::ZERO);
        after(period * 2).await;
        assert_eq!(n.load(Ordering::SeqCst), 2);
        drop(awake);
        after(period * 3).await;
        assert_eq!(n.load(Ordering::SeqCst), 2);
    }

    /// Every provider answers the seam the same way, against a fake shaped as
    /// its docs say its API answers: what one call writes the next reads, a
    /// snapshot and a fork carry the disk, a stopped sandbox wakes, and a
    /// delete is final. One test, since the fakes' addresses are process-wide.
    #[cfg(unix)]
    #[test]
    fn every_provider_answers_the_seam() {
        races::alone("byo_boat::tests::every_provider_answers_the_seam", seam);
    }

    #[cfg(not(unix))]
    #[tokio::test]
    async fn every_provider_answers_the_seam() {
        seam(fakes::start().await).await;
    }

    async fn seam(fake: fakes::Fake) {
        for (var, prefix) in [
            ("DRAY_BOAT_API", "boat"),
            ("DRAY_INSTABOX_API", "instabox"),
            ("DRAY_AGENT37_API", "agent37"),
            ("DRAY_AGENT37_SANDBOX", "agent37sb"),
            ("DRAY_E2B_API", "e2b"),
            ("DRAY_E2B_ENVD", "envd"),
        ] {
            std::env::set_var(var, format!("{}/{prefix}", fake.url));
        }
        for p in Provider::BUILT_IN {
            let c = Conn { account: Account::first(p), key: fakes::KEY.into() };
            let who = p.id();
            let bad = Conn { account: Account::first(p), key: "wrong".into() };
            assert_eq!(bad.verify().await.err().map(|e| e.0), Some(ConnectFailure::Rejected), "{who}");
            c.verify().await.unwrap_or_else(|e| panic!("{who}: {}", e.1));
            assert!(!c.allowed_sizes().await.is_empty(), "{who}");
            if p == Provider::Boat {
                let refused = create(&c, Source::Image(&boat_api::image()), "o/r task", &mint_token(), "large", true).await.unwrap_err();
                assert_eq!(
                    pinned_refusal(&c, "large", refused).await,
                    "Your Boat plan doesn't start 8cpu-16gb. It starts 2cpu-4gb, 4cpu-8gb.",
                    "a size asked for one task names the plan's sizes"
                );
            }

            let size = p.default_size();
            let from = if p == Provider::Boat { boat_api::image() } else { stock(p).to_string() };
            let token = mint_token();
            let (id, loose) = create(&c, Source::Image(&from), "o/r task", &token, size, true).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            loose.kept();
            assert!(p.valid_id(&id), "{who}: {id}");
            let url = up(&c, &id).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            assert!(url.starts_with("wss://") && url.contains("7317") || url.contains("slug"), "{who}: {url}");
            if !p.files_at_create() {
                seed(&c, &id, &token, true).await.unwrap_or_else(|e| panic!("{who}: {e}"));
                let mark = std::fs::read_to_string(fake.home(&id).join(".dray/cloud-machine")).unwrap();
                assert_eq!(mark, id, "{who}: the mark names the machine");
            }
            let home = fake.home(&id);
            assert_eq!(std::fs::read_to_string(home.join(".dray/serve-token")).unwrap(), token, "{who}");
            assert_eq!(std::fs::read_to_string(home.join(TASK_MARK)).unwrap(), task_mark_body(p), "{who}");

            let text = "it's \"$HOME\"\nand on";
            c.put_file(&id, "notes/x.txt", text).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            let read = exec(&c, &id, "cat \"$HOME/notes/x.txt\"", json!({}), 30).await.unwrap();
            assert_eq!((read.exit, read.stdout.as_str()), (0, text), "{who}");
            let env = exec(&c, &id, "printf %s \"$A\"; exit 3", json!({ "A": "a 'b' $c" }), 30).await.unwrap();
            assert_eq!((env.exit, env.stdout.as_str()), (3, "a 'b' $c"), "{who}");
            exec_detached(&c, &id, "printf done > \"$HOME/$OUT\"", json!({ "OUT": "detached" })).await.unwrap();
            let mut landed = false;
            for _ in 0..50 {
                landed = std::fs::read_to_string(home.join("detached")).is_ok_and(|s| s == "done");
                if landed {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(landed, "{who}: a detached command runs");

            #[cfg(target_os = "linux")]
            if p == Provider::Boat {
                unreached_is_tended_through_the_provider(&fake, &c, &id).await;
            }

            #[cfg(target_os = "linux")]
            if p == Provider::Agent37 {
                clones_are_made_and_refused_plainly(&fake, &c, &id).await;
            }

            c.keep_awake(&id).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            c.stop(&id).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            assert!(c.get(&id).await.unwrap().stopped(), "{who}");
            c.resume(&id).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            c.wait_running(&id, START).await.unwrap_or_else(|e| panic!("{who}: {e}"));

            // A build out of memory moves its sandbox to another size, disk
            // kept; E2B has the one size and says it can't.
            match c.allowed_sizes().await.into_iter().find(|s| *s != size) {
                Some(other) if p != Provider::E2b => {
                    resize(&c, &id, other).await.unwrap_or_else(|e| panic!("{who}: {e}"));
                    assert!(c.get(&id).await.unwrap().running(), "{who}: back up after a resize");
                    let read = exec(&c, &id, "cat \"$HOME/notes/x.txt\"", json!({}), 30).await.unwrap();
                    assert_eq!(read.stdout, text, "{who}: a resize keeps the disk");
                }
                _ => assert_eq!(c.resize(&id, size).await.unwrap_err().code, sandbox::NO_RESIZE, "{who}"),
            }
            if p == Provider::Boat {
                assert_eq!(larger_size(&c, "small").await, Some("default"), "one size up");
                assert_eq!(larger_size(&c, "default").await, None, "large is past this plan");
                let refused = resize(&c, &id, "large").await.unwrap_err();
                assert!(plan_refused(&refused), "{who}: a size the plan lacks is refused as a plan's");
                c.resume(&id).await.unwrap();
                c.wait_running(&id, START).await.unwrap();
            }

            let name = p.snapshot_name("o/r", &snapshot_tag());
            assert!(c.keeps_snapshots().await, "{who}");
            assert!(ask_to_save(&c, &id, &name).await.unwrap_or_else(|e| panic!("{who}: {e}")), "{who}");
            saved_snapshot(&c, &name).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            let (copy, loose) = create(&c, Source::Snapshot(&name), "o/r task", &mint_token(), size, true).await.unwrap();
            loose.kept();
            c.wait_running(&copy, START).await.unwrap();
            assert_eq!(std::fs::read_to_string(fake.home(&copy).join("notes/x.txt")).unwrap(), text, "{who}: a snapshot carries the disk");

            c.stop(&copy).await.unwrap();
            let forked = c.fork(&mint_token(), &copy, size).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            assert_eq!(std::fs::read_to_string(fake.home(&forked).join("notes/x.txt")).unwrap(), text, "{who}: a fork carries the disk");

            // A second server's base for the same repo on the same account
            // (#2078): its save takes a name of its own, and each delete
            // leaves the other's snapshot standing.
            let theirs = p.snapshot_name("o/r", &snapshot_tag());
            assert_ne!(theirs, name, "{who}");
            assert!(c.save_snapshot(&forked, &theirs).await.unwrap(), "{who}");
            saved_snapshot(&c, &theirs).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            drop_snapshot(&c, "o/r", &name).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            assert_eq!(c.snapshot_state(&name).await.unwrap(), Snap::Missing, "{who}");
            assert_eq!(c.snapshot_state(&theirs).await.unwrap(), Snap::Ready, "{who}: the other server's base stays");
            drop_snapshot(&c, "o/r", &name).await.unwrap_or_else(|e| panic!("{who}: a second delete is no error: {e}"));

            // A base from before tags names the repo's one shared name, which
            // another server's base may start from too, so it is left.
            let untagged = p.untagged_name("o/r");
            assert!(c.save_snapshot(&forked, &untagged).await.unwrap(), "{who}");
            saved_snapshot(&c, &untagged).await.unwrap();
            drop_snapshot(&c, "o/r", &untagged).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            assert_eq!(c.snapshot_state(&untagged).await.unwrap(), Snap::Ready, "{who}: a shared name is left");
            for leftover in [&theirs, &untagged] {
                c.delete_snapshot(leftover).await.unwrap_or_else(|e| panic!("{who}: {e}"));
            }
            for gone in [&id, &copy, &forked] {
                c.delete(gone).await.unwrap_or_else(|e| panic!("{who}: {e}"));
                c.delete(gone).await.unwrap_or_else(|e| panic!("{who}: a second delete is no error: {e}"));
                assert!(c.get(gone).await.map_or_else(|e| e.not_found(), |s| s.failed()), "{who}: gone");
            }
        }
    }

    /// A dray-serve on a local port, as [`LOAD_PY`] finds one inside a
    /// machine, answering with the rows and idle report it is given.
    #[cfg(target_os = "linux")]
    async fn inside_server(says: std::sync::Arc<std::sync::Mutex<Value>>) -> u16 {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                let read = |m: Option<Result<Message, _>>| m.and_then(Result::ok).and_then(|m: Message| serde_json::from_str::<Value>(m.to_text().ok()?).ok());
                let hello = read(ws.next().await).unwrap();
                assert_eq!((&hello["v"], &hello["token"]), (&json!(crate::serve::PROTOCOL), &json!("tok")));
                ws.send(Message::text("{}")).await.unwrap();
                while let Some(ask) = read(ws.next().await) {
                    let says = says.lock().unwrap().clone();
                    let ok = match (ask["cmd"].as_str().unwrap(), ask["args"]["archived"].as_bool()) {
                        ("list_session_index_items", Some(archived)) => says[if archived { "settled" } else { "live" }].clone(),
                        _ => says["report"].clone(),
                    };
                    // An event ahead of the answer, long enough for each frame size.
                    ws.send(Message::text(json!({ "event": "x".repeat(70_000) }).to_string())).await.unwrap();
                    ws.send(Message::text(json!({ "id": ask["id"], "ok": ok }).to_string())).await.unwrap();
                }
            }
        });
        port
    }

    /// A machine whose address doesn't answer is asked from inside, and held
    /// or let go by the same rules: a subagent past its turn's end is work, a
    /// card waiting on the reader isn't, and a quiet one is set back once.
    #[cfg(target_os = "linux")]
    async fn unreached_is_tended_through_the_provider(fake: &fakes::Fake, c: &Conn, id: &str) {
        let says = std::sync::Arc::new(std::sync::Mutex::new(Value::Null));
        let port = inside_server(says.clone()).await;
        let saved: Saved = serde_json::from_value(json!({ "id": "unreached", "name": "unreached" })).unwrap();
        let token = fake.home(id).join(".dray/serve-token");
        let was = std::fs::read(&token).ok();
        std::fs::remove_file(&token).ok();
        assert!(told_inside(c, id, port).await.unwrap().is_none(), "no answer inside is no answer");
        std::fs::create_dir_all(token.parent().unwrap()).unwrap();
        std::fs::write(&token, "tok\n").unwrap();

        let pass = async |status: &str, report: Value| {
            *says.lock().unwrap() = json!({ "live": [{ "sessionId": "a", "status": status }], "settled": [{}, {}], "report": report });
            let told = told_inside(c, id, port).await.unwrap().expect("it answers inside");
            assert_eq!((told.live.len(), told.settled), (1, 2));
            follow(c, &saved, id, &told).await.unwrap();
            fake.take_ttls(id)
        };
        let busy = |busy: Value| json!({ "idle": false, "idleSeconds": 0, "busy": [busy] });
        let turn = |waiting: bool| busy(json!({ "kind": "turn", "sessionId": "a", "waiting": waiting }));
        let subagent = busy(json!({ "kind": "task", "sessionId": "a", "taskId": "t", "taskType": "local_agent" }));
        let quiet = json!({ "idle": true, "idleSeconds": 5, "busy": [] });
        assert_eq!(pass("in_progress", turn(false)).await, [sandbox::WORK_TTL]);
        assert_eq!(pass("completed", subagent).await, [sandbox::WORK_TTL], "a subagent runs on past its turn");
        assert_eq!(pass("in_progress", turn(true)).await, [sandbox::AWAKE_TTL], "a card isn't work");
        assert_eq!(pass("completed", quiet.clone()).await, [sandbox::AWAKE_TTL]);
        assert!(pass("completed", quiet.clone()).await.is_empty(), "set back once");
        assert_eq!(pass("in_progress", turn(false)).await, [sandbox::WORK_TTL]);
        assert_eq!(pass("completed", quiet).await, [sandbox::AWAKE_TTL], "and once more after more work");
        assert_eq!(pass("in_progress", Value::Null).await, [sandbox::WORK_TTL], "a server with no report is read off its rows");
        std::fs::write(token, was.unwrap_or_default()).unwrap();
    }

    /// A clone on a sandbox (#2413): a public repo, one built twice, one
    /// GitHub won't show with a login and without, and a login the keyring
    /// held. GitHub is a folder of repos, and the fake itself for a private one.
    #[cfg(target_os = "linux")]
    async fn clones_are_made_and_refused_plainly(fake: &fakes::Fake, c: &Conn, id: &str) {
        let home = fake.home(id);
        let hub = home.join("hub");
        let git = |dir: &std::path::Path, args: &[&str]| {
            let ran = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(dir)
                .env("HOME", &home)
                .output()
                .unwrap();
            assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
            String::from_utf8_lossy(&ran.stdout).trim().to_string()
        };
        let work = hub.join("acme/app.git");
        for repo in ["acme/app.git", "acme/empty.git"] {
            std::fs::create_dir_all(hub.join(repo)).unwrap();
            git(&hub.join(repo), &["init", "-q"]);
        }
        std::fs::write(
            home.join(".gitconfig"),
            format!(
                "[url \"{0}/github/acme/private\"]\n\tinsteadOf = https://github.com/acme/private\n[url \"file://{1}/\"]\n\tinsteadOf = https://github.com/\n",
                fake.url,
                hub.display()
            ),
        )
        .unwrap();
        let commit = |text: &str| {
            std::fs::write(work.join("lock"), text).unwrap();
            git(&work, &["add", "-A"]);
            git(&work, &["commit", "-qm", text]);
        };
        commit("one");
        let clone = async |repo: &str, branch: &str| clone_onto(c, id, repo, branch, 60).await.unwrap().map_err(|e| e.why);
        let app = home.join("dray/app");
        let lock = || std::fs::read_to_string(app.join("lock")).unwrap();

        // No login: a public repo comes over plain git, a private one says why.
        clone("acme/app", "").await.unwrap();
        assert_eq!(lock(), "one");
        clone("acme/empty", "").await.unwrap();
        let refused = clone("acme/private", "").await.unwrap_err();
        assert_eq!(refused, CloneRefusal::Unreadable { signed_in: false });
        assert_eq!(refused.reason(), SandboxFailure::RepoAccess);
        assert!(!home.join("dray/private").exists());

        // A second build finds its install's lockfile, and GitHub moved on.
        std::fs::write(app.join("lock"), "the install's").unwrap();
        commit("two");
        clone("acme/app", "").await.unwrap();
        assert_eq!(lock(), "two");
        // A branch pushed again over what the base had.
        git(&work, &["commit", "-q", "--amend", "-m", "again"]);
        clone("acme/app", "main").await.unwrap();
        assert_eq!(git(&app, &["log", "-1", "--format=%s"]), "again");
        git(&work, &["tag", "v1"]);
        clone("acme/app", "v1").await.unwrap();
        assert_eq!(clone("acme/app", "nope").await.unwrap_err().on_a_base("acme/app", None), "acme/app has no branch nope.");

        // A clone cut off is no clone: the next one starts over.
        std::fs::remove_dir_all(&app).unwrap();
        std::fs::create_dir_all(home.join("dray/.app.part/.git")).unwrap();
        clone("acme/app", "").await.unwrap();
        assert_eq!(lock(), "two");

        // A login only a session bus reads, as Agent37's copies had it.
        std::fs::create_dir_all(home.join(".config/gh")).unwrap();
        std::fs::write(home.join(".config/gh/hosts.yml"), "github.com:\n    user: octo\n").unwrap();
        std::fs::write(home.join(".fake-keyring"), "gho_test\n").unwrap();
        assert_eq!(clone("acme/private", "").await.unwrap_err(), CloneRefusal::Unreadable { signed_in: false });
        exec(c, id, GH_FILE_SH, json!({}), 60).await.unwrap();
        assert!(std::fs::read_to_string(home.join(".config/gh/hosts.yml")).unwrap().contains("oauth_token: gho_test"));
        let refused = clone("acme/private", "").await.unwrap_err();
        assert_eq!(refused, CloneRefusal::Unreadable { signed_in: true });
        assert_eq!(
            refused.on_a_base("acme/private", Some("octo")),
            "GitHub account octo can't read acme/private. Give it access on GitHub, or sign in to one that has it in Settings › Sandboxes."
        );
        for left in ["hub", "dray", ".gitconfig", ".config/gh", ".fake-keyring"] {
            let left = home.join(left);
            let _ = if left.is_dir() { std::fs::remove_dir_all(left) } else { std::fs::remove_file(left) };
        }
    }

    #[test]
    fn a_clones_refusal_is_read_off_git_and_gh() {
        let read = |said: &str| CloneRefusal::read(said, "main");
        assert_eq!(read("GraphQL: Could not resolve to a Repository with the name 'o/r'. (repository)"), CloneRefusal::Unreadable { signed_in: true });
        assert_eq!(read("remote: Repository not found.\nfatal: repository 'https://github.com/o/r.git/' not found"), CloneRefusal::Unreadable { signed_in: true });
        assert_eq!(read("HTTP 401: Bad credentials (https://api.github.com/graphql)"), CloneRefusal::DeadLogin);
        assert_eq!(read("remote: The `o' organization has enabled or enforced SAML SSO."), CloneRefusal::Sso);
        assert_eq!(read("fatal: write error: No space left on device\nfatal: fetch-pack: invalid index-pack output"), CloneRefusal::DiskFull);
        let network = "fatal: unable to access 'https://github.com/o/r.git/': Could not resolve host: github.com";
        assert_eq!(read(network), CloneRefusal::Other(network.into()), "offline is no missing access");
        assert!(matches!(read("HTTP 403: API rate limit exceeded for user"), CloneRefusal::Other(_)));
    }

    /// The seam against a real account: `DRAY_LIVE_PROVIDER` names it and
    /// `DRAY_LIVE_KEY` holds the key. Makes, snapshots, forks and deletes real
    /// sandboxes at the smallest size, so it runs only when asked:
    /// `cargo test --lib live_provider_seam -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_provider_seam() {
        let p = Provider::parse(&std::env::var("DRAY_LIVE_PROVIDER").unwrap()).unwrap();
        let c = Conn { account: Account::first(p), key: std::env::var("DRAY_LIVE_KEY").unwrap() };
        let t0 = std::time::Instant::now();
        let say = |what: &str| eprintln!("[{:>6.1}s] {} {what}", t0.elapsed().as_secs_f32(), p.id());
        let who = c.verify().await.unwrap_or_else(|e| panic!("verify: {}", e.1));
        say(&format!("verified, login {who:?}"));
        let sizes = c.allowed_sizes().await;
        say(&format!("sizes {sizes:?}"));
        let size = sizes.first().copied().unwrap_or(p.default_size());
        let mut made = Vec::new();
        let run = async {
            let id = c.create(&mint_token(), Source::Image(stock(p)), "dray-live-test", size, &[]).await?;
            made.push(id.clone());
            say(&format!("created {id}"));
            c.wait_running(&id, START).await?;
            say("running");
            let url = c.host(&id).await?;
            say(&format!("serve url {url}"));
            c.put_file(&id, ".dray-live/x.txt", "it's \"live\"").await?;
            let read = exec(&c, &id, "cat \"$HOME/.dray-live/x.txt\"; whoami; uname -m; nproc; free -m | sed -n 2p; df -h $HOME | tail -1; (command -v systemctl && [ -d /run/systemd/system ] && echo systemd) || echo no-systemd; sudo -n true 2>/dev/null && echo sudo || echo no-sudo", json!({}), 60).await?;
            say(&format!("exec {} -> {:?}", read.exit, read.stdout));
            let env = exec(&c, &id, "printf %s \"$A\"; exit 3", json!({ "A": "a 'b' $c" }), 30).await?;
            assert_eq!((env.exit, env.stdout.as_str()), (3, "a 'b' $c"));
            say("env and exit code ok");
            exec_detached(&c, &id, "sleep 1; printf done > \"$HOME/.dray-live/d\"", json!({})).await?;
            tokio::time::sleep(Duration::from_secs(5)).await;
            let d = exec(&c, &id, "cat \"$HOME/.dray-live/d\" 2>/dev/null || echo missing", json!({}), 30).await?;
            say(&format!("detached -> {:?}", d.stdout.trim()));
            c.keep_awake(&id).await?;
            say("kept awake");
            c.stop(&id).await?;
            let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
            while !c.get(&id).await?.stopped() {
                if tokio::time::Instant::now() > deadline {
                    return Err("never stopped".to_string());
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            say("stopped");
            c.resume(&id).await?;
            c.wait_running(&id, START).await?;
            say("resumed");
            let still = exec(&c, &id, "cat \"$HOME/.dray-live/x.txt\"", json!({}), 30).await?;
            assert_eq!(still.stdout, "it's \"live\"", "the disk survives a stop");
            let name = "dray-live-test-snap";
            let saved = c.save_snapshot(&id, name).await?;
            say(&format!("snapshot asked: {saved}"));
            saved_snapshot(&c, name).await?;
            say("snapshot ready");
            let copy = c.create(&mint_token(), Source::Snapshot(name), "dray-live-copy", size, &[]).await?;
            made.push(copy.clone());
            c.wait_running(&copy, START).await?;
            let carried = exec(&c, &copy, "cat \"$HOME/.dray-live/x.txt\"", json!({}), 60).await?;
            say(&format!("from snapshot -> {:?}", carried.stdout));
            let forked = c.fork(&mint_token(), &copy, size).await?;
            made.push(forked.clone());
            c.wait_running(&forked, START).await?;
            let carried = exec(&c, &forked, "cat \"$HOME/.dray-live/x.txt\"", json!({}), 60).await?;
            say(&format!("fork -> {:?}", carried.stdout));
            Ok::<_, String>(())
        }
        .await;
        // Sandboxes before the snapshot: E2B refuses to delete a template
        // sandboxes made from it still run on.
        for id in &made {
            let gone = c.delete(id).await;
            say(&format!("delete {id}: {gone:?}"));
        }
        let snap = c.delete_snapshot("dray-live-test-snap").await;
        say(&format!("snapshot delete {snap:?}, now {:?}", c.snapshot_state("dray-live-test-snap").await));
        run.unwrap();
        snap.unwrap();
    }

    /// A task machine's start against a real account, as far as its server
    /// answering on its token: Dray's image (`dray-image`, made already),
    /// seeded, the server reached at its public URL. Same variables as
    /// [`live_provider_seam`]; deletes what it made.
    #[tokio::test]
    #[ignore]
    async fn live_task_machine_answers() {
        let p = Provider::parse(&std::env::var("DRAY_LIVE_PROVIDER").unwrap()).unwrap();
        let c = Conn { account: Account::first(p), key: std::env::var("DRAY_LIVE_KEY").unwrap() };
        let token = mint_token();
        let size = c.allowed_sizes().await.first().copied().unwrap_or(p.default_size());
        let (id, loose) = create(&c, from_image(p, IMAGE_NAME), "dray-live-probe", &token, size, true).await.unwrap();
        loose.kept();
        let run = async {
            let url = up(&c, &id).await?;
            seed(&c, &id, &token, true).await?;
            let probe = "ps -eo pid,lstart,args | grep -E '[d]ray-serve|[d]ray-cloud' | cut -c1-160; \
                         printf 'file token %s\\n' \"$(head -c 8 ~/.dray/serve-token)\"; \
                         printf 'serve-port %s\\n' \"$(tr '\\n' ' ' < ~/.dray/serve-port)\"; tail -n 5 ~/.dray/server.log 2>/dev/null";
            let seen = exec(&c, &id, probe, json!({}), 60).await?;
            eprintln!("{url}\nwritten token {}\n{}", &token[..8], seen.stdout);
            Ok::<_, String>(())
        }
        .await;
        let _ = c.delete(&id).await;
        run.unwrap();
    }

    /// Gradle's cause sits above its "* Try:" footer, which was all the
    /// tail showed; the compiler's own `e:` lines say where.
    #[test]
    fn a_gradle_failure_reads_what_went_wrong() {
        let log = "> Task :app:compileDebugKotlin FAILED\n\
e: file:///home/user/dray/dray/apps/android/app/src/main/java/Main.kt:12:5 Unresolved reference 'nope'.\n\
\n\
FAILURE: Build failed with an exception.\n\
\n\
* What went wrong:\n\
Execution failed for task ':app:compileDebugKotlin'.\n\
> A failure occurred while executing org.jetbrains.kotlin.compilerRunner.GradleCompilerRunnerWithWorkers$GradleKotlinCompilerWorkAction\n\
   > Compilation error. See log for more details\n\
\n\
* Try:\n\
> Run with --stacktrace option to get the stack trace.\n\
> Run with --info or --debug option to get more log output.\n\
> Get more help at https://help.gradle.org.\n\
\n\
BUILD FAILED in 41s\n\
31 actionable tasks: 31 executed\n";
        let said = error_lines(log);
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines[0], "Execution failed for task ':app:compileDebugKotlin'.");
        assert!(lines.iter().any(|l| l.starts_with("e: file:///") && l.contains("Unresolved reference")));
        assert!(!said.contains("* Try") && !said.contains("--stacktrace") && !said.contains("BUILD FAILED"));
    }

    /// pnpm's code comes before its stack, colour codes and progress redraws
    /// go, and output naming no error keeps its last lines.
    #[test]
    fn error_lines_pick_the_cause() {
        let pnpm = "Progress: resolved 1\rProgress: resolved 812, done\n\u{1b}[31m ERR_PNPM_OUTDATED_LOCKFILE\u{1b}[39m Cannot install with frozen-lockfile\n    at readLockfile (x.js:1:1)\n    at main (y.js:2:2)\n";
        assert_eq!(error_lines(pnpm), " ERR_PNPM_OUTDATED_LOCKFILE Cannot install with frozen-lockfile");
        let quiet = (1..=12).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        assert_eq!(error_lines(&quiet).lines().collect::<Vec<_>>(), (5..=12).map(|n| format!("line {n}")).collect::<Vec<_>>());
        assert_eq!(error_lines("Found 0 errors.\nmake: *** [all] Error 2"), "make: *** [all] Error 2");
        assert_eq!(error_lines("Found 10 errors in 3 files.\nok"), "Found 10 errors in 3 files.");
        assert_eq!(error_lines(""), "");
        assert!(valid_log_key("build-0") && !valid_log_key("../x") && !valid_log_key(""));
    }

    #[test]
    fn repos_are_checked() {
        assert!(valid_repo("owner/name"));
        assert!(!valid_repo("owner/name/extra"));
        assert!(!valid_repo("owner/na me"));
        assert!(!valid_repo("/name"));
    }

    /// A server holding a token of its own refuses ours for good, so a start
    /// puts ours back rather than waiting six minutes on it (#2081), and not
    /// on every retry while that restart lands.
    #[test]
    fn a_refused_token_is_put_back_now_and_then() {
        let now = tokio::time::Instant::now();
        let refused = format!("boat-bx_1: {}{}", machines::REFUSED, crate::serve::WRONG_TOKEN);
        assert!(reseat_due(&refused, None, now));
        assert!(!reseat_due(&refused, Some(now), now + Duration::from_secs(3)));
        assert!(reseat_due(&refused, Some(now), now + RESEAT_GAP));
        assert!(!reseat_due("boat-bx_1: could not reach wss://x: HTTP error: 502 Bad Gateway", None, now));
        let protocol = format!("boat-bx_1: {}this client speaks serve protocol v2, the server speaks v1", machines::REFUSED);
        assert!(!reseat_due(&protocol, None, now));
    }

    /// Two waits on one machine put its token back one at a time, so the
    /// second can see the first's restart land before restarting it again.
    #[tokio::test]
    async fn one_machine_is_put_back_by_one_wait_at_a_time() {
        let first = reseat_lock("bx_lock_a").await;
        let queued = tokio::time::timeout(Duration::from_millis(50), reseat_lock("bx_lock_a")).await;
        assert!(queued.is_err(), "a second wait on the same machine went ahead");
        let other = tokio::time::timeout(Duration::from_millis(50), reseat_lock("bx_lock_b")).await;
        assert!(other.is_ok(), "another machine's wait was held up");
        drop(first);
        assert!(tokio::time::timeout(Duration::from_millis(50), reseat_lock("bx_lock_a")).await.is_ok());
    }

    #[test]
    fn tokens_are_what_dray_serve_keeps() {
        let token = mint_token();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    /// run.sh says `oom` where the step was killed for memory, however its
    /// tool passed the kill on, and `failed` for any other failure.
    #[test]
    fn a_step_killed_for_memory_reads_oom() {
        let home = std::env::temp_dir().join(format!("dray-run-sh-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(home.join("dray/r")).unwrap();
        let script = home.join("run.sh");
        std::fs::write(&script, RUN_SH).unwrap();
        let status = |cmd: &str| {
            let ran = std::process::Command::new("bash")
                .arg(&script)
                .arg("s")
                .env("HOME", &home)
                .env("DRAY_REPO", "o/r")
                .env("DRAY_CMD", cmd)
                .status()
                .unwrap();
            assert!(ran.success());
            std::fs::read_to_string(home.join(".cache/dray-base/s.status")).unwrap().trim().to_string()
        };
        assert_eq!(status("true"), "done");
        assert_eq!(status("echo 'error: nope'; exit 1"), "failed");
        assert_eq!(status("kill -9 $$"), "oom", "killed outright: 137");
        // cargo passes a compiler's kill on as its own exit 101.
        assert_eq!(status("echo 'process didn'\''t exit successfully: `rustc` (signal: 9, SIGKILL: kill)'; exit 101"), "oom");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_save_swaps_in_this_builds_helper_and_keeps_the_screen() {
        let helper = cloud_helper();
        assert!(helper.starts_with("#!/usr/bin/env bash\n"));
        assert!(helper.trim_end().ends_with("esac"));
        assert!(helper.contains("SCREEN=\"__SCREEN__\"") && helper.contains("display_manager && exec sleep infinity"));

        let home = std::env::temp_dir().join(format!("dray-helper-sh-{}", uuid::Uuid::new_v4().simple()));
        let run = |old: Option<&str>| {
            let _ = std::fs::remove_dir_all(&home);
            std::fs::create_dir_all(home.join(".local/bin")).unwrap();
            std::fs::create_dir_all(home.join(".cache")).unwrap();
            if let Some(old) = old {
                std::fs::write(home.join(".local/bin/dray-cloud"), old).unwrap();
            }
            std::fs::write(home.join(".cache/dray-cloud.new"), format!("{helper}\n")).unwrap();
            let ran = std::process::Command::new("bash").arg("-c").arg(HELPER_SH).env("HOME", &home).status().unwrap();
            assert!(ran.success());
            assert!(!home.join(".cache/dray-cloud.new").exists());
            std::fs::read_to_string(home.join(".local/bin/dray-cloud")).ok()
        };
        let now = run(Some("#!/usr/bin/env bash\nSCREEN=\"1280x800\"\nold\n")).unwrap();
        assert!(now.contains("SCREEN=\"1280x800\"") && now.contains("display_manager"));
        assert!(run(None).is_none(), "a disk that is not Dray's image gets no helper");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn sizes_are_named_by_spec_and_plan_refusals_read() {
        assert_eq!(size_of(Provider::Boat, "large").unwrap().name, "8 vCPU · 16 GB");
        assert_eq!(size_of(Provider::Agent37, "4cpu-16gb").unwrap().name, "4 vCPU · 16 GB");
        assert!(Provider::Boat.rank("huge").is_none());
        let refused = |code: &str| Refusal { code: code.into(), ..Refusal::new("Boat", "") };
        for code in ["machine_class_plan_required", "plan_required", "spec_not_allowed", "tier_limit"] {
            assert!(plan_refused(&refused(code)), "{code}");
        }
        assert!(!plan_refused(&refused("")));
    }

    #[test]
    fn a_spec_maps_onto_each_providers_own_size() {
        assert_eq!(Provider::Boat.size_by_spec("8cpu-16gb"), Ok("large"));
        assert_eq!(task_size(Provider::Boat, Some("8cpu-16gb")), Ok("large"));
        assert!(task_size(Provider::E2b, Some("8cpu-16gb")).is_err());
        assert_eq!(Provider::Boat.size_by_spec("16CPU-32GB"), Ok("xlarge"));
        assert_eq!(Provider::Instabox.size_by_spec("8cpu-16gb"), Ok("8cpu-16gb"));
        assert_eq!(Provider::Agent37.size_by_spec("4cpu-16gb"), Ok("4cpu-16gb"));
        assert_eq!(
            Provider::Boat.size_by_spec("8cpu-64gb").unwrap_err(),
            "Boat has no 8cpu-64gb machine — its sizes are 2cpu-4gb, 4cpu-8gb, 8cpu-16gb and 16cpu-32gb"
        );
        assert_eq!(Provider::E2b.size_by_spec("8cpu-16gb").unwrap_err(), "E2B has no 8cpu-16gb machine — its sizes are 4cpu-8gb alone");
        for p in Provider::BUILT_IN {
            assert_eq!(task_size(p, None), Ok(p.default_size()), "no --size is the provider's default: {}", p.id());
            let (_, vcpu, gb) = p.size_spec(p.default_size()).unwrap();
            assert_eq!(p.size_by_spec(&sandbox::spec_name(vcpu, gb)), Ok(p.default_size()), "{}", p.id());
        }
    }

    #[test]
    fn every_provider_has_its_default_size() {
        for p in Provider::BUILT_IN {
            assert!(p.rank(p.default_size()).is_some(), "{}", p.id());
            assert!(p.basic_sizes().iter().all(|s| p.rank(s).is_some()), "{}", p.id());
        }
    }

    #[test]
    fn a_release_reads_off_dray_serve_version() {
        assert_eq!(release_of("dray-serve 0.26.0\n").as_deref(), Some("0.26.0"));
        assert_eq!(release_of("dray-serve 0.27.0-beta.2").as_deref(), Some("0.27.0-beta.2"));
        assert_eq!(release_of("dray-serve dev"), None, "a local build is no release");
        assert_eq!(release_of("command not found"), None);
        assert!(behind("0.26.0", "0.27.0"));
        assert!(behind("0.27.0-beta.2", "0.27.0"), "a beta sorts below its release");
        assert!(!behind("0.27.0", "0.27.0"));
        assert!(!behind("0.28.0", "0.27.0"), "ahead of the channel is not behind");
    }

    #[test]
    fn dray_is_due_once_per_release_and_never_down_one() {
        let due = |have, tried, latest| DrayDue::of(have, tried, latest, "stable").map(|d| d.want);
        assert_eq!(due(Some("0.32.0"), None, Some("0.36.3")).as_deref(), Some("0.36.3"));
        assert_eq!(due(None, None, Some("0.36.3")).as_deref(), Some("0.36.3"), "one that says none is behind");
        assert_eq!(due(Some("0.36.3"), None, Some("0.36.3")), None);
        assert_eq!(due(Some("0.37.0-beta.1"), None, Some("0.36.3")), None, "a base from beta stays on stable");
        assert_eq!(due(Some("0.32.0"), None, None), None, "releases unread");
        assert_eq!(due(Some("0.32.0"), Some("0.36.3"), Some("0.36.3")), None, "failed once, waits");
        assert_eq!(due(Some("0.32.0"), Some("0.36.3"), Some("0.36.4")).as_deref(), Some("0.36.4"), "a newer one is a new try");
    }

    fn at(s: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)
    }

    #[test]
    fn snapshot_tags_differ() {
        let (a, b) = (snapshot_tag(), snapshot_tag());
        assert_ne!(a, b);
        assert!(a.len() == 8 && a.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{a}");
    }

    #[test]
    fn a_slot_is_the_newest_time_of_day_or_week_passed() {
        // 2026-12-09 is a Wednesday.
        let daily = AutoRebuild { every: Every::Daily, day: 0, minute: 3 * 60 };
        assert_eq!(daily.last_slot(at("2026-12-09T03:00:00Z")), at("2026-12-09T03:00:00Z"));
        assert_eq!(daily.last_slot(at("2026-12-09T02:59:59Z")), at("2026-12-08T03:00:00Z"));
        let monday = AutoRebuild { every: Every::Weekly, day: 0, minute: 3 * 60 };
        assert_eq!(monday.last_slot(at("2026-12-09T12:00:00Z")), at("2026-12-07T03:00:00Z"));
        assert_eq!(monday.last_slot(at("2026-12-07T02:00:00Z")), at("2026-11-30T03:00:00Z"));
        let sunday = AutoRebuild { every: Every::Weekly, day: 6, minute: 23 * 60 + 30 };
        assert_eq!(sunday.last_slot(at("2026-12-09T12:00:00Z")), at("2026-12-06T23:30:00Z"));
    }

    #[test]
    fn an_auto_rebuild_is_due_once_per_slot_after_it_was_set() {
        let mut base = BoatBase {
            repo: "o/r".into(),
            status: BaseStatus::Ready,
            setup: None,
            steps: Vec::new(),
            sandbox: None,
            snapshot: Some("s".into()),
            kept: None,
            kept_at: None,
            built_at: Some("2026-12-01T00:00:00Z".into()),
            error: None,
            dray: None,
            agents: None,
            dray_tried: None,
            agents_checked_at: None,
            job: None,
            auto: None,
            auto_from: None,
            failed_apps: Vec::new(),
            cancelled_at: None,
            logins_due: false,
            size: None,
        };
        assert!(!auto_due(&base, at("2026-12-09T12:00:00Z")), "off is never due");
        base.auto = Some(AutoRebuild { every: Every::Daily, day: 0, minute: 3 * 60 });
        // Set at 11:00 for 03:00: today's slot has passed, so nothing until tomorrow's.
        base.auto_from = Some("2026-12-09T11:00:00Z".into());
        assert!(!auto_due(&base, at("2026-12-09T12:00:00Z")));
        assert!(auto_due(&base, at("2026-12-10T03:00:00Z")));
        // A started run takes its slot, failed or not.
        base.auto_from = Some("2026-12-10T03:00:30Z".into());
        assert!(!auto_due(&base, at("2026-12-10T09:00:00Z")));
        // A rebuild by hand after the slot counts as that slot's.
        base.auto_from = Some("2026-12-09T11:00:00Z".into());
        base.built_at = Some("2026-12-10T04:00:00Z".into());
        assert!(!auto_due(&base, at("2026-12-10T09:00:00Z")));
        // A slot missed while the server was down still runs, once.
        assert!(auto_due(&base, at("2026-12-12T08:00:00Z")));
    }

    /// Dray's own sentences read as their closed reasons; a provider's words
    /// and a build's output read `other`.
    #[test]
    fn a_failure_reads_its_reason_off_drays_own_words() {
        use SandboxFailure::*;
        assert_eq!(reason_of("Boat: couldn't be reached."), Unreachable);
        assert_eq!(reason_of("E2B: didn't answer in time."), Unreachable);
        assert_eq!(reason_of("Your Boat plan doesn't start 8 vCPU · 16 GB. Switched to 4 vCPU · 8 GB; try again."), PlanRefused);
        assert_eq!(reason_of("me/app's base on Boat has expired. Build it again in Settings › Sandboxes."), Expired);
        assert_eq!(reason_of("sbx_1 didn't start in time."), NotStarted);
        assert_eq!(reason_of("Boat couldn't start sbx_1."), NotStarted);
        assert_eq!(reason_of("The machine started, but Dray never answered on it. Last try: refused"), NotAnswering);
        assert_eq!(reason_of("Took over 30 minutes.\nerror: x"), TimedOut);
        assert_eq!(reason_of("Ran out of memory on 4 vCPU · 8 GB."), OutOfMemory);
        assert_eq!(reason_of("Connect Boat in Settings › Sandboxes first."), NotConnected);
        assert_eq!(reason_of("Boat: quota exceeded"), Other);
        assert_eq!(reason_of("npm ERR! code ELIFECYCLE"), Other);

        let refusal = |code: &str, unreached| Refusal { code: code.into(), unreached, ..Refusal::new("Boat", "no") };
        assert_eq!(refusal_reason(&refusal("", true)), Unreachable);
        assert_eq!(refusal_reason(&refusal("plan_required", false)), PlanRefused);
        assert_eq!(refusal_reason(&refusal("snapshot_data_expired", false)), Expired);
        assert_eq!(refusal_reason(&refusal("quota", false)), ProviderRefused);
    }

    /// A base job's phase and reason move where the job says, and only
    /// inside one: a task start runs outside it and sees nothing.
    #[tokio::test]
    async fn a_base_job_tracks_its_phase_and_reason() {
        phase(SandboxPhase::Clone);
        let start = Track { job: SandboxJob::Build, phase: SandboxPhase::Sandbox, reason: None };
        let at = TRACK
            .scope(std::cell::Cell::new(start), async {
                phase(SandboxPhase::Install);
                because(SandboxFailure::CommandFailed);
                TRACK.with(|t| t.get())
            })
            .await;
        assert_eq!(at.phase, SandboxPhase::Install);
        assert_eq!(at.reason, Some(SandboxFailure::CommandFailed));
        let cleared = TRACK
            .scope(std::cell::Cell::new(at), async {
                phase(SandboxPhase::Save);
                TRACK.with(|t| t.get())
            })
            .await;
        assert_eq!(cleared.reason, None);
    }
}
