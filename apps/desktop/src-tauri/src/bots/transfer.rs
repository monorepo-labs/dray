//! Moving a bot to another server (#1862): Edit bot's Runs on. The data moves,
//! never the tasks. The old server packs the bot — its folder whole, history
//! included, its entry, routines, library, and its open chat's logs and
//! pictures — into one file; the app carries it across; the new server makes
//! a new bot from it, with new ids, since the old one may stay. The old bot is
//! deleted where nothing is still coming back to it, and otherwise stays to
//! see its tasks through, its routines paused so they don't run twice.
//!
//! Exactly one copy runs at any point, whoever quits or drops out (#2491):
//!
//! 1. [`begin`] stops the old bot ([`moving`]) and packs it.
//! 2. [`receive`] unpacks it on the new server, listed nowhere.
//! 3. [`leave`] gives the old bot up, in one write. Refused where anything
//!    here changed since the pack, or the move lapsed.
//! 4. [`finish`] lists the copy.
//!
//! The app asks [`drop_move`] what became of any move it did not see through:
//! given up, it is finished; otherwise it is undone, and can't be given up
//! any more. Steps 3 and 4 may be asked for again and answer the same.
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

use super::{bots_dir, chat_sessions, moving, name_free, read_list, save_list, user_name_path, Bot, BOTS_CHANGED, BOTS_LOCK};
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
/// Packed bots waiting to be carried, under `attachments` so `/file` serves them.
const EXPORTS: &str = "exports";
/// In `moves/<move>/`: the old server's note that it gave the bot up, and the
/// new one's copy before and after it is listed.
const LEFT: &str = "left.json";
const ARRIVED: &str = "arrived";
const ARRIVAL: &str = "arrival.json";
const LANDED: &str = "landed.json";

/// One step of any move at a time, so one asked for twice, or undone while it
/// runs, sees the other's end.
static MOVES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    /// Kept for its unsettled tasks or an answer still coming, routines
    /// paused; else deleted.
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

/// Why a bot with a turn running, or a message waiting for one, stays put.
pub(super) fn mid_reply(name: &str) -> String {
    format!("{name} is mid-reply. Move it once it's done.")
}

/// A move's id names a folder, so only an id.
fn checked(move_id: &str) -> Result<&str> {
    uuid::Uuid::parse_str(move_id).context("not a move")?;
    Ok(move_id)
}

async fn move_dir(move_id: &str) -> Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join("moves").join(checked(move_id)?))
}

async fn export_dir(move_id: &str) -> Result<PathBuf> {
    Ok(store::get_home_app_dir().await?.join(ATTACHMENTS).join(EXPORTS).join(checked(move_id)?))
}

/// Starts move `move_id` of bot `id`: stops it and packs it. Refused while a
/// turn runs, the bot's or one of its routines'.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn begin_bot_move(id: String, move_id: String) -> Result<BotExport, Fail> {
    Ok(begin(id, &move_id).await?)
}

async fn begin(id: String, move_id: &str) -> Result<BotExport> {
    let out = export_dir(move_id).await?;
    let _guard = MOVES.lock().await;
    let bot = read_list().await?.into_iter().find(|b| b.id == id).context("no such bot here")?;
    // Stopped before the look for a turn: a send between the two would open one.
    moving::freeze(move_id, &bot)?;
    let packed = async {
        idle(&bot).await?;
        export(bot, move_id, &out).await
    }
    .await;
    if packed.is_err() {
        moving::thaw(move_id);
        tokio::fs::remove_dir_all(&out).await.ok();
    }
    packed
}

/// Refuses while the bot, or a run of one of its routines, has a turn open or
/// a message waiting for one.
async fn idle(bot: &Bot) -> Result<()> {
    if crate::routines::running(&bot.id).await? {
        bail!("{} is running a routine. Move it once it's done.", bot.name);
    }
    let index = store::read_index().await?;
    for item in index.iter().filter(|i| !i.archived && super::same_dir(&i.cwd, &bot.path)) {
        let id = &item.session_id;
        if manager().lock_idle(id).await.is_err() || super::talk::asked(id) {
            bail!(mid_reply(&bot.name));
        }
    }
    if super::since_waiting(&bot.path) {
        bail!(mid_reply(&bot.name));
    }
    Ok(())
}

