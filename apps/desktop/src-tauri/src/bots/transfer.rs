//! Moving a bot to another server (#1862): Edit bot's Runs on. The data moves,
//! never the tasks. The old server packs the bot — its folder whole, history
//! included, its entry, routines, library, and its open chat's logs and
//! pictures — into one file; the app carries it across; the new server makes
//! a new bot from it, with new ids, since the old one may stay. The old bot is
//! deleted where it has no unsettled task, and otherwise stays to see its
//! tasks through, its routines paused so they don't run twice.
//!
//! The agent's own conversation is not carried: each CLI keeps it under paths
//! of its own on the old machine. The moved chat's newest session is marked
//! switched instead, so its first send starts the agent afresh with the chat
//! replayed to it, the way a task's agent switch does.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{bots_dir, chat_sessions, name_free, read_list, save_list, user_name_path, Bot, BOTS_CHANGED, BOTS_LOCK};
use crate::events::{AgentEvent, AgentEventPayload};
use crate::routines::Routine;
use crate::session::manager;
use crate::sink::Sink;
use crate::store::{self, SessionIndexItem, SessionStatus};
use crate::Fail;

/// Bumped when a reader of the last format could not read the new one.
const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const FOLDER: &str = "folder";
const SESSIONS: &str = "sessions";
const ATTACHMENTS: &str = "attachments";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: u32,
    bot: Bot,
    routines: Vec<Routine>,
    library: serde_json::Value,
    user_name: Option<String>,
    /// The open chat, oldest session first.
    chats: Vec<Chat>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Chat {
    session: SessionIndexItem,
    /// Where its log's pictures lived, to point them at their new place.
    attachments_dir: String,
}

/// A packed bot, waiting on the server that packed it to be carried away.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct BotExport {
    /// Under `attachments`, so `/file` serves it.
    pub path: String,
    pub bytes: u64,
}

/// What became of the bot left behind once its copy landed.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct BotLeft {
    /// Kept for its unsettled tasks, routines paused; else deleted.
    pub kept: bool,
    pub tasks: u32,
}

/// Every file under `dir`, relative, symlinks left out: a bot's folder links
/// `.agents/skills` to `.claude/skills`, which its next spawn links again.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir.join(&rel)) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let rel = rel.join(entry.file_name());
            if kind.is_dir() {
                stack.push(rel);
            } else if kind.is_file() {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

fn write_tar(manifest: &Manifest, files: Vec<(String, PathBuf)>, out: impl Write) -> Result<()> {
    let gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
    let mut tar = tar::Builder::new(gz);
    tar.mode(tar::HeaderMode::Deterministic);
    let body = serde_json::to_vec_pretty(manifest)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(body.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    tar.append_data(&mut header, MANIFEST, body.as_slice())?;
    for (name, path) in files {
        let mut file = std::fs::File::open(&path).with_context(|| format!("could not read {}", path.display()))?;
        tar.append_file(&name, &mut file).with_context(|| format!("could not pack {}", path.display()))?;
    }
    tar.into_inner()?.finish()?.flush()?;
    Ok(())
}

fn tar_name(parts: &[&str], rel: &Path) -> String {
    let mut name = parts.join("/");
    for c in rel.components() {
        name.push('/');
        name.push_str(&c.as_os_str().to_string_lossy());
    }
    name
}

/// Packs bot `id` for a move: refused while its chat is mid-turn, since the
/// agent is still writing what would be read.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn export_bot(id: String) -> Result<BotExport, Fail> {
    Ok(export(id).await?)
}

async fn export(id: String) -> Result<BotExport> {
    let bot = read_list().await?.into_iter().find(|b| b.id == id).context("no such bot here")?;
    let chats = chat_sessions(&bot.path).await?;
    for chat in &chats {
        if manager().turn_in_flight(&chat.session_id).await {
            bail!("{} is mid-reply. Move it once it's done.", bot.name);
        }
    }
    let home = store::get_home_app_dir().await?;
    let mut files = Vec::new();
    let folder = PathBuf::from(&bot.path);
    for rel in files_under(&folder) {
        files.push((tar_name(&[FOLDER], &rel), folder.join(&rel)));
    }
    let mut kept = Vec::new();
    for chat in chats {
        let id = chat.session_id.clone();
        let log = store::get_session_path(&id).await?;
        if log.is_file() {
            files.push((format!("{SESSIONS}/{id}.jsonl"), log));
        }
        let pictures = home.join(ATTACHMENTS).join(&id);
        for rel in files_under(&pictures) {
            files.push((tar_name(&[ATTACHMENTS, &id], &rel), pictures.join(&rel)));
        }
        kept.push(Chat { session: chat, attachments_dir: pictures.to_string_lossy().into_owned() });
    }
    let manifest = Manifest {
        format: FORMAT,
        routines: crate::routines::list(Some(&bot.id)).await?,
        library: crate::library::export(&bot.id).await?,
        user_name: tokio::fs::read_to_string(user_name_path().await?).await.ok(),
        chats: kept,
        bot,
    };
    let dir = home.join(ATTACHMENTS).join("exports").join(uuid::Uuid::now_v7().to_string());
    tokio::fs::create_dir_all(&dir).await?;
    let path = dir.join("bot.tar.gz");
    let out = std::fs::File::create(&path)?;
    let packed = tokio::task::spawn_blocking(move || write_tar(&manifest, files, out)).await.context("the packer stopped")?;
    if let Err(e) = packed {
        tokio::fs::remove_dir_all(&dir).await.ok();
        return Err(e);
    }
    let bytes = tokio::fs::metadata(&path).await?.len();
    Ok(BotExport { path: path.to_string_lossy().into_owned(), bytes })
}

/// Removes a packed bot or an uploaded one, once carried or given up on. Only
/// a file under this server's `attachments`.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn drop_bot_export(path: String) -> Result<(), Fail> {
    let file = within_attachments(&path).await?;
    if let Some(dir) = file.parent() {
        tokio::fs::remove_dir_all(dir).await.ok();
    }
    Ok(())
}

