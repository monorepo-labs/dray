//! Which transcripts are held, and reading them: the tail a session opens on,
//! the pages above it, what a dropped connection missed, and letting go.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::{SessionPage, SessionSnapshot, SessionStatus};
use dray_core::thin;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::cloud::over_kept;
use crate::effect::Reply;
use crate::provisional::{Events, is_provisional};
use crate::resync::missed_events;
use crate::servers::{LOCAL, server_of};
use crate::{Chat, Effect, FIRST_TURNS, Load, PAGE_TURNS, Store};

const PAGE_RETRIES: u32 = 3;
/// Reads only a pointer asked for, at once: one for the row it left, one for
/// the row it is on.
const HOVER_READS: usize = 2;
/// How long asks for whole tool calls gather before they go out as one read.
const CALLS_GATHER_MS: u64 = 16;
/// Ids a catch-up names. The last few held can be ones no log has.
pub(crate) const SINCE_IDS: usize = 64;
/// How long a transcript may sit unviewed before it is let go.
const IDLE_MS: i64 = 10 * 60 * 1000;
/// How many stay however recently they were viewed.
const LOADED_CAP: usize = 8;

pub(crate) const NOT_FOUND: &str = "Session not found.";

/// A transcript read on its way. A reply under another ticket was let go.
struct TailRead {
    ticket: u64,
    hovers: usize,
    /// Something other than a hover wants it, so no hover's leaving drops it.
    kept: bool,
}

/// The events a transcript held when a catch-up set out.
pub(crate) struct Held {
    ids: HashSet<String>,
    newest: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Loads {
    reads: HashMap<String, TailRead>,
    tickets: u64,
    pages: HashSet<String>,
    /// Where older turns were asked for while a turn's own rest was being read.
    /// A pane that turn does not fill asks once.
    further: HashSet<String>,
    /// Per session, the byte each event a page was read above begins at. True
    /// for the life of the log, which only grows.
    starts: HashMap<String, HashMap<String, u64>>,
    /// Where each unfinished catch-up started: events arriving live meanwhile
    /// would move "after the newest held" past the ones it never got.
    catching: HashMap<String, Arc<Held>>,
    /// Tool calls being read whole, and those waiting to go out together.
    calls: HashMap<String, HashSet<String>>,
    gathering: HashMap<String, Vec<String>>,
    /// When each transcript was last on screen.
    pub(crate) viewed: HashMap<String, i64>,
    neighbours: HashSet<String>,
    /// Forks being made, whose child may speak before their snapshot is here.
    pub(crate) forking: HashSet<String>,
    /// Where the reader was before the click whose read is still out.
    back: Option<String>,
}

pub(crate) fn parse<T: DeserializeOwned>(reply: Reply) -> Result<T, String> {
    serde_json::from_value(reply?).map_err(|e| e.to_string())
}

impl Loads {
    /// Whether a transcript `ours` names is being read for the reader.
    pub(crate) fn any(&self) -> bool {
        !self.reads.is_empty()
    }
}

impl Store {
    /// Whether a transcript is here to draw, and to take live events.
    pub fn loaded(&self, id: &str) -> bool {
        self.chats.get(id).is_some_and(|c| c.load == Load::Ready)
    }

    pub(crate) fn chat(&mut self, id: &str) -> Option<&mut Chat> {
        self.chats.get_mut(id).filter(|c| c.load == Load::Ready)
    }

    /// The reader opened a session. The app has put it on screen already.
    pub fn select(&mut self, id: &str) {
        let again = self.selected.as_deref() == Some(id);
        let back = self.selected.replace(id.into()).filter(|_| !again);
        self.look_away(back.as_deref());
        self.loads.viewed.insert(id.into(), self.now);
        self.moves += 1;
        self.error = None;
        self.opened(id);
        if let Some(item) = self.session(id).cloned() {
            self.restore_controls(&item);
        }
        if self.loaded(id) {
            return self.refresh_held(id);
        }
        if !again {
            self.loads.back = back;
        }
        self.open(id).load = Load::Loading;
        self.load_tail(id, true, false);
    }

    /// The new-task composer came up.
    pub fn new_task(&mut self) {
        let left = self.selected.take();
        self.look_away(left.as_deref());
        self.moves += 1;
        self.error = None;
        self.default_controls();
    }

    pub(crate) fn look_away(&mut self, left: Option<&str>) {
        if let Some(left) = left {
            self.loads.viewed.insert(left.into(), self.now);
        }
    }

    /// Whether a transcript of `id` is on its way. What arrives meanwhile may
    /// not be in it. For any other the log has it: a server writes before it
    /// sends, and a card is kept apart.
    pub(crate) fn awaits(&self, id: &str) -> bool {
        self.chats.contains_key(id) || self.loads.reads.contains_key(id) || self.loads.forking.contains(id)
    }

    /// Whether a logged event of `id`'s transcript has nowhere to go: no transcript,
    /// none on its way, and no preview for it to retire. Opening the chat reads it.
    pub fn passes_over(&self, id: &str) -> bool {
        !self.awaits(id) && !self.unopened.contains_key(id)
    }

    /// Reads a session's newest turns, one read however many ask at once, so a
    /// hover and the click after it share theirs.
    pub(crate) fn load_tail(&mut self, id: &str, touch: bool, hover: bool) {
        if let Some(read) = self.loads.reads.get_mut(id) {
            read.hovers += usize::from(hover);
            read.kept |= !hover;
            return;
        }
        if self.open_copy(id, touch) {
            return;
        }
        let item = self.session(id).cloned();
        let server = item.as_ref().map_or_else(|| self.servers.of(id), |i| server_of(&i.cwd));
        let server = server.to_string();
        self.loads.tickets += 1;
        let ticket = self.loads.tickets;
        let read = TailRead {
            ticket,
            hovers: usize::from(hover),
            kept: !hover,
        };
        self.loads.reads.insert(id.into(), read);

        let mut args = json!({ "sessionId": id, "turns": FIRST_TURNS });
        self.read_newest_as(&server, item.as_ref().map(|i| i.cwd.as_str()), &mut args);
        let (at, session) = (self.clock, id.to_string());
        let land = move |store: &mut Store, reply: Reply| store.land_tail(&session, ticket, touch, at, reply);
        if self.servers.is_cloud(&server) && !self.servers.reaches(&server) {
            // Its machine is stopped, and looking at a task never wakes one.
            let session = id.to_string();
            self.kept_cloud(&server.clone(), id, move |store, disk| {
                // The hover that asked is over: the copy held is for the next.
                if store.loads.reads.get(&session).is_none_or(|r| r.ticket != ticket) {
                    return;
                }
                let held = store.take_copy(&session).map(|(copy, sure)| {
                    // Asked from there once its machine is back.
                    store.loads.catching.insert(session.clone(), sure);
                    copy
                });
                match joined(disk, held) {
                    Some(copy) => land(store, Ok(copy)),
                    None => store.read_tail(server, ticket, args, land),
                }
            });
        } else {
            self.read_tail(server, ticket, args, land);
        }
    }

