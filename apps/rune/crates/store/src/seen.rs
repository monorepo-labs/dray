//! What the reader is looking at, what they have read, and telling them about
//! the rest.

use std::collections::HashSet;

use dray_core::projects::Project;
use dray_core::store::{SessionIndexItem, SessionStatus};
use serde_json::{Value, json};

use crate::effect::{Announcement, Channel, Dismissed, Effect, Kind};
use crate::{Store, place};

/// An alert lost to a slow link is worse than one the reader's phone also shows.
const ELSEWHERE_MS: u64 = 1500;

/// What is on screen, as the app has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looking {
    /// The open task, or `None` on any other page.
    pub session: Option<String>,
    /// Another window is in front.
    pub away: bool,
}

#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) away: bool,
    /// The panes beside the open task.
    panes: HashSet<String>,
    /// Tasks the crew column draws a card for, their transcripts unread.
    crew: HashSet<String>,
    /// Marked unread by hand, so coming back to the window leaves it.
    kept_unread: Option<String>,
    questions: u64,
    /// Alerts waiting to hear whether another client shows the chat.
    asked_elsewhere: HashSet<u64>,
}

impl Store {
    /// Tells the store what is on screen and what time it is, before anything
    /// is changed. A page left behind is a move, and so is the window's focus.
    pub fn look(&mut self, at: Looking, now: i64) {
        self.now = now;
        if at.session != self.selected {
            match &at.session {
                Some(id) => self.select(id),
                None => self.new_task(),
            }
        }
        if at.away != self.seen.away {
            self.seen.away = at.away;
            if !at.away {
                self.came_back();
            }
        }
    }

    /// The task that is open.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Every session on screen, the open one first.
    pub(crate) fn shown(&self) -> Vec<String> {
        self.selected.iter().chain(&self.seen.panes).cloned().collect()
    }

