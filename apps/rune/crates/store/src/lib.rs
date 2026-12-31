//! What the app knows, folded from the wire. No drawing and no I/O: whatever a
//! change needs done is an [`Effect`] left for the app, which makes the calls and
//! hands the replies back.
//!
//! Holds what several parts share. State only one part reads lives in that part.

mod acts;
pub mod agents;
pub mod bots;
pub mod chat;
mod cloud;
pub mod crew;
mod early;
pub mod effect;
mod events;
pub mod files;
pub mod fixture;
mod keep;
mod load;
mod lost;
pub mod older;
pub mod order;
pub mod picks;
pub mod place;
pub mod project;
mod project_acts;
mod provisional;
pub mod questions;
mod resync;
mod seen;
mod send;
pub mod servers;
pub mod space;
pub mod split;
pub mod terminals;
pub mod tick;
pub mod time;
mod warm;
pub mod worktree;

use std::collections::{HashMap, HashSet};

use dray_core::bots::{Bot, BotPreview};
use dray_core::events::{AgentEvent, AgentEventPayload as P, BackgroundTask};
use dray_core::harness::Harness;
use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub use acts::{Flags, Origin};
pub use agents::{Added, Agent};
pub use bots::in_order;
pub use chat::{Chat, Load, Preview, Retry, Streaming};
pub use effect::{Effect, Errand, GiveBack, Prompt, Ran, Then, nobody};
pub use files::OpenFiles;
pub use lost::{StartFrom, Started, unreached, words_of};
pub use picks::{ComposerPrefs, Control, Controls, PREFS_KEY, Pick, STANCES, offers_fast};
pub use provisional::is_provisional;
pub use questions::{OpenQuestion, Questions, card_questions};
pub use seen::Looking;
pub use send::{images_of, origin};
pub use servers::{LOCAL, server_of as server_of_path};
pub use terminals::{TermTab, Terminals};