    /// How a transcript is asked for. A bot's chat draws the conversation alone.
    /// Anything else over a network comes with its tool bodies cut, and a row
    /// asks for its call. What a cloud task opens from once its machine is gone
    /// is read whole on its own, by [`crate::cloud`].
    pub(crate) fn read_as(&self, server: &str, cwd: Option<&str>, args: &mut Value) {
        if cwd.is_some_and(|cwd| self.bot_at(cwd).is_some()) {
            args["bot"] = true.into();
        } else if server != LOCAL {
            args["lite"] = true.into();
        }
    }

    /// The same for a chat's newest turns. Of one too long to come at once its
    /// newest part will do, where the server knows how; an older one sends it all.
    pub(crate) fn read_newest_as(&self, server: &str, cwd: Option<&str>, args: &mut Value) {
        self.read_as(server, cwd, args);
        if args["lite"] == true {
            args["part"] = true.into();
        }
    }

    fn land_tail(&mut self, id: &str, ticket: u64, touch: bool, at: u64, reply: Reply) {
        self.fold_tail(id, ticket, touch, at, reply);
        self.warm();
        self.ask(crate::Effect::Landed {
            from: self.servers.of(id).into(),
            read: crate::Read::Transcript(id.into()),
            ok: true,
        });
    }

    fn fold_tail(&mut self, id: &str, ticket: u64, touch: bool, at: u64, reply: Reply) {
        if self.loads.reads.get(id).is_none_or(|r| r.ticket != ticket) {
            return;
        }
        self.loads.reads.remove(id);
        // A read outlived by a delete must not put the transcript back.
        let found = match self.deleted.contains(id) {
            true => Ok(None),
            false => parse::<Option<SessionSnapshot>>(reply),
        };
        match found {
            Ok(Some(mut snapshot)) => {
                self.retitle(&mut snapshot.index_item, at);
                self.touch(id, touch);
                self.upsert(snapshot);
                self.evict(None);
            }
            // Left as failed, for whoever asked: with none there it would be asked for again.
            Ok(None) if self.selected.as_deref() != Some(id) && !self.deleted.contains(id) => {
                if let Some(chat) = self.chats.get_mut(id) {
                    chat.fail(NOT_FOUND.into());
                }
            }
            Ok(None) => self.gone(id),
            Err(e) => {
                log::warn!("could not read {id}: {e}");
                // Read as part of a click, its failure is said once: an offline
                // server has a notice of its own.
                let server = self.servers.of(id);
                let says = self.selected.as_deref() == Some(id) && (server == LOCAL || self.servers.reaches(server));
                if says {
                    self.say(e.clone());
                }
                if let Some(chat) = self.chats.get_mut(id).filter(|c| c.load != Load::Ready) {
                    chat.fail(e);
                }
            }
        }
    }

    /// An id that resolves to nothing. Left selected, the composer would resume
    /// a session that is gone, so the reader goes back where they were.
    pub(crate) fn gone(&mut self, id: &str) {
        self.chats.remove(id);
        if self.selected.as_deref() != Some(id) {
            return;
        }
        let back = self.loads.back.take().filter(|back| self.loaded(back));
        self.go(back);
        self.error = Some(NOT_FOUND.into());
    }

    /// Moves the selection from in here, and has the app follow.
    pub(crate) fn go(&mut self, to: Option<String>) {
        let left = std::mem::replace(&mut self.selected, to.clone());
        self.look_away(left.as_deref());
        if let Some(to) = &to {
            self.loads.viewed.insert(to.clone(), self.now);
        }
        self.ask(crate::Effect::Select(to));
    }

    pub(crate) fn touch(&mut self, id: &str, touch: bool) {
        if touch {
            self.loads.viewed.insert(id.into(), self.now);
        }
    }

    /// Puts a transcript on what is held of it, with whatever arrived before it.
    pub(crate) fn upsert(&mut self, snapshot: SessionSnapshot) {
        let id = snapshot.index_item.session_id.clone();
        self.servers.note(&id, server_of(&snapshot.index_item.cwd));
        self.open(&id).land(snapshot);
        let early = self.early.of(&id).to_vec();
        if !early.is_empty() {
            self.open(&id).drain(&early);
            self.early.forget(&id);
        }
        self.sync_wait(&id);
        self.keep_cloud(&id);
        self.follow_writes();
        self.finish_turn(&id);
    }

    /// Reads the rest of a turn that only the newest part of is here.
    fn finish_turn(&mut self, id: &str) {
        if self.chats.get(id).is_some_and(Chat::begins_inside) {
            self.page(id, 1, 0);
        }
    }

    /// A read of a session's newest turns, for a snapshot to land by itself.
    pub fn land_transcript(&mut self, id: &str, reply: Reply) {
        self.open(id);
        self.loads.tickets += 1;
        let ticket = self.loads.tickets;
        let read = TailRead {
            ticket,
            hovers: 0,
            kept: true,
        };
        self.loads.reads.insert(id.into(), read);
        self.land_tail(id, ticket, false, self.clock, reply);
    }

    /// Whether a read of `id`'s transcript is on its way.
    pub fn reading(&self, id: &str) -> bool {
        self.loads.reads.contains_key(id) || self.takes_ahead(id)
    }

    /// Loads a transcript without selecting it: a pane beside the chat, or a
    /// session a key press away.
    pub fn ensure_loaded(&mut self, id: &str, touch: bool) {
        if !self.loaded(id) {
            self.load_tail(id, touch, false);
        }
    }

    /// Starts reading a transcript the pointer rests on. Hand the answer to
    /// [`Store::unhover`] when it leaves.
    pub fn hover(&mut self, id: &str) -> Option<u64> {
        if self.deleted.contains(id) || self.loaded(id) {
            return None;
        }
        self.load_tail(id, true, true);
        let ticket = self.loads.reads.get(id)?.ticket;
        let mut loose: Vec<_> = self.loads.reads.iter().filter(|(_, r)| !r.kept).collect();
        loose.sort_by_key(|(_, r)| r.ticket);
        let spare = loose.len().saturating_sub(HOVER_READS);
        let drop: Vec<String> = loose[..spare].iter().map(|(id, _)| (*id).clone()).collect();
        for id in drop {
            self.drop_read(&id);
        }
        Some(ticket)
    }

    /// The pointer left. The read goes unless another hover holds it or
    /// something opened the session meanwhile.
    pub fn unhover(&mut self, id: &str, ticket: u64) {
        let Some(read) = self.loads.reads.get_mut(id).filter(|r| r.ticket == ticket) else {
            return;
        };
        read.hovers = read.hovers.saturating_sub(1);
        if read.hovers == 0 && !read.kept {
            self.drop_read(id);
            self.warm();
        }
    }

    fn drop_read(&mut self, id: &str) {
        if let Some(read) = self.loads.reads.remove(id) {
            self.ask(crate::Effect::Cancel(read.ticket));
        }
    }

    /// The sessions up to two ⌘⇧↑/↓ presses away, warmed so a press lands on a
    /// loaded one. Never counted as viewed, and one mid-turn is skipped.
    pub fn set_neighbours(&mut self, ids: &[String]) {
        self.loads.neighbours = ids.iter().cloned().collect();
        for id in ids {
            if self.status_of(id) != SessionStatus::InProgress {
                self.ensure_loaded(id, false);
            }
        }
    }