/// Everything a move takes, as it stands: changed since the pack, giving the
/// bot up would lose the change.
async fn print_of(manifest: &Manifest, files: &[(String, PathBuf)]) -> Result<u64> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&(&manifest.bot, &manifest.routines, &manifest.library))?.hash(&mut hasher);
    let files = files.to_vec();
    tokio::task::spawn_blocking(move || {
        // Git rewrites its index on a mere look.
        for (name, path) in files.iter().filter(|(name, _)| name != "folder/.git/index") {
            let at = std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok()));
            (name, at).hash(&mut hasher);
        }
        hasher.finish()
    })
    .await
    .context("the packer stopped")
}

/// What a move of `bot` takes: its manifest, and each file under its name there.
async fn contents(bot: Bot) -> Result<(Manifest, Vec<(String, PathBuf)>)> {
    let home = store::get_home_app_dir().await?;
    let mut files = Vec::new();
    let folder = PathBuf::from(&bot.path);
    for rel in files_under(&folder) {
        files.push((tar_name(&[FOLDER], &rel), folder.join(&rel)));
    }
    let mut kept = Vec::new();
    for chat in chat_sessions(&bot.path).await? {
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
    Ok((manifest, files))
}

async fn export(bot: Bot, move_id: &str, dir: &Path) -> Result<BotExport> {
    let (manifest, files) = contents(bot).await?;
    moving::packed(move_id, print_of(&manifest, &files).await?);
    tokio::fs::create_dir_all(dir).await?;
    let path = dir.join("bot.tar.gz");
    let out = std::fs::File::create(&path)?;
    tokio::task::spawn_blocking(move || write_tar(&manifest, files, out)).await.context("the packer stopped")??;
    let bytes = tokio::fs::metadata(&path).await?.len();
    Ok(BotExport { path: path.to_string_lossy().into_owned(), bytes })
}

/// Keeps move `move_id` standing while the app carries it. False once it lapsed.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn keep_bot_move(move_id: String) -> Result<bool, Fail> {
    Ok(moving::renew(&move_id))
}

/// An app from before #2491 lists the copy before the old bot is gone, so one
/// that quits between the two leaves both running.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn refuse_old_move(path: Option<String>) -> Result<(), Fail> {
    if let Some(dir) = path.as_deref().and_then(|p| Path::new(p).parent().map(Path::to_path_buf)) {
        if within_attachments(path.as_deref().unwrap_or_default()).await.is_ok() {
            tokio::fs::remove_dir_all(dir).await.ok();
        }
    }
    Err(anyhow::anyhow!("Update Dray on your computer to move a bot.").into())
}

async fn within_attachments(path: &str) -> Result<PathBuf> {
    let root = crate::platform::canonicalize(&store::get_home_app_dir().await?.join(ATTACHMENTS)).await?;
    let file = crate::platform::canonicalize(path).await.context("no such file")?;
    if !file.starts_with(&root) || !file.is_file() {
        bail!("not a packed bot");
    }
    Ok(file)
}

/// A bot waiting to be listed here, as it will be: ids and paths of its own.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Arrival {
    bot: Bot,
    /// Its folder on the old server.
    from: String,
    routines: Vec<Routine>,
    library: serde_json::Value,
    user_name: Option<String>,
    chats: Vec<Landing>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Landing {
    /// As the old server had it.
    was: Chat,
    /// As it is indexed here.
    session: SessionIndexItem,
}

/// Unpacks the bot uploaded to `path` for move `move_id`, everything that can
/// refuse it checked: [`finish_bot_move`] comes after the old one is gone.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn receive_bot_move(move_id: String, path: String) -> Result<(), Fail> {
    let file = within_attachments(&path).await?;
    let received = receive(&move_id, &file).await;
    tokio::fs::remove_dir_all(file.parent().unwrap_or(&file)).await.ok();
    Ok(received?)
}

