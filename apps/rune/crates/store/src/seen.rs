//! What the reader is looking at, and what they have read. `notices` tells them
//! about the rest.

use std::collections::{BTreeSet, HashMap, HashSet};

use dray_core::store::SessionStatus;
use serde_json::json;

use crate::Store;
use crate::servers::ServerId;

/// What is on screen, as the app has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looking {
    /// The open task, or `None` on any other page.
    pub session: Option<String>,
    /// Another window is in front.
    pub away: bool,
    /// The window is off screen, so no chat is drawn.
    pub hidden: bool,
}

#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) away: bool,
    /// The panes beside the open task.
    panes: HashSet<String>,
    /// Drawn above the open one, as a bot's earlier sessions are.
    pub(crate) drawn: HashSet<String>,
    /// Marked unread by hand, so coming back to the window leaves it.
    kept_unread: Option<String>,
    hidden: bool,
    /// The open chats each connected server was last told of, `None` until it is.
    pub(crate) told: HashMap<ServerId, Option<Vec<String>>>,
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
        self.seen.hidden = at.hidden;
        self.name_open();
    }

    /// A server opened a connection, which has heard of no open chat.
    pub(crate) fn untold(&mut self, server: &str) {
        self.seen.told.insert(server.into(), None);
        self.name_open();
    }

    /// Its connection dropped.
    pub(crate) fn unreached(&mut self, server: &str) {
        self.seen.told.remove(server);
    }

    /// Names each server its chats on screen, so it leaves out what only an open
    /// one draws of the rest. A chat just named is caught up by the server. One
    /// from before the command refuses it, and goes on sending everything.
    fn name_open(&mut self) {
        let open = self.watched();
        let news: Vec<_> = { self.seen.told.iter() }
            .filter_map(|(server, told)| {
                let its = open.iter().filter(|id| self.servers.of(id) == server);
                let its: Vec<String> = its.cloned().collect::<BTreeSet<_>>().into_iter().collect();
                (told.as_ref() != Some(&its)).then(|| (server.clone(), its))
            })
            .collect();
        for (server, its) in news {
            self.seen.told.insert(server.clone(), Some(its.clone()));
            self.call_server(server, "set_open_chats", json!({ "sessions": its }), |_, _| {});
        }
    }

    /// [`Store::shown`], and none while the window is out of sight.
    pub fn watched(&self) -> Vec<String> {
        if self.seen.hidden { Vec::new() } else { self.shown() }
    }

    /// The task that is open.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Every session on screen, the open one first.
    pub fn shown(&self) -> Vec<String> {
        let beside = self.seen.panes.union(&self.seen.drawn);
        self.selected.iter().chain(beside).cloned().collect()
    }

    /// Whether the reader has it in front of them: open, in a pane, or drawn in the open chat.
    pub fn on_screen(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id) || self.seen.panes.contains(id) || self.seen.drawn.contains(id)
    }

    /// The panes a split view has beside the open task. One arriving gets what
    /// selecting it gets, and one leaving starts its idle clock.
    pub fn set_panes(&mut self, ids: &[String]) {
        let next: HashSet<String> = ids.iter().cloned().collect();
        let prev = std::mem::replace(&mut self.seen.panes, next.clone());
        self.arrive(&prev, &next);
    }

    /// The sessions drawn as part of the open one's chat, on screen as a pane
    /// is. Each is asked for once as it arrives, and again when its server is back.
    pub fn set_drawn(&mut self, ids: &[String]) {
        let next: HashSet<String> = ids.iter().cloned().collect();
        let prev = std::mem::replace(&mut self.seen.drawn, next.clone());
        self.arrive(&prev, &next);
        for id in ids.iter().filter(|id| !prev.contains(*id)) {
            self.ensure_loaded(id, true);
        }
    }

    fn arrive(&mut self, prev: &HashSet<String>, next: &HashSet<String>) {
        for id in prev.symmetric_difference(next) {
            self.loads.viewed.insert(id.clone(), self.now);
        }
        for id in next.difference(prev) {
            if !self.seen.away {
                self.unread_working.remove(id);
                self.read_if_done(id);
            }
            if self.selected.as_deref() != Some(id) {
                self.refresh_held(id);
            }
        }
        self.name_open();
    }

    pub(crate) fn opened(&mut self, id: &str) {
        self.seen.kept_unread = None;
        self.unread_working.remove(id);
        self.read_if_done(id);
    }

    fn read_if_done(&mut self, id: &str) {
        if self.status_of(id) == SessionStatus::Completed {
            self.mark_read(id, false);
        }
    }

    /// Reads a finished turn, unless its mark was put back by hand.
    pub fn clear_mark(&mut self, id: &str) {
        if self.seen.kept_unread.as_deref() != Some(id) {
            self.read_if_done(id);
        }
    }

    /// The reader is through with what it said without opening it, a mark put
    /// back by hand and a turn begun since included.
    pub fn read_through(&mut self, id: &str) {
        self.seen.kept_unread.take_if(|kept| kept == id);
        self.unread_working.remove(id);
        self.read_if_done(id);
        self.list_version += 1;
    }

    /// Reading takes looking, which a window behind another rules out, so a turn
    /// that ended meanwhile is read now.
    fn came_back(&mut self) {
        for id in self.shown() {
            self.clear_mark(&id);
        }
    }

    /// `ending` is a turn's own end, read as it lands. Any other caller may be
    /// a moment behind, so a turn started since keeps running.
    pub(crate) fn mark_read(&mut self, id: &str, ending: bool) {
        if ending || self.statuses.get(id) != Some(&SessionStatus::InProgress) {
            self.set_status(id, SessionStatus::Idle);
        }
        self.unread_working.remove(id);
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
            self.unopened.remove(id);
        }
        // Finished in front of the reader, it is read the moment it is. A hidden
        // task's end is its parent's to tell: unread, it would hold the dock's
        // count up with no row to clear it from.
        let read = self.session(id).is_some_and(|i| i.hidden) || !self.seen.away && self.on_screen(id);
        if status == SessionStatus::Completed && read {
            self.mark_read(id, true);
            return self.keep_cloud(id);
        }
        if status == SessionStatus::InProgress && was == SessionStatus::Completed {
            self.unread_working.insert(id.into());
        }
        self.set_status(id, status);
        self.keep_cloud(id);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::Effect;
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
        let at = Looking {
            session,
            away,
            ..Looking::default()
        };
        store.look(at, 1);
    }

    fn ends(store: &mut Store, id: &str) {
        let done = json!({ "sessionId": id, "status": "completed", "modified": "2026-01-02T00:00:00Z" });
        store.event("session_status", &done);
    }

    fn asks(store: &mut Store, id: &str, request: &str) {
        let ask = json!({ "type": "questions_asked", "requestId": request, "toolUseId": "u", "questions": [] });
        store.event("agent_event", &event_json(id, request, 0, ask));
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
    fn a_task_read_through_from_elsewhere_loses_its_mark_however_it_came() {
        let mut store = store();
        ends(&mut store, "t");
        store.mark_unread("t");
        store.take_effects();
        store.read_through("t");
        assert!(!store.unread("t"));
        let asked = Asked::next(&mut store);
        assert_eq!((asked.cmd, &asked.args["read"]), ("mark_session_read", &json!(true)));

        ends(&mut store, "t");
        store.event("session_status", &json!({ "sessionId": "t", "status": "in_progress" }));
        assert!(store.unread("t"), "a turn on top of what it said");
        store.read_through("t");
        assert!(!store.unread("t") && store.busy("t"));
    }

    /// What each server was told is open since the last look, `server: chats`.
    fn named(store: &mut Store) -> Vec<String> {
        let calls = store.take_effects().into_iter().filter_map(|e| match e {
            Effect::Call {
                server,
                cmd: "set_open_chats",
                args,
                ..
            } => Some((server, args)),
            _ => None,
        });
        let mut said: Vec<_> = calls
            .map(|(server, args)| format!("{server}: {}", args["sessions"]))
            .collect();
        said.sort();
        said
    }

    #[test]
    fn a_server_is_told_its_open_chats_on_every_connect_and_change() {
        let mut store = store();
        store.set_panes(&["pane".into()]);
        assert!(named(&mut store).is_empty(), "nobody to tell yet");
        store.event("live_state", &json!({}));
        assert_eq!(named(&mut store), [r#"local: ["pane","s"]"#]);
        look(&mut store, Some("s"), true);
        assert!(named(&mut store).is_empty(), "behind another window it is still drawn");
        store.servers.note("pane", "box");
        store.event_from("box", "live_state", &json!({}));
        assert_eq!(named(&mut store), [r#"box: ["pane"]"#, r#"local: ["s"]"#]);
        store.look(Looking { hidden: true, ..on_s() }, 1);
        assert_eq!(named(&mut store), ["box: []", "local: []"]);
        look(&mut store, None, false);
        assert_eq!(named(&mut store), [r#"box: ["pane"]"#]);
        store.dropped("gone".into());
        look(&mut store, Some("s"), false);
        assert!(named(&mut store).is_empty());
        store.event("live_state", &json!({}));
        assert_eq!(named(&mut store), [r#"local: ["s"]"#]);
    }

    fn on_s() -> Looking {
        Looking {
            session: Some("s".into()),
            ..Looking::default()
        }
    }

    #[test]
    fn a_window_in_the_background_reads_nothing_until_it_is_back() {
        let mut store = store();
        look(&mut store, Some("s"), true);
        ends(&mut store, "s");
        assert_eq!(store.status_of("s"), SessionStatus::Completed);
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
    fn a_hidden_tasks_end_is_its_parents_to_tell_and_is_read() {
        let mut store = store();
        ends(&mut store, "kid");
        assert_eq!(store.status_of("kid"), SessionStatus::Idle);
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
        store.take_effects();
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