    /// Lets the warmed neighbours go. One viewed lately stays.
    pub fn drop_neighbours(&mut self) {
        self.loads.neighbours.clear();
        self.evict(None);
    }

    /// Reads the turns above what is held. `turns` widens the page, for a
    /// reader hunting further back than a scroll.
    pub fn load_older(&mut self, id: &str, turns: Option<u32>) {
        if self.loads.pages.contains(id) && self.chats.get(id).is_some_and(Chat::begins_inside) {
            self.loads.further.insert(id.into());
        }
        self.page(id, turns.unwrap_or(PAGE_TURNS), 0);
    }

    fn page(&mut self, id: &str, turns: u32, attempt: u32) {
        if self.loads.pages.contains(id) {
            return;
        }
        let Some(chat) = self.chats.get_mut(id).filter(|c| c.load == Load::Ready) else {
            return;
        };
        let Some(before) = chat.older_before else { return };
        chat.loading_older = true;
        // Never a place inside a turn, which would lose its beginning again.
        if let Some(first) = chat.events.first().filter(|e| crate::keep::opens(e)) {
            let starts = self.loads.starts.entry(id.into()).or_default();
            starts.insert(first.id.clone(), before);
        }
        self.loads.pages.insert(id.into());
        let first = chat.events.first().map(|e| e.id.clone());
        let (server, session) = (self.servers.of(id).to_string(), id.to_string());
        match first.filter(|_| self.servers.is_cloud(&server) && !self.servers.reaches(&server)) {
            Some(first) => self.page_kept(&server, session, first, before, turns, attempt),
            None => self.page_read(session, before, turns, attempt),
        }
    }

    /// The turns above event `first` off the disk, its machine being stopped.
    /// All of them: a copy has no places to read on from.
    fn page_kept(&mut self, server: &str, id: String, first: String, before: u64, turns: u32, attempt: u32) {
        self.kept_cloud(server, &id.clone(), move |store, copy| {
            // A row of a chat held cut asks for its call. A bot's asks for none, and
            // reads its messages to its tasks off theirs.
            let bot = store.session(&id).is_some_and(|i| store.bot_at(&i.cwd).is_some());
            let lite = !bot && store.chats.get(&id).is_some_and(|c| c.lite);
            store.ask(Effect::Aside(Box::new(move || {
                let kept = copy.and_then(|copy| parse::<SessionSnapshot>(Ok(copy)).ok());
                let above = kept.and_then(|kept| over_kept(&first, kept)).map(|events| SessionPage {
                    events: if lite { thin::cut(events).0 } else { events },
                    older_before: None,
                });
                Box::new(move |store: &mut Store| match above {
                    Some(page) => store.page_landed(&id, before, turns, attempt, Ok(page)),
                    None => store.page_read(id, before, turns, attempt),
                })
            })));
        });
    }

    fn page_read(&mut self, id: String, before: u64, turns: u32, attempt: u32) {
        let mut args = json!({ "sessionId": id, "before": before, "turns": turns });
        let cwd = self.session(&id).map(|i| i.cwd.clone());
        self.read_as(self.servers.of(&id), cwd.as_deref(), &mut args);
        self.call(&id.clone(), "get_session_page", args, move |store, reply| {
            store.page_landed(&id, before, turns, attempt, parse(reply));
        });
    }

    fn page_landed(&mut self, id: &str, before: u64, turns: u32, attempt: u32, page: Result<SessionPage, String>) {
        self.loads.pages.remove(id);
        if let Some(chat) = self.chats.get_mut(id) {
            chat.loading_older = false;
        }
        match page {
            // Evicted or read again meanwhile, it no longer ends where this page does.
            Ok(page) => {
                let ends_here = self.chat(id).filter(|c| c.older_before == Some(before));
                let landed = ends_here.map(|chat| chat.land_older(page)).is_some();
                self.follow_writes();
                if self.loads.further.remove(id) {
                    self.page(id, PAGE_TURNS, 0);
                } else if !landed {
                    // Read again meanwhile, it could not ask with this one out.
                    self.finish_turn(id);
                }
            }
            Err(e) => {
                log::warn!("could not read further back in {id}: {e}");
                if attempt < PAGE_RETRIES {
                    let id = id.to_string();
                    self.later(1000 << attempt, move |store| store.page(&id, turns, attempt + 1));
                }
            }
        }
    }

    /// Lets go of the pages read above event `keep_from`, as far as one began,
    /// or above the tail the transcript opened on. They are read again on scroll.
    pub fn drop_older(&mut self, id: &str, keep_from: Option<&str>) {
        let Some(starts) = self.loads.starts.get(id) else {
            return;
        };
        let Some(chat) = self.chats.get_mut(id) else { return };
        let tail = starts.iter().max_by_key(|(_, at)| **at).map(|(id, _)| id.as_str());
        let Some(from) = keep_from.or(tail) else { return };
        let Some(at) = chat.events.iter().position(|e| e.id == from) else {
            return;
        };
        let began = (1..=at).rev().find(|at| starts.contains_key(&chat.events[*at].id));
        if let Some(at) = began {
            chat.drop_before(at, starts[&chat.events[at].id]);
            self.follow_writes();
        }
    }

    /// Asks for one tool call's whole events, for a row whose body came cut.
    pub fn complete_call(&mut self, id: &str, call: &str) {
        if !self.loads.calls.entry(id.into()).or_default().insert(call.into()) {
            return;
        }
        let first = self.loads.gathering.is_empty();
        self.loads.gathering.entry(id.into()).or_default().push(call.into());
        if first {
            self.later(CALLS_GATHER_MS, Store::read_calls);
        }
    }

    fn read_calls(&mut self) {
        for (id, calls) in std::mem::take(&mut self.loads.gathering) {
            let args = json!({ "sessionId": id, "callIds": calls });
            let session = id.clone();
            let server = self.servers.of(&id).to_string();
            if self.servers.is_cloud(&server) && !self.servers.reaches(&server) {
                // Its machine is stopped: the copy on disk has them, if anything does.
                self.kept_cloud(&server, &id, move |store, copy| {
                    let whole = copy.map_or_else(Vec::new, |copy| calls_in(copy, &calls));
                    if let Some(chat) = store.chat(&session).filter(|_| !whole.is_empty()) {
                        chat.complete(whole);
                    }
                    store.calls_read(&session, &calls);
                });
                continue;
            }
            self.call(&id, "get_session_calls", args, move |store, reply| {
                match parse::<Vec<AgentEvent>>(reply) {
                    Ok(whole) => {
                        if let Some(chat) = store.chat(&session).filter(|_| !whole.is_empty()) {
                            chat.complete(whole);
                        }
                    }
                    Err(e) => log::warn!("could not read calls of {session}: {e}"),
                }
                store.calls_read(&session, &calls);
            });
        }
    }

    /// One whose read failed, or whose page is read cut again, asks afresh.
    fn calls_read(&mut self, id: &str, calls: &[String]) {
        if let Some(asked) = self.loads.calls.get_mut(id) {
            asked.retain(|call| !calls.contains(call));
        }
    }

