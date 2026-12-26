//! Reads ahead the chats a reader can click on another machine, so a click
//! draws one at once and asks its server only for what is new. From there each
//! follows its chat by itself ([`crate::keep`]): a server sends every event
//! that is logged whether its chat is open or not.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dray_core::events::AgentEvent;
use dray_core::store::{SessionPage, SessionSnapshot, SessionStatus};
use serde_json::{Value, json};

use crate::keep::{Lines, Packed, Standing};
use crate::load::{Held, SINCE_IDS, parse};
use crate::servers::{LOCAL, ServerId, server_of};
use crate::{Chat, Effect, FIRST_TURNS, Store, read_ref};

/// Reads out at once, whatever they are read from: the sandboxes a server
/// started all share its one link, and so does a click.
const AT_ONCE: usize = 3;
/// How many chats are read ahead, the likeliest first.
const MOST: usize = 40;

#[derive(Default)]
pub(crate) struct Warm {
    /// The sessions being read.
    out: HashSet<String>,
    /// Not asked for again on this connection.
    failed: HashSet<String>,
    /// Copies being caught up.
    filling: HashSet<String>,
    /// Those of either the reader opened meanwhile.
    wanted: HashSet<String>,
    /// How often each server's connection has dropped or opened.
    links: HashMap<ServerId, u64>,
}

impl Warm {
    /// A session deleted.
    pub(crate) fn forget(&mut self, id: &str) {
        self.wanted.remove(id);
        self.failed.remove(id);
    }
}

impl Store {
    /// Whether a transcript is being read, for the reader or ahead of them.
    pub(crate) fn busy_reading(&self) -> bool {
        self.loads.any() || !self.warm.wanted.is_empty() || !self.warm.out.is_empty()
    }

    /// Starts reading whatever chat is not held yet.
    pub(crate) fn warm(&mut self) {
        // What the reader waits for goes first.
        if self.loads.any() || !self.warm.wanted.is_empty() {
            return;
        }
        while self.warm.out.len() < AT_ONCE && self.kept.has_room() {
            let Some((id, above)) = self.next_to_warm() else { return };
            match above {
                Some((before, turns)) => self.warm_above(&id, before, turns),
                None => self.warm_one(&id),
            }
        }
    }

    /// Every chat's newest turn, then the rest of those too long to come at once,
    /// and only then the turns above a short one.
    fn next_to_warm(&self) -> Option<(String, Option<(u64, u32)>)> {
        let there = |server: &str| server != LOCAL && self.servers.reaches(server) && self.servers.shown(server);
        let mut rows: Vec<_> = self.sessions.iter().filter(|i| there(server_of(&i.cwd))).collect();
        // One at work or just done is what a reader goes to.
        let news = |i: &&dray_core::store::SessionIndexItem| self.status(i) != SessionStatus::Idle;
        rows.sort_by(|a, b| (news(b), &b.modified).cmp(&(news(a), &a.modified)));
        let free = |id: &&String| {
            !self.chats.contains_key(*id)
                && !self.kept.expects(id)
                && !self.warm.out.contains(*id)
                && !self.warm.failed.contains(*id)
                && !self.deleted.contains(*id)
        };
        let ids: Vec<_> = rows
            .into_iter()
            .take(MOST)
            .map(|i| &i.session_id)
            .filter(free)
            .collect();
        let unread = |id: &&&String| matches!(self.kept.standing(id), Standing::Absent | Standing::Heavy);
        if let Some(id) = ids.iter().find(unread) {
            return Some((id.to_string(), None));
        }
        let unfinished = ids.iter().find_map(|id| Some((id, (self.kept.unfinished(id)?, 1))));
        let (id, above) = unfinished.or_else(|| ids.iter().find_map(|id| Some((id, self.kept.short(id)?))))?;
        Some((id.to_string(), Some(above)))
    }

