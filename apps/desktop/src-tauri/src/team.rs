//! Teams (#1742): who besides the owner may use this server, and who did what.
//!
//! A teammate's app first connects with a pass drayhq.com signed for this
//! server ([`admit`]); the welcome answers a device key of this server's own,
//! which every reconnect sends instead, so a reconnect never needs the site.
//! The member list comes from the site with the org link's minute check
//! ([`apply`]), and anyone gone from it loses their device keys and their open
//! sockets at once. Everything here is visible to every member: what they
//! may not do is change the server itself ([`member_may`]).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;

use crate::sink::Sink;
use crate::store;

/// A teammate as the site names them. `image` is their Google or GitHub
/// picture, or none, and the apps draw an initial then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct TeamMember {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub role: String,
}

/// Who did something: a prompt, a task, an act. Ids only resolve to faces
/// through [`TeamMember`], which `team_members` answers, so a renamed member
/// shows their new name on old messages too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: String,
    pub name: String,
}

/// What the site last said, kept so a restart with the site down still knows
/// who may in.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Roster {
    members: Vec<TeamMember>,
    owner_id: Option<String>,
    pass_keys: Vec<PassKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PassKey {
    kid: String,
    key: String,
}

/// A device let in by a pass. Only the key's hash is kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    hash: String,
    user: String,
    device: String,
    created: u64,
    last_used: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Devices {
    #[serde(default)]
    devices: Vec<Device>,
    /// Members who have connected at least once, so the owner hears of each
    /// newcomer once.
    #[serde(default)]
    seen: Vec<String>,
}

/// Who a connection is, judged at its hello.
#[derive(Debug, Clone, PartialEq)]
pub enum Caller {
    /// The serve token: the owner's own apps, and every caller before teams.
    Owner,
    Member(Author),
}

tokio::task_local! {
    /// The caller a command runs for, set around each dispatch in serve.rs.
    pub static CALLER: Caller;
}

/// The caller of the command running now. Owner outside any dispatch: an
/// agent's `dray`, a routine, Dray's own prompts.
pub fn caller() -> Caller {
    CALLER.try_with(Clone::clone).unwrap_or(Caller::Owner)
}

static ROSTER: Mutex<Option<Roster>> = Mutex::new(None);
/// Pass ids already used, with when each expires, so a pass lets in one device.
static USED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
/// Open member sockets: connection id, then whose and how to close it.
static OPEN: Mutex<Option<HashMap<u64, (String, Arc<tokio::sync::Notify>)>>> = Mutex::new(None);
/// Held across a read-change-write of `members.json`.
static FILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

fn hash(key: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

async fn file(name: &str) -> Option<std::path::PathBuf> {
    store::get_home_app_dir().await.ok().map(|home| home.join(name))
}

fn roster() -> Roster {
    ROSTER.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Reads `team.json` once, at the first ask after a start.
async fn load_roster() {
    if ROSTER.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return;
    }
    let held = match file("team.json").await {
        Some(path) => tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice::<Roster>(&b).ok()),
        None => None,
    };
    ROSTER.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(held.unwrap_or_default());
}

