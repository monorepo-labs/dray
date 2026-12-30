use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use ts_rs::TS;

pub mod audit;
pub mod auto_merge;
pub mod compact;
pub mod learn;
pub(crate) mod moving;
pub mod react;
pub mod recall;
pub mod talk;
pub mod triage;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod transfer;

use crate::{
    events::ApprovalPolicy,
    models::{Effort, ModelId},
    session::{manager, Harness},
    sink::Sink,
    store::{get_home_app_dir, read_json, write_atomic, SessionIndexItem},
    Fail,
};

/// A bot: one long-lived chat with instructions and memory of its own, which
/// everything it spawns reports back to after every turn.
///
/// It is a folder, `bots/<id>/` under the home, holding [`INSTRUCTIONS`] and
/// [`MEMORY`]; the bot's session runs *in* that folder, which is how a session
/// is known to be a bot's — no field on the index says so, so an older build
/// reading the index loses nothing. `bots.json` holds only the list.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// The bot's folder: its session's cwd. Absolute, on the server holding it.
    pub path: String,
    pub created: String,
    /// The face picked when it was made. `None` for a bot made before there
    /// was a pick, which then draws the face its id seeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<BotAvatar>,
    /// Marks a bot whose chat opens on a welcome, drawn by the app and written
    /// to the log when a session starts. Dray Bot's alone; a bot made with New
    /// bot greets with a real turn. The words drawn are `greeting`'s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub welcome: Option<String>,
    /// The messages its chat opens on, worked out by `list_bots` on every read
    /// and never saved: the welcome in today's words, then the question for
    /// the user's name while no bot knows it. Empty with no welcome.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub greeting: Vec<String>,
    /// Where the reader dragged it in their bot list, which spans servers, so
    /// every client sorts all its servers' bots by this. Kept on the bot's own
    /// server so a phone reads the order the desktop wrote (#1670). `None`
    /// sorts after every placed bot, in the order it was listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i64>,
    /// The space the reader filed it under, as `Project::space` is. `None`
    /// shows under All Spaces alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub space: Option<String>,
    /// Whether this server can file a bot under a space, said by `list_bots`
    /// and never saved: absent from one too old to know `set_bot_space`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub takes_space: bool,
    /// Whether the bot may merge pull requests itself, worked out by
    /// `list_bots` from its agent's own settings and never saved. Absent where
    /// its agent takes no such permission. See [`auto_merge`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_merge: Option<bool>,
    /// What `dray bot new` was told to run its first chat on, kept until there
    /// is one: from then on the chat's own index entry says (#2358).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "first_pick_or_none")]
    #[ts(optional)]
    pub first_pick: Option<FirstPick>,
    /// Fields a newer build wrote, carried back untouched: `SessionIndexItem`'s
    /// own `unknown` bargain, since this file is rewritten whole too.
    #[serde(flatten)]
    #[ts(skip)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

/// The agent, model and effort a bot's first chat starts on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct FirstPick {
    pub harness: Harness,
    pub model: ModelId,
    #[serde(default)]
    pub effort: Option<Effort>,
}

/// A pick this build cannot read is no pick, never a bot list that won't load.
fn first_pick_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<FirstPick>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// A bot's face: which shape and which colour, by name. `hue` is the colour as
/// degrees, the only thing a build from before colour names reads, so every
/// pick writes the nearest one beside the name; a face saved with no name is
/// read off its hue alone (#2034).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct BotAvatar {
    pub shape: String,
    pub hue: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub colour: Option<String>,
}

/// The bot's job and standing rules. `AGENTS.md` because every harness Dray
/// runs loads it from its cwd on its own: Codex, pi, fx and grok natively,
/// Claude Code through [`CLAUDE_POINTER`]. Dray injects none of it.
pub const INSTRUCTIONS: &str = "AGENTS.md";
/// Where a bot made before #1118 kept its instructions. Moved to
/// [`INSTRUCTIONS`] at its next spawn; still read so an old Learned row undoes.
pub const LEGACY_INSTRUCTIONS: &str = "INSTRUCTIONS.md";
/// Claude Code reads `CLAUDE.md`, so this one imports [`INSTRUCTIONS`]. Its
/// own `AGENTS.md` fallback skips a folder holding a `CLAUDE.md`, and with
/// both on it never loads an imported file twice, so the file lands once
/// under every setting. Ignored by the folder's git, since grok skips an
/// ignored rules file and would otherwise read the pointer beside the file it
/// points at; that also keeps Dray's file out of the bot's history.
const CLAUDE_POINTER: &str = "CLAUDE.md";
const POINTER_TEXT: &str = "@AGENTS.md\n";
/// A folder, one `YYYY-MM-DD-title.md` per memory. Never put in the prompt:
/// the bot lists and greps it when it needs to, so it costs nothing to keep.
pub const MEMORY: &str = "memory";
/// Documents the bot makes for the user to open later, sorted into category
/// folders by the bot. Made empty so the prompt's path is real from the start.
pub const DOCS: &str = "docs";

/// Past this the bot is asked to tidy the file in a review. The agent loads
/// the file whole, so one let grow without bound crowds out the conversation.
const FILE_CAP: usize = 16_000;

static BOTS_LOCK: Mutex<()> = Mutex::const_new(());

async fn bots_dir() -> Result<PathBuf> {
    Ok(get_home_app_dir().await?.join("bots"))
}

async fn list_path() -> Result<PathBuf> {
    Ok(get_home_app_dir().await?.join("bots.json"))
}

/// Every bot on this server, oldest first. The app's own server makes Dray Bot
/// the first time anything asks, so every user starts with one; a `dray-serve`
/// makes none, or each remote added would put another in the sidebar.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn list_bots() -> Result<Vec<Bot>, Fail> {
    if let Err(e) = ensure_dray_bot().await {
        eprintln!("[dray bot] {e:#}");
    }
    let mut bots = read_list().await?;
    for bot in &mut bots {
        // An empty chat draws this, so onboarding's words show there before
        // anything is sent, not only once the first send makes the chat.
        if let Some(messages) = next_greeting(&bot.id).await {
            bot.greeting = messages;
        } else if bot.welcome.is_some() {
            bot.greeting = greeting(bot, &name_for(bot).await);
        }
        bot.auto_merge = auto_merge::state(bot).await;
        bot.takes_space = true;
    }
    Ok(bots)
}

/// Every bot here as saved, with none made and no greeting worded: what a
/// background reader wants, where `list_bots` makes Dray Bot on first ask.
pub(crate) async fn bots_here() -> Vec<Bot> {
    read_list().await.unwrap_or_default()
}

/// The saved list, or why it could not be read.
pub(crate) async fn read_list() -> Result<Vec<Bot>, Fail> {
    Ok(read_json(&list_path().await?).await?)
}

/// The default bot's name, face and the welcome its chat opens on.
pub const DRAY_BOT: &str = "Dray Bot";
/// Dray Bot's welcome: who it is and what it does, as Grok Bot's opens. Built
/// from the bot's name of the moment, so a renamed Dray Bot says its new one.
fn welcome_text(name: &str, user: Option<&str>) -> String {
    let hello = match user {
        Some(user) => format!("Hi {user}!"),
        None => "Hi!".to_string(),
    };
    format!(
        "{hello} I'm {name}, your new assistant for everything you build. \
I can start and keep track of work across your projects."
    )
}

/// The second message of a bot's first greeting while no bot knows the user's name.
pub const ASK_NAME: &str = "What should I call you?";

/// What a bot may call the user, best source first (#1313).
#[derive(Debug, Clone, PartialEq)]
pub enum UserName {
    /// Told to a bot, written in its [`USER_FILE`], or the account's first name.
    Known(String),
    /// The account's name is only its GitHub login: offered back to confirm,
    /// never used unasked.
    Handle(String),
    Unknown,
}

impl UserName {
    pub fn known(&self) -> Option<&str> {
        match self {
            Self::Known(name) => Some(name),
            _ => None,
        }
    }

    /// The message of its own Dray posts after a bot's first greeting, while
    /// the name is not known.
    pub fn question(&self) -> Option<String> {
        match self {
            Self::Known(_) => None,
            Self::Handle(handle) => Some(format!("Should I call you {handle}, or something else?")),
            Self::Unknown => Some(ASK_NAME.to_string()),
        }
    }
}

/// What the signed-in account's name gives the bots: its first word, as typed,
/// since sign-up asks for a name. The exception is GitHub's fallback to the
/// login where a profile has no name, which is offered back to confirm.
fn account_name(user: &crate::dray_account::DrayUser) -> UserName {
    let Some(name) = clean_name(user.name.split('@').next().unwrap_or_default()) else {
        return UserName::Unknown;
    };
    if user.github_login.as_deref().is_some_and(|login| login.eq_ignore_ascii_case(&name)) {
        return UserName::Handle(name);
    }
    UserName::Known(name.split_whitespace().next().unwrap_or_default().to_string())
}

/// What `bot` may call the user: a name told to any bot wins, then one in its
/// own [`USER_FILE`], then the signed-in account's.
pub async fn name_for(bot: &Bot) -> UserName {
    if let Some(told) = user_name().await {
        return UserName::Known(told);
    }
    if let Some(written) = clean_name(&read_file(&Path::new(&bot.path).join(USER_FILE)).await) {
        return UserName::Known(written);
    }
    match crate::dray_account::signed_in_user().await {
        Some(user) => account_name(&user),
        None => UserName::Unknown,
    }
}

/// What a bot with a welcome opens on. The stored welcome only marks one:
/// the words are rebuilt, so the names in them are today's.
fn greeting(bot: &Bot, user: &UserName) -> Vec<String> {
    if bot.welcome.is_none() {
        return Vec::new();
    }
    let mut messages = vec![welcome_text(&bot.name, user.known())];
    messages.extend(user.question());
    messages
}

/// A bot writes the name the user wants to be called here, in its own folder,
/// where every harness's sandbox lets it write. Dray copies it to
/// [`user_name_path`] after the turn, so every bot shares one name.
pub const USER_FILE: &str = "USER.md";

async fn user_name_path() -> Result<PathBuf> {
    Ok(bots_dir().await?.join(".user-name"))
}

/// The name the user asked the bots to call them, once one was told. Never
/// guessed from git (#1076); the account's name is [`name_for`]'s fallback.
pub async fn user_name() -> Option<String> {
    let text = tokio::fs::read_to_string(user_name_path().await.ok()?).await.ok()?;
    clean_name(&text)
}

/// The first line of what a bot wrote, cut to a name. It rides every bot's
/// prompt, so it is one short line holding nothing that could close a block.
fn clean_name(text: &str) -> Option<String> {
    let line = text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty())?;
    let name: String = line
        .chars()
        .filter(|c| !matches!(c, '"' | '`' | '<' | '>' | '[' | ']' | '{' | '}'))
        .take(60)
        .collect();
    let name = name.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// Takes up the name a bot wrote to its [`USER_FILE`] in `commit`, and tells
/// every other bot's chat.
async fn learn_user_name(bot: &Bot, commit: &str, sink: &Sink) {
    let dir = Path::new(&bot.path);
    let Ok(changed) = git(dir, &["diff-tree", "--no-commit-id", "--name-only", "-r", commit]).await else {
        return;
    };
    // Only a change made in this commit: a bot told a name long ago keeps its
    // file, and copying it every turn would undo a newer name another bot heard.
    if !changed.lines().any(|f| f == USER_FILE) {
        return;
    }
    let Some(name) = clean_name(&read_file(&dir.join(USER_FILE)).await) else { return };
    // Two bots told at once would share `write_atomic`'s temp file, and the
    // name saved could differ from the one their notes carry.
    static USER_NAME_LOCK: Mutex<()> = Mutex::const_new(());
    let _guard = USER_NAME_LOCK.lock().await;
    if user_name().await.as_deref() == Some(name.as_str()) {
        return;
    }
    let written = match user_name_path().await {
        Ok(path) => write_atomic(&path, &name).await,
        Err(e) => Err(e),
    };
    if let Err(e) = written {
        eprintln!("[user name] {e:#}");
        return;
    }
    for other in read_list().await.unwrap_or_default().iter().filter(|b| b.id != bot.id) {
        note_bot(&other.path, Note::UserName, format!("The user asked to be called {name}. Call them that from now on."));
    }
    // Every greeting not yet sent is worded from the name, so open apps read them again.
    sink.emit(BOTS_CHANGED, ()).ok();
}

/// Makes Dray Bot once per home, on the app's own server alone. A marker file
/// rather than a look at the list, so a reader who deletes it is not handed it
/// back on the next read.
async fn ensure_dray_bot() -> Result<()> {
    if !cfg!(feature = "dray-bot") {
        return Ok(());
    }
    let marker = bots_dir().await?.join(".dray-bot-made");
    if tokio::fs::try_exists(&marker).await.unwrap_or(false) {
        return Ok(());
    }
    let _guard = BOTS_LOCK.lock().await;
    // Again under the lock: two first reads at once must not make two.
    if tokio::fs::try_exists(&marker).await.unwrap_or(false) {
        return Ok(());
    }
    // A Dray Bot already in the list is one made before its marker could be
    // written — a stop between the two writes. Only it carries a welcome.
    if !read_list().await?.iter().any(|b| b.welcome.is_some()) {
        // The round face in white, as onboarding draws it (blue before, the
        // nub before that). What is stored as the welcome only marks the bot
        // as one: `greeting` rebuilds the words on every read.
        let avatar = BotAvatar { shape: "round".into(), hue: 250.0, colour: Some("white".into()) };
        make_bot(DRAY_BOT.into(), Some(avatar), Some(welcome_text(DRAY_BOT, None)), None, None).await?;
    }
    tokio::fs::create_dir_all(bots_dir().await?).await?;
    write_atomic(&marker, "").await?;
    Ok(())
}

/// New chats whose first prompt is to be logged after their bot's welcome.
/// Marked at creation rather than read off the event counter: a harness can
/// log a startup error before the first prompt, which moved the counter on
/// and lost the welcome.
static WELCOMES: std::sync::Mutex<Vec<(String, Vec<String>)>> = std::sync::Mutex::new(Vec::new());

/// The words a bot's next new chat opens on in place of its own greeting,
/// set by onboarding, whose last page already said them. On disk, not in
/// memory: Not now leaves the chat unstarted, and a restart before the first
/// send would bring back the stock greeting asking a name already given.
#[derive(Serialize, Deserialize)]
struct NextGreeting {
    id: String,
    messages: Vec<String>,
}

/// Serializes the read-and-remove in [`take_next_greeting`] against a write.
static NEXT_GREETING_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn next_greeting_path() -> Result<PathBuf> {
    Ok(bots_dir().await?.join("next-greeting.json"))
}

/// The greeting waiting for bot `id`'s next new chat, left in place.
async fn next_greeting(id: &str) -> Option<Vec<String>> {
    let found: Option<NextGreeting> = read_json(&next_greeting_path().await.ok()?).await.ok()?;
    found.filter(|g| g.id == id).map(|g| g.messages)
}

/// [`next_greeting`], taken: the chat about to open on it is its only reader.
async fn take_next_greeting(id: &str) -> Option<Vec<String>> {
    let _guard = NEXT_GREETING_LOCK.lock().await;
    let messages = next_greeting(id).await?;
    if let Ok(path) = next_greeting_path().await {
        let _ = tokio::fs::remove_file(path).await;
    }
    Some(messages)
}

/// Has bot `id`'s next new chat open on `messages`, as onboarding's first-task
/// page worded them, rather than its usual greeting.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn greet_next(id: String, messages: Vec<String>, sink: Sink) {
    let written = async {
        let _guard = NEXT_GREETING_LOCK.lock().await;
        let path = next_greeting_path().await?;
        tokio::fs::create_dir_all(bots_dir().await?).await?;
        write_atomic(&path, serde_json::to_vec(&NextGreeting { id, messages })?).await
    };
    if let Err(e) = written.await {
        eprintln!("[next greeting] {e:#}");
    }
    sink.emit(BOTS_CHANGED, ()).ok();
}

/// Marks `session_id` for `bot`'s greeting, and hands the agent the same
/// words ahead of the first prompt: it never wrote them, and the user's first
/// message may be the answer to its "What should I call you?".
async fn mark_welcome(session_id: &str, bot: &Bot) {
    let messages = match take_next_greeting(&bot.id).await {
        Some(messages) => messages,
        None => greeting(bot, &name_for(bot).await),
    };
    if messages.is_empty() {
        return;
    }
    let quoted: Vec<String> = messages.iter().map(|m| format!("> {m}")).collect();
    restore_handover(
        session_id,
        format!(
            "[Dray: your chat opened on these messages of yours, which the user has read:\n\n{}\n\nThe user's first message follows.]\n\n",
            quoted.join("\n>\n")
        ),
    );
    WELCOMES.lock().unwrap().push((session_id.to_string(), messages));
}

/// Marks a new chat in `cwd`: for the conversation so far where the bot has
/// talked before, which is an agent switch, else for its welcome.
pub async fn mark_new_chat(session_id: &str, cwd: &str, harness: Harness) {
    if !opens_chat(session_id) {
        return;
    }
    let Some(bot) = bot_at(cwd).await else { return };
    let earlier: Vec<SessionIndexItem> = chat_sessions(&bot.path)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.session_id != session_id)
        .collect();
    if earlier.is_empty() {
        mark_welcome(session_id, &bot).await;
        return;
    }
    // The chat moves to the new agent, so the old one has nothing left to do.
    for item in &earlier {
        manager().stop(&item.session_id).await;
    }
    let text = handover_prompt(&earlier, harness).await;
    restore_handover(session_id, text);
}

/// Forgets the first pick of the bot at `cwd`, whose first chat `session_id`
/// is now on the index and holds it. Kept until then, so a send refused before
/// that leaves it for the next one.
pub async fn spend_first_pick(session_id: &str, cwd: &str, sink: &Sink) -> Result<()> {
    let held = opens_chat(session_id) && bot_at(cwd).await.is_some_and(|b| b.first_pick.is_some());
    if !held {
        return Ok(());
    }
    {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        let Some(bot) = bots.iter_mut().find(|b| same_dir(&b.path, cwd)) else { return Ok(()) };
        bot.first_pick = None;
        save_list(&bots).await?;
    }
    sink.emit(BOTS_CHANGED, ()).ok();
    Ok(())
}