    fn warm_one(&mut self, id: &str) {
        let mut args = json!({ "sessionId": id, "turns": FIRST_TURNS });
        let cwd = self.session(id).map(|i| i.cwd.clone()).unwrap_or_default();
        let server = server_of(&cwd).to_string();
        self.read_newest_as(&server, Some(&cwd), &mut args);
        self.kept.expect(id);
        self.warm.out.insert(id.into());
        let session = id.to_string();
        self.call_server(server, "get_session_by_id", args, move |store, reply| {
            store.warm.out.remove(&session);
            match reply {
                Ok(reply) if store.kept.expects(&session) => store.pack(&session, move || {
                    Some(Packed::of(parse::<Option<SessionSnapshot>>(Ok(reply)).ok()??))
                }),
                // Settled or dropped meanwhile. A reader who went to it still waits.
                Ok(_) => store.open_wanted(&session),
                Err(e) => {
                    log::debug!("could not read {session} ahead: {e}");
                    store.kept.unexpect(&session);
                    store.warm.failed.insert(session.clone());
                    store.open_wanted(&session);
                }
            }
            store.warm();
        });
    }

    /// Reads the turns above a copy's own, which would otherwise land in view.
    fn warm_above(&mut self, id: &str, before: u64, turns: u32) {
        let mut args = json!({ "sessionId": id, "before": before, "turns": turns });
        let cwd = self.session(id).map(|i| i.cwd.clone()).unwrap_or_default();
        let server = server_of(&cwd).to_string();
        self.read_as(&server, Some(&cwd), &mut args);
        self.warm.out.insert(id.into());
        let session = id.to_string();
        self.call_server(server, "get_session_page", args, move |store, reply| {
            store.ask(Effect::Aside(Box::new(move || {
                let page = parse::<SessionPage>(reply).map(|p| (Lines::of(p.events), p.older_before));
                Box::new(move |store: &mut Store| {
                    store.warm.out.remove(&session);
                    match page {
                        Ok((above, older)) if older < Some(before) => {
                            store.kept.put_above(&session, before, above, older);
                        }
                        // One that gets nowhere would be asked for again for good.
                        _ => {
                            log::debug!("could not read above {session} ahead");
                            store.warm.failed.insert(session);
                        }
                    }
                    store.warm();
                })
            })));
        });
    }

    /// Keeps `chat`, which is leaving the screen.
    pub(crate) fn keep_chat(&mut self, id: &str, chat: Chat) {
        self.kept.expect(id);
        self.pack(id, move || Packed::chat(chat));
    }

    /// Makes a copy away from the window's thread, and keeps it.
    fn pack(&mut self, id: &str, make: impl FnOnce() -> Option<Packed> + Send + 'static) {
        let id = id.to_string();
        let link = self.link(&id);
        self.ask(Effect::Aside(Box::new(move || {
            let packed = make();
            Box::new(move |store: &mut Store| {
                match packed {
                    // It lacks what was said between that connection and this one.
                    _ if store.link(&id) != link => {}
                    // Read by itself or deleted while it was made.
                    Some(packed) if !store.loaded(&id) && !store.deleted.contains(&id) => {
                        let expected = store.kept.expects(&id);
                        store.kept.keep(packed);
                        // Too large to hold, it would be read again for good.
                        if expected && store.kept.standing(&id) == Standing::Absent {
                            store.warm.failed.insert(id.clone());
                        }
                        if !store.servers.reaches(store.servers.of(&id)) {
                            store.kept.is_behind(&id);
                        }
                    }
                    _ => {
                        store.kept.unexpect(&id);
                        store.warm.failed.insert(id.clone());
                    }
                }
                store.open_wanted(&id);
                store.warm();
            })
        })));
    }

    fn link(&self, id: &str) -> u64 {
        self.warm.links.get(self.servers.of(id)).copied().unwrap_or(0)
    }

    /// Whether a copy is held of `id`'s transcript, or one is on its way.
    pub fn follows(&self, id: &str) -> bool {
        self.kept.follows(id)
    }

    /// Takes in a logged event only a copy wants, which nothing drawn moves for.
    pub fn follow(&mut self, payload: &Value) {
        if let Some(event) = read_ref("an event", payload) {
            self.keep_event(&event);
        }
    }

    /// Follows one logged event of a chat that is not open.
    pub(crate) fn keep_event(&mut self, event: &AgentEvent) {
        if self.kept.event(event) {
            self.warm();
        }
    }

