//! What the app knows, folded from the wire. No drawing and no I/O: an event
//! that needs a read answers with the [`Read`]s to make, an action with the
//! [`Effect`]s to carry out, and the caller hands the replies back.
//!
//! Holds what several parts share. State only one part reads lives in that part.

pub mod acts;
pub mod bots;
pub mod chat;
pub mod crew;
pub mod drafts;
pub mod fixture;
mod index;
pub mod order;
pub mod path;
pub mod project;
mod project_acts;
pub mod space;
pub mod split;
pub mod terminals;
pub mod tick;
pub mod time;

use std::collections::{HashMap, HashSet};

use dray_core::bots::{Bot, BotPreview};
use dray_core::events::{AgentEvent, AgentEventPayload as P, BackgroundTask};
use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionPage, SessionSnapshot, SessionStatus};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use acts::{Ask, Effect, Flags, Origin};
pub use chat::{Chat, Load, Streaming};
pub use drafts::{Draft, Drafts};
pub use index::Server;
pub use path::LOCAL;
pub use project_acts::{BranchList, Branches};
pub use terminals::{TermTab, Terminals};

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
    Transcript(String),
}

#[derive(Default)]
pub struct Store {
    pub link: Link,
    /// The active list. The settled one is read only once it is looked at.
    pub sessions: Vec<SessionIndexItem>,
    pub settled: Option<Vec<SessionIndexItem>>,
    /// As the reader arranged them, each in its space.
    pub projects: Vec<Project>,
    /// The reader's own project order, kept under [`project::ORDER_KEY`].
    pub project_order: Vec<String>,
    /// The new task's project.
    pub project: Option<String>,
    pub branches: Branches,
    /// The other machines. Empty until the `machines` job fills it, so
    /// everything is on this one.
    pub servers: Vec<Server>,
    /// The sessions a machine can message, as it last said.
    pub reachable: HashMap<String, HashSet<String>>,
    pub drafts: Drafts,
    pub bots: Vec<Bot>,
    pub previews: HashMap<String, BotPreview>,
    /// Whether the first list has landed, so an empty one can say so.
    pub listed: bool,
    pub chats: HashMap<String, Chat>,
    /// Open permission and question cards, oldest first.
    pub asks: Vec<AgentEvent>,
    pub tasks: HashMap<String, Vec<BackgroundTask>>,
    /// Prompts typed mid-turn, as `queue_changed` carries them.
    pub queued: HashMap<String, Value>,
    /// Ports a session still serves, where serving is all that is left of its work.
    pub serving: HashMap<String, Vec<u16>>,
    /// Sessions whose finished turn was still unread when the next one started.
    pub unread_working: HashSet<String>,
    /// Each row's terminal tabs.
    pub terminals: Terminals,
    /// Moves with anything the sidebar draws.
    pub list_version: u64,
    statuses: HashMap<String, SessionStatus>,
    /// Sessions waiting on a secret or the vault. Their cards are in the log,
    /// so only who is waiting is kept.
    secret_asks: HashMap<String, HashSet<String>>,
    /// The projects as each server gave them.
    raw_projects: Vec<Project>,
    kept: bots::Kept,
    index: index::Index,
    out: Vec<Effect>,
    /// Chats opened so far.
    opened: u64,
}

impl Store {
    pub fn session(&self, id: &str) -> Option<&SessionIndexItem> {
        self.sessions
            .iter()
            .chain(self.settled.iter().flatten())
            .find(|i| i.session_id == id)
            .or_else(|| self.index.strays.get(id))
    }

    /// Live status first: the entry's own is as old as the last list read, and
    /// is what carries `completed` over a restart.
    pub fn status(&self, item: &SessionIndexItem) -> SessionStatus {
        self.statuses.get(&item.session_id).copied().unwrap_or(item.status)
    }

    pub fn status_of(&self, id: &str) -> SessionStatus {
        let known = self.statuses.get(id).copied();
        known.or_else(|| self.session(id).map(|i| i.status)).unwrap_or_default()
    }

    /// A permission, question or secret card is open on it.
    pub fn asking(&self, id: &str) -> bool {
        self.asks.iter().any(|a| a.session_id == id) || self.secret_asks.contains_key(id)
    }

    pub fn asks_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a AgentEvent> {
        self.asks.iter().filter(move |a| a.session_id == id)
    }

    pub fn connected(&mut self) {
        self.link = Link::Up;
        self.list_version += 1;
    }

    pub fn dropped(&mut self, reason: String) {
        self.link = Link::Down(reason);
        self.list_version += 1;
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
        self.land_transcript_at(id, reply, self.asked());
    }