/// Whether new session `session_id` in a bot's folder is the chat itself. A
/// routine's run shares the folder but is never the chat: read as an agent
/// switch, every run killed the chat's agent mid-turn and was handed the whole
/// conversation (#1588).
pub(crate) fn opens_chat(session_id: &str) -> bool {
    crate::routines::pending_run(session_id).is_none()
}

/// Marks a chat being resumed that took over from an earlier agent and has no
/// reply yet: its first send failed, or a restart lost the mark made at
/// creation, and the agent may never have been handed the conversation. A
/// second copy after a reply that never landed costs nothing.
pub async fn mark_handover_if_unanswered(session_id: &str, cwd: &str, harness: Harness) {
    if bot_at(cwd).await.is_none() || HANDOVERS.lock().unwrap().iter().any(|(id, _)| id == session_id) {
        return;
    }
    let chats = chat_sessions(cwd).await.unwrap_or_default();
    let Some(at) = chats.iter().position(|i| i.session_id == session_id) else { return };
    if at == 0 {
        return;
    }
    let replied =
        |e: &crate::events::AgentEvent| e.subagent.is_none() && matches!(e.payload, crate::events::AgentEventPayload::AssistantText { .. });
    let answered =
        crate::store::log_holds(session_id, br#""type":"assistant_text""#, replied).await.unwrap_or_default();
    if !answered {
        let text = handover_prompt(&chats[..at], harness).await;
        restore_handover(session_id, text);
    }
}

/// Marks a chat being resumed whose log holds no prompt yet: its first send
/// failed before the welcome was written, and a restart lost the mark made at
/// creation. Reads the log only for a bot that has a welcome.
pub async fn mark_welcome_if_unlogged(session_id: &str, cwd: &str) {
    let Some(bot) = bot_at(cwd).await else { return };
    if bot.welcome.is_none() {
        return;
    }
    // A chat that took over from an earlier one: the welcome sits at the start
    // of that one.
    let chats = chat_sessions(&bot.path).await.unwrap_or_default();
    if chats.first().is_some_and(|first| first.session_id != session_id) {
        return;
    }
    if WELCOMES.lock().unwrap().iter().any(|(id, _)| id == session_id) {
        return;
    }
    let Ok(dir) = crate::store::get_sessions_dir().await else { return };
    let log = tokio::fs::read_to_string(dir.join(format!("{session_id}.jsonl"))).await.unwrap_or_default();
    // Neither a prompt nor the welcome itself: a stop between saving the two
    // must not have it written twice.
    if !log.contains("\"user_message\"") && !log.contains("\"assistant_text\"") {
        mark_welcome(session_id, &bot).await;
    }
}

/// The greeting to log ahead of `session_id`'s first prompt, taken once.
pub fn take_welcome(session_id: &str) -> Option<Vec<String>> {
    let mut welcomes = WELCOMES.lock().unwrap();
    let at = welcomes.iter().position(|(id, _)| id == session_id)?;
    Some(welcomes.remove(at).1)
}

/// New chats taking over from an earlier agent, with the hand-over each sends
/// ahead of its first prompt. Never logged: the earlier logs already hold the
/// conversation, and a copy would be a second record that can drift.
static HANDOVERS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// The hand-over to send ahead of `session_id`'s first prompt, taken once.
pub fn take_handover(session_id: &str) -> Option<String> {
    let mut handovers = HANDOVERS.lock().unwrap();
    let at = handovers.iter().position(|(id, _)| id == session_id)?;
    Some(handovers.remove(at).1)
}

/// Queues `text` ahead of `session_id`'s next prompt, after anything already
/// waiting there. For a running task handed to a bot, whose child read its
/// system prompt before it had a bot to report to.
pub fn lead_in(session_id: &str, text: String) {
    let mut handovers = HANDOVERS.lock().unwrap();
    match handovers.iter_mut().find(|(id, _)| id == session_id) {
        Some((_, waiting)) => waiting.push_str(&text),
        None => handovers.push((session_id.to_string(), text)),
    }
}

/// Queues a hand-over, or puts one back after a send that failed, so the
/// retry still carries the conversation.
pub fn restore_handover(session_id: &str, text: String) {
    let mut handovers = HANDOVERS.lock().unwrap();
    if !handovers.iter().any(|(id, _)| id == session_id) {
        handovers.push((session_id.to_string(), text));
    }
}

/// What happened to a bot's tasks outside its chat, per bot folder: each
/// task's id, title and acts, oldest first. Each act wakes the bot a moment
/// later with a hidden prompt of its own ([`wake`]), so it never answers a
/// report about a PR that already merged; a prompt it gets meanwhile carries
/// the list instead.
// ponytail: in memory, so a server restart inside the wake's wait drops it.
static SINCE: std::sync::Mutex<Vec<(String, Vec<(String, String, Vec<String>)>)>> =
    std::sync::Mutex::new(Vec::new());

/// Tasks kept per bot, newest kept: the list rides a prompt, so it stays short.
const SINCE_CAP: usize = 8;

/// Merges a bot was already told of, by task and PR, so the watcher that
/// catches one made outside Dray never repeats one Dray noted itself.
static MERGES_TOLD: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<(String, u64)>>> =
    std::sync::LazyLock::new(Default::default);

/// How long an act waits before it wakes the bot: a merge is followed by its
/// settle within seconds, and one turn for both beats two.
const WAKE_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

/// Per bot folder, the newest wake's number: an older one finding a newer
/// standing leaves the send to it.
static WAKING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> =
    std::sync::LazyLock::new(Default::default);

/// An act of the reader's on a session, through a client.
pub enum Act {
    Settled,
    Stopped,
    Deleted,
}

/// Runs `run`, the reader's own `act` on `session_id`, and notes it for the
/// bot whose task that is. Called from the client wire alone, never from
/// `dray`, which is how the bot itself settles and stops its tasks.
pub async fn reader_did<T, E>(
    session_id: &str,
    act: Option<Act>,
    sink: &Sink,
    run: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, E> {
    let Some(act) = act else { return run.await };
    let item = crate::store::get_session_index_item(session_id).await.ok().flatten();
    // Only an act that changes something: settling a settled task or stopping
    // an idle one tells the bot nothing.
    let counts = match act {
        Act::Settled => item.as_ref().is_some_and(|i| !i.archived),
        Act::Stopped => manager().turn_in_flight(session_id).await,
        Act::Deleted => true,
    };
    let text = match act {
        Act::Settled => "the user settled it",
        Act::Stopped => "the user stopped its turn",
        Act::Deleted => "the user deleted it",
    };
    // A stop is noted ahead of the act: the stopped task reports at once, and
    // that report has to carry why the turn ended. So is any act on a task
    // whose bot runs elsewhere: a settle or delete is what tells that bot's
    // poll the task is gone, and an act kept after that poll is never asked
    // for. Anything else once it landed, since a note already sent cannot be
    // taken back.
    let elsewhere = match &item {
        Some(item) => chat_for(item).await.is_none() && owed_root(item).await.is_some(),
        None => false,
    };
    let early = matches!(act, Act::Stopped) || elsewhere;
    let noted = match (counts && early, &item) {
        (true, Some(item)) => note_since(item, text.to_string(), None, sink).await,
        _ => None,
    };
    let out = run.await;
    if let (Ok(_), true, false, Some(item)) = (&out, counts, early, &item) {
        note_since(item, text.to_string(), None, sink).await;
    }
    if let (Err(_), Some(noted), Some(item)) = (&out, noted, &item) {
        take_back(noted, &item.session_id, text).await;
    }
    out
}

/// Where an act was noted, so one that then failed can be taken back.
pub enum Noted {
    /// Into the list for the bot at this folder.
    Here(String),
    /// Kept for the bot's server to collect, by the kept act's id.
    Kept(String),
}

async fn take_back(noted: Noted, task: &str, text: &str) {
    match noted {
        Noted::Here(bot) => {
            let mut since = SINCE.lock().unwrap();
            if let Some((_, tasks)) = since.iter_mut().find(|(path, _)| *path == bot) {
                for (_, _, acts) in tasks.iter_mut().filter(|(id, ..)| *id == task) {
                    acts.retain(|a| a != text);
                }
                tasks.retain(|(_, _, acts)| !acts.is_empty());
            }
        }
        Noted::Kept(id) => {
            if let Err(e) = crate::remote_reports::drop_act(&id).await {
                eprintln!("[bot since err] {e:#}");
            }
        }
    }
}

/// Notes `act`, a clause naming who did what ("the user settled it"), against
/// `task` for its bot, and wakes the bot. `merged` is the PR number where the
/// act is a merge. Where the bot runs on another machine, the act waits here
/// for that machine's server to collect it.
pub async fn note_since(task: &SessionIndexItem, act: String, merged: Option<u64>, sink: &Sink) -> Option<Noted> {
    let Some(chat) = chat_for(task).await else {
        let owed = owed_root(task).await?;
        let title = one_line(&task.title);
        return match crate::remote_reports::keep_act(&owed, &task.session_id, &title, act, merged).await {
            Ok(id) => Some(Noted::Kept(id)),
            Err(e) => {
                eprintln!("[bot since err] {e:#}");
                None
            }
        };
    };
    note_for(&chat, &task.session_id, &task.title, act, merged, sink).map(Noted::Here)
}

/// The title is the one piece of free text, and it sits inside a list the bot
/// is told to trust: kept to one line that cannot close the list.
fn one_line(title: &str) -> String {
    title.replace(['\n', '\r', ']', '"'], " ")
}

/// Folds `act` on task `id` into the list for `chat`'s bot and wakes it.
fn note_for(chat: &SessionIndexItem, id: &str, title: &str, act: String, merged: Option<u64>, sink: &Sink) -> Option<String> {
    if let Some(number) = merged {
        MERGES_TOLD.lock().unwrap().insert((id.to_string(), number));
    }
    // The bot's own chat: the reader acting there is a turn the bot sees.
    if chat.session_id == id {
        return None;
    }
    let path = {
        let mut since = SINCE.lock().unwrap();
        let at = match since.iter().position(|(path, _)| same_dir(path, &chat.cwd)) {
            Some(at) => at,
            None => {
                since.push((chat.cwd.clone(), Vec::new()));
                since.len() - 1
            }
        };
        fold_since(&mut since[at].1, id, &one_line(title), act);
        since[at].0.clone()
    };
    wake(path.clone(), sink.clone());
    Some(path)
}

/// An act another machine kept for a task it runs under a session here,
/// tracked under `parent`: noted for the bot here, or, where that bot is on a
/// machine further up, kept here in turn for it to collect. False where
/// keeping it failed, so it is not acked and comes again.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub async fn note_collected(act: &crate::remote_reports::KeptAct, parent: &str, sink: &Sink) -> bool {
    // A parent gone from here leaves nobody to tell.
    let Some(parent) = crate::store::get_session_index_item(parent).await.ok().flatten() else { return true };
    if let Some(chat) = bot_chat_of(&parent).await {
        note_for(&chat, &act.task, &act.title, act.text.clone(), act.merged, sink);
        return true;
    }
    let Some(owed) = owed_root(&parent).await else { return true };
    match crate::remote_reports::keep_act(&owed, &act.task, &act.title, act.text.clone(), act.merged).await {
        Ok(_) => true,
        Err(e) => {
            eprintln!("[bot since err] {e:#}");
            false
        }
    }
}

/// A bot task's PR, at `url`, that the stalls judge saw go from open to
/// merged. Told unless a merge through Dray already was: this one came from
/// GitHub, or from an agent. The mark matched the task by branch name alone,
/// so the PR is read back first: a fork's answers no head, and a task moved
/// off that branch holds work the merge did not land. False where GitHub
/// could not be asked, so the judge keeps the merge to weigh again.
pub async fn note_seen_merge(task: &SessionIndexItem, number: u64, url: &str, sink: &Sink) -> bool {
    if MERGES_TOLD.lock().unwrap().contains(&(task.session_id.clone(), number)) {
        return true;
    }
    let Some(slug) = crate::github::slug_from_pr_url(url) else { return true };
    let repo = crate::github::slug_key(&slug);
    let head = match crate::github::pr_head_read(&repo, number).await {
        Ok(Some(head)) => head,
        Ok(None) => return true,
        Err(e) => {
            eprintln!("[bot since err] PR #{number}: {e}");
            return false;
        }
    };
    if on_branch(task, &head).await {
        note_since(task, format!("its PR #{number} was merged"), Some(number), sink).await;
    }
    true
}

/// Whether `task` is on `head` now, read off its tree's own HEAD here or on
/// its machine: a task can move off the branch it was made on, and then holds
/// work the merge did not land. A machine that does not answer leaves the
/// branch the task was made on.
async fn on_branch(task: &SessionIndexItem, head: &str) -> bool {
    let here = crate::store::get_session_index_item(&task.session_id).await.ok().flatten().is_some();
    let observed = if task.worktree_removed {
        None
    } else if here {
        crate::git::current_branch(&task.cwd).await
    } else {
        remote_branch(task).await
    };
    crate::store::session_branch(task, observed.as_deref()).as_deref() == Some(head)
}

#[cfg(any(feature = "serve", feature = "desktop"))]
async fn remote_branch(task: &SessionIndexItem) -> Option<String> {
    let machine = crate::remote_reports::machine_of(&task.session_id).await?;
    crate::orchestration::elsewhere::branch_at(&machine, &task.cwd).await
}

#[cfg(not(any(feature = "serve", feature = "desktop")))]
async fn remote_branch(_task: &SessionIndexItem) -> Option<String> {
    None
}

/// The bot chat `task` belongs to on this server: up its tree here, or, for a
/// task on another machine, from the session this server tracks it under.
async fn chat_for(task: &SessionIndexItem) -> Option<SessionIndexItem> {
    if let Some(chat) = bot_chat_of(task).await {
        return Some(chat);
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if let Some(parent) = crate::remote_reports::parent_of(&task.session_id).await {
        let parent = crate::store::get_session_index_item(&parent).await.ok().flatten()?;
        return bot_chat_of(&parent).await;
    }
    None
}

/// The task here, `task` or one above it, that reports to a bot on another
/// machine: the one that machine collects for.
async fn owed_root(task: &SessionIndexItem) -> Option<String> {
    let owed = crate::remote_reports::owed_tasks().await;
    if owed.is_empty() {
        return None;
    }
    let mut at = Some(task.clone());
    for _ in 0..8 {
        let item = at?;
        if owed.contains(&item.session_id) {
            return Some(item.session_id);
        }
        at = crate::store::tree_parent(&item).await.ok().flatten();
    }
    None
}

fn fold_since(tasks: &mut Vec<(String, String, Vec<String>)>, id: &str, title: &str, act: String) {
    match tasks.iter_mut().find(|(task, ..)| task == id) {
        Some((_, _, acts)) if acts.contains(&act) => {}
        Some((_, _, acts)) => acts.push(act),
        None => tasks.push((id.to_string(), title.to_string(), vec![act])),
    }
    if tasks.len() > SINCE_CAP {
        tasks.remove(0);
    }
}

/// How many times a wake is tried, its wait doubling each time, before the
/// list is left for the bot's next prompt to carry.
const WAKE_TRIES: u32 = 4;

/// Wakes the bot at `path` once its acts stop coming for [`WAKE_AFTER`]: the
/// list goes to its chat as Dray's hidden prompt, which every harness takes
/// like any other. Nothing is sent where a prompt carried the list first.
fn wake(path: String, sink: Sink) {
    wake_in(path, sink, WAKE_AFTER, 1);
}

fn wake_in(path: String, sink: Sink, after: std::time::Duration, attempt: u32) {
    let mine = {
        let mut waking = WAKING.lock().unwrap();
        let n = waking.entry(path.clone()).or_insert(0);
        *n += 1;
        *n
    };
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        {
            let mut waking = WAKING.lock().unwrap();
            if waking.get(&path) != Some(&mine) {
                return;
            }
            waking.remove(&path);
        }
        if let Err(e) = send_since(&path, &sink).await {
            eprintln!("[bot wake err] {e:#}");
            if attempt < WAKE_TRIES {
                wake_in(path, sink, after * 2, attempt + 1);
            }
        }
    });
}

async fn send_since(path: &str, sink: &Sink) -> Result<()> {
    let Some(chat) = chat_sessions(path).await?.pop() else { return Ok(()) };
    let tasks = {
        let mut since = SINCE.lock().unwrap();
        match since.iter().position(|(p, _)| same_dir(p, path)) {
            Some(at) => since.remove(at).1,
            None => return Ok(()),
        }
    };
    // Emptied by a failed stop taking its note back.
    if tasks.is_empty() {
        return Ok(());
    }
    let prompt = since_text(&tasks).trim_end().to_string();
    let sent = crate::orchestration::send_review(chat.session_id, prompt, sink.clone()).await;
    if sent.is_err() {
        // Put back ahead of anything noted meanwhile, for the retry or the
        // next prompt, whichever comes first.
        let mut since = SINCE.lock().unwrap();
        let at = match since.iter().position(|(p, _)| same_dir(p, path)) {
            Some(at) => at,
            None => {
                since.push((path.to_string(), Vec::new()));
                since.len() - 1
            }
        };
        let newer = std::mem::take(&mut since[at].1);
        let mut kept = tasks;
        for (id, title, acts) in newer {
            for act in acts {
                fold_since(&mut kept, &id, &title, act);
            }
        }
        since[at].1 = kept;
    }
    sent
}

/// Whether the bot at `path` is still to be told what the user did to its tasks.
#[cfg(any(feature = "serve", feature = "desktop"))]
fn since_waiting(path: &str) -> bool {
    SINCE.lock().unwrap().iter().any(|(p, tasks)| same_dir(p, path) && !tasks.is_empty())
}

