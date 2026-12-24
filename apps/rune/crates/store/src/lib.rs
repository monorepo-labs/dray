//! What the app knows, folded from the wire. No drawing and no I/O: an event
//! that needs a read answers with the [`Read`]s to make, and the caller hands
//! the replies back.
//!
//! Holds what several parts share. State only one part reads lives in that part.

pub mod agents;
pub mod chat;
pub mod files;
pub mod fixture;
pub mod order;
pub mod place;
pub mod questions;
pub mod terminals;
pub mod time;
pub mod worktree;

use std::collections::{HashMap, HashSet};

use dray_core::bots::{Bot, BotPreview};
use dray_core::events::{AgentEvent, AgentEventPayload as P, BackgroundTask, BlockType, DeltaEvent};
use dray_core::harness::Harness;
use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionPage, SessionSnapshot, SessionStatus};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use agents::Agent;
pub use chat::{Chat, Load, Streaming};
pub use files::OpenFiles;
pub use questions::{OpenQuestion, Questions, card_questions};
pub use terminals::{TermTab, Terminals};

/// The server on this computer, and what every id with no other server is on.
pub const LOCAL: &str = "local";

/// Turns a transcript opens with. React's `FIRST_MOUNT`.
pub const FIRST_TURNS: u32 = 8;
pub const PAGE_TURNS: u32 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Link {
    #[default]
    Connecting,
    Up,
    Down(String),
}

/// Something to ask the server for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Sessions,
    Settled,
    Projects,
    Bots,
    Previews,
    Agents,
    Transcript(String),
}

#[derive(Default)]
pub struct Store {
    pub link: Link,
    /// The active list. The settled one is read only once it is looked at.
    pub sessions: Vec<SessionIndexItem>,
    pub settled: Option<Vec<SessionIndexItem>>,
    pub projects: Vec<Project>,
    pub bots: Vec<Bot>,
    pub previews: HashMap<String, BotPreview>,
    /// `None` until the first answer, when nothing is known to be missing.
    pub agents: Option<Vec<Agent>>,
    /// An agent picked for a session's next message, where it is not the session's own.
    pub picked: HashMap<String, Harness>,
    /// Whether the first list has landed, so an empty one can say so.
    pub listed: bool,
    pub chats: HashMap<String, Chat>,
    /// Open permission and question cards, oldest first.
    pub asks: Vec<AgentEvent>,
    pub tasks: HashMap<String, Vec<BackgroundTask>>,
    /// Asked in a message or through a card, and still unanswered.
    pub questions: Questions,
    /// The chats waiting for the model to say something, and how much it has
    /// thought meanwhile, in tokens.
    pub working: HashMap<String, u64>,
    /// Prompts typed mid-turn, as `queue_changed` carries them.
    pub queued: HashMap<String, Value>,
    /// The Files view's tabs. Written by the `files` part alone.
    pub files: OpenFiles,
    /// Each row's terminal tabs.
    pub terminals: Terminals,
    /// Moves with anything the sidebar draws.
    pub list_version: u64,
    /// Servers that cannot be asked anything, by id, each with the line that
    /// says why. This Mac is never in it: a call to it waits.
    pub offline: HashMap<String, String>,
    statuses: HashMap<String, SessionStatus>,
    /// Chats a new turn began in while their last was unread, which takes the
    /// `completed` that marked them.
    unread_working: HashSet<String>,
    /// Chats that read as working on our word alone: a prompt is on its way out
    /// and the server has yet to say so.
    ahead: HashSet<String>,
    /// Sessions waiting on a secret or the vault. Their cards are in the log,
    /// so only who is waiting is kept.
    secret_asks: HashMap<String, HashSet<String>>,
    /// Chats opened so far.
    opened: u64,
}

impl Store {
    pub fn session(&self, id: &str) -> Option<&SessionIndexItem> {
        self.sessions
            .iter()
            .chain(self.settled.iter().flatten())
            .find(|i| i.session_id == id)
    }

    /// The server a session runs on. One connection is held today, to this computer's.
    pub fn server_of(&self, _id: &str) -> &str {
        LOCAL
    }

    /// Live status first: the entry's own is as old as the last list read, and
    /// is what carries `completed` over a restart.
    pub fn status(&self, item: &SessionIndexItem) -> SessionStatus {
        self.statuses.get(&item.session_id).copied().unwrap_or(item.status)
    }