    /// A transcript from another machine coming on screen asks for what it
    /// lacks: nothing else repairs one that missed events on a socket that
    /// stayed up. One with no index entry is mid-send, and would read as deleted.
    pub(crate) fn refresh_held(&mut self, id: &str) {
        let server = self.servers.of(id);
        let listed = self.listed_item(id).is_some();
        if server != LOCAL && self.servers.reaches(server) && self.loaded(id) && listed {
            self.catch_up(id, None, true, true);
        }
    }

    /// Reads what a session's log gained since `given`, or since what is held.
    /// `queue_known`: the server already said what is still queued, so a missed
    /// delivery must not take a row by its place. `drops`: a session the server
    /// no longer has leaves the screen.
    pub(crate) fn catch_up(&mut self, id: &str, given: Option<Arc<Held>>, queue_known: bool, drops: bool) {
        let started = self.loads.catching.get(id).cloned();
        let held = started.or(given).unwrap_or_else(|| {
            let events = self.chats.get(id).map_or(&[][..], |c| &c.events);
            Held::of(events.iter().map(|e| e.id.as_str()))
        });
        self.loads.catching.insert(id.into(), held.clone());
        let catching = Catching {
            id: id.into(),
            held,
            queue_known,
            drops,
        };
        if catching.held.newest.is_empty() {
            return self.missed_from_tail(catching);
        }
        let args = json!({ "sessionId": id, "after": catching.held.newest });
        self.call(id, "get_session_since", args, move |store, reply| {
            // Null where the log has none of those ids, and an older server
            // does not know the command: the tail answers instead.
            match parse::<Option<Vec<AgentEvent>>>(reply) {
                Ok(Some(fresh)) => store.caught_up(catching, Some(shared(fresh))),
                _ => store.missed_from_tail(catching),
            }
        });
    }

    /// Whether `id`'s chat may lack something its server has been asked for.
    pub(crate) fn catching_up(&self, id: &str) -> bool {
        self.loads.catching.contains_key(id)
    }

    fn missed_from_tail(&mut self, catching: Catching) {
        let id = catching.id.clone();
        let mut args = json!({ "sessionId": id, "turns": FIRST_TURNS });
        let cwd = self.session(&id).map(|i| i.cwd.clone());
        self.read_as(self.servers.of(&id), cwd.as_deref(), &mut args);
        self.call(&id, "get_session_by_id", args, move |store, reply| {
            match parse::<Option<SessionSnapshot>>(reply) {
                Ok(Some(tail)) => store.missed_above(catching, shared(tail.events), tail.older_before),
                Ok(None) => store.caught_up(catching, None),
                Err(e) => log::warn!("could not catch {} up: {e}", catching.id),
            }
        });
    }

    /// Pages back from the tail until the log meets an event already held.
    fn missed_above(&mut self, catching: Catching, fetched: Events, before: Option<u64>) {
        match (missed_events(&catching.held.ids, &fetched), before) {
            (Some(missed), _) => self.caught_up(catching, Some(missed)),
            // Nothing held was ever logged, so the whole log is news.
            (None, None) => self.caught_up(catching, Some(fetched)),
            (None, Some(before)) => {
                let id = catching.id.clone();
                let mut args = json!({ "sessionId": id, "before": before, "turns": PAGE_TURNS });
                let cwd = self.session(&id).map(|i| i.cwd.clone());
                self.read_as(self.servers.of(&id), cwd.as_deref(), &mut args);
                self.call(&id, "get_session_page", args, move |store, reply| {
                    match parse::<SessionPage>(reply) {
                        Ok(page) => {
                            let mut all = shared(page.events);
                            all.extend(fetched);
                            store.missed_above(catching, all, page.older_before);
                        }
                        Err(e) => log::warn!("could not catch {} up: {e}", catching.id),
                    }
                });
            }
        }
    }

    fn caught_up(&mut self, catching: Catching, fresh: Option<Events>) {
        let Catching {
            id,
            held,
            queue_known,
            drops,
        } = catching;
        if self.loads.catching.get(&id).is_some_and(|c| Arc::ptr_eq(c, &held)) {
            self.loads.catching.remove(&id);
        }
        let Some(fresh) = fresh else {
            if drops {
                self.loads.back = None;
                self.gone(&id);
            }
            return;
        };
        // Its machine may have stopped before the rest came.
        self.finish_turn(&id);
        if fresh.is_empty() {
            return self.keep_cloud(&id);
        }
        if let Some(chat) = self.chat(&id) {
            chat.caught_up(&held.ids, &fresh);
        } else {
            // Evicted during the read, the copy kept of it lacks these in its middle.
            self.kept.forget(&id);
        }
        if !queue_known {
            self.flushed(&id, &fresh);
        }
        self.keep_cloud(&id);
    }

    /// The link came back. Every transcript held is caught up, and one opened
    /// while it was down is read now.
    pub(crate) fn resync(&mut self, server: &str, queue_known: bool) {
        let held: Vec<String> = self.chats.keys().filter(|id| self.loaded(id)).cloned().collect();
        for id in held
            .iter()
            .filter(|id| self.servers.of(id) == server)
            .cloned()
            .collect::<Vec<_>>()
        {
            if let Some(chat) = self.chats.get_mut(&id) {
                chat.retire_preview();
            }
            self.catch_up(&id, None, queue_known, false);
            // The list read covers the sidebar alone: a settle made meanwhile
            // reached nobody holding the transcript.
            self.reread(&id, crate::nobody());
        }
        for id in self.shown() {
            if self.servers.of(&id) == server && !self.loaded(&id) {
                self.loads.back = None;
                self.load_tail(&id, true, false);
            }
        }
    }

    /// Lets idle transcripts go. The log on disk is whole, so one comes back
    /// through an ordinary read. `settled` names one just put away, which goes now.
    ///
    /// Never one on screen, one with a prompt still on its way, or one holding a
    /// card only its child can raise again. One mid-turn goes on the idle clock
    /// alone: a task that ran for hours after one look kept growing here.
    pub(crate) fn evict(&mut self, settled: Option<&str>) {
        if let Some(settled) = settled {
            self.kept.forget(settled);
        }
        let running = |id: &str| self.status_of(id) == SessionStatus::InProgress;
        let sending = |c: &Chat| c.events.iter().any(|e| is_provisional(e));
        let held = |id: &str, chat: &Chat| self.on_screen(id) || self.asking(id) || sending(chat);
        let viewed = |id: &str| self.loads.viewed.get(id).copied().unwrap_or(0);
        let neighbour = |id: &str| self.loads.neighbours.contains(id);
        let mut drop = Vec::new();
        // Neighbours sit outside the cap, or warming four would drop four the
        // reader opened.
        let mut counted = Vec::new();
        let mut kept = 0usize;
        for (id, chat) in self.chats.iter().filter(|(_, c)| c.load == Load::Ready) {
            let forced = settled == Some(id.as_str());
            let stays = held(id, chat)
                || forced && running(id)
                || settled != Some(id.as_str()) && (neighbour(id) || self.now - viewed(id) < IDLE_MS);
            if !stays {
                drop.push(id.clone());
            } else if !neighbour(id) {
                kept += 1;
                if !held(id, chat) && !running(id) {
                    counted.push(id.clone());
                }
            }
        }
        counted.sort_by_key(|id| viewed(id));
        counted.truncate(kept.saturating_sub(LOADED_CAP));
        drop.extend(counted);
        for id in drop {
            let Some(chat) = self.chats.remove(&id) else { continue };
            if settled != Some(id.as_str()) && self.servers.of(&id) != LOCAL {
                self.keep_chat(&id, chat);
            }
        }
    }