/// Notes the reader's merge of PR `number` against the bot task whose branch
/// it is. `cwd` is the repo root, the task's own tree, or a `github:` repo key,
/// whichever the client merged from; `task` is the task the client named,
/// which may run on another machine. Each is told only while it is still on
/// the PR's head, read back from GitHub, which a fork's PR never answers.
pub async fn note_merge(cwd: &str, number: u64, task: Option<&str>, sink: &Sink) {
    let mut rows: Vec<SessionIndexItem> = Vec::new();
    if let Some(row) = match task {
        Some(id) => task_row(id).await,
        None => None,
    } {
        rows.push(row);
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    rows.extend(crate::stalls::remote_with_pr(cwd, number).await);
    for item in crate::store::list_session_index_items(false).await.unwrap_or_default() {
        if (same_dir(&item.project_path, cwd) || same_dir(&item.cwd, cwd)) && in_bot_tree(&item).await {
            rows.push(item);
        }
    }
    let mut seen = std::collections::HashSet::new();
    rows.retain(|r| seen.insert(r.session_id.clone()));
    if rows.is_empty() {
        return;
    }
    let Some(head) = crate::github::pr_head(cwd, number).await else { return };
    // No PR title: it is the PR author's text, and this list is trusted.
    let act = format!("the user merged its PR #{number}");
    for row in rows {
        if on_branch(&row, &head).await {
            note_since(&row, act.clone(), Some(number), sink).await;
        }
    }
}

/// Task `id` as this server knows it: its own row, what its machine last said
/// of it, or, before it said anything, its machine asked.
pub async fn task_row(id: &str) -> Option<SessionIndexItem> {
    if let Some(row) = crate::store::get_session_index_item(id).await.ok().flatten() {
        return Some(row);
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if let Some(row) = crate::stalls::last_known(id).await {
        return Some(row);
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    if crate::remote_reports::machine_of(id).await.is_some() {
        return crate::orchestration::elsewhere::session_row(id).await.map(|(_, row)| row);
    }
    None
}

/// The list for the bot chat `session_id` belongs to, taken once, as the
/// hidden lines that go ahead of its next prompt.
pub async fn take_since(session_id: &str) -> Option<String> {
    let item = crate::store::get_session_index_item(session_id).await.ok().flatten()?;
    // A routine's run shares the folder but is not the chat: taken there, the
    // list went to a session the bot never reads back.
    if item.routine_run.is_some() {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    lines.extend(roster_note(session_id, &item.cwd).await);
    NOTES.lock().unwrap().retain(|(path, note)| {
        let mine = same_dir(path, &item.cwd);
        if mine {
            lines.push(format!("[Dray: {note}]\n\n"));
        }
        !mine
    });
    let mut since = SINCE.lock().unwrap();
    if let Some(at) = since.iter().position(|(path, _)| same_dir(path, &item.cwd)) {
        let tasks = since.remove(at).1;
        if !tasks.is_empty() {
            lines.push(since_text(&tasks));
        }
    }
    (!lines.is_empty()).then(|| lines.concat())
}

/// Facts a bot's running chat must hear before its next prompt, per bot
/// folder: a rename, or the name the user gave another bot. Its child read
/// both at spawn and would keep the old ones. In memory like [`SINCE`]: a
/// child spawned after a restart reads them in its prompt anyway.
static NOTES: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// What kind of note, so a newer one replaces an older one of its kind.
#[derive(PartialEq)]
enum Note {
    Renamed,
    UserName,
    Moved,
    Docs,
}

/// Tells the bot at `path` `note` ahead of its next prompt.
fn note_bot(path: &str, kind: Note, note: String) {
    let mut notes = NOTES.lock().unwrap();
    let tag = |k: &Note| match k {
        Note::Renamed => "The user renamed you",
        Note::UserName => "The user asked to be called",
        Note::Moved => "Your instructions moved",
        Note::Docs => "Your folder now has",
    };
    notes.retain(|(p, n)| !(same_dir(p, path) && n.starts_with(tag(&kind))));
    debug_assert!(note.starts_with(tag(&kind)));
    notes.push((path.to_string(), note));
}

/// Each act is a clause naming who did it; a run of the user's names them once.
fn since_text(tasks: &[(String, String, Vec<String>)]) -> String {
    const USER: &str = "the user ";
    let lines: Vec<String> = tasks
        .iter()
        .map(|(id, title, acts)| {
            let mut said = String::new();
            for (i, act) in acts.iter().enumerate() {
                let again = i > 0 && acts[i - 1].starts_with(USER) && act.starts_with(USER);
                if i > 0 {
                    said.push_str(", then ");
                }
                said.push_str(if again { &act[USER.len()..] } else { act });
            }
            format!("- Task \"{title}\" ({id}): {said}.")
        })
        .collect();
    format!("[Since your last turn, outside this chat:\n{}]\n\n", lines.join("\n"))
}

/// The other sessions of the bot chat `item` belongs to, unsettled. A switch
/// leaves the earlier ones open, so settling the chat has to settle them all,
/// or the previous agent's session becomes the bot's chat again.
pub async fn rest_of_chat(item: &SessionIndexItem) -> Vec<String> {
    // A routine run or a task shares the folder but is not the chat: read as
    // it, settling a run settled the chat and killed the bot's turn (#1881).
    if !is_chat_session(item) || bot_at(&item.cwd).await.is_none() {
        return Vec::new();
    }
    chat_sessions(&item.cwd)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.session_id != item.session_id)
        .map(|i| i.session_id)
        .collect()
}

/// Whether `item` can be a session of a bot's chat, its folder aside: a
/// routine's run or anything started under another session never is.
pub fn is_chat_session(item: &SessionIndexItem) -> bool {
    item.routine_run.is_none() && item.parent_session_id.is_none()
}

/// Whether `item` is one of a bot's chat sessions, settled or not.
pub async fn is_bot_chat(item: &SessionIndexItem) -> bool {
    is_chat_session(item) && bot_at(&item.cwd).await.is_some()
}

/// A bot's chat, oldest first: every unsettled session run in its folder. An
/// agent switch starts a new session, so one conversation spans several.
pub(crate) async fn chat_sessions(path: &str) -> Result<Vec<SessionIndexItem>> {
    let mut items: Vec<SessionIndexItem> = crate::store::list_session_index_items(false)
        .await?
        .into_iter()
        // A routine run shares the folder and is never the conversation.
        .filter(|i| same_dir(&i.cwd, path) && i.routine_run.is_none())
        .collect();
    items.sort_by_key(|i| chrono::DateTime::parse_from_rfc3339(&i.created).ok());
    Ok(items)
}

/// Where a message for `target` belongs: the newest session of the bot chat it
/// is part of. A task started before an agent switch still names the old
/// session as its parent, and a report sent there would wake the old agent.
pub async fn current_chat(target: SessionIndexItem) -> SessionIndexItem {
    // A routine's run shares the folder but is its own session: the bot's
    // answer to its question goes to the run.
    if target.archived || target.routine_run.is_some() || bot_at(&target.cwd).await.is_none() {
        return target;
    }
    match chat_sessions(&target.cwd).await.ok().and_then(|mut c| c.pop()) {
        Some(newest) => newest,
        None => target,
    }
}

/// How much of the conversation is replayed to the new agent, newest kept.
const HANDOVER_CAP: usize = 30_000;

/// The hidden note a new agent reads ahead of the reader's first message: the
/// conversation so far, replayed from every earlier log rather than
/// summarised, so no turn is spent and a broken old agent cannot block it.
async fn handover_prompt(earlier: &[SessionIndexItem], harness: Harness) -> String {
    handover_text(earlier, harness, false).await
}

/// [`handover_prompt`], worded for a bot `moved` to another server rather
/// than to another agent.
async fn handover_text(earlier: &[SessionIndexItem], harness: Harness, moved: bool) -> String {
    let mut entries: Vec<String> = Vec::new();
    for item in earlier {
        entries.push(format!("[on {}]", item.harness.label()));
        let events = crate::store::list_session_events(&item.session_id).await.unwrap_or_default();
        entries.extend(replay(&events));
    }
    let (kept, cut) = newest_within(&entries, HANDOVER_CAP);
    let conversation = escape(&kept.join("\n\n"), "conversation");

    let mut logs = Vec::new();
    for item in earlier {
        if let Ok(path) = crate::store::get_session_path(&item.session_id).await {
            logs.push(format!("- {}", path.display()));
        }
    }
    let ids: Vec<&str> = earlier.iter().map(|i| i.session_id.as_str()).collect();
    let tasks: Vec<String> = crate::store::list_session_index_items(false)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.parent_session_id.as_deref().is_some_and(|p| ids.contains(&p)))
        .map(|i| format!("- \"{}\" ({})", i.title, i.session_id))
        .collect();
    let tasks = if tasks.is_empty() {
        String::new()
    } else {
        format!("\n\nTasks you started that are still open:\n{}", tasks.join("\n"))
    };
    let older = if cut { "Older messages are left out. " } else { "" };
    let what = match moved {
        true => format!("the user just moved you, this bot, to another machine, running on {}. You are the same bot, with the same instructions, memory and files; only the machine changed. Tasks you started before the move stay on the old machine and no longer report to you here", harness.label()),
        false => format!("the user just moved you, this bot, to {}. You are the same bot, with the same instructions and memory; only the agent running you changed", harness.label()),
    };

    format!(
        "[Dray: {what}. Below is the conversation so far, oldest first, text only. {older}The full logs, one JSON event per line, are:\n{logs}{tasks}\n\nCarry on as if you had been here all along, and don't mention this note.]\n\n<conversation>\n{conversation}\n</conversation>\n\n{NEW_MESSAGE_CUE}\n\n",
        logs = logs.join("\n"),
    )
}

/// The newest entries that fit in `cap` bytes, in order, and whether any were
/// cut. The entry on the boundary keeps its tail, so one long paste cannot
/// leave the new agent with nothing.
fn newest_within(entries: &[String], cap: usize) -> (Vec<String>, bool) {
    let mut kept = Vec::new();
    let mut used = 0;
    for entry in entries.iter().rev() {
        if used + entry.len() <= cap {
            used += entry.len();
            kept.push(entry.clone());
            continue;
        }
        let mut start = entry.len() - (cap - used);
        while !entry.is_char_boundary(start) {
            start += 1;
        }
        if start < entry.len() {
            kept.push(format!("…{}", &entry[start..]));
        }
        kept.reverse();
        return (kept, true);
    }
    kept.reverse();
    (kept, false)
}

/// One session's conversation as the reader saw it: their messages, the bot's
/// replies and its tasks' reports. Tool calls are left out.
fn replay(events: &[crate::events::AgentEvent]) -> Vec<String> {
    use crate::events::AgentEventPayload as P;
    events
        .iter()
        .zip(learn::in_review(events))
        .filter(|(e, review)| e.subagent.is_none() && !review)
        .filter_map(|(e, _)| match &e.payload {
            P::UserMessage { kickoff: true, .. } => None,
            // Already prefixed with who sent it, as the bot first read it.
            P::UserMessage { text, from: Some(_), .. } => Some(text.trim().to_string()),
            P::UserMessage { text, .. } => Some(format!("User: {}", text.trim())),
            P::AssistantText { text, .. } if crate::events::has_text(text) => Some(format!("You: {}", text.trim())),
            _ => None,
        })
        .collect()
}

/// How much of a task's conversation a new agent is handed (#1414): a quarter
/// of a 200k-token window, at about four bytes a token. A bot's chat is mostly
/// talk, so it keeps [`HANDOVER_CAP`].
const TASK_HANDOVER_CAP: usize = 200_000;
/// The opening stretch of a task kept whatever the cap cuts: its brief and the
/// first steers, which the newest messages rarely restate.
const TASK_HANDOVER_HEAD: usize = 30_000;

/// Whether `e` shows the agent it names took part in the conversation: a
/// prompt reached it or a turn of its own closed. A turn that says nothing (an
/// early Stop, an API error) still leaves the CLI holding the conversation.
fn joined(e: &crate::events::AgentEvent) -> bool {
    use crate::events::AgentEventPayload as P;
    e.subagent.is_none()
        && matches!(
            e.payload,
            P::UserMessage { .. } | P::TurnCompleted { .. } | P::AssistantText { .. } | P::ToolCallStarted { .. }
        )
}

/// What followed a task's newest agent switch, as `agent` saw it: the
/// switch's `(to, resumed)`, whether a prompt reached `agent` since (its CLI
/// then holds the conversation), and whether it answered (text or a tool
/// call). Another agent's lines never count: a killed child's reader can log
/// one after the switch. Stops at the first answer, which leaves nothing owed.
async fn since_switch(id: &str, agent: Harness) -> (Option<(Harness, bool)>, bool, bool) {
    use crate::events::AgentEventPayload as P;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let prompted = AtomicBool::new(false);
    // Read newest first, so a prompt's failure comes ahead of the prompt.
    let failed = AtomicBool::new(false);
    let found = crate::store::find_newest(id, |events| {
        events.iter().rev().filter(|e| e.subagent.is_none()).find_map(|e| match &e.payload {
            P::AgentSwitched { to, resumed, .. } => Some(Some((*to, *resumed))),
            _ if e.harness != agent => None,
            P::AssistantText { .. } | P::ToolCallStarted { .. } => Some(None),
            p if crate::session::never_taken(p) => {
                failed.store(true, Relaxed);
                None
            }
            P::UserMessage { .. } if failed.swap(false, Relaxed) => None,
            _ if joined(e) => {
                prompted.store(true, Relaxed);
                None
            }
            _ => None,
        })
    })
    .await
    .ok()
    .flatten();
    let prompted = prompted.load(Relaxed);
    match found {
        Some(None) => (None, true, true),
        Some(switch) => (switch, prompted, false),
        None => (None, prompted, false),
    }
}

/// Whether the agent a task runs on now holds a conversation under its id, so
/// a switch back to it can resume. An unspawned fork holds none of its own,
/// bar pi's and omp's, whose sessions were copied whole at the fork.
pub async fn agent_joined(item: &SessionIndexItem) -> bool {
    (item.fork_from.is_none() || matches!(item.harness, Harness::Pi | Harness::Omp)) && since_switch(&item.session_id, item.harness).await.1
}

/// How every hand-over ends, right before the reader's own words. Dropped
/// where the lead-in has to follow those words instead (`lead_in_around`).
pub const NEW_MESSAGE_CUE: &str = "The user's new message:";

/// The last replay queued for each task, kept whole so it is found in
/// [`HANDOVERS`] by its own text: a conversation about this very code can hold
/// any marker a search for its edges would use.
static TASK_REPLAYS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Takes a task's waiting replay out of [`HANDOVERS`], leaving any lead-in
/// beside it.
pub fn drop_task_handover(session_id: &str) {
    let mut replays = TASK_REPLAYS.lock().unwrap();
    let Some(at) = replays.iter().position(|(id, _)| id == session_id) else { return };
    let (_, replay) = replays.remove(at);
    let mut handovers = HANDOVERS.lock().unwrap();
    let Some(at) = handovers.iter().position(|(id, _)| id == session_id) else { return };
    let text = &mut handovers[at].1;
    if let Some(start) = text.find(&replay) {
        text.replace_range(start..start + replay.len(), "");
    }
    if text.is_empty() {
        handovers.remove(at);
    }
}

/// Whether `session_id`'s queued replay still waits in [`HANDOVERS`], taken by
/// no send yet or put back by a failed one.
fn replay_waiting(session_id: &str) -> bool {
    let replays = TASK_REPLAYS.lock().unwrap();
    let Some((_, replay)) = replays.iter().find(|(id, _)| id == session_id) else { return false };
    HANDOVERS.lock().unwrap().iter().any(|(id, text)| id == session_id && text.contains(replay.as_str()))
}

/// Hands a task's next prompt the conversation where its newest agent switch
/// has no answer yet: the send that made it, a retry after a failed send or a
/// restart, or one after a turn that ended before the agent said anything,
/// whose prompt the CLI may have dropped. Answers whether the agent resumes a
/// conversation of its own; `None` where no switch is waiting.
pub async fn mark_switch_if_unanswered(item: &SessionIndexItem) -> Option<bool> {
    if !item.switched {
        return None;
    }
    let id = &item.session_id;
    let (switch, prompted, answered) = since_switch(id, item.harness).await;
    let Some((_, resumed)) = switch.filter(|(to, _)| !answered && *to == item.harness) else {
        TASK_REPLAYS.lock().unwrap().retain(|(i, _)| i != id);
        return None;
    };
    if !replay_waiting(id) {
        // A bot chat switches agent by a new session, never in place, so a
        // switched one is a chat moved here from another server
        // (`transfer`): its agent is handed the whole chat.
        let replay = match bot_at(&item.cwd).await {
            Some(_) => {
                let chats = chat_sessions(&item.cwd).await.unwrap_or_default();
                handover_text(&chats, item.harness, true).await
            }
            None => {
                let events = crate::store::list_session_events(id).await.unwrap_or_default();
                task_handover_prompt(item, &events, resumed).await
            }
        };
        // After anything already waiting, such as a bot's lead-in note.
        lead_in(id, replay.clone());
        let mut replays = TASK_REPLAYS.lock().unwrap();
        replays.retain(|(i, _)| i != id);
        replays.push((id.clone(), replay));
    }
    Some(resumed || prompted)
}

/// The hidden note a task's new agent reads ahead of the reader's message:
/// the conversation replayed from the log, as a bot's is. An agent picking its
/// own conversation back up is handed only what happened since it left.
async fn task_handover_prompt(item: &SessionIndexItem, events: &[crate::events::AgentEvent], resumed: bool) -> String {
    use crate::events::AgentEventPayload as P;
    let switches: Vec<(usize, Harness)> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e.payload {
            P::AgentSwitched { from, .. } => Some((i, from)),
            _ => None,
        })
        .collect();
    let Some(&(end, _)) = switches.last() else { return String::new() };
    let to = item.harness;
    // Back to an agent: from the switch that took the task off it after it
    // last joined, since a stay with no send gave it nothing to remember.
    let start = match resumed {
        true => events[..end]
            .iter()
            .rposition(|e| e.harness == to && joined(e))
            .and_then(|last| switches.iter().find(|(i, _)| *i > last))
            .map_or(0, |(i, _)| *i),
        false => 0,
    };

    let mut entries = Vec::new();
    if start == 0 {
        entries.push(format!("[on {}]", switches[0].1.label()));
    }
    let mut tools: Vec<String> = Vec::new();
    for e in events[start..end].iter().filter(|e| e.subagent.is_none()) {
        let line = match &e.payload {
            P::AgentSwitched { to, .. } => format!("[on {}]", to.label()),
            P::UserMessage { kickoff: true, .. } => continue,
            P::UserMessage { text, from: Some(_), .. } => text.trim().to_string(),
            P::UserMessage { text, .. } => format!("User: {}", text.trim()),
            P::AssistantText { text, .. } if crate::events::has_text(text) => format!("Agent: {}", text.trim()),
            P::ToolCallStarted { name, tool_type, input, title, .. } => {
                tools.push(tool_line(name, *tool_type, input, title.as_deref(), &item.cwd));
                continue;
            }
            _ => continue,
        };
        if !tools.is_empty() {
            entries.push(std::mem::take(&mut tools).join("\n"));
        }
        entries.push(line);
    }
    if !tools.is_empty() {
        entries.push(tools.join("\n"));
    }

    let (kept, cut) = head_and_newest_within(&entries, TASK_HANDOVER_HEAD, TASK_HANDOVER_CAP);
    let conversation = escape(&kept.join("\n\n"), "conversation");
    let log = crate::store::get_session_path(&item.session_id)
        .await
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let agent = to.label();
    let what = match resumed {
        true => format!("the user moved this task to another agent for a while and has now moved it back to you, {agent}. Below is what happened while you were away"),
        false => format!("the user just moved this task to you, {agent}, from another agent. You work in the same folder and branch, and the work so far is on disk. Below is the conversation so far"),
    };
    let middle = if cut { "Part of the middle is left out, marked […]. " } else { "" };
    format!(
        "[Dray: {what}, oldest first: the user's messages and the agent's replies in full, and each tool call as one line with no output, since the files show the result. {middle}The full log, one JSON event per line, is {log}.\n\nCarry on as if you had been here all along, and don't mention this note.]\n\n<conversation>\n{conversation}\n</conversation>\n\n{NEW_MESSAGE_CUE}\n\n"
    )
}

/// One tool call as a hand-over line: what it did, never what it returned.
fn tool_line(name: &str, kind: crate::events::ToolType, input: &serde_json::Value, title: Option<&str>, cwd: &str) -> String {
    use crate::events::ToolType as T;
    let field = |keys: &[&str]| keys.iter().find_map(|k| input.get(*k).and_then(serde_json::Value::as_str));
    let path = field(&["file_path", "path", "notebook_path"]).map(|p| {
        p.strip_prefix(&format!("{cwd}/")).unwrap_or(p)
    });
    let what = match kind {
        T::Shell => field(&["command", "cmd"]).or(title).map(|c| format!("ran {c}")),
        T::FileEdit => path.map(|p| format!("edited {p}")),
        T::FileRead => path.map(|p| format!("read {p}")),
        T::Search => field(&["pattern", "query"]).map(|q| format!("searched for {q}")),
        T::Web => field(&["url", "query"]).map(|q| format!("looked up {q}")),
        T::SubagentSpawn => field(&["description"]).map(|d| format!("started a subagent: {d}")),
        _ => None,
    };
    let line = what.unwrap_or_else(|| match title {
        Some(t) => format!("{name}: {t}"),
        None => format!("called {name}"),
    });
    // A heredoc or a long prompt is one line here, and a short one.
    let line = format!("- {}", line.split_whitespace().collect::<Vec<_>>().join(" "));
    match line.char_indices().nth(200) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// Every entry where they fit in `cap` bytes; else the oldest up to `head`
/// bytes, a `[…]` where the middle is left out, and the newest that fit in what
/// is left. Answers whether any middle was left out. An opening entry larger
/// than `head` keeps its start, cut off with `…`.
fn head_and_newest_within(entries: &[String], head: usize, cap: usize) -> (Vec<String>, bool) {
    if entries.iter().map(String::len).sum::<usize>() <= cap {
        return (entries.to_vec(), false);
    }
    let mut kept = Vec::new();
    let mut used = 0;
    for entry in entries {
        if used + entry.len() > head {
            break;
        }
        used += entry.len();
        kept.push(entry.clone());
    }
    if kept.is_empty() {
        let mut end = head.min(entries[0].len());
        while !entries[0].is_char_boundary(end) {
            end -= 1;
        }
        kept.push(format!("{}…", &entries[0][..end]));
        used = end;
    }
    // A brief cut short and everything after it whole leaves out no middle.
    let (tail, cut) = newest_within(&entries[kept.len()..], cap - used);
    if cut {
        kept.push("[…]".into());
    }
    kept.extend(tail);
    (kept, cut)
}

/// Makes the folder, both files and the list entry. Both files start empty: the
/// bot is told its job in its first message and writes it down itself. `space`
/// is the one that was up where it was made.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn create_bot(name: String, avatar: Option<BotAvatar>, space: Option<String>) -> Result<Bot, Fail> {
    create_bot_on(name, avatar, space, None).await
}

/// [`create_bot`], keeping `first_pick` for the bot's first chat.
pub async fn create_bot_on(
    name: String,
    avatar: Option<BotAvatar>,
    space: Option<String>,
    first_pick: Option<FirstPick>,
) -> Result<Bot, Fail> {
    // Dray Bot first, so a new bot taking its name is refused here rather
    // than Dray Bot being made beside it on the next read.
    if let Err(e) = ensure_dray_bot().await {
        eprintln!("[dray bot] {e:#}");
    }
    let _guard = BOTS_LOCK.lock().await;
    name_free(&read_list().await?, &name, None)?;
    make_bot(name, avatar, None, space, first_pick).await
}

/// Told to the app whenever the list changes from outside it: `dray bot`.
pub const BOTS_CHANGED: &str = "bots_changed";

/// An Edit bot stance change, carrying the chat's updated index entry. The app
/// syncs its composer pick to it, or a send still holding the old stance would
/// quietly write that one back.
pub const BOT_PERMISSION_CHANGED: &str = "bot_permission_changed";

/// The shapes and colours a face can take, as the app's `SHAPES` and `COLOURS`
/// name them, for a bot made with no pick. Each colour carries the hue an
/// older build draws it with: its own for the eight it knew, the nearest for
/// the four it did not.
const SHAPES: [&str; 10] = ["round", "boxy", "capsule", "nub", "cloud", "hexagon", "triangle", "clover", "ghost", "brain"];
const COLOURS: [(&str, f64); 12] = [
    ("white", 250.0),
    ("brown", 50.0),
    ("red", 25.0),
    ("orange", 50.0),
    ("amber", 80.0),
    ("yellow", 80.0),
    ("green", 145.0),
    ("teal", 185.0),
    ("blue", 250.0),
    ("purple", 295.0),
    ("pink", 340.0),
    ("grey", 250.0),
];

/// Shapes no longer drawn, and the one asking for them now gets.
fn retired(shape: &str) -> Option<&'static str> {
    match shape {
        "organic" => Some("round"),
        "sun" => Some("nub"),
        _ => None,
    }
}