async fn receive(move_id: &str, file: &Path) -> Result<()> {
    let dir = move_dir(move_id).await?;
    let _guard = MOVES.lock().await;
    let staging = dir.join("arriving");
    tokio::fs::remove_dir_all(&staging).await.ok();
    tokio::fs::create_dir_all(&staging).await?;
    let read = async {
        let input = std::fs::File::open(file)?;
        let into = staging.clone();
        tokio::task::spawn_blocking(move || crate::archive::unpack(input, &into)).await.context("the unpacker stopped")??;
        let manifest: Manifest = serde_json::from_slice(&tokio::fs::read(staging.join(MANIFEST)).await.context("not a packed bot")?)
            .context("this packed bot is not one this build reads")?;
        if manifest.format > FORMAT {
            bail!("this bot was packed by a newer Dray; update this server");
        }
        name_free(&read_list().await?, &manifest.bot.name, None)?;
        store::write_atomic(&staging.join(ARRIVAL), serde_json::to_vec(&arrival(manifest).await?)?).await?;
        tokio::fs::rename(&staging, dir.join(ARRIVED)).await.context("could not place the bot's folder")
    }
    .await;
    if read.is_err() {
        tokio::fs::remove_dir_all(&dir).await.ok();
    }
    read
}

/// `manifest`'s bot under ids of its own, minted once so [`finish`] can be cut
/// off and run again without making anything twice.
async fn arrival(manifest: Manifest) -> Result<Arrival> {
    let id = uuid::Uuid::now_v7().to_string();
    let path = bots_dir().await?.join(&id).to_string_lossy().into_owned();
    let newest = manifest.chats.len().saturating_sub(1);
    let chats = manifest.chats.into_iter().enumerate().map(|(at, was)| {
        let mut item = was.session.clone();
        item.session_id = uuid::Uuid::new_v4().to_string();
        item.cwd = path.clone();
        item.project_path = path.clone();
        item.status = SessionStatus::Idle;
        item.archived = false;
        item.thread_id = None;
        item.fork_from = None;
        item.parent_session_id = None;
        item.adopted_by = None;
        item.need = None;
        item.routine_run = None;
        item.other_agents = Vec::new();
        item.switched = at == newest;
        Landing { was, session: item }
    });
    let chats = chats.collect();
    let mut routines = manifest.routines;
    for r in &mut routines {
        r.id = uuid::Uuid::now_v7().to_string();
        r.bot_id = id.clone();
    }
    let from = manifest.bot.path.clone();
    let bot = Bot { id, path, greeting: Vec::new(), takes_space: false, auto_merge: None, welcome: None, ..manifest.bot };
    Ok(Arrival { bot, from, routines, library: manifest.library, user_name: manifest.user_name, chats })
}

/// Lists the bot move `move_id` left here, once its old server gave it up.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn finish_bot_move(move_id: String, sink: Sink) -> Result<Bot, Fail> {
    Ok(finish(&move_id, &sink).await?)
}

async fn finish(move_id: &str, sink: &Sink) -> Result<Bot> {
    let dir = move_dir(move_id).await?;
    let _guard = MOVES.lock().await;
    if let Some(bot) = store::read_json::<Option<Bot>>(&dir.join(LANDED)).await? {
        return Ok(bot);
    }
    let arrived = dir.join(ARRIVED);
    let mut arrival: Arrival =
        serde_json::from_slice(&tokio::fs::read(arrived.join(ARRIVAL)).await.context("no bot is arriving here")?)?;
    let items: Vec<SessionIndexItem> = arrival.chats.iter().map(|c| c.session.clone()).collect();
    {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        // Cut off after this, it is a live bot whose files and chat stand.
        match bots.iter().find(|b| b.id == arrival.bot.id) {
            Some(listed) => arrival.bot = listed.clone(),
            None => {
                place(&arrived, &arrival).await?;
                store::append_session_index_items(items.clone()).await?;
                // Taken since it was checked: the old bot is gone, so nothing
                // may refuse this one now.
                arrival.bot.name = free_name(&arrival.bot.name, |name| bots.iter().any(|b| super::same_name(&b.name, name)));
                bots.push(arrival.bot.clone());
                save_list(&bots).await?;
            }
        }
    }
    let bot = arrival.bot;
    crate::routines::adopt(arrival.routines).await?;
    if let Err(e) = crate::library::adopt(&bot.id, arrival.library, &arrival.from, &bot.path).await {
        eprintln!("[bot move] library not carried over: {e:#}");
    }
    if let Some(name) = arrival.user_name.filter(|n| !n.trim().is_empty()) {
        let at = user_name_path().await?;
        if !at.exists() {
            store::write_atomic(&at, name).await.ok();
        }
    }
    store::write_atomic(&dir.join(LANDED), serde_json::to_vec(&bot)?).await?;
    tokio::fs::remove_dir_all(&arrived).await.ok();
    for item in &items {
        // A turn the usage limit cut off is owed its rest here now.
        if let Some(at) = &item.continue_at {
            crate::auto_continue::arm(item.session_id.clone(), at.clone(), sink.clone());
        }
        sink.emit(crate::orchestration::SESSION_CHANGED, item).ok();
    }
    sink.emit(BOTS_CHANGED, serde_json::Value::Null).ok();
    Ok(bot)
}