    /// The connection to `server` is gone, or this is a new one.
    pub(crate) fn copies_dropped(&mut self, server: &str) {
        *self.warm.links.entry(server.into()).or_default() += 1;
        let (servers, now) = (&self.servers, self.now);
        let row = |id: &str| {
            let modified = self.session(id).map(|i| i.modified.clone());
            // A task in the background goes on logging past its turn.
            let status = match self.tasks.contains_key(id) {
                true => SessionStatus::InProgress,
                false => self.status_of(id),
            };
            (status, modified.unwrap_or_default())
        };
        let rows: HashMap<String, _> = self.kept.held().map(|id| (id.to_string(), row(id))).collect();
        let ours = |id: &str| servers.of(id) == server;
        self.kept.dropped(ours, |id| rows[id].clone(), now);
        self.warm.failed.retain(|id| !ours(id));
        self.warm.filling.retain(|id| !ours(id));
        self.warm.wanted.retain(|id| !ours(id));
    }

    /// `server` listed its sessions again: copies that missed nothing are
    /// current, and the rest are brought up or read afresh.
    pub(crate) fn copies_listed(&mut self, server: &str) {
        for id in self.kept.behind() {
            if self.servers.of(&id) != server {
                continue;
            }
            let row = self.sessions.iter().find(|i| i.session_id == id);
            match row {
                Some(row) if self.kept.missed_nothing(&id, row) => self.kept.presume(&id),
                Some(_) => self.fill(&id),
                // Settled or deleted meanwhile, and not in the way of a click.
                None => self.kept.forget(&id),
            }
        }
        self.warm();
    }

    /// Reads what a copy missed, or lets it go where reading its turns afresh
    /// costs less. Whether it is being read.
    fn fill(&mut self, id: &str) {
        if self.warm.filling.contains(id) {
            return;
        }
        let Some(after) = self.kept.fillable(id, self.now, SINCE_IDS) else {
            return self.kept.forget(id);
        };
        self.warm.filling.insert(id.into());
        let session = id.to_string();
        let args = json!({ "sessionId": id, "after": after });
        self.call(id, "get_session_since", args, move |store, reply| {
            if !store.warm.filling.remove(&session) {
                return;
            }
            match parse::<Option<Vec<AgentEvent>>>(reply) {
                Ok(Some(missed)) => store.kept.fill(&session, Lines::of(missed)),
                _ => store.kept.forget(&session),
            }
            store.open_wanted(&session);
            store.warm();
        });
    }

    /// Whether the reader waits on a read that was made ahead of them.
    pub(crate) fn takes_ahead(&self, id: &str) -> bool {
        self.warm.wanted.contains(id)
    }

    /// Opens a chat the reader went to while it was being read ahead.
    fn open_wanted(&mut self, id: &str) {
        if self.warm.wanted.remove(id) && !self.loaded(id) {
            self.load_tail(id, true, false);
        }
    }

    /// Opens the copy held of `id`. False where there is none to draw, and its
    /// newest turns are to be read. One that may lack something its server would
    /// say now is never drawn as the chat: it is brought up first, one short
    /// round trip.
    pub(crate) fn open_copy(&mut self, id: &str, touch: bool) -> bool {
        let up = self.servers.reaches(self.servers.of(id));
        if self.kept.standing(id) == Standing::Behind && up {
            self.fill(id);
            let filling = self.warm.filling.contains(id);
            if filling {
                self.warm.wanted.insert(id.into());
            }
            return filling;
        }
        // Being read or packed already: the click takes that, unless one is here.
        let here = matches!(self.kept.standing(id), Standing::Current | Standing::Heavy);
        if !here && self.kept.expects(id) && (up || !self.warm.out.contains(id)) {
            self.warm.wanted.insert(id.into());
            return true;
        }
        self.kept.unexpect(id);
        // A stopped sandbox's task has a whole copy on disk to add this one to.
        if !up && self.servers.is_cloud(self.servers.of(id)) {
            return false;
        }
        let Some((mut copy, sure)) = self.take_copy(id) else {
            return false;
        };
        if let Some(item) = self.session(id) {
            copy.index_item = item.clone();
        }
        self.touch(id, touch);
        self.upsert(copy);
        self.evict(None);
        self.catch_up(id, Some(sure), true, true);
        true
    }