/// A face from what `dray bot new` was given: the shape picked at random, the
/// colour white, where not. A colour name wins over a hue; a hue alone names
/// no colour.
pub fn face(shape: Option<&str>, hue: Option<f64>, colour: Option<&str>) -> Result<BotAvatar> {
    let roll = uuid::Uuid::new_v4().as_u128();
    let shape = match shape.map(|s| s.trim().to_lowercase()) {
        Some(s) if SHAPES.contains(&s.as_str()) => s,
        Some(s) if retired(&s).is_some() => retired(&s).unwrap_or_default().to_string(),
        Some(s) => anyhow::bail!("no shape {s:?} — try {}", SHAPES.join(", ")),
        None => SHAPES[(roll % SHAPES.len() as u128) as usize].to_string(),
    };
    if let Some(name) = colour.map(|c| c.trim().to_lowercase()) {
        let Some((name, hue)) = COLOURS.iter().find(|(n, _)| *n == name) else {
            let names: Vec<_> = COLOURS.iter().map(|(n, _)| *n).collect();
            anyhow::bail!("no colour {name:?} — try {}", names.join(", "));
        };
        return Ok(BotAvatar { shape, hue: *hue, colour: Some(name.to_string()) });
    }
    match hue {
        Some(h) if (0.0..=360.0).contains(&h) => Ok(BotAvatar { shape, hue: h, colour: None }),
        Some(h) => anyhow::bail!("hue {h} is out of range — give degrees, 0 to 360"),
        None => Ok(BotAvatar { shape, hue: 250.0, colour: Some("white".into()) }),
    }
}

/// Bots are messaged by name, so two may not share one.
fn name_free(bots: &[Bot], name: &str, except: Option<&str>) -> Result<()> {
    let taken = bots.iter().any(|b| Some(b.id.as_str()) != except && same_name(&b.name, name));
    if taken {
        anyhow::bail!("there is already a bot named {:?}", name.trim());
    }
    Ok(())
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The bot `key` names: its id, else its name in any case.
pub async fn find_bot(key: &str) -> Result<Bot> {
    named(&list_bots().await?, key)
}

fn named(bots: &[Bot], key: &str) -> Result<Bot> {
    let key = key.trim();
    if let Some(bot) = bots.iter().find(|b| b.id == key) {
        return Ok(bot.clone());
    }
    match bots.iter().filter(|b| same_name(&b.name, key)).collect::<Vec<_>>().as_slice() {
        [one] => Ok((*one).clone()),
        [] => anyhow::bail!("no bot named {key:?} — `dray bot ls` lists them"),
        // Names made before they had to differ can still clash.
        several => anyhow::bail!(
            "{} bots are named {key:?} — name one by id: {}",
            several.len(),
            several.iter().map(|b| b.id.as_str()).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// Renames a bot, and its open chat with it so `dray session ls` agrees.
pub async fn rename_bot(key: &str, name: &str, sink: &Sink) -> Result<Bot> {
    update_bot(key, name, None, sink).await
}

/// Edit in the sidebar: the New bot dialog's name, face and stance, on a bot
/// already made. `permission_mode` comes only when the reader changed it, so a
/// phone, which has no picker, renames without touching the stance.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn edit_bot(
    id: String,
    name: String,
    avatar: BotAvatar,
    permission_mode: Option<ApprovalPolicy>,
    sink: Sink,
) -> Result<Bot, Fail> {
    let bot = update_bot(&id, &name, Some(avatar), &sink).await?;
    sink.emit(BOTS_CHANGED, ()).ok();
    if let Some(mode) = permission_mode {
        // Written now rather than on the next send, so it survives a restart
        // and reaches a phone reading the same chat; the child takes it on
        // that send, as a thread's does.
        set_chat_stance(&bot, mode, &sink)
            .await
            .map_err(|e| anyhow::anyhow!("saved the name and face, but not the permission: {e:#}"))?;
    }
    Ok(bot)
}

/// Records `mode` on `bot`'s chat, and nothing else: the composer's touch
/// would also clear a scheduled continue and bring a set-aside chat back.
async fn set_chat_stance(bot: &Bot, mode: ApprovalPolicy, sink: &Sink) -> anyhow::Result<()> {
    let Some(chat) = stance_holder(bot).await else { return Ok(()) };
    if chat.permission_mode == mode {
        return Ok(());
    }
    if let Some(item) = crate::store::set_session_stance(&chat.session_id, mode).await? {
        sink.emit(crate::orchestration::SESSION_CHANGED, &item).ok();
        sink.emit(BOT_PERMISSION_CHANGED, &item).ok();
    }
    Ok(())
}

/// The sidebar's drag: each named bot's place in the reader's whole list. A
/// bot this server does not hold is skipped, since the desktop sends each
/// server only its own.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_bot_order(places: std::collections::HashMap<String, i64>, sink: Sink) -> Result<(), Fail> {
    {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        if !place_bots(&mut bots, &places) {
            return Ok(());
        }
        save_list(&bots).await?;
    }
    // What tells a phone showing the list to read it again.
    sink.emit(BOTS_CHANGED, ()).ok();
    Ok(())
}

/// Files a bot under a space, or clears it with `None`, as `set_project_space`
/// does a project.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn set_bot_space(id: String, space: Option<String>, sink: Sink) -> Result<(), Fail> {
    {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        let Some(bot) = bots.iter_mut().find(|b| b.id == id) else {
            return Err(anyhow::anyhow!("this bot is no longer here").into());
        };
        bot.space = crate::projects::normalize_space(space);
        save_list(&bots).await?;
    }
    sink.emit(BOTS_CHANGED, ()).ok();
    Ok(())
}

/// The bots' half of `projects::retag_space`.
pub(crate) async fn retag_bots(from: &str, to: Option<String>, sink: &Sink) -> Result<(), Fail> {
    {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        if !crate::projects::retag(bots.iter_mut().map(|b| &mut b.space), from, to) {
            return Ok(());
        }
        save_list(&bots).await?;
    }
    sink.emit(BOTS_CHANGED, ()).ok();
    Ok(())
}

/// Writes `places` onto `bots`, answering whether any moved.
fn place_bots(bots: &mut [Bot], places: &std::collections::HashMap<String, i64>) -> bool {
    let mut moved = false;
    for bot in bots {
        if let Some(&at) = places.get(&bot.id) {
            moved |= bot.order.replace(at) != Some(at);
        }
    }
    moved
}

/// Renames the bot `key` names and, given one, changes its face. A rename
/// reaches its open chat's title, and the bot itself before its next prompt.
async fn update_bot(key: &str, name: &str, avatar: Option<BotAvatar>, sink: &Sink) -> Result<Bot> {
    let name = name.trim().to_string();
    if name.is_empty() {
        anyhow::bail!("a bot needs a name");
    }
    let (bot, old) = {
        let _guard = BOTS_LOCK.lock().await;
        let mut bots = read_list().await?;
        let id = named(&bots, key)?.id;
        name_free(&bots, &name, Some(&id))?;
        let Some(bot) = bots.iter_mut().find(|b| b.id == id) else { unreachable!() };
        let old = std::mem::replace(&mut bot.name, name.clone());
        if let Some(avatar) = avatar {
            bot.avatar = Some(avatar);
        }
        let bot = bot.clone();
        save_list(&bots).await?;
        (bot, old)
    };
    if old != name {
        for item in chat_sessions(&bot.path).await.unwrap_or_default() {
            crate::rename_session(item.session_id, name.clone(), sink.clone()).await.ok();
        }
        let note = format!("The user renamed you from \"{old}\" to \"{name}\". Your name is {name} now.");
        note_bot(&bot.path, Note::Renamed, note);
    }
    Ok(bot)
}

/// Held by `dray bot send` from finding a bot has no chat until it has one.
/// One per bot, so an agent slow to start delays no other bot's messages.
pub fn first_chat_lock(bot_id: &str) -> std::sync::Arc<Mutex<()>> {
    static LOCKS: std::sync::Mutex<Vec<(String, std::sync::Arc<Mutex<()>>)>> = std::sync::Mutex::new(Vec::new());
    let mut locks = LOCKS.lock().unwrap();
    match locks.iter().find(|(id, _)| id == bot_id) {
        Some((_, lock)) => lock.clone(),
        None => {
            let lock = std::sync::Arc::new(Mutex::const_new(()));
            locks.push((bot_id.to_string(), lock.clone()));
            lock
        }
    }
}

/// The session a message to `bot` lands in: its chat's newest.
pub async fn chat_of(bot: &Bot) -> Option<SessionIndexItem> {
    chat_sessions(&bot.path).await.ok()?.pop()
}

/// The stance the bot at `cwd` was given in New bot or Edit bot, as `harness`
/// runs it, read off [`stance_holder`]; `None` outside a bot's folder and
/// before its first chat.
pub async fn saved_stance(cwd: &str, harness: Harness) -> Option<ApprovalPolicy> {
    let bot = bot_at(cwd).await?;
    let holder = stance_holder(&bot).await?;
    Some(crate::orchestration::stance_on(harness, holder.permission_mode))
}

/// Where a bot's stance is kept, having no field of its own: its open chat,
/// else its newest settled one, so an Edit bot made between chats is what the
/// next chat starts on rather than dropped.
async fn stance_holder(bot: &Bot) -> Option<SessionIndexItem> {
    match chat_of(bot).await {
        Some(chat) => Some(chat),
        None => last_session_of(bot).await,
    }
}

/// The newest session ever run in `bot`'s folder, settled ones included: the
/// agent and model a new chat for it starts on.
pub async fn last_session_of(bot: &Bot) -> Option<SessionIndexItem> {
    let index = crate::store::read_index().await.ok()?;
    index
        .into_iter()
        .filter(|i| same_dir(&i.cwd, &bot.path) && i.routine_run.is_none())
        .max_by_key(|i| chrono::DateTime::parse_from_rfc3339(&i.created).ok())
}

/// What the CLI is told about a bot it made, renamed or messaged.
pub async fn summary(bot: Bot) -> dray_proto::BotSummary {
    let session_id = chat_of(&bot).await.map(|i| i.session_id);
    dray_proto::BotSummary {
        session_id,
        shape: bot.avatar.as_ref().map(|a| a.shape.clone()),
        hue: bot.avatar.as_ref().map(|a| a.hue),
        colour: bot.avatar.as_ref().and_then(|a| a.colour.clone()),
        id: bot.id,
        name: bot.name,
        path: bot.path,
        role: None,
        working: false,
        tasks: Vec::new(),
    }
}

/// What `dray bot ls` prints for a bot: [`summary`] with its role, whether it
/// is mid-turn, and its open tasks, so a bot can see who already works on what.
/// `items` is the whole index, settled sessions too, for the tree walk.
pub async fn listing(bot: Bot, items: &[SessionIndexItem]) -> dray_proto::BotSummary {
    let role = role(&bot).await;
    let chat = chat_of(&bot).await;
    let tasks = open_tasks(&bot, items)
        .into_iter()
        .map(|t| dray_proto::BotTask {
            session_id: t.session_id.clone(),
            title: t.title.clone(),
            project_path: t.project_path.clone(),
            branch: t.branch.clone(),
            working: t.status == crate::store::SessionStatus::InProgress,
        })
        .collect();
    let mut out = summary(bot).await;
    out.role = role;
    out.working = chat.is_some_and(|c| c.status == crate::store::SessionStatus::InProgress);
    out.tasks = tasks;
    out
}

/// `bot`'s unsettled tasks at any depth, out of the whole index. Every session
/// in its folder is a root, routine runs and settled chats included, so a task
/// a run started is listed while the run itself, a root, never is.
fn open_tasks<'a>(bot: &Bot, items: &'a [SessionIndexItem]) -> Vec<&'a SessionIndexItem> {
    let roots: Vec<&str> =
        items.iter().filter(|i| same_dir(&i.cwd, &bot.path)).map(|i| i.session_id.as_str()).collect();
    if roots.is_empty() {
        return Vec::new();
    }
    crate::stalls::crew(items, &roots)
}