async fn read_devices() -> Devices {
    let Some(path) = file("members.json").await else { return Devices::default() };
    tokio::fs::read(path).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

async fn write_devices(devices: &Devices) {
    let Some(path) = file("members.json").await else { return };
    if let Ok(bytes) = serde_json::to_vec_pretty(devices) {
        if let Err(e) = store::write_private_atomic(&path, &bytes) {
            eprintln!("[team] could not write {}: {e}", path.display());
        }
    }
}

/// The site's answer to the link check: its members, who linked this server,
/// and the keys passes are signed with. Anyone gone loses their devices and
/// their open sockets now. An answer from a site older than teams carries no
/// `members` and changes nothing.
pub async fn apply(answer: &Value, sink: &Sink) {
    let Some(members) = answer.get("members").and_then(|m| serde_json::from_value::<Vec<TeamMember>>(m.clone()).ok())
    else {
        return;
    };
    let next = Roster {
        members,
        owner_id: answer["ownerId"].as_str().map(String::from),
        pass_keys: serde_json::from_value(answer["passKeys"].clone()).unwrap_or_default(),
    };
    let changed = {
        let mut held = ROSTER.lock().unwrap_or_else(|e| e.into_inner());
        let changed = held.as_ref().is_none_or(|r| r.members != next.members || r.owner_id != next.owner_id);
        *held = Some(next.clone());
        changed
    };
    if let Some(path) = file("team.json").await {
        if let Ok(bytes) = serde_json::to_vec_pretty(&next) {
            let _ = store::write_private_atomic(&path, &bytes);
        }
    }
    let ids: HashSet<String> = next.members.iter().map(|m| m.id.clone()).collect();
    revoke_except(&ids).await;
    if changed {
        let _ = sink.emit("team_changed", Value::Null);
    }
}

/// The link is gone: nobody but the owner may in.
pub async fn unlinked(sink: &Sink) {
    *ROSTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Roster::default());
    if let Some(path) = file("team.json").await {
        let _ = tokio::fs::remove_file(path).await;
    }
    revoke_except(&HashSet::new()).await;
    let _ = sink.emit("team_changed", Value::Null);
}

/// Drops every device and closes every socket of anyone not in `keep`.
async fn revoke_except(keep: &HashSet<String>) {
    {
        let _file = FILE.lock().await;
        let mut devices = read_devices().await;
        let before = devices.devices.len();
        devices.devices.retain(|d| keep.contains(&d.user));
        if devices.devices.len() != before {
            write_devices(&devices).await;
        }
    }
    let open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    for (user, close) in open.iter().flatten().map(|(_, v)| v) {
        if !keep.contains(user) {
            eprintln!("[team] closing a socket of {user}: no longer a member");
            close.notify_one();
        }
    }
}

/// Notes a member's socket, answering what closes it when they are removed.
pub fn opened(connection: u64, user: &str) -> Arc<tokio::sync::Notify> {
    let close = Arc::new(tokio::sync::Notify::new());
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(connection, (user.into(), close.clone()));
    close
}

pub fn closed(connection: u64) {
    if let Some(open) = OPEN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        open.remove(&connection);
    }
}

/// Whether anyone besides the owner is in the team, which is what makes
/// the minute check worth running often.
pub fn has_team() -> bool {
    roster().members.len() > 1
}

/// How a hello got in, and the device key to hand back where a pass did.
pub struct Admitted {
    pub caller: Caller,
    pub issued: Option<String>,
}

/// A teammate's hello: a pass for a device's first connect, or the device key
/// a pass earned. `None` where it carries neither, for the token to answer.
pub async fn admit(pass: Option<&str>, member: Option<&str>, device: Option<&str>, sink: &Sink) -> Option<Result<Admitted, String>> {
    load_roster().await;
    if let Some(key) = member.filter(|k| !k.is_empty()) {
        return Some(by_device(key).await);
    }
    let pass = pass.filter(|p| !p.is_empty())?;
    Some(by_pass(pass, device, sink).await)
}

async fn by_device(key: &str) -> Result<Admitted, String> {
    let _file = FILE.lock().await;
    let mut devices = read_devices().await;
    let hashed = hash(key);
    let Some(found) = devices.devices.iter_mut().find(|d| d.hash == hashed) else {
        return Err("this device was removed from the team".into());
    };
    let Some(member) = roster().members.into_iter().find(|m| m.id == found.user) else {
        return Err("you're no longer in this server's team".into());
    };
    // Rewritten at most hourly: a phone reconnects on every network change.
    if now().saturating_sub(found.last_used) > 3600 {
        found.last_used = now();
        write_devices(&devices).await;
    }
    Ok(Admitted { caller: Caller::Member(Author { id: member.id, name: member.name }), issued: None })
}

/// Whether a key is a current teammate's device key: the file and upload
/// routes take one where they take the token.
pub async fn knows_device(key: &str) -> bool {
    if !key.starts_with("drm_") {
        return false;
    }
    load_roster().await;
    by_device(key).await.is_ok()
}