    /// The copy held of `id`, no longer kept, and what of it has nothing missing
    /// in between.
    pub(crate) fn take_copy(&mut self, id: &str) -> Option<(SessionSnapshot, Arc<Held>)> {
        let doubt = self.kept.doubt(id);
        let copy = self.kept.take(id)?;
        let sure = doubt.and_then(|last| copy.events.iter().position(|e| e.id == last));
        let sure = sure.map_or(copy.events.len(), |at| at + 1);
        let held = Held::of(copy.events[..sure].iter().map(|e| e.id.as_str()));
        Some((copy, held))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event_json, ids, said, session_json};
    use crate::seen::Looking;
    use crate::servers::Remote;
    use crate::{Load, Read};

    const THEN: &str = "2026-01-01T00:00:00Z";
    const LATER: &str = "2026-01-02T00:00:00Z";

    fn remote(connected: bool, cloud: bool) -> HashMap<ServerId, Remote> {
        let remote = Remote {
            name: "box".into(),
            connected,
            cloud,
            ..Remote::default()
        };
        HashMap::from([("box".into(), remote)])
    }

    fn row(id: &str, modified: &str, status: &str) -> Value {
        let more = json!({ "cwd": "dray://box/repo", "status": status });
        session_json(id, id, modified, more)
    }

    fn tail(id: &str, events: Vec<Value>) -> Value {
        let mut tail = row(id, THEN, "idle");
        (tail["events"], tail["olderBefore"]) = (events.into(), 9.into());
        tail
    }

    /// Everything asked for, what was to be done aside done.
    fn asked(store: &mut Store) -> Vec<(String, Asked)> {
        let mut out = Vec::new();
        loop {
            let effects = store.take_effects();
            if effects.is_empty() {
                return out;
            }
            for effect in effects {
                match effect {
                    Effect::Aside(work) => work()(store),
                    Effect::Call { cmd, args, land, .. } => {
                        let name = format!("{cmd} {}", args["sessionId"].as_str().unwrap_or_default());
                        out.push((name, Asked::made(cmd, args, land)));
                    }
                    _ => {}
                }
            }
        }
    }

    fn names(asked: &[(String, Asked)]) -> Vec<&str> {
        asked.iter().map(|(name, _)| name.as_str()).collect()
    }

    /// The one call `name` names, out of all that were made.
    fn one(store: &mut Store, name: &str) -> Asked {
        let all = asked(store);
        let told = names(&all).join(", ");
        let found = all.into_iter().find(|(n, _)| n == name);
        found.unwrap_or_else(|| panic!("no {name} in {told}")).1
    }

    fn land(store: &mut Store, read: Asked, answer: Value) {
        read.answers(store, answer);
    }

    fn list(store: &mut Store, rows: Value) {
        store.read_from("box", Read::Sessions);
        let all = asked(store);
        let list = all
            .into_iter()
            .rfind(|(n, _)| n.starts_with("list_session_index_items"));
        list.unwrap().1.answers(store, rows);
    }

    fn look(store: &mut Store, id: Option<&str>) {
        let at = Looking {
            session: id.map(str::to_string),
            ..Looking::default()
        };
        store.look(at, store.now + 1);
    }

    /// `box`, connected, with one session read ahead.
    fn ready(status: &str) -> Store {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        store.now = 1000;
        list(&mut store, json!([row("a", THEN, status)]));
        let read = one(&mut store, "get_session_by_id a");
        assert_eq!(read.args["lite"], true);
        land(&mut store, read, tail("a", vec![said("a", "e1", 1)]));
        let above = one(&mut store, "get_session_page a");
        land(&mut store, above, json!({ "events": [], "olderBefore": null }));
        asked(&mut store);
        assert_eq!(store.kept.standing("a"), Standing::Current);
        store
    }

    fn drop_and_return(store: &mut Store, status: &str, modified: &str) {
        store.set_remotes(remote(false, false));
        store.set_remotes(remote(true, false));
        store.event_from("box", "live_state", &json!({ "queued": [] }));
        list(store, json!([row("a", modified, status)]));
    }