    /// It holds replies nobody has read, a turn begun on top of them included.
    pub fn unread(&self, id: &str) -> bool {
        self.status_of(id) == SessionStatus::Completed || self.unread_working.contains(id)
    }

    pub fn status_of(&self, id: &str) -> SessionStatus {
        let known = self.statuses.get(id).copied();
        known.or_else(|| self.session(id).map(|i| i.status)).unwrap_or_default()
    }

    /// A permission, question or secret card is open on it.
    pub fn asking(&self, id: &str) -> bool {
        self.asks.iter().any(|a| a.session_id == id) || self.secret_asks.contains_key(id)
    }

    /// How many sessions want the reader: the count the dock badge carries.
    ///
    /// The rule the sidebar's rail marks a row by, so the badge promises what
    /// opening the window shows. A session the lists do not hold counts as
    /// well: unread is unread whichever side of the settled split is read in.
    pub fn attention(&self) -> usize {
        // Asked on every change, so each list is walked once: `status_of`
        // searches them all for a session with no live status.
        let mut wanting: HashSet<&str> = self
            .asks
            .iter()
            .map(|a| a.session_id.as_str())
            .chain(self.secret_asks.keys().map(String::as_str))
            .collect();
        let live = self.statuses.iter();
        wanting.extend(
            live.filter(|(_, s)| **s == SessionStatus::Completed)
                .map(|(id, _)| id.as_str()),
        );
        let listed = self.sessions.iter().chain(self.settled.iter().flatten());
        wanting.extend(
            listed
                .filter(|i| self.status(i) == SessionStatus::Completed)
                .map(|i| i.session_id.as_str()),
        );
        wanting.len()
    }

    /// It is waiting on the reader, or a hidden session under it is: that one has
    /// no row, so nobody would be told.
    pub fn asking_below(&self, id: &str) -> bool {
        let askers = self.asks.iter().map(|a| &a.session_id).chain(self.secret_asks.keys());
        self.asking(id) || { askers }.any(|asker| self.hidden_under(asker, id))
    }

    fn hidden_under(&self, id: &str, root: &str) -> bool {
        let mut seen = HashSet::new();
        let mut at = self.session(id);
        while let Some(item) = at.filter(|i| i.hidden && seen.insert(i.session_id.as_str())) {
            let parent = item.parent_session_id.as_deref();
            let held = parent.filter(|p| self.session(p).is_some());
            let Some(up) = held.or(item.adopted_by.as_deref()) else {
                return false;
            };
            if up == root {
                return true;
            }
            at = self.session(up);
        }
        false
    }

    pub fn asks_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a AgentEvent> {
        self.asks.iter().filter(move |a| a.session_id == id)
    }

    /// The bot whose folder `cwd` is, which is all that makes a session a bot's.
    pub fn bot_at(&self, cwd: &str) -> Option<&Bot> {
        self.bots.iter().find(|b| trimmed(&b.path) == trimmed(cwd))
    }

    /// The bot's chat: its newest unsettled session that is no routine's run.
    pub fn bot_session(&self, bot: &Bot) -> Option<&SessionIndexItem> {
        self.sessions
            .iter()
            .filter(|i| !i.archived && i.routine_run.is_none() && trimmed(&i.cwd) == trimmed(&bot.path))
            .max_by_key(|i| time::millis(&i.created))
    }

    /// What the sidebar lists: no bot's ongoing chat, which has a row of its
    /// own, and no hidden session whose parent is here to show it.
    pub fn listed_sessions(&self) -> Vec<&SessionIndexItem> {
        let held: HashSet<&str> = self.sessions.iter().map(|i| i.session_id.as_str()).collect();
        let parent = |i: &SessionIndexItem| {
            let up = [&i.parent_session_id, &i.adopted_by];
            up.into_iter().flatten().any(|p| held.contains(p.as_str()))
        };
        self.sessions
            .iter()
            .filter(|i| !(i.hidden && parent(i)) && self.bot_at(&i.cwd).is_none())
            .collect()
    }

    pub fn connected(&mut self) {
        self.link = Link::Up;
        self.list_version += 1;
    }

    pub fn dropped(&mut self, reason: String) {
        self.link = Link::Down(reason);
        self.list_version += 1;
    }