async fn within_attachments(path: &str) -> Result<PathBuf> {
    let root = crate::platform::canonicalize(&store::get_home_app_dir().await?.join(ATTACHMENTS)).await?;
    let file = crate::platform::canonicalize(path).await.context("no such file")?;
    if !file.starts_with(&root) || !file.is_file() {
        bail!("not a packed bot");
    }
    Ok(file)
}

/// Removes `dir` on drop: a failed import leaves nothing half made.
struct Undo(Vec<PathBuf>);

impl Drop for Undo {
    fn drop(&mut self) {
        for path in &self.0 {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(path);
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Makes a new bot here from a packed one uploaded to `path`.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn import_bot(path: String, sink: Sink) -> Result<Bot, Fail> {
    Ok(import(path, sink).await?)
}

async fn import(path: String, sink: Sink) -> Result<Bot> {
    let file = within_attachments(&path).await?;
    let home = store::get_home_app_dir().await?;
    let staging = home.join("imports").join(uuid::Uuid::now_v7().to_string());
    tokio::fs::create_dir_all(&staging).await?;
    let mut undo = Undo(vec![staging.clone()]);
    let input = std::fs::File::open(&file)?;
    let into = staging.clone();
    tokio::task::spawn_blocking(move || crate::archive::unpack(input, &into)).await.context("the unpacker stopped")??;
    let manifest: Manifest = serde_json::from_slice(&tokio::fs::read(staging.join(MANIFEST)).await.context("not a packed bot")?)
        .context("this packed bot is not one this build reads")?;
    if manifest.format > FORMAT {
        bail!("this bot was packed by a newer Dray; update this server");
    }

    let _guard = BOTS_LOCK.lock().await;
    let mut bots = read_list().await?;
    name_free(&bots, &manifest.bot.name, None)?;
    let id = uuid::Uuid::now_v7().to_string();
    let dir = bots_dir().await?.join(&id);
    tokio::fs::create_dir_all(dir.parent().context("no bots folder")?).await?;
    match tokio::fs::rename(staging.join(FOLDER), &dir).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => tokio::fs::create_dir_all(&dir).await?,
        Err(e) => return Err(anyhow::Error::from(e).context("could not place the bot's folder")),
    }
    undo.0.push(dir.clone());
    let path = dir.to_string_lossy().into_owned();

    let mut items = Vec::new();
    let newest = manifest.chats.len().saturating_sub(1);
    for (at, chat) in manifest.chats.iter().enumerate() {
        let old = &chat.session.session_id;
        let new = uuid::Uuid::new_v4().to_string();
        let to_dir = home.join(ATTACHMENTS).join(&new);
        let pictures = staging.join(ATTACHMENTS).join(old);
        if pictures.is_dir() {
            tokio::fs::create_dir_all(to_dir.parent().context("no attachments folder")?).await?;
            tokio::fs::rename(&pictures, &to_dir).await?;
            undo.0.push(to_dir.clone());
        }
        let text = tokio::fs::read_to_string(staging.join(SESSIONS).join(format!("{old}.jsonl"))).await.unwrap_or_default();
        // A line this build can't read is dropped rather than the move: the
        // conversation is what matters, and a newer event draws nothing here.
        let mut events: Vec<AgentEvent> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        store::repoint_events(&mut events, &new, Path::new(&chat.attachments_dir), &to_dir, &chat.session.cwd);
        let harness = chat.session.harness;
        if at == newest {
            let seq = events.iter().map(|e| e.seq).max().map_or(0, |s| s + 1);
            events.push(AgentEvent::mint(
                new.clone(),
                harness,
                seq,
                None,
                None,
                AgentEventPayload::AgentSwitched { from: harness, to: harness, resumed: false },
            ));
        }
        let body: String =
            events.iter().map(|e| serde_json::to_string(e).map(|s| format!("{s}\n"))).collect::<Result<Vec<_>, _>>()?.concat();
        let log = store::get_session_path(&new).await?;
        tokio::fs::write(&log, body).await?;
        undo.0.push(log);

        let mut item = chat.session.clone();
        item.session_id = new;
        item.cwd = path.clone();
        item.project_path = path.clone();
        item.status = SessionStatus::Idle;
        item.archived = false;
        item.thread_id = None;
        item.fork_from = None;
        item.parent_session_id = None;
        item.adopted_by = None;
        item.need = None;
        item.continue_at = None;
        item.routine_run = None;
        item.other_agents = Vec::new();
        item.switched = at == newest;
        items.push(item);
    }

    let bot = Bot { id: id.clone(), path: path.clone(), greeting: Vec::new(), auto_merge: None, welcome: None, ..manifest.bot.clone() };
    for item in &items {
        store::append_session_index_item(item.clone()).await?;
    }
    bots.push(bot.clone());
    save_list(&bots).await?;
    // Landed: from here a failure costs a piece of it, never the bot.
    undo.0.retain(|p| p == &staging);
    drop(undo);

    if let Err(e) = crate::routines::adopt(&id, manifest.routines).await {
        eprintln!("[bot move] routines not carried over: {e:#}");
    }
    if let Err(e) = crate::library::adopt(&id, manifest.library, &manifest.bot.path, &path).await {
        eprintln!("[bot move] library not carried over: {e:#}");
    }
    if let Some(name) = manifest.user_name.filter(|n| !n.trim().is_empty()) {
        let at = user_name_path().await?;
        if !at.exists() {
            store::write_atomic(&at, name).await.ok();
        }
    }
    tokio::fs::remove_dir_all(file.parent().unwrap_or(&file)).await.ok();
    sink.emit(BOTS_CHANGED, serde_json::Value::Null).ok();
    for item in &items {
        sink.emit(crate::orchestration::SESSION_CHANGED, item).ok();
    }
    Ok(bot)
}

/// Settles what is left of bot `id` here once its copy landed elsewhere:
/// deleted where it has no unsettled task, else kept for them, its routines
/// paused and its name "<name> Local", so the copy keeps the name and the
/// sidebar never shows two of one ("Dev" and "Dev Local", Yogesh's pick over
/// a mark). `export` is the packed file, removed either way.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn leave_bot(id: String, export: Option<String>, sink: Sink) -> Result<BotLeft, Fail> {
    if let Some(export) = export {
        drop_bot_export(export).await.ok();
    }
    let bots = read_list().await?;
    let bot = bots.iter().find(|b| b.id == id).context("no such bot here")?.clone();
    let tasks = open_tasks(&bot).await?;
    if tasks == 0 {
        super::delete_bot(id, sink).await?;
        return Ok(BotLeft { kept: false, tasks });
    }
    crate::routines::pause_bot(&bot.id).await?;
    sink.emit(crate::routines::ROUTINES_CHANGED, ()).ok();
    let local = local_name(&bot.name, |name| bots.iter().any(|b| b.id != bot.id && super::same_name(&b.name, name)));
    if let Err(e) = super::rename_bot(&bot.id, &local, &sink).await {
        eprintln!("[bot move] {} kept but not renamed: {e:#}", bot.name);
    }
    sink.emit(BOTS_CHANGED, serde_json::Value::Null).ok();
    Ok(BotLeft { kept: true, tasks })
}

/// "<name> Local", numbered where another bot here holds that name already.
fn local_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = format!("{} Local", name.trim());
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base} {n}")).find(|candidate| !taken(candidate)).expect("some number is free")
}