#[derive(Deserialize)]
struct Claims {
    kid: String,
    aud: String,
    sub: String,
    exp: u64,
    iat: u64,
    jti: String,
    #[serde(default)]
    device: String,
}

async fn by_pass(pass: &str, device: Option<&str>, sink: &Sink) -> Result<Admitted, String> {
    let claims = match check_pass(pass, &roster()) {
        Err(Refusal::UnknownKey) => {
            // A rotated key: read the site again once before refusing.
            crate::org_link::refresh(sink).await;
            check_pass(pass, &roster()).map_err(|r| r.to_string())?
        }
        other => other.map_err(|r| r.to_string())?,
    };
    let linked = crate::org_link::linked_server_id().await;
    if linked.as_deref() != Some(claims.aud.as_str()) {
        return Err("that pass is for another server".into());
    }
    let mut member = roster().members.into_iter().find(|m| m.id == claims.sub);
    if member.is_none() {
        // Joined in the last minute: the site knows before this server does.
        crate::org_link::refresh(sink).await;
        member = roster().members.into_iter().find(|m| m.id == claims.sub);
    }
    let member = member.ok_or("you aren't in this server's team")?;
    {
        let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
        let used = used.get_or_insert_default();
        let t = now();
        used.retain(|_, exp| *exp > t);
        if used.insert(claims.jti.clone(), claims.exp).is_some() {
            return Err("that pass was already used".into());
        }
    }
    let key = format!("drm_{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let first = {
        let _file = FILE.lock().await;
        let mut devices = read_devices().await;
        let name = device.filter(|d| !d.is_empty()).unwrap_or(&claims.device);
        devices.devices.push(Device {
            hash: hash(&key),
            user: member.id.clone(),
            device: name.chars().take(80).collect(),
            created: now(),
            last_used: now(),
        });
        let first = !devices.seen.contains(&member.id);
        if first {
            devices.seen.push(member.id.clone());
        }
        write_devices(&devices).await;
        first
    };
    if first {
        // The owner hears of everyone a pass let in, which is what shows a
        // pass the site should never have signed.
        let _ = sink.emit("team_member_joined", json!({ "member": member }));
    }
    let _ = sink.emit("team_changed", Value::Null);
    Ok(Admitted { caller: Caller::Member(Author { id: member.id, name: member.name }), issued: Some(key) })
}

#[derive(Debug, PartialEq)]
enum Refusal {
    Malformed,
    UnknownKey,
    BadSignature,
    Expired,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::Malformed => "that pass can't be read",
            Refusal::UnknownKey => "that pass was signed by a key this server doesn't know",
            Refusal::BadSignature => "that pass isn't signed by drayhq.com",
            Refusal::Expired => "that pass has expired; connect again",
        })
    }
}

/// Signature and lifetime. The audience and membership are the caller's.
fn check_pass(pass: &str, roster: &Roster) -> Result<Claims, Refusal> {
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let (payload, signature) = pass.split_once('.').ok_or(Refusal::Malformed)?;
    let claims: Claims =
        serde_json::from_slice(&b64.decode(payload).map_err(|_| Refusal::Malformed)?).map_err(|_| Refusal::Malformed)?;
    let key = roster.pass_keys.iter().find(|k| k.kid == claims.kid).ok_or(Refusal::UnknownKey)?;
    let key = b64.decode(&key.key).map_err(|_| Refusal::UnknownKey)?;
    let signature = b64.decode(signature).map_err(|_| Refusal::Malformed)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(payload.as_bytes(), &signature)
        .map_err(|_| Refusal::BadSignature)?;
    let t = now();
    // A minute of clock skew either way.
    if claims.exp + 60 < t || claims.iat > t + 60 {
        return Err(Refusal::Expired);
    }
    Ok(claims)
}

/// The owner as an author, where this server knows who that is: the account
/// its app signed in with, or whoever linked it.
pub async fn owner_author() -> Option<Author> {
    if let Some(user) = crate::dray_account::signed_in_user().await {
        return Some(Author { id: user.id, name: user.name });
    }
    load_roster().await;
    let roster = roster();
    let id = roster.owner_id?;
    let name = roster.members.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_default();
    Some(Author { id, name })
}