    pub fn land_sessions(&mut self, reply: Value) {
        if let Some(sessions) = read("the session list", reply) {
            self.sessions = sessions;
            self.listed = true;
            self.list_version += 1;
        }
    }

    pub fn land_settled(&mut self, reply: Value) {
        self.settled = read("the settled list", reply).or(self.settled.take());
        self.list_version += 1;
    }

    pub fn land_projects(&mut self, reply: Value) {
        if let Some(projects) = read("the projects", reply) {
            self.projects = projects;
            self.list_version += 1;
        }
    }

    pub fn land_bots(&mut self, reply: Value) {
        if let Some(mut bots) = read::<Vec<Bot>>("the bots", reply) {
            in_order(&mut bots);
            self.bots = bots;
            self.list_version += 1;
        }
    }

    pub fn land_previews(&mut self, reply: Value) {
        if let Some(previews) = read::<HashMap<String, BotPreview>>("the bots' previews", reply) {
            self.previews.extend(previews);
            self.list_version += 1;
        }
    }

    pub fn land_agents(&mut self, reply: Value) {
        self.agents = read("the agents", reply).or(self.agents.take());
    }

    /// The transcript to draw for `id`, made empty and loading on first ask.
    pub fn open(&mut self, id: &str) -> &mut Chat {
        self.chats.entry(id.to_string()).or_insert_with(|| {
            self.opened += 1;
            // High enough apart that a chat let go and opened again never comes
            // back to a version its last copy was drawn at.
            Chat::at(self.opened << 32)
        })
    }

    pub fn land_transcript(&mut self, id: &str, reply: Result<Value, String>) {
        let chat = self.open(id);
        let snapshot = match reply {
            Ok(Value::Null) => Err("Session not found.".to_string()),
            Ok(reply) => serde_json::from_value::<SessionSnapshot>(reply).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        };
        match snapshot {
            Ok(snapshot) => chat.land(snapshot),
            Err(e) if chat.load == Load::Ready => log::warn!("could not catch {id} up: {e}"),
            Err(e) => {
                chat.load = Load::Failed(e);
                chat.version += 1;
            }
        }
    }

    pub fn land_older(&mut self, id: &str, reply: Result<Value, String>) {
        let chat = self.open(id);
        match reply.and_then(|r| serde_json::from_value::<SessionPage>(r).map_err(|e| e.to_string())) {
            Ok(page) => chat.land_older(page),
            Err(e) => {
                chat.loading_older = false;
                chat.version += 1;
                log::warn!("could not read further back in {id}: {e}");
            }
        }
    }

    /// Folds one server event in, and answers what now has to be read.
    /// `selected` is the session on screen, whose finished turn is read at once.
    pub fn event(&mut self, name: &str, payload: &Value) -> Vec<Read> {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        // Not on the stream itself, which says nothing of either and never stops.
        let was = (name != "agent_event").then(|| self.preview_key(id)).flatten();
        match name {
            "agent_event" => {
                if let Some(event) = read::<AgentEvent>("an event", payload.clone()) {
                    self.agent_event(event);
                }
            }
            "live_state" => return self.live_state(payload),
            "session_status" => {
                let Some(status) = read::<SessionStatus>("a status", payload["status"].clone()) else {
                    return Vec::new();
                };
                if status == SessionStatus::InProgress && self.status_of(id) == SessionStatus::Completed {
                    self.unread_working.insert(id.into());
                }
                self.ahead.remove(id);
                self.statuses.insert(id.into(), status);
                if let Some(modified) = payload["modified"].as_str() {
                    self.patch(id, |i| i.modified = modified.into());
                }
                if status != SessionStatus::InProgress {
                    self.working.remove(id);
                    if let Some(chat) = self.chats.get_mut(id) {
                        chat.stopped();
                    }
                    self.strand(id);
                }
            }
            "session_title" => {
                let (title, locked) = (
                    payload["title"].as_str().unwrap_or_default(),
                    payload["titleLocked"] == true,
                );
                // A generated title can land after the reader's own rename.
                self.patch(id, |i| {
                    if locked || !i.title_locked {
                        i.title = title.into();
                        i.title_locked |= locked;
                    }
                });
            }
            "session_created" | "session_changed" | "session_model_changed" => {
                if let Some(item) = read::<SessionIndexItem>("a session", payload.clone()) {
                    self.place(item);
                }
            }
            "session_deleted" => {
                self.sessions.retain(|i| i.session_id != id);
                self.settled.iter_mut().for_each(|s| s.retain(|i| i.session_id != id));
                self.asks.retain(|a| a.session_id != id);
                self.chats.remove(id);
                self.statuses.remove(id);
                self.unread_working.remove(id);
                self.ahead.remove(id);
                self.tasks.remove(id);
                self.working.remove(id);
                self.queued.remove(id);
                self.secret_asks.remove(id);
                self.questions.forget(id);
                self.picked.remove(id);
            }
            "queue_changed" => {
                self.queue(payload);
                if let Some(chat) = self.chats.get_mut(id) {
                    chat.version += 1;
                }
            }
            "questions_changed" => {
                self.questions.changed(id, &payload["questions"]);
                self.list_version += 1;
            }
            "acp_agents_changed" => return vec![Read::Agents],
            "projects_changed" => return vec![Read::Projects],
            "bots_changed" | "account_changed" => return vec![Read::Bots],
            _ => return Vec::new(),
        }
        if name == "agent_event" {
            return Vec::new();
        }
        self.list_version += 1;
        let now = self.preview_key(id);
        if now.is_some() && now != was {
            return vec![Read::Previews];
        }
        Vec::new()
    }