/// Unsettled tasks under any of the bot's chats, here and on other machines.
async fn open_tasks(bot: &Bot) -> Result<u32> {
    let index = store::read_index().await?;
    let chats: Vec<String> = index.iter().filter(|i| super::same_dir(&i.cwd, &bot.path)).map(|i| i.session_id.clone()).collect();
    let mut n = 0;
    for item in index.iter().filter(|i| !i.archived && i.routine_run.is_none() && !super::same_dir(&i.cwd, &bot.path)) {
        if super::bot_chat_of(item).await.is_some_and(|c| chats.contains(&c.session_id)) {
            n += 1;
        }
    }
    let far = crate::remote_reports::tracked_under(&chats).await;
    let settled: Vec<&str> = index.iter().filter(|i| i.archived).map(|i| i.session_id.as_str()).collect();
    n += far.iter().filter(|c| !settled.contains(&c.as_str())).count();
    Ok(n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-bot-move-{name}-{}", uuid::Uuid::now_v7().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The bot kept for its tasks is "<name> Local", numbered past any taken.
    #[test]
    fn the_bot_left_behind_is_named_local() {
        assert_eq!(local_name("Dev", |_| false), "Dev Local");
        assert_eq!(local_name(" Dev ", |n| n == "Dev Local"), "Dev Local 2");
        assert_eq!(local_name("Dev", |n| n == "Dev Local" || n == "Dev Local 2"), "Dev Local 3");
    }

    /// The folder packs whole, history included, and its skills link is left
    /// for the next spawn to make again: the unpacker refuses any link.
    #[cfg(unix)]
    #[test]
    fn a_bot_folder_packs_without_its_links_and_unpacks_whole() {
        let folder = scratch("folder");
        std::fs::create_dir_all(folder.join(".git/objects/ab")).unwrap();
        std::fs::create_dir_all(folder.join("memory")).unwrap();
        std::fs::create_dir_all(folder.join(".claude/skills/deploy")).unwrap();
        std::fs::write(folder.join("AGENTS.md"), "Ships the site.\n").unwrap();
        std::fs::write(folder.join(".git/objects/ab/cdef"), b"blob").unwrap();
        std::fs::write(folder.join("memory/2026-12-06-pricing.md"), "$12 a month").unwrap();
        std::fs::write(folder.join(".claude/skills/deploy/SKILL.md"), "how").unwrap();
        std::fs::create_dir_all(folder.join(".agents")).unwrap();
        std::os::unix::fs::symlink(folder.join(".claude/skills"), folder.join(".agents/skills")).unwrap();

        let rels = files_under(&folder);
        assert!(rels.iter().all(|r| !r.starts_with(".agents")), "{rels:?}");
        assert_eq!(rels.len(), 4);

        let bot = Bot {
            id: "b1".into(),
            name: "Ops".into(),
            path: folder.to_string_lossy().into_owned(),
            created: "2026-12-06T00:00:00Z".into(),
            avatar: None,
            welcome: None,
            greeting: Vec::new(),
            order: None,
            auto_merge: None,
            first_pick: None,
            unknown: Default::default(),
        };
        let manifest =
            Manifest { format: FORMAT, bot, routines: Vec::new(), library: serde_json::Value::Null, user_name: Some("Sam".into()), chats: Vec::new() };
        let files = rels.iter().map(|r| (tar_name(&[FOLDER], r), folder.join(r))).collect();
        let mut packed = Vec::new();
        write_tar(&manifest, files, &mut packed).unwrap();

        let out = scratch("out");
        crate::archive::unpack(packed.as_slice(), &out).unwrap();
        assert_eq!(std::fs::read_to_string(out.join("folder/AGENTS.md")).unwrap(), "Ships the site.\n");
        assert_eq!(std::fs::read(out.join("folder/.git/objects/ab/cdef")).unwrap(), b"blob");
        assert_eq!(std::fs::read_to_string(out.join("folder/memory/2026-12-06-pricing.md")).unwrap(), "$12 a month");
        let read: Manifest = serde_json::from_slice(&std::fs::read(out.join(MANIFEST)).unwrap()).unwrap();
        assert_eq!((read.bot.name.as_str(), read.user_name.as_deref()), ("Ops", Some("Sam")));
        std::fs::remove_dir_all(folder).unwrap();
        std::fs::remove_dir_all(out).unwrap();
    }
}