/// Whoever is acting now, as recorded on what they do. None for the owner
/// of a server that knows no account, which every reader takes as the owner.
pub async fn actor() -> Option<Author> {
    match caller() {
        Caller::Member(author) => Some(author),
        Caller::Owner => owner_author().await,
    }
}

/// How a bot's act notes name whoever acted: their name on a server with a
/// team, "the user" on a server of one, as before teams.
pub async fn who_acts() -> String {
    if !has_team() {
        return "the user".into();
    }
    match actor().await.map(|a| a.name.trim().to_string()).filter(|n| !n.is_empty()) {
        Some(name) => name,
        None => "the user".into(),
    }
}

/// Each session's newest prompt's author, so a task its agent starts is
/// credited to whoever that agent was answering. In memory: a restart loses
/// only the credit of tasks started before the next prompt.
/// `None` as a value is the owner; a session missing has had no prompt noted.
static LAST_AUTHOR: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// Notes who sent a session's newest prompt; `None` is the owner.
pub fn note_prompt(session_id: &str, author: Option<&Author>) {
    let mut held = LAST_AUTHOR.lock().unwrap_or_else(|e| e.into_inner());
    held.get_or_insert_default().insert(session_id.into(), author.map(|a| a.id.clone()));
}

fn last_author(session_id: &str) -> Option<Option<String>> {
    LAST_AUTHOR.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|h| h.get(session_id).cloned())
}

/// Who a new session is credited to: a teammate starting it themselves, or
/// for an agent's task, whoever its parent was last answering. `None` is the
/// owner, so a server with no team writes nothing new.
pub async fn creator(parent: Option<&str>) -> Option<String> {
    if let Caller::Member(author) = caller() {
        return Some(author.id);
    }
    let parent = parent?;
    if let Some(noted) = last_author(parent) {
        return noted;
    }
    store::get_session_index_item(parent).await.ok().flatten().and_then(|item| item.created_by)
}

/// Whether a phone of `user` (`None` the owner) hears of `session_id`: on a
/// server with a team, only a session they started or last wrote to. On a
/// server of one, everything, as before teams.
pub async fn concerns(session_id: &str, user: Option<&str>) -> bool {
    if !has_team() {
        return true;
    }
    let wrote = last_author(session_id).is_some_and(|noted| noted.as_deref() == user);
    let started = store::get_session_index_item(session_id).await.ok().flatten().map(|i| i.created_by);
    wrote || started.is_some_and(|by| by.as_deref() == user)
}

/// Commands a member may call: reading and working with sessions, bots and
/// projects. Everything else changes the server itself — its settings, its
/// agent logins, its vault, its updates, its links — and stays the owner's.
/// Deny by default, so a command added later is the owner's until named here.
pub fn member_may(cmd: &str) -> bool {
    matches!(
        cmd,
        // Reading
        "live_state" | "list_session_index_items" | "session_index_item" | "get_session_by_id" | "get_session_page"
            | "get_session_calls" | "get_session_since" | "list_subagents" | "list_attachments" | "fx_subagent_events"
            | "session_keeps_children" | "worktree_disposition" | "held_session_flags" | "parent_reports"
            | "bot_answers" | "bot_stalls" | "bot_previews" | "bot_task_reply" | "list_bots" | "list_routines"
            | "list_local_servers" | "list_projects" | "agent_availability" | "list_models" | "list_drafts"
            | "team_members" | "bot_learned_diff" | "list_slash_commands" | "agent_accounts" | "merge_access"
            | "get_integrations" | "list_issue_filters" | "fetch_issue_asset" | "transcription_status"
            // The changes panel, files and PRs of a session
            | "changes_since" | "file_change" | "head_tree" | "work_status" | "log_commits" | "log_branch_commits"
            | "repo_checkouts" | "list_branches" | "search_files" | "warm_file_index" | "list_dir"
            | "read_attachments" | "read_file" | "prs_for_branch" | "pr_marks" | "pr_detail" | "pr_search" | "list_issues"
            | "get_issue"
            // Working
            | "send_msg" | "start_pr_session" | "interrupt_session" | "stop_task" | "switch_agent" | "cancel_queued"
            | "respond_permission" | "answer_questions" | "react_to_message" | "mark_session_read"
            | "set_session_flags" | "hold_session_flags" | "hold_session_settle" | "unhold_session_flags"
            | "release_held_flag" | "flush_held_flags" | "rename_session" | "delete_session" | "fork_session"
            | "set_auto_continue" | "remove_session_worktree" | "approve_issue" | "merge_pr" | "mark_pr_ready"
            | "nudge_bot" | "auto_merge_card" | "send_issue_to_bot" | "start_bot" | "save_draft"
            | "create_draft" | "delete_draft" | "transcribe_upload" | "push_register" | "push_unregister"
            // An app's own counters, which say nothing about the server
            | "analytics_identity" | "analytics_setting" | "track_feature" | "track_render_error"
            | "track_active_day" | "track_sign_in_gate" | "island_opened"
    )
}