/// The warning a task of `own`'s starting in `project` gets, where other bots
/// have open tasks there. Soft on purpose: the bot reads it and decides,
/// since two tasks in one repo are usually on different things.
pub async fn overlap(project: &str, own: &Bot) -> Option<String> {
    let bots = read_list().await.ok()?;
    let items = crate::store::read_index().await.ok()?;
    let mut lines = Vec::new();
    for bot in bots.iter().filter(|b| b.id != own.id) {
        let tasks: Vec<String> = open_tasks(bot, &items)
            .into_iter()
            .filter(|t| same_dir(&t.project_path, project))
            .map(|t| format!("\"{}\" ({})", t.title, t.session_id))
            .collect();
        if !tasks.is_empty() {
            lines.push(format!("- {}: {}", bot.name, tasks.join(", ")));
        }
    }
    (!lines.is_empty()).then(|| {
        format!(
            "Other bots have open tasks in this project:\n{}\nIf this task overlaps one of theirs, ask that bot with `dray bot send --ask` before going further.",
            lines.join("\n")
        )
    })
}

/// What a bot is for, as the others read it: the first line of its
/// `AGENTS.md`, markdown marks taken off. `None` while the file is empty.
async fn role(bot: &Bot) -> Option<String> {
    role_line(&read_file(&Path::new(&bot.path).join(INSTRUCTIONS)).await)
}

/// Longest role shown, in characters: one line in every other bot's prompt.
const ROLE_CAP: usize = 160;

fn role_line(instructions: &str) -> Option<String> {
    let line = instructions
        .lines()
        .map(|l| l.trim_start_matches(['#', '-', '*', '>', ' ', '\t']).trim())
        .find(|l| !l.is_empty())?;
    Some(match line.char_indices().nth(ROLE_CAP) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    })
}

/// The other bots as `bot`'s prompt lists them, one line each with its role.
async fn roster(bots: &[Bot], bot: &Bot) -> String {
    let mut lines = Vec::new();
    for other in bots.iter().filter(|b| b.id != bot.id) {
        let role = role(other).await.unwrap_or_else(|| "no role written yet".into());
        // No ids: a message names its sender by chat session, and a second id
        // for the same bot read to a bot as a second bot.
        lines.push(format!("- \"{}\": {role}", other.name));
    }
    if lines.is_empty() {
        "There are no other bots yet.".into()
    } else {
        format!("The other bots, each with its role:\n\n{}", lines.join("\n"))
    }
}

/// The roster each bot session's prompt was given, so a change to the bots or
/// their roles reaches a running chat ahead of its next prompt, as OpenBot
/// resends its teammate list. In memory: a respawn reads a fresh prompt.
static ROSTER_SEEN: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// The note for `session_id` where the roster moved since it last saw it. A
/// bot chat with no roster on record — resumed after a restart without a fresh
/// prompt, as fx and grok are — is given the current one once.
async fn roster_note(session_id: &str, cwd: &str) -> Option<String> {
    let bots = read_list().await.ok()?;
    let bot = bots.iter().find(|b| same_dir(&b.path, cwd))?;
    let seen = ROSTER_SEEN.lock().unwrap().get(session_id).cloned();
    let now = roster(&bots, bot).await;
    if seen.as_ref() == Some(&now) {
        return None;
    }
    ROSTER_SEEN.lock().unwrap().insert(session_id.to_string(), now.clone());
    Some(format!("[Dray: the other bots changed. This replaces the list you were given. {now}]\n\n"))
}

/// The folder, both files and the list entry. Takes no lock: callers hold it.
async fn make_bot(
    name: String,
    avatar: Option<BotAvatar>,
    welcome: Option<String>,
    space: Option<String>,
    first_pick: Option<FirstPick>,
) -> Result<Bot, Fail> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(anyhow::anyhow!("a bot needs a name").into());
    }
    let id = uuid::Uuid::now_v7().to_string();
    let dir = bots_dir().await?.join(&id);
    tokio::fs::create_dir_all(&dir).await.context("could not make the bot's folder")?;
    write_atomic(&dir.join(INSTRUCTIONS), "").await?;
    // Before the first commit, so the ignore rule is in it and the pointer never is.
    write_pointer(&dir).await;
    tokio::fs::create_dir_all(dir.join(MEMORY)).await.context("could not make the bot's memory folder")?;
    tokio::fs::create_dir_all(dir.join(DOCS)).await.ok();

    let bot = Bot {
        id,
        name,
        path: dir.to_string_lossy().into_owned(),
        created: chrono::Utc::now().to_rfc3339(),
        avatar,
        welcome,
        greeting: Vec::new(),
        order: None,
        space: crate::projects::normalize_space(space),
        takes_space: false,
        auto_merge: None,
        first_pick,
        unknown: Default::default(),
    };
    let mut bots = read_list().await?;
    bots.push(bot.clone());
    save_list(&bots).await?;
    // A bot without history still works, so this failing fails nothing.
    if let Err(e) = start_history(&bot).await {
        eprintln!("[bot history] {e:#}");
    }
    Ok(bot)
}

/// Drops the list entry and the folder. The bot's sessions stay in the index,
/// as any session does once its project is gone; delete those on their own.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn delete_bot(id: String, sink: Sink) -> Result<(), Fail> {
    // A first message opening the bot's chat holds this until the chat is on
    // the index, so the settle below sees it rather than leaving it open on a
    // folder that is about to go. Taken before `BOTS_LOCK`, as the send does.
    let first = first_chat_lock(&id);
    let _first = first.lock().await;
    let _guard = BOTS_LOCK.lock().await;
    let mut bots = read_list().await?;
    let Some(at) = bots.iter().position(|b| b.id == id) else {
        return Ok(());
    };
    // Every chat still open in its folder is settled first, here rather than
    // by the caller: the frontend holds one side of the index and, with the
    // settled list up, cannot see the open chat. Settling stops it and its
    // hidden children; once the folder is gone nothing marks it a bot's.
    let open: Vec<String> = crate::store::read_index()
        .await?
        .into_iter()
        .filter(|s| !s.archived && Path::new(&s.cwd) == Path::new(&bots[at].path))
        .map(|s| s.session_id)
        .collect();
    for session_id in open {
        crate::write_session_flags(&session_id, Some(true), None, None, None, crate::MidTurn::Stop, sink.clone()).await?;
    }
    let bot = bots.remove(at);
    save_list(&bots).await?;
    if let Err(e) = crate::routines::remove_bot(&bot.id).await {
        eprintln!("[routines] {e:#}");
    }
    if let Err(e) = crate::library::remove_bot(&bot.id).await {
        eprintln!("[library] {e:#}");
    }
    // Only a folder this module made: a list entry edited by hand must not
    // aim the removal anywhere else.
    if Path::new(&bot.path).starts_with(bots_dir().await?) {
        tokio::fs::remove_dir_all(&bot.path).await.ok();
    }
    Ok(())
}

/// A bot chat's inbox row: its newest line — the reader's own message, the
/// bot's reaction to it, or its last reply — and the replies since the reader
/// last wrote. Worded here so every client draws it as it is.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "events.ts")]
pub struct BotPreview {
    pub text: Option<String>,
    pub replies: u32,
    /// `text` is already one plain line, to draw as it is. A server from
    /// before this sends the raw reply, which the client still cleans.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub plain: bool,
}

/// Each bot chat's inbox row, keyed by session.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn bot_previews(
    session_ids: Vec<String>,
) -> Result<std::collections::HashMap<String, BotPreview>, Fail> {
    let mut previews = std::collections::HashMap::new();
    for id in session_ids {
        let (text, replies) = crate::store::inbox_line(&id).await?;
        previews.insert(id, BotPreview { text, replies, plain: true });
    }
    Ok(previews)
}

/// How far back [`bot_task_reply`] reads a bot's chat: a task with no report
/// anywhere must not read a very long chat whole.
const REPLY_SCAN: u64 = 32 * 1024 * 1024;

/// How many of a task's reports [`bot_task_reply`] looks past for one the bot
/// answered.
const REPORTS_TRIED: usize = 10;

/// What a bot last told the reader about one of its tasks: its reply to the
/// task's newest report it answered. A report it let pass — answered by
/// messaging the task, or a turn that failed — is looked past, since its reply
/// to the one before is still its latest word on the task. `None` where there
/// is none to show, and the Waiting on you row opens the task instead.
///
/// Two passes, so a long chat costs a byte search: back from the end, each
/// chunk searched for the task's id and only a line holding it parsed, to a
/// report; then forward from there, parsing to the reply's end. Read where
/// asked rather than recorded as it happens, since a record would still need
/// this walk for every report logged before it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn bot_task_reply(session_id: String, task_id: String) -> Result<Option<String>, Fail> {
    let Some((mut log, len)) = crate::store::open_log(&session_id).await? else { return Ok(None) };
    Ok(task_reply(&mut log, len, &task_id, 256 * 1024).await?)
}

/// [`bot_task_reply`] over a log `len` bytes long, read `chunk` bytes at a time.
async fn task_reply(
    log: &mut (impl tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin),
    len: u64,
    task_id: &str,
    chunk: u64,
) -> Result<Option<String>> {
    let finder = memchr::memmem::FinderRev::new(task_id.as_bytes());
    let mut before = None;
    for _ in 0..REPORTS_TRIED {
        let report = crate::store::scan_back(log, len, before, REPLY_SCAN, chunk, |chunk, at| {
            finder.rfind_iter(chunk).find_map(|hit| {
                let start = memchr::memrchr(b'\n', &chunk[..hit]).map_or(0, |i| i + 1);
                let end = memchr::memchr(b'\n', &chunk[hit..]).map_or(chunk.len(), |i| hit + i);
                let report = log_line(&chunk[start..end]).is_some_and(|l| l.report_from() == Some(task_id));
                report.then_some((at + start as u64, at + end as u64))
            })
        })
        .await?;
        let Some((start, end)) = report else { return Ok(None) };
        let mut texts = Vec::new();
        crate::store::scan_forward(log, end, chunk as usize, |line| reply_goes_on(line, &mut texts)).await?;
        if !texts.is_empty() {
            return Ok(Some(texts.join("\n\n")));
        }
        before = Some(start);
    }
    Ok(None)
}

/// The kinds of line [`bot_task_reply`] reads, parsed no further.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ReplyPayload {
    UserMessage {
        text: String,
        from: Option<ReplySender>,
    },
    AssistantText {
        text: String,
    },
    TurnCompleted {
        status: String,
        #[serde(rename = "finalText")]
        final_text: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplySender {
    session_id: String,
    bot_id: Option<String>,
}

impl ReplyPayload {
    /// The task a report came from: a relayed message from a session, not a
    /// bot, and not a stall nudge, which is Dray's (`nudge_bot`) and gets no reply.
    fn report_from(&self) -> Option<&str> {
        let Self::UserMessage { text, from: Some(from) } = self else { return None };
        // Past the sender line `attribute` writes, which ends in a blank line.
        let said = text.split_once("]\n\n").map_or(text.as_str(), |(_, rest)| rest);
        (from.bot_id.is_none() && !said.starts_with("Stall nudge:")).then_some(from.session_id.as_str())
    }
}

/// A main-thread line of a kind [`ReplyPayload`] names; `None` for any other,
/// tested by needle before parsing.
fn log_line(line: &[u8]) -> Option<ReplyPayload> {
    use memchr::memmem::Finder;
    use std::sync::LazyLock;
    static NEEDLES: LazyLock<[Finder; 3]> = LazyLock::new(|| {
        [r#""type":"user_message""#, r#""type":"assistant_text""#, r#""type":"turn_completed""#]
            .map(|n| Finder::new(n.as_bytes()).into_owned())
    });
    #[derive(Deserialize)]
    struct Line {
        subagent: Option<serde::de::IgnoredAny>,
        payload: ReplyPayload,
    }
    if !NEEDLES.iter().any(|n| n.find(line).is_some()) {
        return None;
    }
    serde_json::from_slice::<Line>(line).ok().filter(|l| l.subagent.is_none()).map(|l| l.payload)
}

/// Takes the bot's text after a report until its turn ends or the next message
/// comes in. Reports landing back to back share the text after them, since a
/// bot busy when they land answers them together; anything else coming in ends
/// the reply. A failed turn's error sentence, which the harness also sends as
/// text, is no reply.
fn reply_goes_on(line: &[u8], texts: &mut Vec<String>) -> bool {
    match log_line(line) {
        Some(ReplyPayload::AssistantText { text }) => {
            if crate::events::has_text(&text) {
                texts.push(text);
            }
            true
        }
        // A reply ends with its turn.
        Some(ReplyPayload::TurnCompleted { status, final_text }) => {
            if status == "error" && final_text.is_some() && texts.last() == final_text.as_ref() {
                texts.pop();
            }
            false
        }
        Some(message) => texts.is_empty() && message.report_from().is_some(),
        None => true,
    }
}

/// Dray's own prompts on their way into a bot's chat, as (session, text): a
/// kickoff, or a review (#973). The transcript draws no bubble for either.
/// Read where the prompt's event is built: threading a flag through
/// `send_msg`'s twenty parameters for two callers would touch every other one.
/// Keyed on the text too, so a message the reader sends meanwhile is never
/// taken for one.
static DRAY_PROMPTS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

pub fn mark_dray_prompt(session_id: &str, prompt: &str) {
    DRAY_PROMPTS.lock().unwrap().push((session_id.to_string(), prompt.to_string()));
}

/// Whether `prompt` is Dray's own prompt for `session_id`, leaving the mark for
/// [`take_dray_prompt`]: a prompt queued behind a running turn is logged later.
pub fn is_dray_prompt(session_id: &str, prompt: &str) -> bool {
    DRAY_PROMPTS.lock().unwrap().iter().any(|(s, p)| s == session_id && p == prompt)
}

/// Whether `prompt`, now being logged in `session_id`, is Dray's own, and forgets it.
pub fn take_dray_prompt(session_id: &str, prompt: &str) -> bool {
    let mut marks = DRAY_PROMPTS.lock().unwrap();
    let at = marks.iter().position(|(s, p)| s == session_id && p == prompt);
    at.map(|i| marks.remove(i)).is_some()
}

/// Opens a bot's chat with the bot speaking first: a prompt the reader never
/// sees asks it to introduce itself, so the chat starts on its greeting.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn start_bot(
    id: String,
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    sink: Sink,
) -> Result<SessionIndexItem, Fail> {
    if !harness.names_a_cli() {
        return Err(anyhow::anyhow!("invalid harness").into());
    }
    let bot = list_bots()
        .await?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| anyhow::anyhow!("no bot {id}"))?;
    let session_id = uuid::Uuid::now_v7().to_string();
    let user = name_for(&bot).await;
    let prompt = kickoff_prompt(&bot, &user).await;
    mark_dray_prompt(&session_id, &prompt);
    if let Some(question) = user.question() {
        NAME_ASKS.lock().unwrap().push((session_id.clone(), question));
    }
    let sent = manager()
        .send_msg(
            &session_id, &prompt, &[], &[], harness, model, effort, permission_mode, fast,
            &bot.path, None, false, None, None, true, None, false, Some(&bot.name), None,
            crate::session::Origin::of_client(crate::analytics::client()), None, &sink,
        )
        .await;
    // A send that failed before logging the prompt left the mark behind.
    take_dray_prompt(&session_id, &prompt);
    let item = sent?
        .snapshot
        .map(|s| s.index_item)
        .ok_or_else(|| anyhow::anyhow!("the bot's chat started but returned no index entry"))?;
    sink.emit(crate::orchestration::SESSION_CREATED, &item).ok();
    // Here rather than at `create_bot`, which knows no agent yet: New bot
    // calls the two back to back. A remote reader's app counts it instead.
    if !crate::analytics::client_counts() {
        crate::analytics::bot_created(Some(item.harness), "app");
    }
    Ok(item)
}

/// Kickoff chats owed [`UserName::question`] once the greeting's turn ends.
/// Dray asks rather than the bot, so the question is always a message of its
/// own, which one model turn cannot promise; the kickoff tells the bot it is
/// coming.
static NAME_ASKS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// The question for the user's name owed by `session_id`'s turn that just
/// ended, where it was a kickoff owing one. Taken once, asked or not.
pub fn take_name_ask(session_id: &str) -> Option<String> {
    let mut asks = NAME_ASKS.lock().unwrap();
    let at = asks.iter().position(|(id, _)| id == session_id)?;
    Some(asks.remove(at).1)
}

/// What the bot is asked before anyone has written to it. The projects ride
/// along so its guess at a job has something to go on.
async fn kickoff_prompt(bot: &Bot, user: &UserName) -> String {
    let projects: Vec<String> = crate::projects::list_projects()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| Path::new(&p.path).file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let projects = if projects.is_empty() { "none yet".to_string() } else { projects.join(", ") };
    let (greet, unnamed) = match user {
        UserName::Known(user) => (format!("Greet the user as {user}"), String::new()),
        UserName::Handle(handle) => (
            "Greet the user without a name".to_string(),
            format!(" Their account is named {handle}, which may not be what they go by, so don't call them that yet: Dray asks whether to in a message of its own right after yours, so don't ask that either."),
        ),
        UserName::Unknown => (
            "Greet the user without a name".to_string(),
            " Never guess their name, from git or anywhere: Dray asks what to call them in a message of its own right after yours, so don't ask that either.".to_string(),
        ),
    };
    fill(KICKOFF_PROMPT, &[("name", &bot.name), ("projects", &projects), ("greet", &greet), ("unnamed", &unnamed)])
}

/// Caller holds `BOTS_LOCK`: the file is rewritten whole.
async fn save_list(bots: &[Bot]) -> Result<()> {
    write_atomic(&list_path().await?, serde_json::to_string_pretty(bots)?).await
}

async fn read_file(path: &Path) -> String {
    tokio::fs::read_to_string(path).await.unwrap_or_default()
}

/// The bot whose session runs in `cwd`, if any.
pub async fn bot_at(cwd: &str) -> Option<Bot> {
    let bots = read_list().await.ok()?;
    bots.into_iter().find(|b| same_dir(&b.path, cwd))
}

/// The bot whose folder is `path` or holds it. Inside counts: git finds the
/// bot's history from any folder under it.
pub async fn bot_holding(path: &str) -> Option<Bot> {
    let bots = read_list().await.ok()?;
    bots.into_iter().find(|b| holds(&b.path, path))
}