    #[test]
    fn a_click_draws_what_was_read_ahead_and_asks_only_for_what_is_new() {
        let mut store = ready("idle");
        store.follow(&said("a", "e2", 2));
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e1 e2", "in the click itself");
        assert!(store.chats["a"].lite);
        assert_eq!(store.chats["a"].older_before, None);
        let calls = asked(&mut store);
        let reads = names(&calls);
        assert!(reads.contains(&"get_session_since a") && !reads.contains(&"get_session_by_id a"));
    }

    #[test]
    fn the_likeliest_are_read_first_and_a_few_at_once() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        let rows = json!([
            row("old", THEN, "idle"),
            row("new", LATER, "idle"),
            row("busy", THEN, "in_progress"),
            row("last", "2025-01-01T00:00:00Z", "idle"),
        ]);
        list(&mut store, rows);
        let mut out = asked(&mut store);
        let reads = |out: &[(String, Asked)]| -> Vec<String> {
            let names = names(out).into_iter();
            names
                .filter_map(|n| n.strip_prefix("get_session_by_id "))
                .map(str::to_string)
                .collect()
        };
        assert_eq!(reads(&out), ["busy", "new", "old"]);
        let at = out.iter().position(|(n, _)| n == "get_session_by_id new").unwrap();
        land(&mut store, out.remove(at).1, tail("new", vec![]));
        assert_eq!(reads(&asked(&mut store)), ["last"]);
    }

    #[test]
    fn a_short_copy_is_given_the_turns_above_once_every_chat_has_its_newest() {
        let asks = |id: &str, seq: u64| event_json("a", id, seq, json!({ "type": "user_message", "text": id }));
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", LATER, "idle"), row("b", THEN, "idle")]));
        let mut out = asked(&mut store);
        let mut take = |store: &mut Store, name: &str| {
            out.extend(asked(store));
            let at = out.iter().position(|(n, _)| n == name);
            at.map(|at| out.remove(at).1)
        };
        let (a, b) = (
            take(&mut store, "get_session_by_id a"),
            take(&mut store, "get_session_by_id b"),
        );
        a.unwrap().answers(&mut store, tail("a", vec![asks("p3", 3)]));
        b.unwrap().fails(&mut store, "no");
        let page = take(&mut store, "get_session_page a").expect("one turn does not fill a pane");
        assert_eq!(
            (&page.args["before"], &page.args["turns"], &page.args["lite"]),
            (&json!(9), &json!(2), &json!(true))
        );
        store.follow(&said("a", "e4", 4));
        page.answers(
            &mut store,
            json!({ "events": [asks("p1", 1), asks("p2", 2)], "olderBefore": null }),
        );
        assert!(take(&mut store, "get_session_page a").is_none(), "that was all of it");
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "p1 p2 p3 e4");
        assert_eq!(store.chats["a"].older_before, None);
    }

    #[test]
    fn a_turn_too_long_to_come_at_once_is_finished_before_older_ones_are_read() {
        let asks = |id: &str| event_json("a", id, 1, json!({ "type": "user_message", "text": id }));
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", LATER, "idle"), row("b", THEN, "idle")]));
        let mut out = asked(&mut store);
        let mut take = |store: &mut Store, name: &str| {
            out.extend(asked(store));
            let at = out.iter().position(|(n, _)| n == name)?;
            Some(out.remove(at).1)
        };
        let a = take(&mut store, "get_session_by_id a").unwrap();
        let b = take(&mut store, "get_session_by_id b").unwrap();
        b.answers(&mut store, tail("b", vec![said("b", "e2", 2)]));
        // A prompt sent since does not make the turn it began inside whole.
        store.follow(&event_json(
            "b",
            "p3",
            3,
            json!({ "type": "user_message", "text": "p3" }),
        ));
        let rest = take(&mut store, "get_session_page b").unwrap();
        assert_eq!((&rest.args["before"], &rest.args["turns"]), (&json!(9), &json!(1)));
        a.answers(&mut store, tail("a", vec![asks("p1")]));
        take(&mut store, "get_session_page a").expect("the only one short of turns that is not out");
        rest.answers(&mut store, json!({ "events": [asks("p1")], "olderBefore": 4 }));
        let above = take(&mut store, "get_session_page b").unwrap();
        assert_eq!((&above.args["before"], &above.args["turns"]), (&json!(4), &json!(1)));
        assert_eq!(store.kept.unfinished("b"), None);
    }

    #[test]
    fn a_click_takes_the_read_that_is_out() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        let read = one(&mut store, "get_session_by_id a");
        look(&mut store, Some("a"));
        let calls = asked(&mut store);
        assert!(!names(&calls).contains(&"get_session_by_id a"));
        store.event_from("box", "agent_event", &said("a", "e2", 2));
        land(&mut store, read, tail("a", vec![said("a", "e1", 1)]));
        asked(&mut store);
        assert_eq!(ids(&store, "a"), "e1 e2");

        look(&mut store, None);
        list(&mut store, json!([row("b", THEN, "idle")]));
        let read = one(&mut store, "get_session_by_id b");
        look(&mut store, Some("b"));
        read.fails(&mut store, "no");
        one(&mut store, "get_session_by_id b");
    }

    #[test]
    fn nothing_is_read_ahead_of_what_the_reader_waits_for() {
        let mut store = ready("idle");
        store.ensure_loaded("elsewhere", true);
        store.servers.note("elsewhere", "box");
        list(&mut store, json!([row("a", THEN, "idle"), row("b", THEN, "idle")]));
        assert!(!names(&asked(&mut store)).contains(&"get_session_by_id b"));
    }

    #[test]
    fn this_mac_is_not_read_ahead_nor_a_server_out_of_reach() {
        let mut store = Store::default();
        store.land_sessions(json!([session_json("s", "s", THEN, json!({}))]));
        assert!(asked(&mut store).is_empty());
        store.set_remotes(remote(false, false));
        store.warm();
        assert!(asked(&mut store).is_empty());
    }

    #[test]
    fn one_read_that_failed_is_left_until_the_next_connection() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        one(&mut store, "get_session_by_id a").fails(&mut store, "no");
        store.warm();
        assert!(asked(&mut store).is_empty());
        drop_and_return(&mut store, "idle", THEN);
        one(&mut store, "get_session_by_id a");
    }

    #[test]
    fn a_reconnect_that_missed_nothing_reads_nothing() {
        let mut store = ready("idle");
        drop_and_return(&mut store, "idle", THEN);
        assert_eq!(store.kept.standing("a"), Standing::Current);
        let calls = asked(&mut store);
        assert!(!names(&calls).iter().any(|n| n.starts_with("get_session")));
    }

    #[test]
    fn one_that_moved_while_the_link_was_down_is_never_drawn_as_it_was() {
        let mut store = ready("idle");
        store.set_remotes(remote(false, false));
        store.set_remotes(remote(true, false));
        store.event_from("box", "live_state", &json!({ "queued": [] }));
        asked(&mut store);
        look(&mut store, Some("a"));
        assert_eq!(store.chats["a"].load, Load::Loading);
        let read = one(&mut store, "get_session_by_id a");
        let events = vec![said("a", "e1", 1), said("a", "e2", 2)];
        land(&mut store, read, tail("a", events));
        assert_eq!(ids(&store, "a"), "e1 e2");
    }

    fn long(id: &str) -> Value {
        noise(id, 7, 12000)
    }

    /// One event no deflate makes smaller than a megabyte.
    fn huge(id: &str, seed: u64) -> Value {
        noise(id, seed + 7, 130_000)
    }

    fn noise(id: &str, seed: u64, words: usize) -> Value {
        let mut state = seed;
        let mut noise = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            format!("{state:016x}")
        };
        let text: String = (0..words).map(|_| noise()).collect();
        event_json("a", id, 1, json!({ "type": "assistant_text", "text": text }))
    }

    #[test]
    fn a_long_turn_is_caught_up_by_what_it_missed_and_opens_with_it() {
        let mut store = ready("in_progress");
        store.follow(&long("e2"));
        drop_and_return(&mut store, "in_progress", THEN);
        let since = one(&mut store, "get_session_since a");
        assert_eq!(since.args["after"], json!(["e1", "e2"]));
        store.follow(&said("a", "e4", 4));
        look(&mut store, Some("a"));
        assert_eq!(store.chats["a"].load, Load::Loading, "it says nothing old");
        let calls = asked(&mut store);
        assert!(!names(&calls).contains(&"get_session_by_id a"));
        land(&mut store, since, json!([said("a", "e3", 3)]));
        assert_eq!(ids(&store, "a"), "e1 e2 e3 e4");
    }

    #[test]
    fn a_stopped_machines_chat_is_drawn_as_it_was_last_heard() {
        let mut store = ready("idle");
        store.set_remotes(remote(false, false));
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e1");
    }

    #[test]
    fn a_long_turns_end_makes_room_as_the_next_begins() {
        let mut store = ready("idle");
        store.follow(&long("e2"));
        assert!(asked(&mut store).is_empty());
        let prompt = json!({ "type": "user_message", "text": "next" });
        store.event_from("box", "agent_event", &event_json("a", "e3", 3, prompt));
        let read = one(&mut store, "get_session_by_id a");
        store.follow(&said("a", "e4", 4));
        land(&mut store, read, tail("a", vec![said("a", "e3", 3)]));
        asked(&mut store);
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e3 e4");
    }

    #[test]
    fn a_click_on_a_sandboxs_chat_never_waits_for_all_of_it() {
        let mut store = ready("idle");
        store.set_remotes(remote(true, true));
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e1");
        let all = asked(&mut store);
        assert!(!names(&all).contains(&"get_session_by_id a"), "only for what is new");
        store.servers.note("c", "box");
        store.ensure_loaded("c", true);
        assert_eq!(one(&mut store, "get_session_by_id c").args["lite"], true);
    }

    #[test]
    fn a_few_are_read_at_once_over_every_machine_together() {
        let mut store = Store::default();
        let mut remotes = remote(true, true);
        remotes.insert("two".into(), remotes["box"].clone());
        store.set_remotes(remotes);
        let rows = |on: &str| -> Vec<Value> {
            let row = |n| {
                let id = format!("{on}{n}");
                session_json(&id, &id, THEN, json!({ "cwd": format!("dray://{on}/repo") }))
            };
            (0..3).map(row).collect()
        };
        list(&mut store, rows("box").into());
        store.read_from("two", Read::Sessions);
        let all = asked(&mut store);
        let (list, _) = all
            .into_iter()
            .partition::<Vec<_>, _>(|(n, _)| n.starts_with("list_session"));
        list.into_iter()
            .next_back()
            .unwrap()
            .1
            .answers(&mut store, rows("two").into());
        asked(&mut store);
        assert_eq!(store.warm.out.len(), AT_ONCE);
    }

    #[test]
    fn a_hover_then_a_click_on_a_sandboxs_chat_saves_it_whole() {
        let mut store = ready("idle");
        store.set_remotes(remote(true, true));
        assert!(
            store.hover("a").is_none(),
            "drawn from its copy, with no read to cancel"
        );
        look(&mut store, Some("a"));
        let calls = asked(&mut store);
        assert!(!names(&calls).contains(&"get_session_by_id a"));
        for (name, call) in calls {
            if name == "get_session_since a" {
                call.answers(&mut store, json!([]));
            }
        }
        assert!(store.cloud.keeping(|id| id == "a"));
    }

    #[test]
    fn a_read_that_fails_leaves_the_chat_that_is_drawn() {
        let mut store = ready("idle");
        look(&mut store, Some("a"));
        store.land_transcript("a", Err("lost the connection to box".into()));
        assert_eq!(
            (ids(&store, "a").as_str(), &store.chats["a"].load),
            ("e1", &Load::Ready)
        );
    }

    #[test]
    fn a_doubt_outlasts_a_look_while_the_machine_is_stopped() {
        for cloud in [false, true] {
            let mut store = ready("idle");
            drop_and_return(&mut store, "idle", THEN);
            store.follow(&said("a", "e3", 3));
            store.set_remotes(remote(false, cloud));
            look(&mut store, Some("a"));
            for (name, call) in asked(&mut store) {
                match name.as_str() {
                    "cloud_transcript a" => call.answers(&mut store, Value::Null),
                    "get_session_since a" => call.fails(&mut store, "gone"),
                    _ => {}
                }
            }
            for (_, call) in asked(&mut store) {
                call.fails(&mut store, "gone");
            }
            assert_eq!(ids(&store, "a"), "e1 e3");
            store.set_remotes(remote(true, cloud));
            store.event_from("box", "live_state", &json!({ "queued": [] }));
            let since = one(&mut store, "get_session_since a");
            assert_eq!(since.args["after"], json!(["e1"]), "cloud: {cloud}");
        }
    }

    #[test]
    fn one_too_large_to_hold_is_read_once() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        let read = one(&mut store, "get_session_by_id a");
        let huge = (0..12).map(|n| huge(&format!("e{n}"), n)).collect();
        land(&mut store, read, tail("a", huge));
        assert!(!names(&asked(&mut store)).contains(&"get_session_by_id a"));
        assert_eq!(store.kept.standing("a"), Standing::Absent);
    }

    #[test]
    fn a_click_asks_from_before_a_drop_that_seemed_to_miss_nothing() {
        let mut store = ready("idle");
        drop_and_return(&mut store, "idle", THEN);
        store.follow(&said("a", "e3", 3));
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e1 e3");
        let since = one(&mut store, "get_session_since a");
        assert_eq!(since.args["after"], json!(["e1"]));
        land(&mut store, since, json!([said("a", "e2", 2), said("a", "e3", 3)]));
        assert_eq!(ids(&store, "a"), "e1 e2 e3");
    }

    #[test]
    fn one_with_work_in_the_background_is_read_again_after_a_drop() {
        let mut store = ready("idle");
        let task = json!({ "taskId": "t", "taskType": "local_agent", "description": "look" });
        let tasks = json!({ "type": "background_tasks_changed", "tasks": [task] });
        store.event_from("box", "agent_event", &event_json("a", "t1", 2, tasks));
        assert!(store.tasks.contains_key("a"));
        drop_and_return(&mut store, "idle", THEN);
        one(&mut store, "get_session_by_id a");
    }

    #[test]
    fn one_put_away_as_it_is_read_still_opens() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        let read = one(&mut store, "get_session_by_id a");
        look(&mut store, Some("a"));
        store.evict(Some("a"));
        land(&mut store, read, tail("a", vec![said("a", "e1", 1)]));
        let read = one(&mut store, "get_session_by_id a");
        land(&mut store, read, tail("a", vec![said("a", "e1", 1)]));
        assert_eq!(ids(&store, "a"), "e1");
        assert!(store.warm.wanted.is_empty());
    }

    #[test]
    fn one_deleted_as_the_reader_waits_holds_up_no_other() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        let read = one(&mut store, "get_session_by_id a");
        look(&mut store, Some("a"));
        store.event("session_deleted", &json!({ "sessionId": "a" }));
        read.fails(&mut store, "no");
        list(&mut store, json!([row("b", THEN, "idle")]));
        one(&mut store, "get_session_by_id b");
    }

    #[test]
    fn a_click_draws_the_copy_that_is_being_read_again() {
        let mut store = ready("idle");
        store.follow(&long("e2"));
        let prompt = json!({ "type": "user_message", "text": "next" });
        store.event_from("box", "agent_event", &event_json("a", "e3", 3, prompt));
        let read = one(&mut store, "get_session_by_id a");
        look(&mut store, Some("a"));
        assert_eq!(ids(&store, "a"), "e1 e2 e3");
        land(&mut store, read, tail("a", vec![said("a", "e3", 3)]));
        assert_eq!(ids(&store, "a"), "e1 e2 e3");
    }

    #[test]
    fn what_was_packed_over_a_drop_is_not_taken_as_current() {
        let mut store = Store::default();
        store.set_remotes(remote(true, false));
        list(&mut store, json!([row("a", THEN, "idle")]));
        one(&mut store, "get_session_by_id a").answers(&mut store, tail("a", vec![said("a", "e1", 1)]));
        let packing = store.take_effects().into_iter().find_map(|e| match e {
            Effect::Aside(work) => Some(work),
            _ => None,
        });
        drop_and_return(&mut store, "idle", LATER);
        packing.unwrap()()(&mut store);
        assert_eq!(store.kept.standing("a"), Standing::Absent);
    }

    #[test]
    fn a_machine_taken_off_the_list_takes_its_copies() {
        let mut store = ready("idle");
        store.set_remotes(HashMap::new());
        assert_eq!(store.kept.standing("a"), Standing::Absent);
    }
}