/// Whether a member may send to, stop or answer for a session: one they
/// started, or a bot's chat, which is the team's. Anyone else's task they
/// read only.
pub async fn member_may_drive(member: &Author, item: &store::SessionIndexItem) -> bool {
    item.created_by.as_deref() == Some(member.id.as_str()) || crate::bots::bot_at(&item.cwd).await.is_some()
}

/// Commands that act on one session, named by `sessionId`, which a member
/// may call only on a session [`member_may_drive`] allows.
const DRIVES: &[&str] = &[
    "send_msg",
    "interrupt_session",
    "stop_task",
    "switch_agent",
    "cancel_queued",
    "respond_permission",
    "answer_questions",
    "set_session_flags",
    "rename_session",
    "delete_session",
    "set_auto_continue",
    "remove_session_worktree",
    "hold_session_flags",
    "hold_session_settle",
    "unhold_session_flags",
    "approve_issue",
    "merge_pr",
    "mark_pr_ready",
];

/// The refusal a member gets, or `None` where the call may go ahead. The
/// owner is never refused.
pub async fn judge(cmd: &str, args: &Value) -> Option<String> {
    let Caller::Member(member) = caller() else { return None };
    if !member_may(cmd) {
        return Some("Only the server's owner can do that.".into());
    }
    if let Some(problem) = outside(cmd, args).await {
        return Some(problem);
    }
    if !DRIVES.contains(&cmd) {
        return None;
    }
    let Some(session_id) = args.get("sessionId").and_then(Value::as_str) else { return None };
    // A new session's id names nothing yet, and starting one is allowed.
    let item = store::get_session_index_item(session_id).await.ok().flatten()?;
    if member_may_drive(&member, &item).await {
        return None;
    }
    load_roster().await;
    let name = match &item.created_by {
        Some(id) => roster().members.into_iter().find(|m| &m.id == id).map(|m| m.name),
        None => owner_author().await.map(|a| a.name),
    };
    Some(match name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
        Some(name) => format!("This is {name}'s task. You can read it but not change it."),
        None => "This is someone else's task. You can read it but not change it.".into(),
    })
}