/// The session whose browser a `dray browser` step from `session_id` drives.
/// A bot chat is every session in its folder, and an agent switch starts a
/// newer one, so its pages live on the oldest (#878); `botBrowser` in the
/// frontend picks the same. Anything else, a bot's tasks included, its own.
pub async fn browser_owner(session_id: &str) -> String {
    let Some(item) = crate::store::get_session_index_item(session_id).await.ok().flatten() else {
        return session_id.to_string();
    };
    if bot_at(&item.cwd).await.is_none() {
        return session_id.to_string();
    }
    match chat_sessions(&item.cwd).await.ok().and_then(|c| c.into_iter().next()) {
        Some(oldest) => oldest.session_id,
        None => session_id.to_string(),
    }
}

/// Component-wise, so `bots/bb` is not inside `bots/b`.
pub(crate) fn holds(dir: &str, path: &str) -> bool {
    Path::new(path).starts_with(dir)
}

fn same_dir(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Whether two sessions' `cwd`s are one folder, as a bot's chat and its runs share.
pub fn same_folder(a: &str, b: &str) -> bool {
    same_dir(a, b)
}

/// Whether `item` is a bot's session, or anything one started, at any depth.
///
/// Everything under a bot runs hidden and reports back after every turn, and a
/// grandchild belongs to that arrangement as much as a child does. A bot on
/// another machine is in no index here, so its tree starts at the task it
/// started here, the one this server keeps reports for.
pub async fn in_bot_tree(item: &SessionIndexItem) -> bool {
    if bot_chat_of(item).await.is_some() {
        return true;
    }
    let owed = crate::remote_reports::owed_tasks().await;
    !owed.is_empty() && crate::store::reaches(item, |i| owed.contains(&i.session_id)).await.unwrap_or(false)
}

/// The bot chat session `item` is, or the one it descends from.
pub(crate) async fn bot_chat_of(item: &SessionIndexItem) -> Option<SessionIndexItem> {
    let bots = read_list().await.ok()?;
    if bots.is_empty() {
        return None;
    }
    let mut at = Some(item.clone());
    // Bounded: an index that points a session at its own ancestor must cost a
    // wrong answer, never a hung turn.
    for _ in 0..8 {
        let item = at?;
        if bots.iter().any(|b| same_dir(&b.path, &item.cwd)) {
            return Some(item);
        }
        at = crate::store::tree_parent(&item).await.ok().flatten();
    }
    None
}

/// Whether `item` is a bot's task, whose sub-tasks outlive it: settling or
/// deleting it leaves them running, adopted by the nearest live ancestor, where
/// any other session's hidden children go with it. Only under a bot here: one
/// on another machine leaves no live session here to adopt them.
pub async fn keeps_children(item: &SessionIndexItem) -> bool {
    bot_at(&item.cwd).await.is_none() && bot_chat_of(item).await.is_some()
}

/// `base` with the bot's own block added where `cwd` is a bot's folder, or the
/// task block where `session_id` is a task reporting back to a bot's tree.
///
/// Every harness's system-prompt slot goes through here, so a bot is the same
/// bot on each. Read at spawn: a session already running keeps the text it
/// started with, which is fine for the bot's own edits — it made them, so it
/// knows — and is why Settings says an edit lands at the bot's next start.
/// The instructions are not in it: the agent loads `AGENTS.md` itself, and
/// injecting them too would put them in its context twice.
pub async fn system_prompt(base: &str, session_id: &str, cwd: &str, harness: Harness) -> String {
    let bots = read_list().await.unwrap_or_default();
    let Some(bot) = bots.iter().find(|b| same_dir(&b.path, cwd)) else {
        return if reports_to_parent(session_id).await {
            format!("{base}\n\n{}", TASK_PROMPT.trim_end())
        } else {
            base.to_string()
        };
    };
    let others = roster(&bots, bot).await;
    ROSTER_SEEN.lock().unwrap().insert(session_id.to_string(), others.clone());
    prepare_folder(bot).await;
    let instructions = read_file(&Path::new(&bot.path).join(INSTRUCTIONS)).await;
    let user = name_for(bot).await;
    format!("{base}\n\n{}", bot_block(bot, &others, &instructions, &user, harness))
}

/// Where a bot sends long work that changes no repo. Measured on a Mac: a
/// background subagent outlives the turn and wakes the parent with its result
/// on Claude Code and grok. Codex keeps one running but never wakes the
/// parent, fx holds the turn until it ends, and pi has none, so those start a
/// task. The tool is named because Codex reached for a background shell until
/// told which tool to use.
fn long_work(harness: Harness) -> &'static str {
    match harness {
        Harness::ClaudeCode => {
            "Other work that takes more than a couple of minutes or has several steps, such as setting up a machine, research, checking logs or taking a snapshot, goes to a background subagent: the Agent tool with `run_in_background: true`. Your turn then ends at once, and its result comes back to you on its own. Pass on what matters when it reports."
        }
        Harness::Grok => {
            "Other work that takes more than a couple of minutes or has several steps, such as setting up a machine, research, checking logs or taking a snapshot, goes to a background subagent: `spawn_subagent` with `background: true`, and no waiting on it. Your turn then ends at once, and its result comes back to you on its own. Pass on what matters when it reports."
        }
        _ => {
            "So does other work that takes more than a couple of minutes or has several steps, such as setting up a machine, research, checking logs or taking a snapshot: start it with `--no-project` or `--no-worktree`, below."
        }
    }
}

/// Readies the folder of the bot whose session runs in `cwd`, where it is a
/// bot's. For a resume that sends no prompt, grok's and fx's, which would
/// otherwise skip [`system_prompt`] and the move of an old `INSTRUCTIONS.md`.
pub async fn prepare(cwd: &str) {
    if let Some(bot) = bot_at(cwd).await {
        prepare_folder(&bot).await;
    }
}

/// Makes `docs/` where it is missing. A missing one means a bot older than
/// the rule, and a grok or fx chat resumes on the prompt it started with, so
/// the bot is told once, whatever its agent.
async fn ensure_docs(bot: &Bot) {
    let dir = Path::new(&bot.path);
    if !dir.join(DOCS).exists() && tokio::fs::create_dir_all(dir.join(DOCS)).await.is_ok() {
        note_bot(
            &bot.path,
            Note::Docs,
            format!("Your folder now has `{DOCS}/`. Put every document you make for the user to open later there, such as a guide, a summary, a plan or research notes, never on the Desktop, in `/tmp` or in a repo, and give the user its path. Sort them into a folder per category: `{DOCS}/personal/` for the user's personal things, and others you name as needed. Not for task scratch files or memory."),
        );
    }
}

/// What every spawn of a bot needs on disk before its agent reads the folder.
async fn prepare_folder(bot: &Bot) {
    let dir = Path::new(&bot.path);
    // Ahead of the history, so a folder getting its first commit here never
    // commits the pointer.
    write_pointer(dir).await;
    // Every bot's spawn passes here, so a bot made before there was history
    // gets it on first use, and its prompt is true from its first turn.
    if let Err(e) = start_history(bot).await {
        eprintln!("[bot history] {e:#}");
    }
    if let Err(e) = move_legacy_instructions(bot).await {
        eprintln!("[bot instructions] {e:#}");
    }
    // A bot made before memory was a folder has none, and the prompt sends it
    // straight to one. Its old `MEMORY.md` is left alone: bots had no users yet.
    tokio::fs::create_dir_all(dir.join(MEMORY)).await.ok();
    ensure_docs(bot).await;
    learn::ensure_skills(dir).await;
    if let Err(e) = write_user_file(bot).await {
        eprintln!("[user name] {e:#}");
    }
}

/// Writes the name the bots already know to a [`USER_FILE`] the bot has none
/// of, so its first turn finds it there. Committed on its own: in the turn's
/// commit it would draw a "Learned" row and read as the user telling the name.
async fn write_user_file(bot: &Bot) -> Result<()> {
    let dir = Path::new(&bot.path);
    if tokio::fs::symlink_metadata(dir.join(USER_FILE)).await.is_ok() {
        return Ok(());
    }
    let UserName::Known(name) = name_for(bot).await else { return Ok(()) };
    let _guard = HISTORY_LOCK.lock().await;
    write_atomic(&dir.join(USER_FILE), &format!("{name}\n")).await?;
    if dir.join(".git").exists() {
        commit_paths(bot, "Note the user's name", &[USER_FILE]).await?;
    }
    Ok(())
}

/// Writes the `CLAUDE.md` that imports the instructions for Claude Code, and
/// the ignore rule that keeps it out of grok's rules and the bot's history. A
/// `CLAUDE.md` already there is left alone.
async fn write_pointer(dir: &Path) {
    let ignore = dir.join(".gitignore");
    let ignored = read_file(&ignore).await;
    let rule = format!("/{CLAUDE_POINTER}");
    if !ignored.lines().any(|l| l.trim() == rule || l.trim() == CLAUDE_POINTER) {
        let sep = if ignored.is_empty() || ignored.ends_with('\n') { "" } else { "\n" };
        if let Err(e) = write_atomic(&ignore, &format!("{ignored}{sep}{rule}\n")).await {
            eprintln!("[bot instructions] {e:#}");
        }
    }
    let pointer = dir.join(CLAUDE_POINTER);
    if tokio::fs::symlink_metadata(&pointer).await.is_err() {
        if let Err(e) = write_atomic(&pointer, POINTER_TEXT).await {
            eprintln!("[bot instructions] {e:#}");
        }
    }
}

/// Moves a bot's `INSTRUCTIONS.md` to `AGENTS.md` (#1118) and commits the
/// move on its own, with the ignore rule [`write_pointer`] added, so the turn
/// that follows reads no rule as removed and re-added. An `AGENTS.md` the bot
/// already has keeps its text, with the old file's appended below.
async fn move_legacy_instructions(bot: &Bot) -> Result<()> {
    let dir = Path::new(&bot.path);
    let legacy = dir.join(LEGACY_INSTRUCTIONS);
    if !legacy.exists() {
        return Ok(());
    }
    let _guard = HISTORY_LOCK.lock().await;
    let old = tokio::fs::read_to_string(&legacy).await.context("could not read INSTRUCTIONS.md")?;
    let now = read_file(&dir.join(INSTRUCTIONS)).await;
    // Ending on the old text whole, as a move writes it, means one cut off
    // before the removal; appending again would repeat every rule. Matched
    // as that block, never a substring, which a longer rule can hold.
    let (tail, block) = (now.trim_end(), old.trim_end());
    let copied = tail == block || tail.ends_with(&format!("\n\n{block}"));
    let merged = if now.trim().is_empty() {
        old
    } else if old.trim().is_empty() || copied {
        now
    } else {
        format!("{}\n\n{old}", now.trim_end())
    };
    write_atomic(&dir.join(INSTRUCTIONS), &merged).await?;
    tokio::fs::remove_file(&legacy).await.context("could not remove INSTRUCTIONS.md")?;
    // A grok or fx chat resumes on the prompt it started with, which still
    // names the old file, so the bot is told whatever its agent.
    note_bot(
        &bot.path,
        Note::Moved,
        format!("Your instructions moved from `{LEGACY_INSTRUCTIONS}` to `{INSTRUCTIONS}`, which your agent loads on its own at the start of every session. Edit `{INSTRUCTIONS}` from now on; `{LEGACY_INSTRUCTIONS}` is gone."),
    );
    if !dir.join(".git").exists() {
        return Ok(());
    }
    // A pathspec naming a file neither on disk nor tracked fails the add.
    let mut paths = Vec::new();
    for path in [INSTRUCTIONS, ".gitignore", LEGACY_INSTRUCTIONS] {
        if dir.join(path).exists() || !git(dir, &["ls-files", "--", path]).await?.trim().is_empty() {
            paths.push(path);
        }
    }
    commit_paths(bot, "Move INSTRUCTIONS.md to AGENTS.md", &paths).await
}

/// The bot's own block, `{name}`, `{path}`, `{others}` and `{instructions}`
/// (a note on the file, never its text) filled at spawn.
const BOT_PROMPT: &str = include_str!("bots/bot_prompt.md");
/// Told to every task under a bot. Unaware its reply is relayed, a task also
/// sent it with `dray session send`, and the bot read every report twice.
const TASK_PROMPT: &str = include_str!("bots/task_prompt.md");
/// The bot's first turn, before anyone has written to it.
const KICKOFF_PROMPT: &str = include_str!("bots/kickoff_prompt.md");

/// Fills `{key}` placeholders in one pass, so a value spelling a placeholder —
/// the bot's own files can say anything — is never filled in turn. An unknown
/// `{…}` is left as written.
fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let hit = after.find('}').and_then(|end| {
            vars.iter().find(|(key, _)| *key == &after[..end]).map(|(_, value)| (*value, end))
        });
        match hit {
            Some((value, end)) => {
                out.push_str(value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim_end().to_string()
}

/// Whether Dray relays this session's turns to its parent: the check
/// [`report_to_parent`](crate::orchestration::report_to_parent) makes, read
/// off the index entry `send_msg` writes before the spawn.
async fn reports_to_parent(session_id: &str) -> bool {
    match crate::store::get_session_index_item(session_id).await {
        Ok(Some(item)) => {
            item.parent_session_id.is_some() && in_bot_tree(&item).await
        }
        _ => false,
    }
}

/// One bot's folder at a time: a first-use init and a turn's commit must not
/// both run `git add` in it.
static HISTORY_LOCK: Mutex<()> = Mutex::const_new(());

/// Makes the bot's folder a git repository with a first commit, where it is
/// not one yet. `.git` is looked for rather than asked of git, which would
/// answer for a repository the home happens to sit inside.
async fn start_history(bot: &Bot) -> Result<()> {
    let _guard = HISTORY_LOCK.lock().await;
    let dir = Path::new(&bot.path);
    if dir.join(".git").exists() {
        return Ok(());
    }
    git(dir, &["init", "-q", "-b", "main"]).await?;
    commit_all(bot, Some("Start history")).await.map(drop)
}

/// Commits what a turn of the bot at `cwd` changed in its folder, where `cwd`
/// is a bot's, and reads back the lessons in it. Dray does it rather than the
/// bot, which could forget. `None` where `cwd` is no bot's.
///
/// Only the bot's chat owes a tidy: a routine's run shares the folder, and a
/// tidy sent there would land its rows outside the chat.
pub async fn commit_turn(cwd: &str, session_id: &str, notes: learn::TurnNotes, sink: &Sink) -> Option<learn::Turn> {
    let bot = bot_at(cwd).await?;
    let mut turn = commit_bot_turn(&bot, notes).await;
    let chat = crate::store::get_session_index_item(session_id).await.ok().flatten().is_some_and(|i| is_chat_session(&i));
    if !chat {
        turn.tidy = None;
    }
    if let Some(commit) = &turn.commit {
        learn_user_name(&bot, commit, sink).await;
    }
    Some(turn)
}

async fn commit_bot_turn(bot: &Bot, notes: learn::TurnNotes) -> learn::Turn {
    let mut turn = learn::Turn { notes, ..Default::default() };
    if let Err(e) = start_history(bot).await {
        eprintln!("[bot history] {e:#}");
        return turn;
    }
    let dir = Path::new(&bot.path);
    let _guard = HISTORY_LOCK.lock().await;
    if turn.notes.reviewing() {
        match learn::keep_rules(dir, turn.notes.tidying()).await {
            Ok(true) => eprintln!("[bot learn] a review took a rule away from {}; put back", bot.name),
            Ok(false) => {}
            Err(e) => eprintln!("[bot learn] {e:#}"),
        }
    }
    learn::saves_committed(dir);
    turn.commit = match commit_all(bot, None).await {
        Ok(commit) => commit,
        Err(e) => {
            eprintln!("[bot history] {e:#}");
            None
        }
    };
    if let Some(commit) = &turn.commit {
        match learn::read_commit(dir, commit).await {
            Ok((files, oversize)) => (turn.files, turn.oversize) = (files, oversize),
            Err(e) => eprintln!("[bot learn] {e:#}"),
        }
    }
    turn.tidy = learn::tidy_owed(dir).await;
    turn
}

/// Stages everything and commits it, where anything changed, answering the
/// commit. `None` names the files changed instead.
async fn commit_all(bot: &Bot, message: Option<&str>) -> Result<Option<String>> {
    let dir = Path::new(&bot.path);
    git(dir, &["add", "-A"]).await?;
    let changed = git(dir, &["diff", "--cached", "--name-only", "-z"]).await?;
    let files: Vec<&str> = changed.split('\0').filter(|f| !f.is_empty()).collect();
    if files.is_empty() {
        return Ok(None);
    }
    let message = message.map_or_else(|| turn_message(&files), str::to_string);
    commit_as(bot, &["commit", "-q", "-m", &message]).await?;
    Ok(Some(git(dir, &["rev-parse", "HEAD"]).await?.trim().to_string()))
}

/// Commits `paths` alone, staged first, leaving anything else in the folder
/// for the turn's own commit.
async fn commit_paths(bot: &Bot, message: &str, paths: &[&str]) -> Result<()> {
    let mut add = vec!["add", "-A", "--"];
    add.extend_from_slice(paths);
    git(Path::new(&bot.path), &add).await?;
    let mut commit = vec!["commit", "-q", "-m", message, "--"];
    commit.extend_from_slice(paths);
    commit_as(bot, &commit).await
}

/// Runs a commit as the bot: its own name on every one, so its history needs
/// no global identity and reads as its own. Given each time rather than
/// written to the repo's config once, which a setup cut off after `init`
/// would skip.
async fn commit_as(bot: &Bot, args: &[&str]) -> Result<()> {
    let name = format!("user.name={}", bot.name);
    let email = format!("user.email={}@bots.dray.local", bot.id);
    let mut all = vec!["-c", name.as_str(), "-c", email.as_str()];
    all.extend_from_slice(args);
    git(Path::new(&bot.path), &all).await.map(drop)
}

/// The two halves of what a "Learned" row changed, for View diff.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn bot_learned_diff(session_id: String, commit: String, path: String) -> Result<learn::LearnedDiff, Fail> {
    let bot = bot_of_session(&session_id).await?;
    Ok(learn::diff(&bot, &commit, &path).await?)
}

/// Undo on a "Learned" row: reverts that one file or skill of the commit and says so in
/// the chat, where the row reads it back as undone.
///
/// The bot is told too, hidden like a review: a running child read its
/// instructions at spawn and still follows the rule the file no longer holds.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn bot_undo_learned(session_id: String, commit: String, path: String, sink: Sink) -> Result<(), Fail> {
    let bot = bot_of_session(&session_id).await?;
    let tidy = learn::is_tidy(&bot, &commit, &path).await;
    let live = learn::undo(&bot, &commit, &path).await?;
    let item = crate::store::get_session_index_item(&session_id).await?.context("no such session")?;
    let told = learn::undone_prompt(&live, &commit, tidy);
    let payload = crate::events::AgentEventPayload::LearnedUndone { commit, path };
    manager().log_event(&session_id, item.harness, payload, &sink).await?;
    crate::orchestration::send_review(session_id, told, sink).await?;
    Ok(())
}