use servers::{Servers, server_of};
use ui_turns::queue::Queued;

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
    /// The other servers that keep a row's terminals apart by number.
    pub numbering: HashSet<String>,
    pub link: Link,
    /// The active list. The settled one is read only once it is looked at.
    pub sessions: Vec<SessionIndexItem>,
    pub settled: Option<Vec<SessionIndexItem>>,
    /// Every server's, as the reader arranged them. Changed through
    /// [`Store::land_projects_of`], or the next answer undoes it.
    pub projects: Vec<Project>,
    /// The same as each server gave them, unarranged.
    pub(crate) raw_projects: Vec<Project>,
    /// The paths in the order the reader dragged them into.
    pub(crate) project_order: Vec<String>,
    pub bots: Vec<Bot>,
    pub(crate) bot_lists: bots::Lists,
    /// A space is being renamed or removed: what is filed in it is part under
    /// the old name and part under the new.
    pub retagging: bool,
    pub previews: HashMap<String, BotPreview>,
    /// `None` until the first answer, when nothing is known to be missing.
    pub agents: Option<Vec<Agent>>,
    /// The same, of each other server.
    pub(crate) other_agents: HashMap<String, Vec<Agent>>,
    /// An agent picked for a session's next message, where it is not the session's own.
    pub picked: HashMap<String, Harness>,
    /// Whether the first list has landed, so an empty one can say so.
    pub listed: bool,
    /// The servers whose active list has been read. A row an event brought, or a
    /// read that failed, does not count.
    pub lists_read: HashSet<String>,
    /// The transcripts opened, or being read. One only written to is not here:
    /// parts take its being here to mean somebody asked for it.
    pub chats: HashMap<String, Chat>,
    /// What is being written in the ones not opened yet.
    pub(crate) unopened: HashMap<String, Chat>,
    /// Open permission and question cards, oldest first.
    pub asks: Vec<AgentEvent>,
    pub tasks: HashMap<String, Vec<BackgroundTask>>,
    /// Asked in a message or through a card, and still unanswered.
    pub questions: Questions,
    /// The chats waiting for the model to say something, and how much it has
    /// thought meanwhile, in tokens.
    pub working: HashMap<String, u64>,
    /// The ports each session's tasks serve on.
    pub serving: HashMap<String, Vec<u16>>,
    /// Prompts waiting behind the running turn, oldest first.
    pub queued: HashMap<String, Vec<Queued>>,
    /// Sessions whose turn began before the one ahead of it was read.
    pub unread_working: HashSet<String>,
    /// What the composer's controls hold.
    pub controls: Controls,
    /// The project a new task starts in, or a stand-in from [`place`].
    pub project: Option<String>,
    /// The pick whose project is being cloned for a start.
    pub cloning: Option<String>,
    /// The reader's last action that failed, said over the composer.
    pub error: Option<String>,
    /// The Files view's tabs. Written by the `files` part alone.
    pub files: OpenFiles,
    /// Each row's terminal tabs.
    pub terminals: Terminals,
    /// Moves with anything the sidebar draws.
    pub list_version: u64,
    /// Servers that cannot be asked anything, by id, each with the line that
    /// says why. This Mac is never in it: a call to it waits.
    pub offline: HashMap<String, String>,
    /// What the reader calls every other machine, by the id its paths carry.
    pub machines: HashMap<String, String>,
    /// This machine has no network at all.
    pub no_network: bool,
    /// Which machine each session is on.
    pub servers: Servers,
    /// The sessions elsewhere each server can message.
    pub reachable: HashMap<String, HashSet<String>>,

    pub(crate) now: i64,
    pub(crate) selected: Option<String>,
    /// Moves each time the reader goes somewhere, so what was asked for from
    /// one place does not report into another.
    pub(crate) moves: u64,
    pub(crate) statuses: HashMap<String, SessionStatus>,
    /// The servers' own word alone, where `statuses` also holds a send's guess.
    pub(crate) server_statuses: HashMap<String, SessionStatus>,
    /// Sessions waiting on a secret or the vault. Their cards are in the log,
    /// so only who is waiting is kept.
    pub(crate) secret_asks: HashMap<String, HashSet<String>>,
    pub(crate) deleted: HashSet<String>,
    /// Counts what is heard, so a slower read can tell what overtook it.
    pub(crate) clock: u64,
    /// When each session's entry last moved here.
    writes_at: HashMap<String, u64>,
    titles: HashMap<String, Title>,
    /// Settled here before the settled list was ever read.
    put_away: Vec<SessionIndexItem>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) acts: acts::Acts,
    pub(crate) picks: picks::Picks,
    pub(crate) loads: load::Loads,
    pub(crate) sends: send::Sends,
    pub(crate) seen: seen::Seen,
    pub(crate) early: early::Early,
    pub(crate) kept: keep::Kept,
    pub(crate) warm: warm::Warm,
    pub(crate) cloud: cloud::Cloud,
    pub(crate) writes: older::Writes,
    /// Chats opened so far.
    opened: u64,
}

/// The last title heard for a session, and when.
struct Title {
    at: u64,
    title: String,
    locked: bool,
}

impl Store {
    /// A session wherever it is held: a list, else its open transcript.
    pub fn session(&self, id: &str) -> Option<&SessionIndexItem> {
        let open = || self.chats.get(id).and_then(|c| c.item.as_ref());
        self.listed_item(id).or_else(open)
    }

    pub(crate) fn listed_item(&self, id: &str) -> Option<&SessionIndexItem> {
        self.sessions
            .iter()
            .chain(self.settled.iter().flatten())
            .find(|i| i.session_id == id)
    }