    /// A transcript read at `asked`, so a title heard since stands over its row's.
    pub fn land_transcript_at(&mut self, id: &str, reply: Result<Value, String>, asked: u64) {
        let chat = self.open(id);
        let snapshot = match reply {
            Ok(Value::Null) => Err("Session not found.".to_string()),
            Ok(reply) => serde_json::from_value::<SessionSnapshot>(reply).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        };
        match snapshot {
            Ok(snapshot) => {
                let row = snapshot.index_item.clone();
                chat.land(snapshot);
                self.keep_stray(self.retitled(row, asked));
            }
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

    /// Folds one server event in, and answers what now has to be read. What
    /// else it asks for waits in [`Store::outbox`].
    pub fn event(&mut self, name: &str, payload: &Value) -> Vec<Read> {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        // Not for each piece of a reply: finding the row walks the whole list.
        let moves = name != "agent_event" || payload["payload"]["type"] == "user_message";
        let was = moves.then(|| self.chat_moment(id));
        let mut reads = self.fold(name, payload, id);
        if was.is_some_and(|was| self.chat_moment(id) != was) {
            reads.push(Read::Previews);
        }
        reads
    }

    /// When a bot's chat last moved, which is when its preview is stale.
    /// `None` for any other session.
    fn chat_moment(&self, id: &str) -> Option<(SessionStatus, String)> {
        let item = self.session(id).filter(|i| self.bot_at(&i.cwd).is_some())?;
        Some((self.status(item), item.modified.clone()))
    }

    fn fold(&mut self, name: &str, payload: &Value, id: &str) -> Vec<Read> {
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
                if !self.heard_status(id, status) {
                    return Vec::new();
                }
                if let Some(modified) = payload["modified"].as_str() {
                    self.patch(id, |i| i.modified = modified.into());
                }
                if status != SessionStatus::InProgress {
                    if let Some(chat) = self.chats.get_mut(id) {
                        chat.stopped();
                    }
                    self.strand(id);
                }
            }
            "session_title" => self.heard_title(
                id,
                payload["title"].as_str().unwrap_or_default(),
                payload["titleLocked"] == true,
            ),
            "session_created" | "session_changed" | "session_model_changed" | "bot_permission_changed" => {
                if let Some(item) = read::<SessionIndexItem>("a session", payload.clone()) {
                    self.follow_read_mark(&item);
                    let after = self.apply(item);
                    self.out.extend(after);
                }
            }
            "session_serving" => match read::<Vec<u16>>("the ports", payload["ports"].clone()) {
                Some(ports) if !ports.is_empty() => drop(self.serving.insert(id.into(), ports)),
                _ => drop(self.serving.remove(id)),
            },
            "issues_changed" => self.land_issues(id, payload["issues"].clone()),
            "session_deleted" => {
                self.forget(id);
                self.out.push(Effect::Leave(id.into()));
            }
            "queue_changed" => {
                self.queue(payload);
                if let Some(chat) = self.chats.get_mut(id) {
                    chat.version += 1;
                }
            }
            // Merged without moving the new task's pick.
            "projects_changed" => self.merge_projects(path::LOCAL, payload.clone()),
            "drafts_changed" => {
                let read = self.reload_drafts();
                self.out.extend(read);
            }
            "bots_changed" | "account_changed" => return vec![Read::Bots],
            _ => return Vec::new(),
        }
        self.list_version += (name != "agent_event") as u64;
        Vec::new()
    }

    fn agent_event(&mut self, event: AgentEvent) {
        let id = event.session_id.clone();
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
                self.serving.remove(&id);
                if tasks.is_empty() {
                    self.tasks.remove(&id);
                    self.strand(&id);
                } else {
                    self.tasks.insert(id.clone(), tasks.clone());
                }
                if let Some(chat) = self.chats.get_mut(&id) {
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
            // Any message brings a set-aside task back. The server clears it
            // too, and says nothing where the prompt came off its queue.
            P::UserMessage { .. } => {
                let now = time::now_iso();
                self.patch(&id, |i| {
                    i.aside = false;
                    i.continue_at = None;
                    i.continue_off = false;
                    i.modified = now.clone();
                });
                self.list_version += 1;
            }
            // Here even where its `session_changed` was missed.
            P::AgentSwitched { to, .. } => {
                let to = *to;
                self.patch(&id, |i| i.harness = to);
                self.list_version += 1;
            }
            _ => {}
        }
        if let Some(chat) = self.chats.get_mut(&id) {
            chat.event(event);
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
        self.index.heard.clear();
        self.serving = list("serving")
            .into_iter()
            .filter_map(|s| {
                let ports = read("the ports", s["ports"].clone())?;
                Some((s["sessionId"].as_str()?.to_string(), ports))
            })
            .collect();
        let again = self.reread_open();
        self.out.extend(again);
        let drafts = self.reload_drafts();
        self.out.extend(drafts);
        self.list_version += 1;
        let mut reads = vec![Read::Sessions, Read::Projects, Read::Bots];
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
            chat.version += 1;
        }
    }
}

/// The request a permission or question card answers to.
pub fn request_of(event: &AgentEvent) -> Option<&str> {
    match &event.payload {
        P::PermissionRequested { request_id, .. } | P::QuestionsAsked { request_id, .. } => Some(request_id),
        _ => None,
    }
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
            [Read::Sessions, Read::Projects, Read::Bots, Read::Transcript("s".into())]
        );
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