/// Puts an arriving bot's folder, pictures and logs where they belong. Each
/// step is skipped where a run cut off before did it.
async fn place(arrived: &Path, arrival: &Arrival) -> Result<()> {
    let home = store::get_home_app_dir().await?;
    let dir = PathBuf::from(&arrival.bot.path);
    tokio::fs::create_dir_all(dir.parent().context("no bots folder")?).await?;
    let folder = arrived.join(FOLDER);
    if folder.is_dir() && !dir.exists() {
        tokio::fs::rename(&folder, &dir).await.context("could not place the bot's folder")?;
    }
    tokio::fs::create_dir_all(&dir).await?;
    for (at, Landing { was, session }) in arrival.chats.iter().enumerate() {
        let (old, new) = (&was.session.session_id, &session.session_id);
        let to_dir = home.join(ATTACHMENTS).join(new);
        let pictures = arrived.join(ATTACHMENTS).join(old);
        if pictures.is_dir() && !to_dir.exists() {
            tokio::fs::create_dir_all(to_dir.parent().context("no attachments folder")?).await?;
            tokio::fs::rename(&pictures, &to_dir).await?;
        }
        let text = tokio::fs::read_to_string(arrived.join(SESSIONS).join(format!("{old}.jsonl"))).await.unwrap_or_default();
        // A line this build can't read is dropped rather than the move: the
        // conversation is what matters, and a newer event draws nothing here.
        let mut events: Vec<AgentEvent> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        store::repoint_events(&mut events, new, Path::new(&was.attachments_dir), &to_dir, &was.session.cwd);
        let harness = session.harness;
        if at + 1 == arrival.chats.len() {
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
        store::write_atomic(&store::get_session_path(new).await?, body).await?;
    }
    Ok(())
}

/// The old server's note that a bot is given up, and what becomes of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Left {
    bot: String,
    /// What it is called from now on, where it is kept.
    local: Option<String>,
    tasks: u32,
    /// Deleted or renamed: nothing left to do here.
    done: bool,
}

impl Left {
    fn answer(&self) -> BotLeft {
        BotLeft { kept: self.local.is_some(), tasks: self.tasks }
    }
}

/// Gives up the bot of move `move_id`, its copy waiting on the new server:
/// deleted where nothing is still coming back to it, else kept for that, its
/// routines paused and its name "<name> Local", so the copy keeps the name and
/// the sidebar never shows two of one ("Dev" and "Dev Local", Yogesh's pick
/// over a mark).
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn leave_bot_move(move_id: String, sink: Sink) -> Result<BotLeft, Fail> {
    Ok(leave(&move_id, &sink).await?)
}

async fn leave(move_id: &str, sink: &Sink) -> Result<BotLeft> {
    let note = move_dir(move_id).await?.join(LEFT);
    let _guard = MOVES.lock().await;
    if let Some(left) = store::read_json::<Option<Left>>(&note).await? {
        return see_off(move_id, left, sink).await;
    }
    let left = async {
        let (id, print) = moving::claim(move_id).context("The move was cut off. Move it again.")?;
        let bots = read_list().await?;
        let bot = bots.iter().find(|b| b.id == id).context("no such bot here")?.clone();
        let (manifest, files) = contents(bot.clone()).await?;
        if idle(&bot).await.is_err() || print != Some(print_of(&manifest, &files).await?) {
            bail!("{} changed while it was moving. Move it again.", bot.name);
        }
        let tasks = open_tasks(&bot).await?;
        let owed = tasks > 0
            || moving::waiting(&bot.path)
            || super::talk::waits(&bot.id)
            || crate::remote_asks::waits(&bot.id).await;
        let taken = |name: &str| bots.iter().any(|b| b.id != bot.id && super::same_name(&b.name, name));
        let left = Left { local: owed.then(|| local_name(&bot.name, taken)), tasks, done: false, bot: id };
        tokio::fs::create_dir_all(note.parent().context("no moves folder")?).await?;
        store::write_atomic(&note, serde_json::to_vec(&left)?).await?;
        Ok(left)
    }
    .await;
    match left {
        Ok(left) => see_off(move_id, left, sink).await,
        Err(e) => {
            moving::thaw(move_id);
            Err(e)
        }
    }
}