    /// The server a session runs on.
    pub fn server_of(&self, id: &str) -> &str {
        self.servers.of(id)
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

    /// Whether a turn is running, a send's own word on it included.
    pub fn busy(&self, id: &str) -> bool {
        self.status_of(id) == SessionStatus::InProgress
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

    pub fn connected(&mut self) {
        self.link = Link::Up;
        self.list_version += 1;
        self.sync_models();
        self.call_server(LOCAL.into(), "network_offline", json!({}), |store, reply| {
            if let Ok(Value::Bool(offline)) = reply {
                store.set_offline(offline);
            }
        });
    }

    pub fn dropped(&mut self, reason: String) {
        self.link = Link::Down(reason);
        self.unreached(LOCAL);
        self.list_version += 1;
    }

    /// Asks for one of the lists again, of every server that can answer now. The
    /// rest are asked as they connect.
    pub fn read(&mut self, read: Read) {
        if let Read::Transcript(_) = read {
            return self.read_from(LOCAL, read);
        }
        for server in self.servers.answering() {
            self.read_from(&server, read.clone());
        }
    }

    /// The same of `server` alone. A transcript is on its session's own.
    pub fn read_from(&mut self, server: &str, read: Read) {
        let (cmd, args) = match &read {
            Read::Sessions => ("list_session_index_items", json!({ "archived": false })),
            Read::Settled => ("list_session_index_items", json!({ "archived": true })),
            Read::Projects => ("list_projects", json!({})),
            Read::Bots => ("list_bots", json!({})),
            Read::Agents => ("agent_availability", json!({})),
            // Counted as viewed, or it would be let go as it lands.
            Read::Transcript(id) => return self.ensure_loaded(id, true),
            Read::Previews => {
                let chats = self.bots.iter().filter_map(|b| self.bot_session(b));
                let ours = chats.map(|s| &s.session_id).filter(|id| self.servers.of(id) == server);
                let ids: Vec<&String> = ours.collect();
                if ids.is_empty() {
                    return;
                }
                ("bot_previews", json!({ "sessionIds": ids }))
            }
        };
        let (from, at) = (server.to_string(), self.clock);
        self.call_server(server.into(), cmd, args, move |store, reply| {
            // Taken off the list, or turned off, while the read was out.
            if !store.servers.shown(&from) {
                return;
            }
            let ok = store.land_read(&from, &read, at, reply);
            store.ask(Effect::Landed { from, read, ok });
        });
    }

    /// Whether there was an answer to land.
    fn land_read(&mut self, from: &str, read: &Read, at: u64, reply: effect::Reply) -> bool {
        let list = match reply {
            Ok(list) => list,
            // A server from before there were bots.
            Err(e) if *read == Read::Bots && e.contains("unknown command") => json!([]),
            Err(e) => {
                log::warn!("{read:?}: {e}");
                // An offline machine has a notice of its own. Projects held from
                // the last read stand in for a failed one.
                let bare = match read {
                    Read::Sessions | Read::Settled => true,
                    Read::Projects => self.projects.is_empty(),
                    _ => false,
                };
                if *read == Read::Bots {
                    self.bots_refused(from, &e);
                }
                if from == LOCAL && bare {
                    self.say(e);
                }
                return false;
            }
        };
        match read {
            Read::Sessions | Read::Settled => self.land_list(from, *read == Read::Settled, list, at),
            Read::Projects => {
                self.land_projects_of(from, list);
                // Whichever machine answers first, the pick starts here.
                if from == LOCAL {
                    self.aim();
                }
            }
            Read::Bots => self.land_bots_of(from, list),
            Read::Agents => self.land_agents_of(from, list),
            Read::Previews | Read::Transcript(_) => self.land_previews(list),
        }
        if !matches!(read, Read::Agents | Read::Previews | Read::Transcript(_)) {
            self.read_from(from, Read::Previews);
        }
        true
    }

    pub fn land_sessions(&mut self, reply: Value) {
        self.land_list(LOCAL, false, reply, self.clock);
    }

    pub fn land_settled(&mut self, reply: Value) {
        self.land_list(LOCAL, true, reply, self.clock);
    }

    /// `server`'s share of a list, read when `clock` stood at `at`. Replies and
    /// events leave a server on separate queues, so a row that moved here since
    /// stays: taken whole, the read brought a settled one back.
    fn land_list(&mut self, server: &str, settled: bool, reply: Value, at: u64) {
        let Some(mut rows) = rows::<SessionIndexItem>("the session list", reply) else {
            return;
        };
        for row in &mut rows {
            self.retitle(row, at);
            self.servers.note(&row.session_id, server);
            // A pick moved while this server was out of reach sent no event here.
            // Ours mirror every send of our own, so one that differs moved elsewhere.
            let was = self.listed_item(&row.session_id);
            if was.is_some_and(|was| was.model != row.model || was.effort != row.effort) {
                self.follow_model(row);
            }
            // Marked read here on an older row, a running task would stay idle
            // for its whole turn.
            let id = &row.session_id;
            let read_here = self.statuses.get(id) == Some(&SessionStatus::Idle);
            if row.status == SessionStatus::InProgress && read_here && !self.server_statuses.contains_key(id) {
                self.set_status(id, row.status);
            }
        }
        rows.retain(|i| !self.moved_since(&i.session_id, at));
        // Another machine's share waits for this one's, or the side would open
        // on half of it.
        let early = settled && server != LOCAL && self.settled.is_none();
        let held = match settled {
            true => self
                .settled
                .take()
                .unwrap_or_else(|| std::mem::take(&mut self.put_away)),
            false => std::mem::take(&mut self.sessions),
        };
        let stays = |i: &SessionIndexItem| server_of(&i.cwd) != server || self.moved_since(&i.session_id, at);
        let held = held.into_iter().filter(stays);
        let rows = beside(server, rows, held);
        match settled {
            true if early => self.put_away = rows,
            true => self.settled = Some(rows),
            false => {
                self.sessions = rows;
                self.lists_read.insert(server.into());
                self.listed |= server == LOCAL;
            }
        }
        self.list_version += 1;
        self.sync_waits();
        if !settled {
            self.copies_listed(server);
        }
        self.keep_cloud_chats();
    }

    pub fn land_projects(&mut self, reply: Value) {
        self.land_projects_of(LOCAL, reply);
        self.aim();
    }

    /// A launch whose first read beat the server to it picked no project. A
    /// change to the list is not one: the reader may have picked none.
    fn aim(&mut self) {
        if self.project.is_none() {
            self.pick_newest(LOCAL);
        }
    }

    pub fn land_agents(&mut self, reply: Value) {
        self.land_agents_of(LOCAL, reply);
    }

    /// The agents on `server`. `None` until it has answered, when nothing is
    /// known to be missing.
    pub fn agents_on(&self, server: &str) -> Option<&[Agent]> {
        match server {
            LOCAL => self.agents.as_deref(),
            _ => self.other_agents.get(server).map(Vec::as_slice),
        }
    }

    /// `harness` as `server` lists it, where it said it can't run it. Silence
    /// is no word on it.
    pub fn missing_on(&self, server: &str, harness: Harness) -> Option<&Agent> {
        let agents = self.agents_on(server)?;
        agents.iter().find(|a| a.harness == harness && !a.available)
    }

    /// Takes `harness` as installed on `server`, ahead of its next answer.
    pub fn installed_on(&mut self, server: &str, harness: Harness) {
        let agents = match server {
            LOCAL => self.agents.as_mut(),
            _ => self.other_agents.get_mut(server),
        };
        let agent = agents.and_then(|all| all.iter_mut().find(|a| a.harness == harness));
        if let Some(agent) = agent {
            agent.available = true;
        }
    }

    /// Whether a turn may be running on `harness` on this machine. A running
    /// session with no row could be on any agent, so it counts, which delays an
    /// update and never breaks a turn.
    pub fn turn_running_on(&self, harness: Harness) -> bool {
        self.statuses.iter().any(|(id, status)| {
            let on = self.session(id).is_none_or(|item| item.harness == harness);
            *status == SessionStatus::InProgress && self.server_of(id) == LOCAL && on
        })
    }

    /// The servers that have said which agents they have.
    pub fn agent_servers(&self) -> impl Iterator<Item = &str> {
        let here = self.agents.is_some().then_some(LOCAL);
        here.into_iter().chain(self.other_agents.keys().map(String::as_str))
    }

    /// Asks `server` for its agents again, keeping the last answer until then.
    pub fn read_agents(&mut self, server: &str) {
        self.read_from(server, Read::Agents);
    }

    /// What `server` said of the agents it can run.
    pub fn land_agents_of(&mut self, server: &str, reply: Value) {
        self.note_acp_agents(server, &reply);
        let Some(agents) = read("the agents", reply) else {
            return;
        };
        match server {
            LOCAL => self.agents = Some(agents),
            _ => drop(self.other_agents.insert(server.into(), agents)),
        }
    }

    /// `server`'s rows on one side, those of a settled side not read yet too.
    pub fn rows_of(&self, server: &str, settled: bool) -> Vec<SessionIndexItem> {
        let side = match settled {
            true => self.settled.as_ref().unwrap_or(&self.put_away),
            false => &self.sessions,
        };
        let mine = side.iter().filter(|i| server_of(&i.cwd) == server);
        mine.cloned().collect()
    }

    /// The reader has seen it: a finished turn's mark comes off at once, ahead
    /// of the server's answer. Whether there was one to clear.
    pub fn seen(&mut self, id: &str) -> bool {
        let finished = self.status_of(id) == SessionStatus::Completed;
        if finished {
            self.set_status(id, SessionStatus::Idle);
        }
        let kept = self.unread_working.remove(id);
        self.list_version += kept as u64;
        finished
    }

    /// What moves a bot's inbox line: its chat's status and last activity.
    pub(crate) fn preview_key(&self, id: &str) -> Option<(SessionStatus, String)> {
        let item = self.session(id).filter(|i| !i.archived)?;
        self.bot_at(&item.cwd)?;
        Some((self.status(item), item.modified.clone()))
    }

    /// The transcript to draw for `id`, made empty and loading on first ask.
    pub fn open(&mut self, id: &str) -> &mut Chat {
        self.chats.entry(id.to_string()).or_insert_with(|| {
            self.opened += 1;
            // High enough apart that a chat let go and opened again never comes
            // back to a version its last copy was drawn at.
            let mut chat = Chat::at(self.opened << 32);
            chat.streaming = self.unopened.remove(id).and_then(|p| p.streaming);
            chat
        })
    }

    /// Marks a session's entry as moved here, over any read already out.
    pub(crate) fn note_write(&mut self, id: &str) {
        self.clock += 1;
        self.writes_at.insert(id.into(), self.clock);
    }

    pub(crate) fn moved_since(&self, id: &str, at: u64) -> bool {
        self.writes_at.get(id).is_some_and(|moved| *moved > at)
    }

    /// Puts a title heard since the read was asked for over the one it brought.
    /// One made by Dray never undoes a rename.
    pub(crate) fn retitle(&self, item: &mut SessionIndexItem, at: u64) {
        if let Some(heard) = self.titles.get(&item.session_id)
            && heard.at > at
            && (heard.locked || !item.title_locked)
        {
            (item.title, item.title_locked) = (heard.title.clone(), heard.locked);
        }
    }

    /// Files an entry as its server now has it, in whichever list it belongs to,
    /// and in the open transcript.
    pub(crate) fn place(&mut self, item: SessionIndexItem) {
        let id = item.session_id.clone();
        self.servers.note(&id, server_of(&item.cwd));
        self.note_write(&id);
        if let Some(open) = self.chats.get_mut(&id).and_then(|c| c.item.as_mut()) {
            // Its picks stay as the composer last left them.
            let picks = (open.model.clone(), open.effort, open.permission_mode, open.fast);
            *open = item.clone();
            (open.model, open.effort, open.permission_mode, open.fast) = picks;
        }
        let settled = item.archived;
        self.put_away.retain(|i| i.session_id != id);
        let away = self.settled.as_mut().unwrap_or(&mut self.put_away);
        let (home, other) = match settled {
            true => (away, &mut self.sessions),
            false => (&mut self.sessions, away),
        };
        other.retain(|i| i.session_id != id);
        match home.iter_mut().find(|i| i.session_id == id) {
            Some(held) => *held = item,
            None => home.push(item),
        }
        self.list_version += 1;
        self.sync_wait(&id);
        if settled {
            self.evict(Some(&id));
        } else {
            self.warm();
        }
    }

    /// A session's entry, on either side, the settled one read or not.
    pub fn anywhere(&self, id: &str) -> Option<&SessionIndexItem> {
        let away = || self.put_away.iter().find(|i| i.session_id == id);
        self.listed_item(id).or_else(away)
    }

    /// Changes how a session's entry is drawn, moving it to the list that says.
    pub fn redraw(&mut self, id: &str, change: impl Fn(&mut SessionIndexItem)) {
        let Some(item) = self.anywhere(id) else { return };
        let mut next = item.clone();
        change(&mut next);
        match next.archived == item.archived {
            true => self.patch(id, change),
            false => self.place(next),
        }
    }

    /// Changes a session's entry everywhere it is held.
    pub(crate) fn patch(&mut self, id: &str, change: impl Fn(&mut SessionIndexItem)) {
        let open = self.chats.get_mut(id).and_then(|c| c.item.as_mut());
        self.sessions
            .iter_mut()
            .chain(self.settled.iter_mut().flatten())
            .filter(|i| i.session_id == id)
            .chain(open)
            .for_each(change);
        self.list_version += 1;
    }
}

/// A task's title as it is drawn: one line, where what is stored may hold several,
/// for a title can be the prompt's own first words.
pub fn one_line(title: &str) -> String {
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The request a permission or question card answers to.
pub fn request_of(event: &AgentEvent) -> Option<&str> {
    match &event.payload {
        P::PermissionRequested { request_id, .. } | P::QuestionsAsked { request_id, .. } => Some(request_id),
        _ => None,
    }
}

/// `server`'s fresh `rows` with the others' `held`. This machine's stay first.
fn beside<T>(server: &str, rows: Vec<T>, held: impl Iterator<Item = T>) -> Vec<T> {
    if server == LOCAL {
        rows.into_iter().chain(held).collect()
    } else {
        held.chain(rows).collect()
    }
}

/// A list without the entries this build can't read: one row from a newer
/// server never costs the rest.
pub(crate) fn rows<T: DeserializeOwned>(what: &str, reply: Value) -> Option<Vec<T>> {
    let list = read::<Vec<Value>>(what, reply)?;
    Some(list.into_iter().filter_map(|row| read(what, row)).collect())
}

pub(crate) fn read<T: DeserializeOwned>(what: &str, value: Value) -> Option<T> {
    serde_json::from_value(value)
        .map_err(|e| log::warn!("could not read {what}: {e}"))
        .ok()
}

/// [`read`] of a value that is only lent. Copying it first would cost as much again.
pub(crate) fn read_ref<T: DeserializeOwned>(what: &str, value: &Value) -> Option<T> {
    T::deserialize(value)
        .map_err(|e| log::warn!("could not read {what}: {e}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event_json, session_json};

    const AT: &str = "2026-01-01T00:00:00Z";

    fn store() -> Store {
        let mut store = Store::default();
        store.land_sessions(json!([
            session_json("s", "One", AT, json!({ "status": "in_progress" })),
            session_json("t", "Two", AT, json!({ "titleLocked": true })),
        ]));
        store
    }

    fn ids(items: &[SessionIndexItem]) -> Vec<&str> {
        items.iter().map(|i| i.session_id.as_str()).collect()
    }

    /// The call for this list, among everything a reconnect asks.
    fn asked(store: &mut Store, cmd: &str) -> Asked {
        Asked::all(store).into_iter().find(|a| a.cmd == cmd).expect(cmd)
    }

    /// `agentUpdates.test.ts`'s `turnRunningOn`.
    #[test]
    fn a_turn_holds_its_own_agents_update() {
        use Harness::{Fx, Pi};
        let said = |rows: &[(&str, &str, &str)], status: &str| {
            let mut store = Store::default();
            let row = |(id, harness, _): &(&str, &str, &str)| session_json(id, id, AT, json!({ "harness": harness }));
            store.land_sessions(rows.iter().filter(|r| !r.1.is_empty()).map(row).collect());
            for (id, _, server) in rows {
                store.servers.note(id, server);
                let id = json!({ "sessionId": id, "status": status });
                store.event_from(server, "session_status", &id);
            }
            store
        };
        let running = |rows: &[(&str, &str, &str)]| said(rows, "in_progress");
        let own = running(&[("a", "pi", LOCAL)]);
        assert!(own.turn_running_on(Pi) && !own.turn_running_on(Fx));
        assert!(!said(&[("a", "pi", LOCAL)], "completed").turn_running_on(Pi));
        let unlisted = running(&[("gone", "", LOCAL)]);
        assert!(unlisted.turn_running_on(Pi) && unlisted.turn_running_on(Fx));
        let far = running(&[("a", "pi", "vps"), ("gone", "", "vps")]);
        assert!(!far.turn_running_on(Pi), "on another machine, row or no row");
    }

    #[test]
    fn a_bot_works_while_its_chat_or_a_routine_does() {
        let mut store = store();
        let bot = json!({ "id": "dev", "name": "Dev", "path": "/bots/dev/", "created": AT });
        store.land_bots(json!([bot]));
        assert!(!store.bot_working("dev"), "another folder's turn");
        let rows = [
            (json!({}), false),
            (json!({ "status": "in_progress" }), true),
            (json!({ "status": "in_progress", "routineRun": "r" }), true),
            (json!({ "status": "in_progress", "archived": true }), false),
        ];
        for (mut row, works) in rows {
            row["cwd"] = json!("/bots/dev");
            store.land_sessions(json!([session_json("c", "Dev", AT, row.clone())]));
            assert_eq!(store.bot_working("dev"), works, "{row}");
        }
        assert!(!store.bot_working("gone"));
    }

    #[test]
    fn settling_moves_a_session_between_the_lists_held() {
        let mut store = store();
        let settled = session_json("t", "Two", "2026-01-02T00:00:00Z", json!({ "archived": true }));
        store.event("session_changed", &settled);
        assert_eq!(ids(&store.sessions), ["s"]);
        store.land_settled(json!([]));
        assert!(store.settled.as_ref().unwrap().is_empty(), "the read is newer");

        store.read(Read::Settled);
        let read = Asked::next(&mut store);
        store.event("session_changed", &settled);
        read.answers(&mut store, json!([]));
        assert_eq!(
            ids(store.settled.as_ref().unwrap()),
            ["t"],
            "settled while the list was read"
        );
    }

    #[test]
    fn a_list_an_event_overtook_neither_loses_a_task_nor_brings_one_back() {
        let mut store = store();
        store.read(Read::Sessions);
        let read = Asked::next(&mut store);
        store.event("session_created", &session_json("made", "Made", AT, Value::Null));
        store.event("session_deleted", &json!({ "sessionId": "t" }));
        store.event("session_changed", &session_json("s", "Newer", AT, Value::Null));
        store.event(
            "session_title",
            &json!({ "sessionId": "u", "title": "Heard", "titleLocked": true }),
        );
        read.answers(
            &mut store,
            json!([
                session_json("s", "Read", AT, Value::Null),
                session_json("t", "Two", AT, Value::Null),
                session_json("u", "Read", AT, Value::Null),
            ]),
        );
        assert_eq!(ids(&store.sessions), ["u", "s", "made"]);
        assert_eq!(store.session("s").unwrap().title, "Newer");
        assert_eq!(store.session("u").unwrap().title, "Heard");
    }

    #[test]
    fn a_title_heard_before_the_read_was_asked_for_gives_way_to_it() {
        let mut store = store();
        store.event(
            "session_title",
            &json!({ "sessionId": "t", "title": "Heard", "titleLocked": true }),
        );
        assert_eq!(store.session("t").unwrap().title, "Heard");
        store.land_sessions(json!([session_json("t", "Read", AT, Value::Null)]));
        assert_eq!(store.session("t").unwrap().title, "Read");
    }

    #[test]
    fn a_running_task_outranks_a_read_mark_made_on_its_older_row() {
        let mut store = store();
        store.statuses.insert("t".into(), SessionStatus::Idle);
        let row = json!([session_json("t", "Two", AT, json!({ "status": "in_progress" }))]);
        store.land_sessions(row.clone());
        assert!(store.busy("t"));
        store.event(
            "session_status",
            &json!({ "sessionId": "t", "status": "idle", "modified": null }),
        );
        store.land_sessions(row);
        assert!(!store.busy("t"), "there is a live word since");
    }

    #[test]
    fn a_bots_chat_and_a_hidden_child_are_not_listed() {
        let mut store = store();
        store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b/", "created": AT }]));
        for (id, more) in [
            ("chat", json!({ "cwd": "/bots/b" })),
            ("kid", json!({ "hidden": true, "parentSessionId": "s" })),
            ("lost", json!({ "hidden": true, "parentSessionId": "x" })),
        ] {
            store.event("session_created", &session_json(id, id, AT, more));
        }
        let ids: Vec<_> = store.listed_sessions().iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, ["s", "t", "lost"]);
        assert_eq!(store.bot_session(&store.bots[0]).unwrap().session_id, "chat");
    }

    #[test]
    fn a_reconnect_rereads_the_lists_that_are_held() {
        let mut store = store();
        store.event("live_state", &json!({ "asks": [], "tasks": [], "queued": [] }));
        let cmds: Vec<_> = Asked::all(&mut store).iter().map(|a| a.cmd).collect();
        let lists = [
            "list_session_index_items",
            "list_projects",
            "list_bots",
            "agent_availability",
            "set_open_chats",
        ];
        assert_eq!(cmds, lists);
        store.land_settled(json!([]));
        store.event("live_state", &json!({}));
        assert_eq!(Asked::all(&mut store).len(), 6);
        store.read(Read::Bots);
        let bot = json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT }]);
        store.land_sessions(json!([session_json("chat", "Chat", AT, json!({ "cwd": "/bots/b" }))]));
        asked(&mut store, "list_bots").answers(&mut store, bot);
        assert_eq!(Asked::next(&mut store).args["sessionIds"], json!(["chat"]));
    }

    #[test]
    fn a_missing_field_costs_one_event_and_never_the_store() {
        let mut store = store();
        store.event("agent_event", &json!({ "sessionId": "s" }));
        store.event(
            "agent_event",
            &event_json("s", "x", 0, json!({ "type": "from the future" })),
        );
        store.event("nobody knows", &Value::Null);
        assert_eq!(ids(&store.sessions), ["s", "t"]);
    }

    #[test]
    fn a_rename_reaches_the_open_chat_and_leaves_what_its_composer_picked() {
        let mut store = store();
        crate::fixture::holding(&mut store, "t", Vec::new(), None);
        store.patch("t", |i| i.model = dray_core::models::ModelId::new("haiku"));
        let more = json!({ "model": "opus", "pinned": true });
        store.event("session_changed", &session_json("t", "Renamed", AT, more));
        let open = store.chats["t"].item.as_ref().unwrap();
        assert_eq!((open.title.as_str(), open.pinned), ("Renamed", true));
        assert_eq!(open.model.as_str(), "haiku");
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
    fn a_title_is_drawn_on_one_line_as_a_browser_has_it() {
        assert_eq!(
            one_line("Fix the login\n\nand  its test\n"),
            "Fix the login and its test"
        );
    }
}