    /// What moves a bot's inbox line: its chat's status and last activity.
    fn preview_key(&self, id: &str) -> Option<(SessionStatus, String)> {
        let item = self.session(id).filter(|i| !i.archived)?;
        self.bot_at(&item.cwd)?;
        Some((self.status(item), item.modified.clone()))
    }

    /// The reader has seen it: a finished turn's mark comes off at once, ahead
    /// of the server's answer. Whether there was one to clear.
    pub fn seen(&mut self, id: &str) -> bool {
        let finished = self.status_of(id) == SessionStatus::Completed;
        if finished {
            self.statuses.insert(id.into(), SessionStatus::Idle);
        }
        let kept = self.unread_working.remove(id);
        self.list_version += (finished || kept) as u64;
        finished
    }

    /// A prompt is on its way out: its session reads as working at once, and its
    /// row is drawn, ahead of the server's word on either. One whose transcript
    /// was never read has nowhere to draw it.
    pub fn sending(&mut self, id: &str, prompt: AgentEvent) {
        if self.status_of(id) != SessionStatus::InProgress {
            self.ahead.insert(id.into());
            self.statuses.insert(id.into(), SessionStatus::InProgress);
        }
        self.working.insert(id.into(), 0);
        if let Some(chat) = self.chats.get_mut(id) {
            chat.say(prompt);
        }
        self.list_version += 1;
    }

    /// Lets the wait go that [`Store::sending`] put up: the prompt never went,
    /// and nothing else would end it. A turn the server says is running goes on.
    pub fn release(&mut self, id: &str) {
        if !self.ahead.remove(id) {
            return;
        }
        self.statuses.insert(id.into(), SessionStatus::Idle);
        self.working.remove(id);
        if let Some(chat) = self.chats.get_mut(id) {
            chat.stopped();
        }
        self.list_version += 1;
    }

    /// Files an entry as if the server had just said it: a new task's own row,
    /// drawn before the server has made one.
    pub fn file(&mut self, item: SessionIndexItem) {
        self.place(item);
        self.list_version += 1;
    }

    /// Changes one entry ahead of the server saying so.
    pub fn amend(&mut self, id: &str, change: impl Fn(&mut SessionIndexItem)) {
        self.patch(id, change);
        self.list_version += 1;
    }

    /// Drops a task that was never made, and everything held of it.
    pub fn unfile(&mut self, id: &str) {
        self.event("session_deleted", &serde_json::json!({ "sessionId": id }));
    }