/// Deletes or renames a bot given up, again where a restart cut that off.
async fn see_off(move_id: &str, mut left: Left, sink: &Sink) -> Result<BotLeft> {
    if left.done {
        return Ok(left.answer());
    }
    match &left.local {
        None => super::delete_bot(left.bot.clone(), sink.clone()).await?,
        Some(local) => {
            crate::routines::pause_bot(&left.bot).await?;
            sink.emit(crate::routines::ROUTINES_CHANGED, ()).ok();
            if let Err(e) = super::rename_bot(&left.bot, local, sink).await {
                eprintln!("[bot move] kept but not renamed {local}: {e:#}");
            }
            let bot = read_list().await?.into_iter().find(|b| b.id == left.bot);
            for chat in chat_sessions(&bot.map(|b| b.path).unwrap_or_default()).await? {
                if let Some(at) = &chat.continue_at {
                    store::take_continue_at(&chat.session_id, at).await?;
                }
            }
        }
    }
    left.done = true;
    store::write_atomic(&move_dir(move_id).await?.join(LEFT), serde_json::to_vec(&left)?).await?;
    tokio::fs::remove_dir_all(export_dir(move_id).await?).await.ok();
    moving::thaw(move_id);
    sink.emit(BOTS_CHANGED, serde_json::Value::Null).ok();
    Ok(left.answer())
}

/// Undoes move `move_id` on this server, either end of it, and answers what
/// became of the old bot where it was already given up: that move can only be
/// finished. Undone, it can never be given up after.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn drop_bot_move(move_id: String, sink: Sink) -> Result<Option<BotLeft>, Fail> {
    Ok(drop_move(&move_id, &sink).await?)
}

async fn drop_move(move_id: &str, sink: &Sink) -> Result<Option<BotLeft>> {
    let dir = move_dir(move_id).await?;
    let _guard = MOVES.lock().await;
    if let Some(left) = store::read_json::<Option<Left>>(&dir.join(LEFT)).await? {
        // Given up is given up, whether or not the rest can be done now.
        if let Err(e) = see_off(move_id, left.clone(), sink).await {
            eprintln!("[bot move] {e:#}");
        }
        return Ok(Some(left.answer()));
    }
    moving::thaw(move_id);
    tokio::fs::remove_dir_all(export_dir(move_id).await?).await.ok();
    if !dir.join(LANDED).exists() {
        tokio::fs::remove_dir_all(&dir).await.ok();
    }
    Ok(None)
}

/// Sees off every bot given up before a restart, ahead of anything that would
/// run it, and drops packs nothing will carry.
pub async fn resume(sink: &Sink) -> Result<()> {
    let home = store::get_home_app_dir().await?;
    tokio::fs::remove_dir_all(home.join(ATTACHMENTS).join(EXPORTS)).await.ok();
    let Ok(mut moves) = tokio::fs::read_dir(home.join("moves")).await else { return Ok(()) };
    let bots = read_list().await?;
    while let Some(entry) = moves.next_entry().await? {
        let id = entry.file_name().to_string_lossy().into_owned();
        let left = match store::read_json::<Option<Left>>(&entry.path().join(LEFT)).await {
            Ok(Some(left)) if !left.done => left,
            _ => continue,
        };
        if let Some(bot) = bots.iter().find(|b| b.id == left.bot) {
            moving::given_up(&id, bot);
        }
        if let Err(e) = see_off(&id, left, sink).await {
            eprintln!("[bot move] {e:#}");
        }
    }
    Ok(())
}

/// "<name> Local", numbered where another bot here holds that name already.
fn local_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    free_name(&format!("{} Local", name.trim()), taken)
}

/// `name`, numbered where it is taken.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name} {n}")).find(|candidate| !taken(candidate)).expect("some number is free")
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
            space: None,
            takes_space: false,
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