async fn bot_of_session(session_id: &str) -> Result<Bot> {
    let item = crate::store::get_session_index_item(session_id).await?.context("no such session")?;
    bot_at(&item.cwd).await.context("that session is no bot's chat")
}

fn turn_message(files: &[&str]) -> String {
    let shown = files.iter().take(3).copied().collect::<Vec<_>>().join(", ");
    match files.len() {
        n if n > 3 => format!("Update {shown} and {} more", n - 3),
        _ => format!("Update {shown}"),
    }
}

/// Runs git in a bot's folder, cut off from the reader's global setup: their
/// hooks would run against the notes and could fail or hang a commit, their
/// ignore rules could leave the bot's notes untracked, a signing key would
/// prompt on every turn, and Git for Windows' `autocrlf` would hand back a
/// restored note with CRLF endings it was never written with.
async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = tokio::process::Command::new("git")
        .args(["-c", "core.hooksPath=/dev/null", "-c", "core.excludesFile=/dev/null", "-c", "commit.gpgsign=false"])
        .args(["-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .await
        .context("could not run git")?;
    if !out.status.success() {
        anyhow::bail!("git: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What the prompt says about the instructions file, never its text: the
/// agent loads that itself. Something only where the bot must act on it; a
/// file over its cap is tidied in a review (`learn::tidy_owed`), not here.
fn instructions_note(instructions: &str) -> String {
    if instructions.trim().is_empty() {
        format!("`{INSTRUCTIONS}` is empty: your job is whatever the user tells you first, so write it down there.")
    } else {
        String::new()
    }
}

fn bot_block(bot: &Bot, others: &str, instructions: &str, user: &UserName, harness: Harness) -> String {
    let user = match user {
        UserName::Known(user) => format!(
            "Call the user {user}. If they ask to be called something else, write just that name to `{USER_FILE}` in your folder and use it from then on; Dray shares it with the other bots."
        ),
        UserName::Handle(handle) => format!(
            "Your chat opens by asking the user \"Should I call you {handle}, or something else?\": {handle} is their Dray account's name and may be a username, so don't call them that until they say so. Their reply answers it. In that turn, before anything else, write the name to `{USER_FILE}` in your folder: just {handle} if they agree in any way (\"yes\", \"sure\", \"fine\"), else just the name they give. Then call them by it. Dray shares the file with the other bots."
        ),
        UserName::Unknown => format!(
            "You don't know the user's name yet. Never guess it, from git, the computer's account or anywhere else. Your chat opens by asking what to call them; when they say, write just that name to `{USER_FILE}` in your folder and use it from then on. Dray shares it with the other bots."
        ),
    };
    fill(
        BOT_PROMPT,
        &[
            ("name", &bot.name),
            ("path", &bot.path),
            ("instructions", &instructions_note(instructions)),
            ("others", others),
            ("user", &user),
            ("long_work", long_work(harness)),
            ("max_hops", &talk::MAX_HOPS.to_string()),
        ],
    )
}

/// A closing tag inside the text would end the block early and let the rest
/// read as prompt — so it is broken up, as OpenBot does for its own file.
fn escape(text: &str, tag: &str) -> String {
    text.replace(&format!("</{tag}>"), &format!("<\\/{tag}>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot() -> Bot {
        Bot { id: "b".into(), name: "Ops".into(), path: "/h/bots/b".into(), created: String::new(), avatar: None, welcome: None, greeting: Vec::new(), order: None, space: None, takes_space: false, auto_merge: None, first_pick: None, unknown: Default::default() }
    }

    /// The real file passes over a log in memory, at chunk sizes that cut
    /// lines in two, so a report straddling a chunk is still found and read.
    #[tokio::test]
    async fn task_reply_reads_the_bot_text_after_each_report() {
        let report = |id: &str, said: &str| {
            let text = format!("[message from the Dray session \"{id}\" ({id})]\n\n{said}");
            serde_json::json!({ "type": "user_message", "text": text, "from": { "sessionId": id, "title": id } })
        };
        let user = |text: &str| serde_json::json!({ "type": "user_message", "text": text, "from": null });
        let said = |text: &str| serde_json::json!({ "type": "assistant_text", "block": { "messageId": "m", "index": 0 }, "text": text });
        let mut payloads = vec![
            report("a", "Old report"),
            said("Old reply"),
            report("a", "Should I keep it?"),
            report("b", "Done"),
            said("A asks whether to keep it."),
            said("B is done."),
            report("a", "Stall nudge: this task has sat idle"),
            said("ignored"),
            report("c", "Which port?"),
            user("thanks"),
            said("You're welcome."),
            report("d", "Pick one?"),
            said("D asks you to pick one."),
            // Answered by messaging the task, so nothing in the chat.
            report("d", "Going with the first."),
            report("c", "Which port, again?"),
            said("API Error: Can't reach the API server"),
            serde_json::json!({ "type": "turn_completed", "status": "error", "finalText": "API Error: Can't reach the API server" }),
            report("f", "First"),
            said("F reply"),
        ];
        // More unanswered reports than `bot_task_reply` looks past.
        for _ in 0..REPORTS_TRIED {
            payloads.extend([report("f", "Again"), user("ok")]);
        }
        // Serialized the way the log writes them, so the needle tests are pinned too.
        let mut lines: Vec<String> = payloads
            .into_iter()
            .map(|payload| serde_json::json!({ "id": "x", "subagent": null, "payload": payload }).to_string())
            .collect();
        lines.insert(6, serde_json::json!({ "subagent": { "id": "s" }, "payload": said("a subagent's word") }).to_string());
        let log = lines.join("\n") + "\n";

        let both = Some("A asks whether to keep it.\n\nB is done.".to_string());
        let want = [
            // An error sentence is no reply, and the reader's message closed c's first report.
            ("a", both.clone()),
            ("b", both),
            ("c", None),
            // d's newest report was let pass, so its reply to the one before stands.
            ("d", Some("D asks you to pick one.".to_string())),
            ("e", None),
            // Looking past stops after REPORTS_TRIED reports.
            ("f", None),
        ];
        for chunk in [61, 300, 1 << 20] {
            for (task, reply) in &want {
                let mut file = std::io::Cursor::new(log.as_bytes());
                let got = task_reply(&mut file, log.len() as u64, task, chunk).await.unwrap();
                assert_eq!(&got, reply, "task {task}, chunk {chunk}");
            }
        }
    }

    fn indexed(id: &str, cwd: &str, parent: Option<&str>, run: bool) -> SessionIndexItem {
        let mut item: SessionIndexItem = serde_json::from_value(serde_json::json!({
            "sessionId": id, "harness": "claude_code", "cwd": cwd, "projectPath": "/r",
            "title": id, "status": "idle", "parentSessionId": parent,
            "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
            "archived": false, "pinned": false,
        }))
        .unwrap();
        if run {
            item.routine_run = Some("r1".into());
        }
        item
    }

    /// A task a routine run started is the bot's, though the run is not a task.
    #[test]
    fn open_tasks_include_what_a_routine_run_started() {
        let items = [
            indexed("chat", "/h/bots/b", None, false),
            indexed("run", "/h/bots/b", Some("chat"), true),
            indexed("by-chat", "/r", Some("chat"), false),
            indexed("by-run", "/r", Some("run"), false),
            indexed("elsewhere", "/r", Some("other"), false),
        ];
        let ids: Vec<&str> = open_tasks(&bot(), &items).iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(ids.contains(&"by-chat") && ids.contains(&"by-run"));
    }

    /// A routine run or a task in the bot's folder shares its cwd with the chat
    /// and must never stand in for it: settling one settled the chat (#1881).
    #[test]
    fn only_the_chat_itself_is_a_chat_session() {
        assert!(is_chat_session(&indexed("chat", "/h/bots/b", None, false)));
        assert!(!is_chat_session(&indexed("run", "/h/bots/b", Some("chat"), true)));
        assert!(!is_chat_session(&indexed("task", "/h/bots/b", Some("chat"), false)));
        // A run whose chat was deleted is still a run.
        assert!(!is_chat_session(&indexed("orphan-run", "/h/bots/b", None, true)));
    }

    #[test]
    fn a_role_is_the_first_line_of_agents_md_bare() {
        assert_eq!(role_line(""), None);
        assert_eq!(role_line("\n  \n# \n"), None);
        assert_eq!(role_line("\n# Runs releases for dray.\n\nMore rules."), Some("Runs releases for dray.".into()));
        assert_eq!(role_line("- Watches CI"), Some("Watches CI".into()));
        let long = "é".repeat(ROLE_CAP + 5);
        assert_eq!(role_line(&long), Some(format!("{}…", "é".repeat(ROLE_CAP))));
    }

    #[test]
    fn block_points_at_the_instructions_and_memory_without_their_text() {
        let block = bot_block(&bot(), "The other bots, each with its role:\n\n- \"Research\": Reads papers.", "Watch CI.", &UserName::Unknown, Harness::ClaudeCode);
        assert!(!block.contains("Watch CI."), "the agent loads AGENTS.md itself");
        assert!(block.contains(&format!("`{INSTRUCTIONS}`")));
        assert!(block.contains("/h/bots/b"));
        assert!(block.contains(&format!("`{MEMORY}/`")));
        assert!(block.contains("YYYY-MM-DD-short-title.md"));
        assert!(block.contains(&format!("`{DOCS}/personal/`")));
        assert!(block.contains("never ask it to report back"));
        assert!(block.contains("dray session settle <id> --delete-worktree"));
        assert!(block.contains("- \"Research\": Reads papers."));
    }

    /// Claude Code and grok are told to use a background subagent, naming the
    /// tool; Codex, fx and pi have none that wakes the bot, so their long work
    /// goes to a task.
    #[test]
    fn long_work_goes_where_the_harness_can_take_it() {
        let claude = bot_block(&bot(), "", "", &UserName::Unknown, Harness::ClaudeCode);
        assert!(claude.contains("the Agent tool with `run_in_background: true`"));
        let grok = bot_block(&bot(), "", "", &UserName::Unknown, Harness::Grok);
        assert!(grok.contains("`spawn_subagent` with `background: true`"));
        for harness in [Harness::Pi, Harness::Codex, Harness::Fx] {
            let block = bot_block(&bot(), "", "", &UserName::Unknown, harness);
            assert!(!block.contains("subagent"), "{harness:?}");
            assert!(block.contains("start it with `--no-project` or `--no-worktree`"), "{harness:?}");
        }
        assert!(!claude.contains("{long_work}"));
    }

    #[test]
    fn a_first_pick_survives_the_list_and_an_unreadable_one_costs_only_itself() {
        let pick = FirstPick { harness: Harness::ClaudeCode, model: ModelId::new("haiku"), effort: Some(Effort::Low) };
        let saved = serde_json::to_value(Bot { first_pick: Some(pick.clone()), ..bot() }).unwrap();
        assert_eq!(saved["firstPick"], serde_json::json!({"harness": "claude_code", "model": "haiku", "effort": "low"}));
        assert_eq!(serde_json::from_value::<Bot>(saved.clone()).unwrap().first_pick, Some(pick));

        let mut newer = saved;
        newer["firstPick"]["effort"] = "beyond".into();
        let read: Bot = serde_json::from_value(newer).unwrap();
        assert_eq!((read.name.as_str(), read.first_pick), ("Ops", None));
        assert!(serde_json::to_value(bot()).unwrap().get("firstPick").is_none());
    }

    fn named_bot(id: &str, name: &str) -> Bot {
        Bot { id: id.into(), name: name.into(), ..bot() }
    }

    #[test]
    fn places_only_the_bots_named_and_says_when_one_moved() {
        let mut bots = vec![named_bot("a", "A"), named_bot("b", "B")];
        let places = std::collections::HashMap::from([("b".to_string(), 0), ("elsewhere".to_string(), 1)]);
        assert!(place_bots(&mut bots, &places));
        assert_eq!(bots.iter().map(|b| b.order).collect::<Vec<_>>(), [None, Some(0)]);
        assert!(!place_bots(&mut bots, &places));
    }

    #[test]
    fn an_unplaced_bot_writes_no_order_and_an_old_list_reads() {
        assert!(!serde_json::to_string(&bot()).unwrap().contains("order"));
        let old: Bot = serde_json::from_str(r#"{"id":"b","name":"Ops","path":"/p","created":""}"#).unwrap();
        assert_eq!(old.order, None);
        let placed = Bot { order: Some(3), ..bot() };
        assert!(serde_json::to_string(&placed).unwrap().contains(r#""order":3"#));
    }

    #[test]
    fn an_old_list_reads_as_filed_nowhere_and_a_filed_bot_keeps_its_space() {
        let old: Bot = serde_json::from_str(r#"{"id":"b","name":"Ops","path":"/p","created":""}"#).unwrap();
        assert_eq!((old.space.as_deref(), old.takes_space), (None, false));
        let saved = serde_json::to_value(&old).unwrap();
        assert!(saved.get("space").is_none() && saved.get("takesSpace").is_none());
        let filed = Bot { space: Some("Work".into()), ..bot() };
        let back: Bot = serde_json::from_value(serde_json::to_value(&filed).unwrap()).unwrap();
        assert_eq!(back.space.as_deref(), Some("Work"));
    }

    #[test]
    fn rewriting_the_list_keeps_what_a_newer_build_wrote() {
        let bot: Bot = serde_json::from_str(r#"{"id":"b","name":"Ops","path":"/p","created":"","fromLater":[1]}"#).unwrap();
        assert_eq!(serde_json::to_value(&bot).unwrap()["fromLater"], serde_json::json!([1]));
    }

    #[test]
    fn a_bot_is_found_by_id_or_by_name_in_any_case() {
        let bots = [named_bot("1", "Ops"), named_bot("2", "Research"), named_bot("3", "twin"), named_bot("4", "Twin")];
        assert_eq!(named(&bots, "ops").unwrap().id, "1");
        assert_eq!(named(&bots, " Research ").unwrap().id, "2");
        assert_eq!(named(&bots, "2").unwrap().id, "2");
        assert!(named(&bots, "nobody").unwrap_err().to_string().contains("dray bot ls"));
        assert!(named(&bots, "TWIN").unwrap_err().to_string().contains("3, 4"));
    }

    #[test]
    fn two_bots_cannot_share_a_name() {
        let bots = [named_bot("1", "Ops")];
        assert!(name_free(&bots, " ops", None).is_err());
        assert!(name_free(&bots, "OPS", Some("1")).is_ok(), "renaming a bot to its own name");
        assert!(name_free(&bots, "Research", None).is_ok());
    }

    #[test]
    fn a_face_takes_what_it_is_given_and_picks_the_rest() {
        let face1 = face(Some("Ghost"), Some(145.0), None).unwrap();
        assert_eq!((face1.shape.as_str(), face1.hue, face1.colour), ("ghost", 145.0, None));
        let picked = face(None, None, None).unwrap();
        assert!(SHAPES.contains(&picked.shape.as_str()));
        assert_eq!((picked.colour.as_deref(), picked.hue), (Some("white"), 250.0));
        assert!(face(Some("droplet"), None, None).is_err(), "the droplet is left out, as in the app");
        assert!(face(None, Some(400.0), None).is_err());
    }

    #[test]
    fn a_colour_name_writes_the_hue_an_older_build_draws() {
        let yellow = face(Some("round"), Some(10.0), Some("Yellow")).unwrap();
        assert_eq!((yellow.colour.as_deref(), yellow.hue), (Some("yellow"), 80.0));
        assert!(face(None, None, Some("mauve")).unwrap_err().to_string().contains("teal"));
    }

    #[test]
    fn a_retired_shape_is_drawn_as_its_heir() {
        assert_eq!(face(Some("organic"), Some(25.0), None).unwrap().shape, "round");
        assert_eq!(face(Some("sun"), Some(25.0), None).unwrap().shape, "nub");
    }

    #[test]
    fn a_face_saved_before_colour_names_still_reads() {
        let old: BotAvatar = serde_json::from_str(r#"{"shape":"cloud","hue":250}"#).unwrap();
        assert_eq!((old.shape.as_str(), old.hue, old.colour.as_deref()), ("cloud", 250.0, None));
        let written = serde_json::to_string(&old).unwrap();
        assert!(!written.contains("colour"), "no name is written where none was picked");
    }

    fn event(payload: serde_json::Value, subagent: bool) -> crate::events::AgentEvent {
        let mut event = crate::events::AgentEvent::mint(
            "s".into(),
            Harness::ClaudeCode,
            0,
            None,
            None,
            serde_json::from_value(payload).unwrap(),
        );
        if subagent {
            event.subagent = Some(crate::events::Subagent { id: "a".into(), label: None });
        }
        event
    }

    #[test]
    fn replay_keeps_the_conversation_and_drops_the_rest() {
        use serde_json::json;
        let prompt = |text: &str, kickoff: bool, from: serde_json::Value| {
            json!({"type": "user_message", "text": text, "images": [], "issues": [], "kickoff": kickoff, "from": from})
        };
        let said = |text: &str| json!({"type": "assistant_text", "block": null, "text": text});
        let events = vec![
            event(prompt("[Dray: greet]", true, json!(null)), false),
            event(said("Hi Yogesh"), false),
            event(prompt("ship it", false, json!(null)), false),
            event(said("subagent chatter"), true),
            event(json!({"type": "error", "source": "harness", "message": "boom", "fatal": false}), false),
            event(said("  "), false),
            event(prompt("[message from the Dray session \"T\" (x)]\n\ndone", false, json!({"sessionId": "x", "title": "T"})), false),
            event(said("It landed."), false),
        ];
        assert_eq!(
            replay(&events),
            vec![
                "You: Hi Yogesh",
                "User: ship it",
                "[message from the Dray session \"T\" (x)]\n\ndone",
                "You: It landed.",
            ]
        );
    }

    #[test]
    fn replay_keeps_the_tail_of_a_message_too_long_to_fit() {
        let entries = vec!["old".to_string(), format!("You: {}", "é".repeat(20)), "User: hi".to_string()];
        let (kept, cut) = newest_within(&entries, 20);
        assert!(cut);
        assert_eq!(kept.last().unwrap(), "User: hi");
        assert!(kept[0].starts_with('…') && kept[0].ends_with('é'));
        assert_eq!(newest_within(&entries, 1000), (entries.clone(), false));
    }

    #[test]
    fn a_task_replay_keeps_its_brief_and_its_latest() {
        let entries: Vec<String> = (0..10).map(|i| format!("{i}{}", "x".repeat(9))).collect();
        assert_eq!(head_and_newest_within(&entries, 30, 200), (entries.clone(), false));
        let (kept, cut) = head_and_newest_within(&entries, 30, 60);
        assert!(cut);
        let firsts: Vec<char> = kept.iter().map(|e| e.chars().next().unwrap()).collect();
        assert_eq!(firsts, ['0', '1', '2', '[', '7', '8', '9']);

        // A brief longer than the whole head keeps its start.
        let long = vec![format!("User: {}", "é".repeat(40)), "Agent: done".into()];
        let (kept, cut) = head_and_newest_within(&long, 20, 40);
        assert!(kept[0].starts_with("User: ") && kept[0].ends_with('…'));
        assert_eq!(kept.last().unwrap(), "Agent: done");
        // Nothing between the two is gone, so no `[…]` says so.
        assert!(!cut && kept.len() == 2, "{kept:?}");
    }

    /// Claude, then Codex, then Claude with no send, then grok, then back to
    /// Claude: its conversation ends before Codex, so Codex's part goes too.
    #[tokio::test]
    async fn a_resumed_agent_hears_everything_since_it_last_took_part() {
        use serde_json::json;
        let on = |h: Harness, payload: serde_json::Value| crate::events::AgentEvent { harness: h, ..event(payload, false) };
        let say = |text: &str| json!({"type": "user_message", "text": text, "images": [], "issues": [], "kickoff": false});
        let switch = |from: &str, to: &str| json!({"type": "agent_switched", "from": from, "to": to, "resumed": false});
        let (c, x, g) = (Harness::ClaudeCode, Harness::Codex, Harness::Grok);
        let events = vec![
            on(c, say("one")),
            on(x, switch("claude_code", "codex")),
            on(x, say("two")),
            on(c, switch("codex", "claude_code")),
            on(g, switch("claude_code", "grok")),
            on(g, say("three")),
            on(c, switch("grok", "claude_code")),
        ];
        let item = SessionIndexItem::new(
            "s", c, "/p", "/p", None, None, "one", crate::models::ModelId::new("haiku"), None,
            crate::events::ApprovalPolicy::Auto, false, None,
        );
        let note = task_handover_prompt(&item, &events, true).await;
        assert!(note.contains("User: two") && note.contains("User: three"), "{note}");
        assert!(!note.contains("User: one"), "{note}");

        // A switch away drops that replay whole, markers in its chat and all,
        // and keeps a lead-in queued before it.
        let id = "drop-a-stale-replay";
        let note = format!("{note}\n<conversation>\n[Dray: quoted]");
        lead_in(id, "[Dray: you report to Ops now.]\n\n".into());
        lead_in(id, note.clone());
        TASK_REPLAYS.lock().unwrap().push((id.into(), note));
        drop_task_handover(id);
        assert_eq!(take_handover(id).as_deref(), Some("[Dray: you report to Ops now.]\n\n"));
    }

    /// A prompt the new agent never took leaves it with no conversation, so the
    /// next send opens one instead of resuming what was never made.
    #[tokio::test]
    async fn a_prompt_the_new_agent_never_took_is_not_its_conversation() {
        use serde_json::json;
        let on = |h: Harness, payload: serde_json::Value| crate::events::AgentEvent { harness: h, ..event(payload, false) };
        let say = json!({"type": "user_message", "text": "hi", "images": [], "issues": [], "kickoff": false});
        let unsent = json!({"type": "error", "source": "process", "message": "This message could not be sent: gone", "fatal": false});
        let switch = json!({"type": "agent_switched", "from": "claude_code", "to": "codex", "resumed": false});
        for (last, prompted) in [(Some(unsent), false), (None, true)] {
            let id = format!("switch-unsent-{}", uuid::Uuid::now_v7());
            let log = [Some(switch.clone()), Some(say.clone()), last];
            for payload in log.into_iter().flatten() {
                crate::store::append_session_event(&id, on(Harness::Codex, payload)).await.unwrap();
            }
            let read = since_switch(&id, Harness::Codex).await;
            let _ = std::fs::remove_file(crate::store::get_sessions_dir().await.unwrap().join(format!("{id}.jsonl")));
            assert_eq!(read, (Some((Harness::Codex, false)), prompted, false));
        }
    }

    #[test]
    fn a_tool_call_replays_as_one_line() {
        use crate::events::ToolType as T;
        let edit = serde_json::json!({"file_path": "/w/src/App.css", "old_string": "a"});
        assert_eq!(tool_line("Edit", T::FileEdit, &edit, None, "/w"), "- edited src/App.css");
        let run = serde_json::json!({"command": "pnpm test\n  --run"});
        assert_eq!(tool_line("Bash", T::Shell, &run, None, "/w"), "- ran pnpm test --run");
        assert_eq!(tool_line("mcp__x", T::Mcp, &serde_json::json!({}), None, "/w"), "- called mcp__x");
        let long = serde_json::json!({"command": "y".repeat(500)});
        assert!(tool_line("Bash", T::Shell, &long, None, "/w").ends_with('…'));
    }

    #[test]
    fn the_block_speaks_of_the_file_only_where_the_bot_must_act() {
        assert!(bot_block(&bot(), "", " \n", &UserName::Unknown, Harness::ClaudeCode).contains("is empty: your job is whatever the user tells you first"));
        let long = "é".repeat(FILE_CAP + 1);
        assert!(!bot_block(&bot(), "", &long, &UserName::Unknown, Harness::ClaudeCode).contains("ask the user which rules"));
    }

    #[test]
    fn every_template_is_filled_whole() {
        let block = bot_block(&bot(), "", "a", &UserName::Known("Yogesh".into()), Harness::ClaudeCode);
        let kickoff = fill(KICKOFF_PROMPT, &[("name", "Ops"), ("projects", "dray"), ("greet", "Hi"), ("unnamed", "")]);
        let review = fill(include_str!("bots/review_prompt.md"), &[("reason", "The user just corrected you.")]);
        for text in [&block, &kickoff, &review] {
            assert!(!text.contains('{'), "{text}");
        }
        assert!(block.contains(INSTRUCTIONS));
    }

    #[test]
    fn the_bot_is_told_its_name_and_the_users() {
        let known = bot_block(&bot(), "", "", &UserName::Known("Yogesh".into()), Harness::ClaudeCode);
        assert!(known.starts_with("# Your name is Ops"));
        assert!(known.contains("Call the user Yogesh."));
        let unknown = bot_block(&bot(), "", "", &UserName::Unknown, Harness::ClaudeCode);
        assert!(unknown.contains("Never guess it"));
        assert!(unknown.contains(USER_FILE));
        let handle = bot_block(&bot(), "", "", &UserName::Handle("yogesharc".into()), Harness::ClaudeCode);
        assert!(handle.contains("\"Should I call you yogesharc, or something else?\""));
        assert!(!handle.contains("Call the user yogesharc"));
    }

    fn account(name: &str, github_login: Option<&str>) -> crate::dray_account::DrayUser {
        crate::dray_account::DrayUser {
            id: "u".into(),
            name: name.into(),
            email: None,
            username: Some("sam".into()),
            github_login: github_login.map(Into::into),
            image: None,
            providers: Vec::new(),
        }
    }

    #[test]
    fn the_account_name_is_trusted_unless_it_is_the_github_login() {
        let known = |n: &str| UserName::Known(n.into());
        assert_eq!(account_name(&account("Yogesh Dhakal", Some("yogesharc"))), known("Yogesh"));
        assert_eq!(account_name(&account("yogesh dhakal", None)), known("yogesh"));
        assert_eq!(account_name(&account("yogesh", None)), known("yogesh"));
        assert_eq!(account_name(&account("YogeshArc", None)), known("YogeshArc"));
        assert_eq!(account_name(&account("sam", None)), known("sam"));
        assert_eq!(account_name(&account("Anne-Marie O'Neil", None)), known("Anne-Marie"));
        assert_eq!(account_name(&account("李明", None)), known("李明"));
        // GitHub names the account after the login where the profile has no name.
        assert_eq!(account_name(&account("yogesharc", Some("YogeshArc"))), UserName::Handle("yogesharc".into()));
        assert_eq!(account_name(&account("  ", None)), UserName::Unknown);
    }

    #[test]
    fn the_greeting_asks_the_name_only_while_nobody_knows_it() {
        let dray = Bot { name: "Jarvis".into(), welcome: Some("old words".into()), ..bot() };
        let asking = greeting(&dray, &UserName::Unknown);
        assert_eq!(asking.len(), 2);
        assert!(asking[0].starts_with("Hi! I'm Jarvis,"));
        assert_eq!(asking[1], ASK_NAME);
        assert_eq!(greeting(&dray, &UserName::Known("Yogesh".into())), vec![welcome_text("Jarvis", Some("Yogesh"))]);
        assert!(greeting(&bot(), &UserName::Unknown).is_empty());
        let confirming = greeting(&dray, &UserName::Handle("yogesharc".into()));
        assert!(confirming[0].starts_with("Hi! I'm Jarvis,"));
        assert_eq!(confirming[1], "Should I call you yogesharc, or something else?");
    }

    #[test]
    fn a_written_name_is_kept_to_one_short_line() {
        assert_eq!(clean_name("\n# Yogesh\nmore").as_deref(), Some("Yogesh"));
        assert_eq!(clean_name("\"Yogi\" [x]").as_deref(), Some("Yogi x"));
        assert_eq!(clean_name(&"a".repeat(100)).map(|n| n.len()), Some(60));
        assert_eq!(clean_name(" \n\n"), None);
    }

    #[test]
    fn a_newer_note_replaces_one_of_its_kind() {
        let path = "/h/bots/notes-test";
        note_bot(path, Note::Renamed, "The user renamed you from \"A\" to \"B\".".into());
        note_bot(path, Note::UserName, "The user asked to be called Y.".into());
        note_bot(path, Note::Renamed, "The user renamed you from \"B\" to \"C\".".into());
        let mine: Vec<String> =
            NOTES.lock().unwrap().iter().filter(|(p, _)| p == path).map(|(_, n)| n.clone()).collect();
        assert_eq!(mine.len(), 2);
        assert!(mine.iter().any(|n| n.contains("to \"C\"")));
        NOTES.lock().unwrap().retain(|(p, _)| p != path);
    }

    #[tokio::test]
    async fn old_instructions_move_to_agents_md_in_a_commit_of_their_own() {
        let dir = std::env::temp_dir().join(format!("dray-bot-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        tokio::fs::write(dir.join(LEGACY_INSTRUCTIONS), "# Ops\n\n- Watch CI\n").await.unwrap();
        let bot = Bot { path: dir.to_string_lossy().into_owned(), ..bot() };
        start_history(&bot).await.unwrap();

        write_pointer(&dir).await;
        move_legacy_instructions(&bot).await.unwrap();
        move_legacy_instructions(&bot).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(dir.join(INSTRUCTIONS)).await.unwrap(), "# Ops\n\n- Watch CI\n");
        assert!(!dir.join(LEGACY_INSTRUCTIONS).exists());
        assert_eq!(tokio::fs::read_to_string(dir.join(CLAUDE_POINTER)).await.unwrap(), POINTER_TEXT);
        let log = git(&dir, &["log", "--format=%s"]).await.unwrap();
        assert_eq!(log, "Move INSTRUCTIONS.md to AGENTS.md\nStart history\n");
        assert_eq!(git(&dir, &["status", "--porcelain"]).await.unwrap(), "", "the pointer is ignored, the rest committed");
        assert_eq!(git(&dir, &["ls-files"]).await.unwrap(), ".gitignore\nAGENTS.md\n");

        // A second write leaves the ignore rule and a pointer already there alone.
        tokio::fs::write(dir.join(CLAUDE_POINTER), "mine").await.unwrap();
        write_pointer(&dir).await;
        assert_eq!(tokio::fs::read_to_string(dir.join(".gitignore")).await.unwrap(), "/CLAUDE.md\n");
        assert_eq!(tokio::fs::read_to_string(dir.join(CLAUDE_POINTER)).await.unwrap(), "mine");
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn an_older_bot_is_told_of_docs_once() {
        let dir = std::env::temp_dir().join(format!("dray-bot-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let bot = Bot { path: dir.to_string_lossy().into_owned(), ..bot() };
        let told = || NOTES.lock().unwrap().iter().filter(|(p, n)| p == &bot.path && n.contains("`docs/personal/`")).count();
        ensure_docs(&bot).await;
        assert!(dir.join(DOCS).is_dir());
        assert_eq!(told(), 1);
        NOTES.lock().unwrap().retain(|(p, _)| p != &bot.path);
        ensure_docs(&bot).await;
        assert_eq!(told(), 0);
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn old_instructions_join_an_agents_md_already_there() {
        let dir = std::env::temp_dir().join(format!("dray-bot-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        tokio::fs::write(dir.join(LEGACY_INSTRUCTIONS), "- Old rule\n").await.unwrap();
        tokio::fs::write(dir.join(INSTRUCTIONS), "- New rule\n").await.unwrap();
        let bot = Bot { path: dir.to_string_lossy().into_owned(), ..bot() };
        move_legacy_instructions(&bot).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(dir.join(INSTRUCTIONS)).await.unwrap(), "- New rule\n\n- Old rule\n");
        assert!(!dir.join(LEGACY_INSTRUCTIONS).exists());
        assert!(NOTES.lock().unwrap().iter().any(|(p, n)| p == &bot.path && n.starts_with("Your instructions moved")));
        NOTES.lock().unwrap().retain(|(p, _)| p != &bot.path);

        // Cut off after the write and before the removal: the next start
        // finds both, and must not append the old rules a second time.
        tokio::fs::write(dir.join(LEGACY_INSTRUCTIONS), "- Old rule\n").await.unwrap();
        move_legacy_instructions(&bot).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(dir.join(INSTRUCTIONS)).await.unwrap(), "- New rule\n\n- Old rule\n");
        assert!(!dir.join(LEGACY_INSTRUCTIONS).exists());

        // A rule only contained in a longer one was never copied.
        tokio::fs::write(dir.join(INSTRUCTIONS), "- Always ask before deleting\n").await.unwrap();
        tokio::fs::write(dir.join(LEGACY_INSTRUCTIONS), "- Always ask\n").await.unwrap();
        move_legacy_instructions(&bot).await.unwrap();
        assert_eq!(
            tokio::fs::read_to_string(dir.join(INSTRUCTIONS)).await.unwrap(),
            "- Always ask before deleting\n\n- Always ask\n"
        );
        NOTES.lock().unwrap().retain(|(p, _)| p != &bot.path);
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[tokio::test]
    async fn history_starts_once_and_commits_only_a_change() {
        let dir = std::env::temp_dir().join(format!("dray-bot-{}", uuid::Uuid::now_v7()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        tokio::fs::write(dir.join(INSTRUCTIONS), "").await.unwrap();
        let bot = Bot { path: dir.to_string_lossy().into_owned(), ..bot() };
        let log = || async { git(&dir, &["log", "--format=%an|%s"]).await.unwrap() };

        start_history(&bot).await.unwrap();
        start_history(&bot).await.unwrap();
        assert_eq!(log().await, "Ops|Start history\n");

        commit_all(&bot, None).await.unwrap();
        assert_eq!(log().await.lines().count(), 1);

        tokio::fs::create_dir_all(dir.join(MEMORY)).await.unwrap();
        tokio::fs::write(dir.join(MEMORY).join("tea.md"), "likes tea").await.unwrap();
        commit_all(&bot, None).await.unwrap();
        assert_eq!(log().await.lines().next(), Some("Ops|Update memory/tea.md"));
        tokio::fs::remove_dir_all(&dir).await.ok();
    }

    #[test]
    fn since_folds_acts_per_task_and_keeps_the_newest_tasks() {
        let mut tasks = Vec::new();
        fold_since(&mut tasks, "a", "Boat", "the user merged its PR #980".into());
        fold_since(&mut tasks, "a", "Boat", "the user settled it".into());
        fold_since(&mut tasks, "a", "Boat", "the user settled it".into());
        fold_since(&mut tasks, "b", "Fix", "its PR #981 was merged".into());
        fold_since(&mut tasks, "b", "Fix", "the user settled it".into());
        assert_eq!(
            since_text(&tasks),
            "[Since your last turn, outside this chat:\n\
             - Task \"Boat\" (a): the user merged its PR #980, then settled it.\n\
             - Task \"Fix\" (b): its PR #981 was merged, then the user settled it.]\n\n"
        );
        for i in 0..SINCE_CAP {
            fold_since(&mut tasks, &i.to_string(), "t", "stopped its turn".into());
        }
        assert_eq!(tasks.len(), SINCE_CAP);
        assert_eq!(tasks[0].0, "0");
    }

    #[test]
    fn a_turn_message_names_three_files_at_most() {
        assert_eq!(turn_message(&["a", "b", "c", "d", "e"]), "Update a, b, c and 2 more");
    }

    #[test]
    fn a_folder_inside_a_bot_is_the_bots() {
        assert!(holds("/h/bots/b", "/h/bots/b/memory"));
        assert!(holds("/h/bots/b", "/h/bots/b/"));
        assert!(!holds("/h/bots/b", "/h/bots/bb"));
    }

    #[test]
    fn dirs_match_with_or_without_a_trailing_slash() {
        assert!(same_dir("/h/bots/b/", "/h/bots/b"));
        assert!(!same_dir("/h/bots/b", "/h/bots/bb"));
    }
}