    fn agent_event(&mut self, event: AgentEvent) {
        let id = event.session_id.clone();
        self.wait(&event);
        match &event.payload {
            P::PermissionRequested { .. } | P::QuestionsAsked { .. } => {
                if !self.asks.iter().any(|a| a.id == event.id) {
                    self.asks.push(event);
                }
                return self.asks_moved(&id);
            }
            P::PermissionDecided { request_id, .. } => {
                let of = |a: &AgentEvent| request_of(a) == Some(request_id.as_str()) && a.session_id == id;
                self.asks.retain(|a| !of(a));
                return self.asks_moved(&id);
            }
            P::BackgroundTasksChanged { tasks } => {
                if tasks.is_empty() {
                    self.tasks.remove(&id);
                    self.strand(&id);
                } else {
                    self.tasks.insert(id.clone(), tasks.clone());
                }
                if let Some(chat) = self.chats.get_mut(&id) {
                    chat.moved_on = true;
                    chat.version += 1;
                }
                return;
            }
            P::SecretRequested { request_id, .. } | P::VaultUnlockRequested { request_id, .. } => {
                self.secret_asks
                    .entry(id.clone())
                    .or_default()
                    .insert(request_id.clone());
                self.list_version += 1;
            }
            // Closes either kind of card.
            P::SecretAnswered { request_id, .. } => {
                if let Some(open) = self.secret_asks.get_mut(&id) {
                    open.remove(request_id);
                    if open.is_empty() {
                        self.secret_asks.remove(&id);
                    }
                }
                self.list_version += 1;
            }
            _ => {}
        }
        if let Some(chat) = self.chats.get_mut(&id) {
            chat.event(event);
        }
    }

    /// Starts and ends the wait for the model. A block that draws ends it, bar
    /// fx's: its calls arrive whole, with nothing said before them, so there the
    /// wait is the turn.
    fn wait(&mut self, event: &AgentEvent) {
        let id = &event.session_id;
        match &event.payload {
            P::ModelRequestStarted | P::UserMessage { .. } => {
                self.working.insert(id.clone(), 0);
            }
            // The same payload carries every other count, so only a reading counts.
            P::UsageUpdate(usage) => {
                if let (Some(tokens), Some(thought)) = (self.working.get_mut(id), usage.reasoning_tokens) {
                    *tokens = thought;
                }
            }
            P::TurnCompleted { .. } => {
                self.working.remove(id);
            }
            P::Delta(DeltaEvent::BlockStart { block_type, .. })
                if event.subagent.is_none() && event.harness != Harness::Fx =>
            {
                if *block_type == BlockType::Thinking {
                    self.working.insert(id.clone(), 0);
                } else {
                    self.working.remove(id);
                }
            }
            _ => {}
        }
    }

    /// The server's unlogged state, sent on every connect. It replaces ours:
    /// whatever moved while the link was down is in it or gone.
    fn live_state(&mut self, state: &Value) -> Vec<Read> {
        let list = |key: &str| state[key].as_array().cloned().unwrap_or_default();
        self.asks = list("asks")
            .into_iter()
            .filter_map(|a| read("an open card", a))
            .collect();
        self.tasks = list("tasks")
            .into_iter()
            .filter_map(|t| read::<AgentEvent>("a task set", t))
            .filter_map(|e| match e.payload {
                P::BackgroundTasksChanged { tasks } => Some((e.session_id, tasks)),
                _ => None,
            })
            .collect();
        self.questions.connected(&state["questions"]);
        self.secret_asks.clear();
        for card in list("secrets") {
            if let (Some(id), Some(request)) = (card["sessionId"].as_str(), card["payload"]["requestId"].as_str()) {
                self.secret_asks.entry(id.into()).or_default().insert(request.into());
            }
        }
        self.queued.clear();
        list("queued").iter().for_each(|q| self.queue(q));
        // The index is written on every change, so the list read after this is the answer.
        self.statuses.clear();
        self.list_version += 1;
        let mut reads = vec![Read::Sessions, Read::Projects, Read::Bots, Read::Agents];
        if self.settled.is_some() {
            reads.push(Read::Settled);
        }
        reads.extend(self.chats.keys().cloned().map(Read::Transcript));
        reads
    }

    fn queue(&mut self, payload: &Value) {
        let Some(id) = payload["sessionId"].as_str() else {
            return;
        };
        if payload["queued"].as_array().is_none_or(Vec::is_empty) {
            self.queued.remove(id);
        } else {
            self.queued.insert(id.into(), payload["queued"].clone());
        }
    }

    /// Drops cards nothing could answer: no turn running, and no task whose
    /// subagent might be the one asking. The server's own rule (`Live::strand`).
    fn strand(&mut self, id: &str) {
        if self.status_of(id) != SessionStatus::InProgress && !self.tasks.contains_key(id) {
            self.asks.retain(|a| a.session_id != id);
            self.asks_moved(id);
        }
    }