/// Whether a member's call names a place outside the server's projects and
/// sessions: a `cwd` elsewhere, a `..` in a folder, an image path outside
/// the attachments. Members work in what the owner attached, not anywhere on
/// the machine.
async fn outside(cmd: &str, args: &Value) -> Option<String> {
    use std::path::{Component, Path};
    let climbs = |p: &str| Path::new(p).components().any(|c| matches!(c, Component::ParentDir));
    if let Some(dir) = args.get("dir").and_then(Value::as_str) {
        if climbs(dir) {
            return Some("That folder is outside this project.".into());
        }
    }
    if cmd == "read_attachments" {
        let home = store::get_home_app_dir().await.ok()?.join("attachments");
        let paths = args.get("paths").and_then(Value::as_array).cloned().unwrap_or_default();
        let ok = paths.iter().filter_map(Value::as_str).all(|p| !climbs(p) && Path::new(p).starts_with(&home));
        return (!ok).then(|| "Only attachments can be read here.".into());
    }
    // A file read names its path where other calls name a folder.
    let named = if cmd == "read_file" { args.get("path") } else { args.get("cwd") };
    let cwd = named.and_then(Value::as_str).filter(|c| !c.is_empty())?;
    if climbs(cwd) {
        return Some("That's outside this server's projects.".into());
    }
    let mut roots: Vec<String> = crate::projects::list_projects().await.map(|ps| ps.into_iter().map(|p| p.path).collect()).unwrap_or_default();
    roots.extend(store::read_index().await.unwrap_or_default().into_iter().map(|i| i.cwd));
    if let Ok(home) = store::get_home_app_dir().await {
        // Bots' folders, where their chats run.
        roots.push(home.join("bots").to_string_lossy().into_owned());
    }
    let inside = roots.iter().any(|root| !root.is_empty() && Path::new(cwd).starts_with(root));
    (!inside).then(|| "That's outside this server's projects.".into())
}

/// `team_members`: everyone in this server's team, who owns it, and who the
/// asker is, so an app can draw faces and tell its own messages apart.
pub async fn members() -> Value {
    load_roster().await;
    let roster = roster();
    let you = actor().await;
    json!({
        "members": roster.members,
        "ownerId": roster.owner_id,
        "you": you,
        "owner": caller() == Caller::Owner,
    })
}

/// `team_devices`: the owner's list of teammates' devices, for Remove.
pub async fn devices() -> Value {
    load_roster().await;
    let roster = roster();
    let devices = read_devices().await;
    let rows: Vec<Value> = devices
        .devices
        .iter()
        .map(|d| {
            let member = roster.members.iter().find(|m| m.id == d.user);
            json!({
                "id": &d.hash[..16],
                "user": d.user,
                "name": member.map(|m| m.name.clone()),
                "image": member.and_then(|m| m.image.clone()),
                "device": d.device,
                "lastUsed": d.last_used,
            })
        })
        .collect();
    json!({ "devices": rows })
}

/// `team_forget_device`: the owner removes one device here, at once, without
/// the site. Its sockets close; its key never works again.
pub async fn forget_device(id: &str, sink: &Sink) -> Result<(), String> {
    let user = {
        let _file = FILE.lock().await;
        let mut devices = read_devices().await;
        let Some(at) = devices.devices.iter().position(|d| d.hash.starts_with(id) && id.len() >= 16) else {
            return Err("no such device".into());
        };
        let gone = devices.devices.remove(at);
        write_devices(&devices).await;
        gone.user
    };
    // Every socket of that user closes; their other devices reconnect at once
    // with their own keys.
    let open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    for (owner, close) in open.iter().flatten().map(|(_, v)| v) {
        if *owner == user {
            close.notify_one();
        }
    }
    drop(open);
    let _ = sink.emit("team_changed", Value::Null);
    Ok(())
}