    /// Once a minute, and whenever a transcript lands.
    pub fn sweep(&mut self) {
        self.evict(None);
    }
}

/// A catch-up on its way.
struct Catching {
    id: String,
    held: Arc<Held>,
    queue_known: bool,
    drops: bool,
}

impl Held {
    pub(crate) fn of<'a>(ids: impl Iterator<Item = &'a str>) -> Arc<Held> {
        let all: Vec<String> = ids.map(str::to_string).collect();
        Arc::new(Held {
            newest: all[all.len().saturating_sub(SINCE_IDS)..].to_vec(),
            ids: all.into_iter().collect(),
        })
    }
}

/// Every event of `calls` that `copy`, a transcript read off this disk, has.
fn calls_in(copy: Value, calls: &[String]) -> Vec<AgentEvent> {
    let copy = parse::<SessionSnapshot>(Ok(copy)).ok();
    let events = copy.into_iter().flat_map(|copy| copy.events);
    let of = |e: &AgentEvent| match &e.payload {
        P::ToolCallStarted { call_id, .. } | P::ToolCallCompleted { call_id, .. } => calls.contains(call_id),
        _ => false,
    };
    events.filter(of).collect()
}

/// A stopped machine's task out of its two copies: the one on disk is whole, and
/// the one held here may have seen more since that was made.
fn joined(disk: Option<Value>, held: Option<SessionSnapshot>) -> Option<Value> {
    let Some(mut held) = held else { return disk };
    let whole = disk.and_then(|disk| parse::<SessionSnapshot>(Ok(disk)).ok());
    if let Some(mut whole) = whole {
        let after = |of: &[AgentEvent], id: Option<&AgentEvent>| {
            let id = &id?.id;
            of.iter().rposition(|e| e.id == *id).map(|at| at + 1)
        };
        if after(&whole.events, held.events.last()).is_some() {
            held = whole;
        } else if let Some(at) = after(&held.events, whole.events.last()) {
            whole.events.extend(held.events.drain(at..));
            held = SessionSnapshot { lite: true, ..whole };
        }
    }
    serde_json::to_value(held).ok()
}