    fn asks_moved(&mut self, id: &str) {
        self.list_version += 1;
        if let Some(chat) = self.chats.get_mut(id) {
            chat.moved_on = true;
            chat.version += 1;
        }
    }

    /// Files an entry as the server now has it, in whichever list it belongs to.
    fn place(&mut self, item: SessionIndexItem) {
        let id = item.session_id.clone();
        // Only the read mark's own move: a turn's status comes from `session_status`.
        let read_mark = [SessionStatus::Idle, SessionStatus::Completed];
        if read_mark.contains(&self.status_of(&id)) && read_mark.contains(&item.status) {
            self.statuses.insert(id.clone(), item.status);
            self.unread_working.remove(&id);
        }
        let (home, other) = if item.archived {
            (self.settled.as_mut(), Some(&mut self.sessions))
        } else {
            (Some(&mut self.sessions), self.settled.as_mut())
        };
        if let Some(other) = other {
            other.retain(|i| i.session_id != id);
        }
        if let Some(home) = home {
            match home.iter_mut().find(|i| i.session_id == id) {
                Some(held) => *held = item,
                None => home.push(item),
            }
        }
    }

    fn patch(&mut self, id: &str, change: impl Fn(&mut SessionIndexItem)) {
        self.sessions
            .iter_mut()
            .chain(self.settled.iter_mut().flatten())
            .filter(|i| i.session_id == id)
            .for_each(change);
    }
}

/// The request a permission or question card answers to.
pub fn request_of(event: &AgentEvent) -> Option<&str> {
    match &event.payload {
        P::PermissionRequested { request_id, .. } | P::QuestionsAsked { request_id, .. } => Some(request_id),
        _ => None,
    }
}

/// `inOrder`: placed bots by their `order`, then the rest as listed. Stable, so
/// a tie or a new bot keeps the place it came in.
pub fn in_order(bots: &mut [Bot]) {
    bots.sort_by_key(|b| b.order.unwrap_or(i64::MAX));
}

fn trimmed(path: &str) -> &str {
    path.trim_end_matches('/')
}