/// The org link's check, every 30s while anyone besides the owner is in the
/// team and every five minutes otherwise. It is what reports this server's
/// address to teammates and what ends a removed member's access, so 30s
/// keeps a removal inside the minute.
pub async fn run(sink: Sink) {
    load_roster().await;
    loop {
        crate::org_link::refresh(&sink).await;
        let wait = if has_team() { Duration::from_secs(30) } else { Duration::from_secs(300) };
        // Woken too: a fresh link, and Remote access coming up, are worth a check now.
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = WAKE.notified() => {}
        }
    }
}

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Runs [`run`]'s check now rather than at its next turn.
pub fn wake() {
    WAKE.notify_one();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(claims: Value, seed: [u8; 32]) -> (String, PassKey) {
        use ring::signature::KeyPair;
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let payload = b64.encode(claims.to_string());
        let signature = b64.encode(pair.sign(payload.as_bytes()).as_ref());
        (format!("{payload}.{signature}"), PassKey { kid: "k1".into(), key: b64.encode(pair.public_key().as_ref()) })
    }

    fn claims(exp: u64) -> Value {
        json!({ "v": 1, "kid": "k1", "aud": "srv", "sub": "u1", "name": "Sam", "image": null,
                "device": "Pixel", "iat": now(), "exp": exp, "jti": "j1" })
    }

    #[test]
    fn checks_a_pass_signed_by_a_known_key() {
        let (pass, key) = signed(claims(now() + 300), [7; 32]);
        let roster = Roster { pass_keys: vec![key], ..Default::default() };
        let got = check_pass(&pass, &roster).unwrap();
        assert_eq!((got.aud.as_str(), got.sub.as_str(), got.device.as_str()), ("srv", "u1", "Pixel"));
    }

    #[test]
    fn refuses_a_forged_expired_or_unknown_pass() {
        let (pass, key) = signed(claims(now() + 300), [7; 32]);
        let (_, other) = signed(claims(now() + 300), [8; 32]);
        let roster = Roster { pass_keys: vec![PassKey { kid: "k1".into(), key: other.key }], ..Default::default() };
        assert_eq!(check_pass(&pass, &roster).err(), Some(Refusal::BadSignature));

        let roster = Roster { pass_keys: vec![key.clone()], ..Default::default() };
        let (old, _) = signed(claims(now() - 120), [7; 32]);
        assert_eq!(check_pass(&old, &roster).err(), Some(Refusal::Expired));

        assert_eq!(check_pass(&pass, &Roster::default()).err(), Some(Refusal::UnknownKey));
        // A payload altered after signing.
        let (payload, signature) = pass.split_once('.').unwrap();
        let mut body: Value = serde_json::from_slice(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
        body["sub"] = json!("someone-else");
        let tampered = format!("{}.{signature}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body.to_string()));
        assert_eq!(check_pass(&tampered, &roster).err(), Some(Refusal::BadSignature));
    }

    /// A pass apps/web's `signPass` made (secret `fixture-secret`, iat 1000),
    /// so the two ends can't drift on the format. Long expired, which is
    /// checked after the signature: `Expired` means the signature held.
    #[test]
    fn checks_a_pass_the_site_signed() {
        let pass = "eyJ2IjoxLCJraWQiOiI3cGlTM1FxTUx0ciIsImF1ZCI6InNydiIsInN1YiI6InUxIiwibmFtZSI6IlNhbSIsImltYWdlIjpudWxsLCJkZXZpY2UiOiJQaXhlbCIsImlhdCI6MTAwMCwiZXhwIjoxMzAwLCJqdGkiOiJjMTEyZDE4Mi01YWQ2LTRlMmYtYmE2MC1iNzM4NjlkNjBkZDgifQ.AosS3Zca34BjSscuFZxlNolp39RAJiKnFc6CoSuCeMSs8NJIlfpJAvymsM5dqSBCAqe5Zz9r2Vsj1QW4Q4ZfAw";
        let key = PassKey { kid: "7piS3QqMLtr".into(), key: "aNl7GSe2y7PITTZoDozk-1CJmwpPp8ScVJNCV_b4oyw".into() };
        let roster = Roster { pass_keys: vec![key.clone()], ..Default::default() };
        assert_eq!(check_pass(pass, &roster).err(), Some(Refusal::Expired));
        let wrong = Roster { pass_keys: vec![PassKey { key: key.key.replace('a', "b"), ..key }], ..Default::default() };
        assert_ne!(check_pass(pass, &wrong).err(), Some(Refusal::Expired));
    }

    #[test]
    fn members_may_not_change_the_server() {
        for cmd in ["send_msg", "list_session_index_items", "get_session_page", "team_members"] {
            assert!(member_may(cmd), "{cmd}");
        }
        for cmd in ["save_secret", "add_agent_account", "update_server", "org_link_start", "set_remote_access", "read_doc", "add_project", "mcp_pair", "set_share_machines", "a_command_added_later"] {
            assert!(!member_may(cmd), "{cmd}");
        }
    }
}