pub(crate) fn shared(events: Vec<AgentEvent>) -> Events {
    events.into_iter().map(Arc::new).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, asks, event_json, holding, ids, said, session_json, tail};
    use crate::seen::Looking;
    use crate::servers::Remote;

    const MINUTE: i64 = 60_000;

    fn look(store: &mut Store, id: Option<&str>, now: i64) {
        let session = id.map(str::to_string);
        let at = Looking {
            session,
            ..Looking::default()
        };
        store.look(at, now);
    }

    fn page(events: Vec<Value>, before: Option<u64>) -> Value {
        json!({ "events": events, "olderBefore": before })
    }

    /// Every loaded session, by name.
    fn held(store: &Store) -> String {
        let mut ids: Vec<&str> = store
            .chats
            .keys()
            .filter(|id| store.loaded(id))
            .map(String::as_str)
            .collect();
        ids.sort_unstable();
        ids.join(" ")
    }

    /// A store that can reach another machine, `box`, which `far` is on.
    fn with_box() -> Store {
        let mut store = Store::default();
        let remote = Remote {
            name: "box".into(),
            connected: true,
            cloud: false,
            ..Remote::default()
        };
        store.land_sessions(json!([far_row()]));
        // After its row, or it would be read ahead of the test's own read.
        store.servers.remotes.insert("box".into(), remote);
        store.servers.note("far", "box");
        store.take_effects();
        store
    }

    fn far_row() -> Value {
        session_json(
            "far",
            "far",
            "2026-01-01T00:00:00Z",
            json!({ "cwd": "dray://box/repo" }),
        )
    }

    fn far_tail(events: Vec<Value>, before: Option<u64>) -> Value {
        let mut row = far_row();
        (row["events"], row["olderBefore"]) = (events.into(), before.into());
        row
    }

    #[test]
    fn a_click_joins_the_hover_ahead_of_it_and_keeps_its_read() {
        let mut store = Store::default();
        let ticket = store.hover("s").unwrap();
        look(&mut store, Some("s"), 1);
        store.unhover("s", ticket);
        let reads: Vec<_> = Asked::all(&mut store)
            .into_iter()
            .filter(|a| a.cmd == "get_session_by_id")
            .collect();
        assert_eq!(reads.len(), 1);
        for read in reads {
            read.answers(&mut store, tail("s", vec![said("s", "a", 1)], None));
        }
        assert_eq!(ids(&store, "s"), "a");
        assert!(store.hover("s").is_none(), "nothing left to read");
    }

    #[test]
    fn a_hover_that_left_lands_nothing_and_two_are_out_at_most() {
        let mut store = Store::default();
        let ticket = store.hover("a").unwrap();
        let read = Asked::next(&mut store);
        store.unhover("a", ticket);
        let dropped = store.take_effects();
        assert!(matches!(dropped[..], [crate::Effect::Cancel(t)] if t == ticket));
        read.answers(&mut store, tail("a", vec![], None));
        assert_eq!(held(&store), "");
        for id in ["b", "c", "d"] {
            store.hover(id);
        }
        for (read, id) in Asked::all(&mut store).into_iter().zip(["b", "c", "d"]) {
            read.answers(&mut store, tail(id, vec![], None));
        }
        assert_eq!(held(&store), "c d", "the oldest gave way");
    }

    #[test]
    fn what_arrives_before_the_transcript_is_laid_over_it() {
        let mut store = Store::default();
        look(&mut store, Some("s"), 1);
        store.event("agent_event", &said("s", "live", 5));
        let block = |kind: &str, more: Value| {
            let mut payload = json!({ "type": "delta", "delta": kind, "block": { "messageId": "m", "index": 0 } });
            payload
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            event_json("s", "", 0, payload)
        };
        store.event(
            "agent_event",
            &block("block_start", json!({ "blockType": { "type": "text" } })),
        );
        store.event("agent_event", &block("text_delta", json!({ "text": "wri" })));
        let read = Asked::all(&mut store).pop().unwrap();
        read.answers(&mut store, tail("s", vec![said("s", "a", 1)], None));
        assert_eq!(ids(&store, "s"), "a live");
        assert_eq!(store.chats["s"].streaming.as_ref().unwrap().text, "wri");
    }

    #[test]
    fn one_only_written_to_is_not_taken_for_opened() {
        let mut store = Store::default();
        let written = |kind: &str| {
            let mut payload = json!({ "type": "delta", "delta": kind, "block": { "messageId": "m", "index": 0 } });
            payload["blockType"] = json!({ "type": "text" });
            payload["text"] = json!("wri");
            event_json("s", "", 0, payload)
        };
        store.event("agent_event", &written("block_start"));
        store.event("agent_event", &written("text_delta"));
        assert!(!store.chats.contains_key("s"));
        assert_eq!(store.open("s").streaming.as_ref().unwrap().text, "wri");

        store.chats.clear();
        store.event("agent_event", &written("block_start"));
        store.event("agent_event", &written("block_stop"));
        assert!(store.unopened.is_empty(), "nothing is kept once it is written");
    }

    #[test]
    fn one_gone_with_nobody_on_it_reads_as_failed() {
        let mut store = Store::default();
        store.open("s");
        store.land_transcript("s", Ok(Value::Null));
        assert!(matches!(store.chats["s"].load, Load::Failed(_)));
    }

    #[test]
    fn a_session_that_is_gone_puts_the_reader_back() {
        let mut store = Store::default();
        holding(&mut store, "a", vec![], None);
        look(&mut store, Some("a"), 1);
        look(&mut store, Some("gone"), 2);
        let read = Asked::all(&mut store)
            .into_iter()
            .rfind(|a| a.cmd == "get_session_by_id")
            .unwrap();
        read.answers(&mut store, Value::Null);
        assert_eq!(store.selected(), Some("a"));
        assert_eq!(store.error.as_deref(), Some(NOT_FOUND));
        let asked = store.take_effects();
        assert!(
            asked
                .iter()
                .any(|e| matches!(e, crate::Effect::Select(Some(id)) if id == "a"))
        );
    }

    #[test]
    fn a_failed_read_is_said_and_opening_it_again_reads_again() {
        let mut store = Store::default();
        look(&mut store, Some("s"), 1);
        let read = |store: &mut Store| {
            let reads = Asked::all(store);
            reads
                .into_iter()
                .find(|a| a.cmd == "get_session_by_id")
                .expect("a read")
        };
        read(&mut store).fails(&mut store, "no disk");
        assert_eq!(store.error.as_deref(), Some("no disk"));
        assert_eq!(store.chats["s"].load, Load::Failed("no disk".into()));
        look(&mut store, None, 2);
        look(&mut store, Some("s"), 3);
        assert_eq!(store.chats["s"].load, Load::Loading);
        read(&mut store).answers(&mut store, tail("s", vec![], None));
        assert!(store.loaded("s"));
    }

    #[test]
    fn a_page_is_read_once_at_a_time_and_tried_again_three_times() {
        let mut store = Store::default();
        holding(&mut store, "s", vec![asks("s", "c", 3)], Some(20));
        store.load_older("s", None);
        store.load_older("s", None);
        assert!(store.chats["s"].loading_older);
        for _ in 0..PAGE_RETRIES {
            Asked::next(&mut store).fails(&mut store, "gone");
            Asked::tick(&mut store);
        }
        let asked = Asked::next(&mut store);
        assert_eq!(
            (asked.args["before"].as_u64(), asked.args["turns"].as_u64()),
            (Some(20), Some(16))
        );
        asked.fails(&mut store, "gone");
        Asked::tick(&mut store);
        assert!(Asked::all(&mut store).is_empty());
        store.load_older("s", Some(64));
        Asked::next(&mut store).answers(&mut store, page(vec![said("s", "b", 2)], None));
        assert_eq!(ids(&store, "s"), "b c");
        store.load_older("s", None);
        assert!(Asked::all(&mut store).is_empty(), "the log's start is held");
    }

    #[test]
    fn a_turn_begun_inside_is_finished_and_never_cut_there_again() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        let read = Asked::next(&mut store);
        assert_eq!((&read.args["lite"], &read.args["part"]), (&json!(true), &json!(true)));
        read.answers(
            &mut store,
            far_tail(vec![said("far", "e", 5), said("far", "f", 6)], Some(40)),
        );
        assert!(store.chats["far"].begins_inside());
        let rest = Asked::next(&mut store);
        assert_eq!(
            (rest.cmd, &rest.args["before"], &rest.args["turns"]),
            ("get_session_page", &json!(40), &json!(1))
        );
        assert!(rest.args["part"].is_null());
        rest.answers(
            &mut store,
            page(vec![asks("far", "c", 3), said("far", "d", 4)], Some(20)),
        );
        assert!(!store.chats["far"].begins_inside());
        store.load_older("far", None);
        Asked::next(&mut store).answers(&mut store, page(vec![asks("far", "a", 1)], None));
        store.drop_older("far", None);
        assert_eq!(ids(&store, "far"), "c d e f");
    }

    #[test]
    fn a_stopped_machines_older_turns_come_off_the_disk() {
        let mut store = with_box();
        store.servers.remotes.get_mut("box").unwrap().cloud = true;
        store.ensure_loaded("far", true);
        let newest = far_tail(vec![asks("far", "c", 3), said("far", "d", 4)], Some(40));
        Asked::next(&mut store).answers(&mut store, newest);
        store.load_older("far", None);
        // It stops as the page is read.
        store.servers.remotes.get_mut("box").unwrap().connected = false;
        Asked::next(&mut store).fails(&mut store, "box is not connected");
        store.take_effects();

        store.load_older("far", None);
        assert!(store.chats["far"].loading_older);
        let copy = Asked::next(&mut store);
        assert_eq!(copy.cmd, "cloud_transcript");
        let kept = ["a", "b", "c", "d"].map(|id| asks("far", id, 0)).to_vec();
        copy.answers(&mut store, far_tail(kept, None));
        assert!(Asked::all(&mut store).is_empty());
        assert_eq!(ids(&store, "far"), "a b c d");
        assert!(!store.chats["far"].loading_older && store.chats["far"].older_before.is_none());

        store.drop_older("far", None);
        assert_eq!(ids(&store, "far"), "c d");
        store.load_older("far", None);
        Asked::next(&mut store).answers(&mut store, Value::Null);
        assert_eq!(
            Asked::next(&mut store).cmd,
            "get_session_page",
            "no copy: as any other server's"
        );
    }

    #[test]
    fn a_stopped_bots_older_messages_come_whole_and_a_tasks_calls_cut() {
        let long = "x".repeat(4000);
        let sent = json!({ "type": "tool_call_started", "callId": "t", "name": "Bash", "toolType": "other",
            "input": { "command": format!("dray session send t1 '{long}'") }, "rawInput": null, "title": null });
        let kept = |bot: bool| {
            let mut store = with_box();
            if bot {
                let bots = json!([{ "id": "b", "name": "Bot", "path": "dray://box/repo", "created": "" }]);
                store.land_bots_of("box", bots);
            }
            let newest = far_tail(vec![asks("far", "c", 3)], Some(40));
            store.ensure_loaded("far", true);
            Asked::next(&mut store).answers(&mut store, newest);
            store.take_effects();
            store.chats.get_mut("far").unwrap().lite = true;
            let there = store.servers.remotes.get_mut("box").unwrap();
            (there.cloud, there.connected) = (true, false);
            store.load_older("far", None);
            let copy = far_tail(
                vec![
                    asks("far", "a", 1),
                    event_json("far", "b", 2, sent.clone()),
                    asks("far", "c", 3),
                ],
                None,
            );
            Asked::next(&mut store).answers(&mut store, copy);
            assert!(Asked::all(&mut store).is_empty());
            assert_eq!(ids(&store, "far"), "a b c");
            serde_json::to_string(&*store.chats["far"].events[1])
                .unwrap()
                .contains(&long)
        };
        assert!(kept(true), "nothing in its chat asks for the rest");
        assert!(!kept(false));
    }

    #[test]
    fn older_turns_asked_for_while_a_turn_is_finished_are_read_after_it() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![said("far", "e", 5)], Some(40)));
        store.load_older("far", None);
        let rest = Asked::next(&mut store);
        assert!(Asked::all(&mut store).is_empty(), "one page at a time");
        rest.answers(&mut store, page(vec![asks("far", "c", 3)], Some(20)));
        let older = Asked::next(&mut store);
        assert_eq!(
            (&older.args["before"], &older.args["turns"]),
            (&json!(20), &json!(PAGE_TURNS))
        );
        older.answers(&mut store, page(vec![asks("far", "a", 1)], Some(4)));
        assert_eq!(ids(&store, "far"), "a c e");
        assert!(Asked::all(&mut store).is_empty(), "asked for once");
    }

    #[test]
    fn a_turn_being_finished_as_its_chat_catches_up_brings_no_older_ones() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![said("far", "e", 5)], Some(40)));
        let rest = Asked::next(&mut store);
        store.refresh_held("far");
        Asked::next(&mut store).answers(&mut store, json!([]));
        rest.answers(&mut store, page(vec![asks("far", "c", 3)], Some(20)));
        assert!(Asked::all(&mut store).is_empty(), "nobody asked for them");
    }

    #[test]
    fn a_chat_read_again_with_a_page_out_has_its_turn_finished_after_it() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![asks("far", "c", 3)], Some(20)));
        store.load_older("far", None);
        let old = Asked::next(&mut store);
        store.chats.remove("far");
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![said("far", "z", 9)], Some(80)));
        assert!(Asked::all(&mut store).is_empty(), "one page at a time");
        old.answers(&mut store, page(vec![asks("far", "a", 1)], None));
        assert_eq!(Asked::next(&mut store).args["before"], 80);
    }

    #[test]
    fn a_turn_begun_inside_is_finished_once_its_machine_is_back() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![said("far", "e", 5)], Some(40)));
        Asked::next(&mut store).fails(&mut store, "box is not connected");
        store.take_effects();
        store.resync("box", true);
        let mut all = Asked::all(&mut store);
        let since = all.iter().position(|a| a.cmd == "get_session_since").unwrap();
        all.remove(since).answers(&mut store, json!([]));
        let rest = Asked::all(&mut store).into_iter().find(|a| a.cmd == "get_session_page");
        assert_eq!(rest.unwrap().args["before"], 40);
    }

    #[test]
    fn a_server_that_sends_the_turn_whole_is_asked_no_more() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        let whole = far_tail(vec![asks("far", "a", 1), said("far", "b", 2)], Some(4));
        Asked::next(&mut store).answers(&mut store, whole);
        assert!(Asked::all(&mut store).iter().all(|a| a.cmd != "get_session_page"));
    }

    #[test]
    fn older_pages_are_let_go_whole_and_read_again() {
        let mut store = Store::default();
        holding(&mut store, "s", vec![asks("s", "e", 5), said("s", "f", 6)], Some(40));
        for (events, before) in [(["c", "d"], Some(20)), (["a", "b"], None)] {
            store.load_older("s", None);
            let events = vec![asks("s", events[0], 0), said("s", events[1], 0)];
            Asked::next(&mut store).answers(&mut store, page(events, before));
        }
        assert_eq!(ids(&store, "s"), "a b c d e f");
        store.drop_older("s", Some("d"));
        assert_eq!(
            (ids(&store, "s"), store.chats["s"].older_before),
            ("c d e f".into(), Some(20))
        );
        store.drop_older("s", None);
        assert_eq!(
            (ids(&store, "s"), store.chats["s"].older_before),
            ("e f".into(), Some(40))
        );
        store.load_older("s", None);
        assert_eq!(Asked::next(&mut store).args["before"], 40);
    }

    #[test]
    fn calls_asked_for_together_are_read_together_and_once() {
        let mut store = Store::default();
        holding(&mut store, "s", vec![said("s", "cut", 1)], None);
        for call in ["x", "y", "x"] {
            store.complete_call("s", call);
        }
        Asked::tick(&mut store);
        let asked = Asked::next(&mut store);
        assert_eq!(asked.args["callIds"], json!(["x", "y"]));
        let whole = event_json(
            "s",
            "cut",
            1,
            json!({ "type": "assistant_text", "text": "the whole of it" }),
        );
        asked.answers(&mut store, json!([whole]));
        let is_whole = |p: &dray_core::events::AgentEventPayload| matches!(p, dray_core::events::AgentEventPayload::AssistantText { text, .. } if text == "the whole of it");
        assert!(is_whole(&store.chats["s"].events[0].payload));
        store.complete_call("s", "x");
        Asked::tick(&mut store);
        Asked::next(&mut store).fails(&mut store, "a page read cut again asks afresh");
    }

    #[test]
    fn a_transcript_unviewed_for_ten_minutes_goes_and_what_must_stay_does() {
        let mut store = Store::default();
        for id in ["idle", "open", "pane", "busy", "card", "secret", "near"] {
            holding(&mut store, id, vec![], None);
        }
        look(&mut store, Some("open"), 1);
        store.set_panes(&["pane".into()]);
        store.set_neighbours(&["near".into()]);
        store.set_status("busy", SessionStatus::InProgress);
        let ask = json!({ "type": "questions_asked", "requestId": "r", "toolUseId": "u", "questions": [] });
        store.event("agent_event", &event_json("card", "q", 0, ask));
        let secret = json!({ "type": "vault_unlock_requested", "requestId": "v" });
        store.event("agent_event", &event_json("secret", "v", 0, secret));
        look(&mut store, Some("open"), 9 * MINUTE);
        store.sweep();
        assert_eq!(held(&store), "busy card idle near open pane secret");
        look(&mut store, Some("open"), 11 * MINUTE);
        store.sweep();
        assert_eq!(held(&store), "card near open pane secret");
        store.drop_neighbours();
        assert_eq!(held(&store), "card open pane secret");
    }

    #[test]
    fn a_session_drawn_above_is_asked_for_once_and_again_when_its_server_is_back() {
        let mut store = Store::default();
        holding(&mut store, "s", vec![], None);
        look(&mut store, Some("s"), 1);
        store.take_effects();
        store.set_drawn(&["old".into()]);
        assert!(store.reading("old"));
        Asked::next(&mut store).fails(&mut store, "no");
        assert!(!store.reading("old"));
        store.set_drawn(&["old".into()]);
        assert!(Asked::all(&mut store).is_empty(), "the same list");
        store.resync(LOCAL, true);
        let again = Asked::all(&mut store)
            .into_iter()
            .find(|a| a.args["sessionId"] == "old");
        again
            .expect("asked again")
            .answers(&mut store, tail("old", vec![], None));
        assert_eq!(held(&store), "old s");
    }

    #[test]
    fn a_session_drawn_above_stays_ten_minutes_after_its_chat_was_left() {
        let mut store = Store::default();
        holding(&mut store, "old", vec![], None);
        store.set_drawn(&["old".into()]);
        look(&mut store, None, 11 * MINUTE);
        store.sweep();
        assert_eq!(held(&store), "old");
        store.set_drawn(&[]);
        look(&mut store, None, 20 * MINUTE);
        store.sweep();
        assert_eq!(held(&store), "old");
        look(&mut store, None, 22 * MINUTE);
        store.sweep();
        assert_eq!(held(&store), "");
    }

    #[test]
    fn the_cap_and_a_settle_leave_one_mid_turn() {
        let mut store = Store::default();
        holding(&mut store, "busy", vec![], None);
        store.set_status("busy", SessionStatus::InProgress);
        for i in 0..8 {
            store.now = i + 1;
            holding(&mut store, &format!("s{i}"), vec![], None);
        }
        assert_eq!(held(&store), "busy s1 s2 s3 s4 s5 s6 s7");
        store.evict(Some("busy"));
        assert_eq!(held(&store), "busy s1 s2 s3 s4 s5 s6 s7");
    }

    /// `earlyEvents.test.ts`, "holds a card for any chat, and the rest only for one on its way in".
    #[test]
    fn an_event_is_held_only_for_a_transcript_on_its_way() {
        let mut store = Store::default();
        store.event("agent_event", &said("s", "a", 1));
        assert!(store.early.of("s").is_empty(), "the log has it");
        store.ensure_loaded("s", true);
        store.event("agent_event", &said("s", "b", 2));
        Asked::next(&mut store).answers(&mut store, tail("s", vec![said("s", "a", 1)], None));
        assert_eq!(ids(&store, "s"), "a b");
        store.fork("s", false);
        let fork = Asked::next(&mut store);
        let made = fork.args["forkId"].as_str().unwrap().to_string();
        store.event("agent_event", &said(&made, "c", 2));
        assert_eq!(store.early.of(&made).len(), 1);
        fork.fails(&mut store, "no");
        store.event("agent_event", &said(&made, "d", 3));
        assert_eq!(store.early.of(&made).len(), 1);
    }

    #[test]
    fn past_eight_the_least_recently_viewed_goes_and_neighbours_are_not_counted() {
        let mut store = Store::default();
        store.set_neighbours(&["n".into()]);
        Asked::next(&mut store).answers(&mut store, tail("n", vec![], None));
        for i in 0..9 {
            store.now = i;
            holding(&mut store, &format!("s{i}"), vec![], None);
        }
        assert_eq!(held(&store), "n s1 s2 s3 s4 s5 s6 s7 s8");
    }

    #[test]
    fn a_settled_transcript_goes_at_once_unless_it_is_on_screen() {
        let mut store = Store::default();
        for id in ["s", "open"] {
            holding(&mut store, id, vec![], None);
        }
        look(&mut store, Some("open"), 1);
        for id in ["s", "open"] {
            let row = session_json(id, id, "2026-01-01T00:00:00Z", json!({ "archived": true }));
            store.event("session_changed", &row);
        }
        assert_eq!(held(&store), "open");
    }

    #[test]
    fn an_evicted_transcript_from_another_machine_draws_at_once_and_asks_for_what_is_new() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        let read = Asked::next(&mut store);
        assert_eq!(read.args["lite"], true);
        read.answers(&mut store, far_tail(vec![asks("far", "a", 1)], Some(4)));
        store.now = 11 * MINUTE;
        store.sweep();
        assert_eq!(held(&store), "");
        // At once: it is still being packed, and the click takes it from there.
        store.ensure_loaded("far", true);
        let since = Asked::next(&mut store);
        assert_eq!(ids(&store, "far"), "a");
        assert_eq!((since.cmd, &since.args["after"]), ("get_session_since", &json!(["a"])));
        store.event("agent_event", &said("far", "c", 3));
        since.answers(&mut store, json!([said("far", "b", 2), said("far", "c", 3)]));
        assert_eq!(ids(&store, "far"), "a b c");
    }

    #[test]
    fn a_copy_evicted_during_its_catch_up_is_forgotten() {
        let mut store = with_box();
        store.ensure_loaded("far", true);
        Asked::next(&mut store).answers(&mut store, far_tail(vec![said("far", "a", 1)], None));
        store.refresh_held("far");
        let since = Asked::next(&mut store);
        store.now = 11 * MINUTE;
        store.sweep();
        since.answers(&mut store, json!([said("far", "b", 2)]));
        store.ensure_loaded("far", true);
        assert_eq!(
            Asked::next(&mut store).cmd,
            "get_session_by_id",
            "its middle would be missing"
        );
    }

    #[test]
    fn a_reconnect_reads_back_until_the_log_meets_what_is_held() {
        let mut store = Store::default();
        holding(&mut store, "s", vec![said("s", "a", 1)], None);
        store.event("live_state", &json!({ "queued": [] }));
        let mut asked = Asked::all(&mut store);
        let at = asked.iter().position(|a| a.cmd == "get_session_since").unwrap();
        // An older server does not know the command.
        asked.remove(at).fails(&mut store, "unknown command get_session_since");
        Asked::next(&mut store).answers(&mut store, tail("s", vec![said("s", "d", 4)], Some(30)));
        store.event("agent_event", &said("s", "e", 5));
        let read = Asked::next(&mut store);
        assert_eq!((read.cmd, read.args["before"].as_u64()), ("get_session_page", Some(30)));
        let events = vec![said("s", "a", 1), said("s", "b", 2), said("s", "c", 3)];
        read.answers(&mut store, page(events, None));
        assert_eq!(ids(&store, "s"), "a b c d e");
    }

    #[test]
    fn a_reconnect_rereads_an_open_tasks_entry_and_one_that_never_loaded() {
        let mut store = Store::default();
        look(&mut store, Some("s"), 1);
        let read = Asked::all(&mut store)
            .into_iter()
            .find(|a| a.cmd == "get_session_by_id")
            .unwrap();
        read.fails(&mut store, "lost the connection to This Mac");
        store.event("live_state", &json!({}));
        let read = Asked::all(&mut store)
            .into_iter()
            .find(|a| a.cmd == "get_session_by_id");
        read.expect("it is read now")
            .answers(&mut store, tail("s", vec![], None));
        store.event("live_state", &json!({}));
        let row = Asked::all(&mut store)
            .into_iter()
            .find(|a| a.cmd == "session_index_item")
            .unwrap();
        row.answers(
            &mut store,
            session_json("s", "Settled", "2026-01-01T00:00:00Z", json!({ "archived": true })),
        );
        assert!(store.session("s").unwrap().archived);
    }

    #[test]
    fn opening_the_same_one_twice_still_knows_the_way_back() {
        let mut store = Store::default();
        holding(&mut store, "a", vec![said("a", "a", 1)], None);
        look(&mut store, Some("a"), 1);
        store.take_effects();
        look(&mut store, Some("gone"), 2);
        store.select("gone");
        Asked::next(&mut store).answers(&mut store, Value::Null);
        assert_eq!(store.selected(), Some("a"));
    }
}