    pub(crate) fn on_screen(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id) || self.seen.panes.contains(id)
    }

    /// The panes a split view has beside the open task. One arriving gets what
    /// selecting it gets, and one leaving starts its idle clock.
    pub fn set_panes(&mut self, ids: &[String]) {
        let next: HashSet<String> = ids.iter().cloned().collect();
        let prev = std::mem::replace(&mut self.seen.panes, next.clone());
        for id in prev.symmetric_difference(&next) {
            self.loads.viewed.insert(id.clone(), self.now);
        }
        for id in next.difference(&prev) {
            if !self.seen.away {
                self.unread_working.remove(id);
                self.read_if_done(id);
            }
            if self.selected.as_deref() != Some(id) {
                self.refresh_held(id);
            }
        }
    }

    /// The tasks the crew column draws. Not on screen in the sense above: a
    /// card there is seen, the transcript behind it is not.
    pub fn set_crew(&mut self, ids: &[String]) {
        self.seen.crew = ids.iter().cloned().collect();
    }

    /// Opening a task answers what was said about it.
    pub(crate) fn opened(&mut self, id: &str) {
        self.dismiss(id, Dismissed::ByOpening);
        self.seen.kept_unread = None;
        self.unread_working.remove(id);
        self.read_if_done(id);
    }

    fn read_if_done(&mut self, id: &str) {
        if self.status_of(id) == SessionStatus::Completed {
            self.mark_read(id, false);
        }
    }

    /// Reading takes looking, which a window behind another rules out, so a turn
    /// that ended meanwhile is read now.
    fn came_back(&mut self) {
        for id in self.shown() {
            if self.seen.kept_unread.as_ref() != Some(&id) {
                self.read_if_done(&id);
            }
        }
    }

    /// `ending` is a turn's own end, read as it lands. Any other caller may be
    /// a moment behind, so a turn started since keeps running.
    pub(crate) fn mark_read(&mut self, id: &str, ending: bool) {
        if ending || self.statuses.get(id) != Some(&SessionStatus::InProgress) {
            self.set_status(id, SessionStatus::Idle);
        }
        self.unread_working.remove(id);
        self.dismiss(id, Dismissed::ByOpening);
        // Lost, it costs one stale mark after a restart.
        self.call(
            id,
            "mark_session_read",
            json!({ "sessionId": id, "read": true }),
            |_, _| {},
        );
    }

    /// The reader asked for the mark back, from the row's menu.
    pub fn mark_unread(&mut self, id: &str) {
        self.seen.kept_unread = Some(id.into());
        self.set_status(id, SessionStatus::Completed);
        self.call(
            id,
            "mark_session_read",
            json!({ "sessionId": id, "read": false }),
            |_, _| {},
        );
    }

    /// The live word on a session's turn: the server's, or a send's own guess.
    pub(crate) fn set_status(&mut self, id: &str, status: SessionStatus) {
        self.statuses.insert(id.into(), status);
        self.sync_wait(id);
        self.list_version += 1;
    }

    pub(crate) fn dismiss(&mut self, id: &str, kinds: Dismissed) {
        self.ask(Effect::Dismiss {
            session: id.into(),
            kinds,
        });
    }

    /// The server says a turn started or ended.
    pub(crate) fn status_said(&mut self, id: &str, status: SessionStatus, modified: Option<&str>) {
        // Its child dying is the last thing a deleted session says.
        if self.deleted.contains(id) {
            return;
        }
        self.server_statuses.insert(id.into(), status);
        if let Some(modified) = modified {
            self.patch(id, |i| i.modified = modified.into());
        }
        let was = self.status_of(id);
        if status != SessionStatus::InProgress {
            self.working.remove(id);
            // The agent waits on nothing now, unless a background task's
            // subagent is the one asking.
            if self.tasks.get(id).is_none_or(Vec::is_empty) {
                self.drop_asks(id);
            }
            if let Some(chat) = self.chats.get_mut(id) {
                chat.stopped();
            }
        }
        // Finished in front of the reader, it is read the moment it is.
        if status == SessionStatus::Completed && self.announce(id, Kind::Completed, "Done") {
            self.mark_read(id, true);
            return self.keep_cloud(id);
        }
        if status == SessionStatus::InProgress && was == SessionStatus::Completed {
            self.unread_working.insert(id.into());
        }
        self.set_status(id, status);
        self.keep_cloud(id);
    }

    /// A session wherever it can be named: the list, else the open transcript.
    fn announced(&self, id: &str) -> Option<&SessionIndexItem> {
        self.session(id)
    }

    /// A hidden task's end is its parent's to tell.
    fn left_to_parent(&self, id: &str, kind: Kind) -> bool {
        kind == Kind::Completed && self.announced(id).is_some_and(|i| i.hidden)
    }

    /// Whether a session may be named right now. One in another space keeps
    /// running, but naming it over a shared screen is what spaces are there to stop.
    pub fn may_announce(&self, id: &str, kind: Kind) -> bool {
        if self.left_to_parent(id, kind) {
            return false;
        }
        let Some(space) = &self.space else { return true };
        self.announced(id)
            .is_some_and(|i| self.in_space(&i.project_path, space))
    }

    /// Tells the reader on the one channel they will notice: nothing for what
    /// they are looking at, a sound and a card from elsewhere in the window, the
    /// desktop when another app is in front. Whether they were already looking.
    pub(crate) fn announce(&mut self, id: &str, kind: Kind, label: &'static str) -> bool {
        // A hidden task's finish is read rather than withheld: unread, it would
        // hold the dock's count up with no row to clear it from.
        if !self.may_announce(id, kind) {
            return self.left_to_parent(id, kind);
        }
        let title = self.announced(id).map(|i| i.title.clone()).unwrap_or_default();
        let say = |channel| Announcement {
            session: id.into(),
            kind,
            label,
            title: title.clone(),
            channel,
        };
        if self.seen.away {
            self.unless_seen_elsewhere(say(Channel::Away));
            return false;
        }
        if self.on_screen(id) {
            return true;
        }
        self.unless_seen_elsewhere(say(Channel::Sound));
        // A crew row opens itself for a card, so the card is in front of them.
        if kind == Kind::Asking && self.seen.crew.contains(id) {
            return true;
        }
        self.ask(Effect::Announce(say(Channel::Card)));
        false
    }

    /// Holds an alert for a chat another client has on screen, the reader's
    /// phone say. Anything but a quick yes is no.
    fn unless_seen_elsewhere(&mut self, say: Announcement) {
        self.seen.questions += 1;
        let question = self.seen.questions;
        self.seen.asked_elsewhere.insert(question);
        let (id, late) = (say.session.clone(), say.clone());
        let args = json!({ "sessionId": id });
        self.call(&id, "viewed_elsewhere", args, move |store, held| {
            if store.seen.asked_elsewhere.remove(&question) && held != Ok(Value::Bool(true)) {
                store.ask(Effect::Announce(say));
            }
        });
        self.later(ELSEWHERE_MS, move |store| {
            if store.seen.asked_elsewhere.remove(&question) {
                store.ask(Effect::Announce(late));
            }
        });
    }

    /// Whether a task in `project` shows in `space`. One with no project shows
    /// in every space, and one on a machine still to be given its project where
    /// that project's checkouts do.
    fn in_space(&self, project: &str, space: &str) -> bool {
        let of = |p: &&Project| {
            let remote = place::attach_remote(project);
            p.path == project || remote.is_some() && p.remote.as_deref() == remote
        };
        let mut checkouts = self.projects.iter().filter(of);
        place::is_scratch(project) || checkouts.any(|p| self.space_of(p) == Some(space))
    }

    /// A space is filed per checkout, so a copy attached after the filing has
    /// none and takes the project's.
    fn space_of<'a>(&'a self, project: &'a Project) -> Option<&'a str> {
        fn key(p: &Project) -> &str {
            p.remote.as_deref().unwrap_or(&p.path)
        }
        fn own(p: &Project) -> Option<&str> {
            p.space.as_deref().filter(|s| !s.is_empty())
        }
        let kin = self.projects.iter().filter(|p| key(p) == key(project));
        own(project).or_else(|| kin.filter_map(own).next())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event_json, session_json};
    use crate::servers::LOCAL;

    const AT: &str = "2026-01-01T00:00:00Z";

    fn store() -> Store {
        let mut store = Store::default();
        let running = json!({ "status": "in_progress" });
        store.land_sessions(json!([
            session_json("s", "Open", AT, running.clone()),
            session_json("t", "Other", AT, running.clone()),
            session_json(
                "kid",
                "Hidden",
                AT,
                json!({ "status": "in_progress", "hidden": true, "projectPath": "/x" })
            ),
        ]));
        look(&mut store, Some("s"), false);
        store.take_effects();
        store
    }

    fn look(store: &mut Store, session: Option<&str>, away: bool) {
        let session = session.map(str::to_string);
        store.look(Looking { session, away }, 1);
    }

    fn ends(store: &mut Store, id: &str) {
        let done = json!({ "sessionId": id, "status": "completed", "modified": "2026-01-02T00:00:00Z" });
        store.event("session_status", &done);
    }

    fn asks(store: &mut Store, id: &str, request: &str) {
        let ask = json!({ "type": "questions_asked", "requestId": request, "toolUseId": "u", "questions": [] });
        store.event("agent_event", &event_json(id, request, 0, ask));
    }

    /// What is told, on which channel, once every question about another client is a no.
    fn told(store: &mut Store) -> Vec<(Channel, String)> {
        let mut told = Vec::new();
        let mut effects = store.take_effects();
        while !effects.is_empty() {
            for effect in std::mem::take(&mut effects) {
                match effect {
                    Effect::Announce(say) => told.push((say.channel, format!("{} {}", say.session, say.label))),
                    Effect::Call {
                        cmd: "viewed_elsewhere",
                        land,
                        ..
                    } => land(store, Ok(false.into())),
                    _ => {}
                }
            }
            effects = store.take_effects();
        }
        told
    }

    #[test]
    fn a_turn_ending_in_front_of_the_reader_is_read_as_it_lands() {
        let mut store = store();
        ends(&mut store, "s");
        assert_eq!(store.status_of("s"), SessionStatus::Idle);
        assert_eq!(store.session("s").unwrap().modified, "2026-01-02T00:00:00Z");
        let asked = Asked::next(&mut store);
        assert_eq!((asked.cmd, &asked.args["read"]), ("mark_session_read", &json!(true)));
    }

    #[test]
    fn a_window_in_the_background_reads_nothing_until_it_is_back() {
        let mut store = store();
        look(&mut store, Some("s"), true);
        ends(&mut store, "s");
        assert_eq!(store.status_of("s"), SessionStatus::Completed);
        assert_eq!(told(&mut store), [(Channel::Away, "s Done".into())]);
        look(&mut store, Some("s"), false);
        assert_eq!(store.status_of("s"), SessionStatus::Idle);
        assert_eq!(Asked::next(&mut store).cmd, "mark_session_read");
    }

    #[test]
    fn a_mark_put_back_by_hand_outlives_the_window_and_not_an_opening() {
        let mut store = store();
        ends(&mut store, "s");
        store.mark_unread("s");
        look(&mut store, Some("s"), true);
        look(&mut store, Some("s"), false);
        assert_eq!(store.status_of("s"), SessionStatus::Completed);
        look(&mut store, None, false);
        look(&mut store, Some("s"), false);
        assert_eq!(store.status_of("s"), SessionStatus::Idle);
    }

    #[test]
    fn elsewhere_in_the_window_it_is_a_sound_and_a_card() {
        let mut store = store();
        ends(&mut store, "t");
        let both = |what: &str| [(Channel::Card, what.to_string()), (Channel::Sound, what.to_string())];
        assert_eq!(told(&mut store), both("t Done"));
        assert_eq!(store.status_of("t"), SessionStatus::Completed);
        asks(&mut store, "t", "r1");
        assert_eq!(told(&mut store), both("t Needs an answer"));
        store.set_crew(&["t".into()]);
        asks(&mut store, "t", "r2");
        assert_eq!(
            told(&mut store),
            [(Channel::Sound, "t Needs an answer".into())],
            "its row opens itself"
        );
        asks(&mut store, "s", "r3");
        assert_eq!(told(&mut store), [], "the card is on screen");
    }

    #[test]
    fn a_chat_open_on_the_phone_is_read_there_and_a_slow_answer_is_no() {
        let mut store = store();
        look(&mut store, Some("s"), true);
        ends(&mut store, "s");
        let asked = Asked::all(&mut store)
            .into_iter()
            .find(|a| a.cmd == "viewed_elsewhere")
            .unwrap();
        asked.answers(&mut store, true.into());
        assert_eq!(told(&mut store), []);
        look(&mut store, Some("t"), true);
        ends(&mut store, "s");
        let effects = store.take_effects();
        let mut late = None;
        for effect in effects {
            match effect {
                Effect::Later(_, tick) => tick(&mut store),
                Effect::Call {
                    cmd: "viewed_elsewhere",
                    land,
                    ..
                } => late = Some(land),
                _ => {}
            }
        }
        late.unwrap()(&mut store, Ok(false.into()));
        assert_eq!(told(&mut store).len(), 1, "told once, at the wait's end");
    }

    #[test]
    fn a_hidden_tasks_end_is_its_parents_to_tell_and_is_read() {
        let mut store = store();
        ends(&mut store, "kid");
        assert_eq!(store.status_of("kid"), SessionStatus::Idle);
        assert_eq!(told(&mut store), []);
        asks(&mut store, "kid", "r");
        assert_eq!(told(&mut store).len(), 2, "a card is not");
    }

    #[test]
    fn a_task_in_another_space_is_not_named() {
        let mut store = store();
        let project = |path: &str, space: Value, remote: Value| json!({ "path": path, "name": path, "space": space, "remote": remote, "lastSelected": "" });
        store.land_projects(json!([
            project("/repo", json!("work"), json!("github.com/a/b")),
            project("dray://box/repo", Value::Null, json!("github.com/a/b")),
            project("/x", Value::Null, Value::Null),
        ]));
        store.space = Some("home".into());
        assert!(!store.may_announce("t", Kind::Completed));
        store.space = Some("work".into());
        assert!(store.may_announce("t", Kind::Completed));
        assert!(!store.may_announce("kid", Kind::Asking));
        assert!(!store.may_announce("nobody", Kind::Asking));
        assert!(store.in_space("dray://box/:attach/github.com/a/b", "work"));
        assert!(
            store.in_space("dray://box/repo", "work"),
            "a copy filed nowhere takes the project's"
        );
        assert!(
            store.in_space("/h/scratch/2026-01-02-fix-0a1b2c", "home"),
            "no project is in every space"
        );
    }

    #[test]
    fn the_docks_count_is_the_rows_marked() {
        let mut store = store();
        assert_eq!(store.attention(), 0);
        ends(&mut store, "t");
        assert_eq!(store.attention(), 1);
        asks(&mut store, "t", "r");
        assert_eq!(store.attention(), 1, "once, unread and waiting both");
        asks(&mut store, "s", "r2");
        assert_eq!(store.attention(), 2);
        store.set_status("settled", SessionStatus::Completed);
        assert_eq!(store.attention(), 3, "unread is unread off the list too");

        let mut fresh = Store::default();
        fresh.land_sessions(json!([
            session_json("a", "a", AT, json!({ "status": "completed" })),
            session_json("b", "b", AT, Value::Null),
        ]));
        assert_eq!(fresh.attention(), 1, "it survived the last run");
        fresh.set_status("a", SessionStatus::Idle);
        assert_eq!(fresh.attention(), 0);
    }

    #[test]
    fn a_card_closes_on_its_own_decision_and_no_other() {
        let mut store = store();
        for request in ["a", "b", "b"] {
            asks(&mut store, "s", request);
        }
        let open = |store: &Store| -> Vec<String> {
            store
                .asks_of("s")
                .filter_map(crate::request_of)
                .map(str::to_string)
                .collect()
        };
        assert_eq!(open(&store), ["a", "b"]);
        let decided = json!({
            "type": "permission_decided", "requestId": "a", "toolUseId": "u", "behavior": "allow", "label": "Allow"
        });
        store.event("agent_event", &event_json("s", "3", 0, decided));
        assert_eq!(open(&store), ["b"]);
        assert!(store.asking("s"));
        ends(&mut store, "s");
        assert!(!store.asking("s"), "nothing is left to answer");
    }

    fn tasks(store: &mut Store, of: Value) {
        store.event(
            "agent_event",
            &event_json("s", "", 0, json!({ "type": "background_tasks_changed", "tasks": of })),
        );
    }

    #[test]
    fn a_card_outlives_its_turn_while_a_task_could_be_the_one_asking() {
        let mut store = store();
        let task = json!([{ "taskId": "1", "taskType": "local_agent", "description": "x" }]);
        tasks(&mut store, task.clone());
        assert_eq!(store.tasks["s"].len(), 1);
        asks(&mut store, "s", "r");
        ends(&mut store, "s");
        assert!(store.asking("s"));
        tasks(&mut store, json!([]));
        assert!(!store.asking("s"), "the server has said the turn is over");

        tasks(&mut store, task);
        asks(&mut store, "s", "r");
        store.server_statuses.clear();
        store.take_effects();
        tasks(&mut store, json!([]));
        let asked = Asked::next(&mut store);
        assert!(
            store.asking("s"),
            "nothing heard since the server connected, so it is asked"
        );
        asked.fails(&mut store, "down");
        assert!(store.asking("s"));
        tasks(&mut store, json!([]));
        let asked = Asked::next(&mut store);
        store.server_statuses.insert("s".into(), SessionStatus::InProgress);
        asked.answers(&mut store, session_json("s", "s", AT, json!({ "status": "completed" })));
        assert!(store.asking("s"), "a word heard during the read wins");
        store.server_statuses.clear();
        tasks(&mut store, json!([]));
        let done = session_json("s", "s", AT, json!({ "status": "completed" }));
        Asked::next(&mut store).answers(&mut store, done);
        assert!(!store.asking("s"));
    }

    #[test]
    fn a_reconnect_takes_the_servers_cards_over_ours() {
        let mut store = store();
        asks(&mut store, "s", "old");
        asks(&mut store, "t", "gone");
        store.servers.note("far", "box");
        asks(&mut store, "far", "theirs");
        told(&mut store);
        let ask = json!({ "type": "questions_asked", "requestId": "new", "toolUseId": "u", "questions": [] });
        let secret = json!({ "type": "vault_unlock_requested", "requestId": "v" });
        let state = json!({
            "asks": [event_json("s", "9", 0, ask)], "tasks": [], "queued": [],
            "secrets": [event_json("kid", "8", 0, secret)],
        });
        store.event("live_state", &state);
        let open: Vec<_> = store.asks.iter().filter_map(crate::request_of).collect();
        assert_eq!(open, ["theirs", "new"], "another machine's cards are its own to say");
        assert!(store.asking("kid") && !store.asking("t"));
        let effects = store.take_effects();
        let mut down = effects.iter().filter_map(|e| match e {
            Effect::Dismiss { session, .. } => Some(session.as_str()),
            _ => None,
        });
        assert_eq!((down.next(), down.next()), (Some("t"), None));
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::Announce(_))),
            "none of it is news"
        );
        assert_eq!(store.servers.of("s"), LOCAL);
    }

    #[test]
    fn the_wait_is_the_turns_own() {
        let mut store = store();
        crate::fixture::holding(&mut store, "t", vec![], None);
        let mut say = |payload: Value| {
            store.event(
                "agent_event",
                &event_json("t", &payload.to_string(), 0, payload.clone()),
            );
            let chat = &store.chats["t"];
            (chat.waiting, chat.thinking_tokens)
        };
        let block = json!({ "messageId": "m", "index": 0 });
        let opens = |kind: &str| json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": { "type": kind } });
        let thinks = |n: Value| json!({ "type": "usage_update", "reasoningTokens": n });
        assert_eq!(say(json!({ "type": "model_request_started" })), (true, 0));
        assert_eq!(say(opens("thinking")), (true, 0));
        assert_eq!(say(thinks(json!(40))), (true, 40));
        assert_eq!(say(thinks(Value::Null)), (true, 40), "a reading of something else");
        assert_eq!(say(opens("text")), (false, 0));
        assert_eq!(say(thinks(json!(9))), (false, 0));
        assert_eq!(say(json!({ "type": "user_message", "text": "go on" })), (true, 0));
        assert_eq!(
            say(json!({ "type": "turn_completed", "status": "success" })),
            (false, 0)
        );
        say(json!({ "type": "model_request_started" }));
        ends(&mut store, "t");
        assert!(!store.chats["t"].waiting, "however it ended");
    }

    #[test]
    fn on_fx_the_turn_is_the_wait() {
        let mut store = store();
        crate::fixture::holding(&mut store, "t", vec![], None);
        let mut start = event_json("t", "m", 0, json!({ "type": "model_request_started" }));
        start["harness"] = "fx".into();
        store.event("agent_event", &start);
        let kind = json!({ "type": "text" });
        let block = json!({ "messageId": "m", "index": 0 });
        start["payload"] = json!({ "type": "delta", "delta": "block_start", "block": block, "blockType": kind });
        store.event("agent_event", &start);
        assert!(store.chats["t"].waiting);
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
                store.event(
                    "agent_event",
                    &event_json(
                        "s",
                        request,
                        0,
                        json!({ "type": "questions_asked", "requestId": request, "toolUseId": "u", "questions": [] }),
                    ),
                );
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
}