fn read<T: DeserializeOwned>(what: &str, value: Value) -> Option<T> {
    serde_json::from_value(value)
        .map_err(|e| log::warn!("could not read {what}: {e}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{event_json, session_json};
    use serde_json::json;

    fn store() -> Store {
        let mut store = Store::default();
        let at = "2026-01-01T00:00:00Z";
        store.land_sessions(json!([
            session_json("s", "One", at, json!({ "status": "in_progress" })),
            session_json("t", "Two", at, json!({ "titleLocked": true })),
        ]));
        store
    }

    fn ask(id: &str, request: &str) -> Value {
        event_json(
            "s",
            id,
            0,
            json!({
                "type": "questions_asked", "requestId": request, "toolUseId": "u", "questions": []
            }),
        )
    }

    #[test]
    fn a_card_closes_on_its_own_decision_and_no_other() {
        let mut store = store();
        store.event("agent_event", &ask("1", "a"));
        store.event("agent_event", &ask("2", "b"));
        store.event("agent_event", &ask("2", "b"));
        assert_eq!(store.asks.len(), 2);
        let decided = json!({
            "type": "permission_decided", "requestId": "a", "toolUseId": "u", "behavior": "allow", "label": "Allow"
        });
        store.event("agent_event", &event_json("s", "3", 0, decided));
        assert_eq!(store.asks_of("s").filter_map(request_of).collect::<Vec<_>>(), ["b"]);
        assert!(store.asking("s"));
        store.event(
            "session_status",
            &json!({ "sessionId": "s", "status": "completed", "modified": null }),
        );
        assert!(!store.asking("s"), "nothing is left to answer");
    }

    #[test]
    fn a_hidden_tasks_card_lights_every_row_above_it_up_to_one_with_a_row() {
        let mut store = store();
        let at = "2026-01-01T00:00:00Z";
        let task = |parent: &str, hidden: bool| json!({ "parentSessionId": parent, "hidden": hidden });
        store.land_sessions(json!([
            session_json("top", "Top", at, json!({})),
            session_json("chat", "Chat", at, task("top", false)),
            session_json("mid", "Mid", at, task("chat", true)),
            session_json("s", "Asker", at, task("mid", true)),
            session_json(
                "adopted",
                "Adopted",
                at,
                json!({
                    "parentSessionId": "gone", "adoptedBy": "chat", "hidden": true
                })
            ),
        ]));
        assert!(!store.asking_below("chat"));
        store.event("agent_event", &ask("1", "a"));
        assert!(store.asking_below("s") && store.asking_below("mid") && store.asking_below("chat"));
        assert!(!store.asking_below("top"), "the chat has a row of its own");
        assert!(store.hidden_under("adopted", "chat"));
    }

    #[test]
    fn a_bots_line_is_read_again_whenever_its_chat_moves() {
        let mut store = store();
        let at = "2026-01-01T00:00:00Z";
        store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": at }]));
        let chat = |modified: &str| session_json("chat", "Chat", modified, json!({ "cwd": "/bots/b/" }));
        let previews = vec![Read::Previews];
        assert_eq!(store.event("session_created", &chat(at)), previews);
        assert!(store.event("session_changed", &chat(at)).is_empty(), "nothing moved");
        assert_eq!(store.event("session_changed", &chat("2026-01-02T00:00:00Z")), previews);
        let status = |id: &str| json!({ "sessionId": id, "status": "in_progress", "modified": null });
        assert_eq!(store.event("session_status", &status("chat")), previews);
        assert!(store.event("session_status", &status("t")).is_empty(), "no bot's");
    }

    #[test]
    fn a_reconnect_takes_the_servers_live_state_over_ours() {
        let mut store = store();
        store.event("agent_event", &ask("1", "old"));
        store.open("s");
        let reads = store.event(
            "live_state",
            &json!({ "asks": [ask("9", "new")], "tasks": [], "queued": [] }),
        );
        assert_eq!(store.asks_of("s").filter_map(request_of).collect::<Vec<_>>(), ["new"]);
        assert_eq!(
            reads,
            [
                Read::Sessions,
                Read::Projects,
                Read::Bots,
                Read::Agents,
                Read::Transcript("s".into())
            ]
        );
    }

    /// `attention.test.ts`, case for case.
    #[test]
    fn attention_counts_what_the_rail_marks() {
        let at = "2026-01-01T00:00:00Z";
        let with = |listed: Value, live: &[(&str, &str)], asks: &[&str]| {
            let mut store = Store::default();
            store.land_sessions(listed);
            for (id, status) in live {
                store.event("session_status", &json!({ "sessionId": id, "status": status }));
            }
            for request in asks {
                store.event("agent_event", &ask(request, request));
            }
            store.attention()
        };
        let s = |status: &str| session_json("s", "One", at, json!({ "status": status }));
        let live = |status| [("s", status)];
        assert_eq!(with(json!([s("idle")]), &live("idle"), &[]), 0, "all idle");
        assert_eq!(
            with(json!([s("completed")]), &live("completed"), &[]),
            1,
            "finished unread"
        );
        assert_eq!(
            with(json!([s("in_progress")]), &live("in_progress"), &["a"]),
            1,
            "waiting"
        );
        assert_eq!(
            with(json!([s("completed")]), &live("completed"), &["a"]),
            1,
            "both, once"
        );
        let rest = session_json("t", "Two", at, json!({}));
        assert_eq!(with(json!([s("completed"), rest]), &[], &[]), 1, "the index, at launch");
        assert_eq!(with(json!([s("completed")]), &live("idle"), &[]), 0, "live wins");
        assert_eq!(with(json!([]), &live("completed"), &[]), 1, "in no list held");
    }

    #[test]
    fn an_answered_ask_no_longer_wants_the_reader() {
        let mut store = store();
        store.event("agent_event", &ask("1", "a"));
        assert_eq!(store.attention(), 1);
        let decided = json!({
            "type": "permission_decided", "requestId": "a", "toolUseId": "u", "behavior": "allow", "label": "Allow"
        });
        store.event("agent_event", &event_json("s", "2", 0, decided));
        assert_eq!(store.attention(), 0);
    }

    fn block(kind: &str, harness: &str) -> Value {
        let mut e = event_json(
            "s",
            "",
            0,
            json!({
                "type": "delta", "delta": "block_start", "block": { "messageId": "m", "index": 0 }, "blockType": { "type": kind }
            }),
        );
        e["harness"] = json!(harness);
        e
    }

    #[test]
    fn a_wait_lasts_until_a_block_that_draws() {
        let mut store = store();
        let live = |p: Value| event_json("s", "", 0, p);
        store.event("agent_event", &live(json!({ "type": "user_message", "text": "hi" })));
        assert_eq!(store.working.get("s"), Some(&0), "a prompt going out starts one");
        store.event("agent_event", &live(json!({ "type": "turn_started" })));
        assert!(store.working.contains_key("s"));
        store.event(
            "agent_event",
            &live(json!({ "type": "usage_update", "reasoningTokens": 40 })),
        );
        assert_eq!(store.working.get("s"), Some(&40));
        store.event(
            "agent_event",
            &live(json!({ "type": "usage_update", "reasoningTokens": null })),
        );
        assert_eq!(
            store.working.get("s"),
            Some(&40),
            "another count says nothing of thinking"
        );
        store.event("agent_event", &block("thinking", "claude_code"));
        assert_eq!(store.working.get("s"), Some(&0));
        store.event("agent_event", &block("text", "fx"));
        assert!(store.working.contains_key("s"), "fx says nothing before a call");
        store.event("agent_event", &block("text", "claude_code"));
        assert!(!store.working.contains_key("s"));
        store.event("agent_event", &live(json!({ "type": "model_request_started" })));
        store.event("session_status", &json!({ "sessionId": "s", "status": "idle" }));
        assert!(!store.working.contains_key("s"), "a stop ends it");
    }

    #[test]
    fn placed_bots_come_first_by_place_then_the_rest_as_listed() {
        let bot = |id: &str, order: Value| json!({ "id": id, "name": id, "path": format!("/b/{id}"), "created": "", "order": order });
        let mut store = store();
        store.land_bots(json!([
            bot("new", Value::Null),
            bot("b", json!(1)),
            bot("old", Value::Null),
            bot("a", json!(0))
        ]));
        let ids: Vec<_> = store.bots.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "new", "old"]);
    }

    #[test]
    fn a_turn_begun_on_unread_replies_keeps_them_unread_until_seen() {
        let mut store = store();
        let status = |s: &str| json!({ "sessionId": "s", "status": s, "modified": null });
        store.event("session_status", &status("completed"));
        store.event("session_status", &status("in_progress"));
        assert!(store.unread("s"));
        assert!(!store.unread("t"));
        assert!(!store.seen("s"), "the server holds no mark to clear");
        assert!(!store.unread("s"));
        assert_eq!(store.status_of("s"), SessionStatus::InProgress);
    }

    #[test]
    fn a_generated_title_never_undoes_a_rename() {
        let mut store = store();
        store.event(
            "session_title",
            &json!({ "sessionId": "t", "title": "Generated", "titleLocked": false }),
        );
        assert_eq!(store.session("t").unwrap().title, "Two");
        store.event(
            "session_title",
            &json!({ "sessionId": "s", "title": "Generated", "titleLocked": false }),
        );
        assert_eq!(store.session("s").unwrap().title, "Generated");
    }

    #[test]
    fn settling_moves_a_session_between_the_lists_held() {
        let mut store = store();
        store.settled = Some(Vec::new());
        store.event(
            "session_changed",
            &session_json("t", "Two", "2026-01-02T00:00:00Z", json!({ "archived": true })),
        );
        assert_eq!(store.sessions.len(), 1);
        assert_eq!(store.settled.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn a_bots_chat_and_a_hidden_child_are_not_listed() {
        let mut store = store();
        let at = "2026-01-01T00:00:00Z";
        store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b/", "created": at }]));
        store.event(
            "session_created",
            &session_json("chat", "Chat", at, json!({ "cwd": "/bots/b" })),
        );
        store.event(
            "session_created",
            &session_json("kid", "Kid", at, json!({ "hidden": true, "parentSessionId": "s" })),
        );
        store.event(
            "session_created",
            &session_json("lost", "Lost", at, json!({ "hidden": true, "parentSessionId": "x" })),
        );
        let ids: Vec<_> = store.listed_sessions().iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, ["s", "t", "lost"]);
        assert_eq!(store.bot_session(&store.bots[0]).unwrap().session_id, "chat");
    }
}
