//! A cloud task's transcript kept on this machine, whole, so it opens and
//! scrolls back while its machine is stopped: looking at one never wakes it.
//! Written whenever a loaded one stops changing outside a turn. One on screen
//! came with its tool bodies cut, so the whole of it is read apart, once nobody
//! waits on the link.

use std::collections::HashMap;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::{SessionIndexItem, SessionPage, SessionSnapshot, SessionStatus};
use serde_json::{Value, json};
use ui_turns::thin;

use crate::load::{SINCE_IDS, parse};
use crate::provisional::is_provisional;
use crate::servers::{LOCAL, server_of};
use crate::{Effect, FIRST_TURNS, Store};

const PAGE_TURNS: u32 = 64;
/// The same with its tool bodies whole, which can be a megabyte of them.
const WHOLE_TURNS: u32 = 8;
/// How long a whole copy waits, so the click that asked for it is well over.
const WHOLE_WAIT_MS: u64 = 4000;

#[derive(Default)]
pub(crate) struct Cloud {
    /// What was last written per session, so an unchanged transcript costs nothing.
    written: HashMap<String, String>,
    /// One save at a time per session, each replacing the file through one temp
    /// path, with the newest copy asked for meanwhile.
    saving: HashMap<String, Option<Save>>,
    /// Those whose whole copy is still to be read.
    due: HashMap<String, SessionIndexItem>,
    /// The bots' chats kept without being opened, by when they last moved.
    chats: HashMap<String, String>,
}

struct Save {
    server: String,
    snapshot: SessionSnapshot,
    /// How its pages are asked for: a bot's chat as the conversation alone, or
    /// its copy would carry every tool call its chat never draws.
    bot: bool,
    /// A copy that reaches the first turn is on disk already, which only another may replace.
    over: bool,
}

/// What `kept`, the copy on disk, has above event `first`. `None` where it does
/// not reach the first turn itself, or has no such event.
pub(crate) fn over_kept(first: &str, kept: SessionSnapshot) -> Option<Vec<AgentEvent>> {
    let at = kept.events.iter().position(|e| e.id == first)?;
    if kept.older_before.is_some() {
        return None;
    }
    Some(kept.events.into_iter().take(at).collect())
}

/// A card only the child that raised it can act on, and the reconnect's
/// `live_state` redraws any still open.
fn unkept(event: &AgentEvent) -> bool {
    crate::early::is_ask(event) || matches!(event.payload, P::PermissionDecided { .. })
}

/// Whether an event came with its body cut.
fn is_cut(event: &AgentEvent) -> bool {
    match &event.payload {
        P::ToolCallStarted { input, .. } => thin::is_cut(input),
        P::ToolCallCompleted { result, .. } => result.structured.as_ref().is_some_and(thin::is_cut),
        _ => false,
    }
}

impl Cloud {
    #[cfg(test)]
    pub(crate) fn is_kept(&self, session: &str) -> bool {
        self.due.contains_key(session) || self.saving.contains_key(session)
    }

    pub(crate) fn forget(&mut self, session: &str) {
        self.due.remove(session);
    }
}

impl Store {
    /// Keeps an open cloud transcript, unless its turn is running.
    pub(crate) fn keep_cloud(&mut self, id: &str) {
        let server = self.servers.of(id).to_string();
        if !self.servers.is_cloud(&server) || self.status_of(id) == SessionStatus::InProgress || !self.loaded(id) {
            return;
        }
        // It may lack something in its middle until then, and is asked about again.
        if self.catching_up(id) {
            return;
        }
        let Some(chat) = self.chats.get(id) else { return };
        let last = chat.events.last().map_or("", |e| &e.id);
        let title = chat.item.as_ref().map_or("", |i| &i.title);
        let mark = format!("{}:{last}:{title}", chat.events.len());
        if self.cloud.written.get(id) == Some(&mark) {
            return;
        }
        let Some(item) = chat.item.clone() else { return };
        let bot = self.bot_at(&item.cwd).is_some();
        let whole = bot || chat.older_before.is_none() && !chat.events.iter().any(|e| is_cut(e));
        let snapshot = whole.then(|| chat.clone().into_snapshot()).flatten();
        self.cloud.written.insert(id.into(), mark);
        match snapshot {
            Some(snapshot) => self.save_cloud(Save {
                server,
                snapshot,
                bot,
                over: false,
            }),
            None if self.cloud.due.insert(id.into(), item).is_none() => self.whole_later(id),
            None => {}
        }
    }

    fn whole_later(&mut self, id: &str) {
        let id = id.to_string();
        self.later(WHOLE_WAIT_MS, move |store| store.save_whole(&id));
    }

    /// Brings the copy on disk up to the newest event, reading only what it
    /// lacks. One at a time, and never while the reader waits on a transcript.
    fn save_whole(&mut self, id: &str) {
        if !self.cloud.due.contains_key(id) {
            return;
        }
        if !self.cloud.saving.is_empty() || self.busy_reading() {
            return self.whole_later(id);
        }
        let Some(item) = self.cloud.due.remove(id) else { return };
        let item = self.session(id).cloned().unwrap_or(item);
        let server = server_of(&item.cwd).to_string();
        // Its turn's end asks again, and so do the catch-up it waits on and the
        // next look at one whose machine stopped.
        let unsettled = self.status(&item) == SessionStatus::InProgress || self.loaded(id) && self.catching_up(id);
        if unsettled || !self.servers.reaches(&server) {
            self.cloud.written.remove(id);
            return;
        }
        self.cloud.saving.insert(id.into(), None);
        let args = json!({ "server": server, "sessionId": id });
        self.call_server(LOCAL.into(), "cloud_transcript", args, move |store, reply| {
            store.ask(Effect::Aside(Box::new(move || {
                let kept = parse::<Option<SessionSnapshot>>(reply).ok().flatten();
                let whole = kept.filter(|kept| kept.older_before.is_none() && !kept.events.is_empty());
                Box::new(move |store: &mut Store| match whole {
                    Some(mut snapshot) => {
                        snapshot.index_item = item;
                        store.add_missing(Save {
                            server,
                            snapshot,
                            bot: false,
                            over: true,
                        });
                    }
                    None => store.read_whole(server, item, false),
                })
            })));
        });
    }

    /// Adds what a whole copy lacks: out of the open transcript where that has
    /// it uncut, else from the machine.
    fn add_missing(&mut self, mut save: Save) {
        let id = save.snapshot.index_item.session_id.clone();
        let events = &save.snapshot.events;
        let last = events.last().map(|e| e.id.clone());
        let open = self.chats.get(&id).map_or(&[][..], |c| &c.events);
        let from = open.iter().rposition(|e| Some(&e.id) == last.as_ref());
        if let Some(fresh) = from
            .map(|at| &open[at + 1..])
            .filter(|new| !new.iter().any(|e| is_cut(e)))
        {
            save.snapshot.events.extend(fresh.iter().map(|e| (**e).clone()));
            return self.write_cloud(save);
        }
        let after: Vec<_> = events[events.len().saturating_sub(SINCE_IDS)..]
            .iter()
            .map(|e| &e.id)
            .collect();
        let args = json!({ "sessionId": id, "after": after });
        self.call_server(save.server.clone(), "get_session_since", args, move |store, reply| {
            match parse::<Option<Vec<AgentEvent>>>(reply) {
                Ok(Some(fresh)) => {
                    save.snapshot.events.extend(fresh);
                    store.write_cloud(save);
                }
                // Its log has none of these, or the server is older than the question.
                _ => store.read_whole(save.server, save.snapshot.index_item, true),
            }
        });
    }

    /// Reads a session whole, from its newest turns back to its first. Those
    /// that are open and came uncut are not read again. `over`: see [`Save`].
    fn read_whole(&mut self, server: String, item: SessionIndexItem, over: bool) {
        let id = item.session_id;
        let uncut = self.chat(&id).filter(|c| !c.events.iter().any(|e| is_cut(e)));
        if let Some(mut snapshot) = uncut.and_then(|c| c.clone().into_snapshot()) {
            let (events, before) = (std::mem::take(&mut snapshot.events), snapshot.older_before);
            let save = Save {
                server,
                snapshot,
                bot: false,
                over,
            };
            return self.page_cloud(save, events, before);
        }
        let args = json!({ "sessionId": id, "turns": WHOLE_TURNS });
        self.call_server(
            server.clone(),
            "get_session_by_id",
            args,
            move |store, reply| match parse::<Option<SessionSnapshot>>(reply) {
                Ok(Some(mut snapshot)) => {
                    let (events, before) = (std::mem::take(&mut snapshot.events), snapshot.older_before);
                    let save = Save {
                        server,
                        snapshot,
                        bot: false,
                        over,
                    };
                    store.page_cloud(save, events, before);
                }
                _ => {
                    store.cloud.written.remove(&id);
                    store.saved(&id);
                }
            },
        );
    }

    /// One save is over, and the next copy of the same session goes.
    fn saved(&mut self, id: &str) {
        if let Some(next) = self.cloud.saving.remove(id).flatten() {
            self.save_cloud(next);
        }
    }

    /// Keeps every cloud bot's chat before it is opened here, and again after
    /// each turn: a launch with the machine asleep has nothing else to draw.
    pub(crate) fn keep_cloud_chats(&mut self) {
        let wanted = self.sessions.iter().filter(|i| {
            let server = server_of(&i.cwd);
            self.servers.is_cloud(server)
                && self.servers.reaches(server)
                && !i.archived
                && self.bot_at(&i.cwd).is_some()
                && !self.loaded(&i.session_id)
                && self.status(i) != SessionStatus::InProgress
                && self.cloud.chats.get(&i.session_id) != Some(&i.modified)
        });
        for item in wanted.cloned().collect::<Vec<_>>() {
            let (id, server) = (item.session_id, server_of(&item.cwd).to_string());
            self.cloud.chats.insert(id.clone(), item.modified);
            let args = json!({ "sessionId": id, "turns": FIRST_TURNS, "bot": true });
            self.call_server(
                server.clone(),
                "get_session_by_id",
                args,
                move |store, reply| match parse::<Option<SessionSnapshot>>(reply) {
                    Ok(Some(snapshot)) => store.save_cloud(Save {
                        server,
                        snapshot,
                        bot: true,
                        over: false,
                    }),
                    Ok(None) => {}
                    Err(_) => drop(store.cloud.chats.remove(&id)),
                },
            );
        }
    }

    fn save_cloud(&mut self, save: Save) {
        let id = save.snapshot.index_item.session_id.clone();
        if let Some(next) = self.cloud.saving.get_mut(&id) {
            *next = Some(save);
            return;
        }
        self.cloud.saving.insert(id.clone(), None);
        if save.snapshot.older_before.is_none() {
            return self.write_cloud(save);
        }
        // The copy on disk supplies the older turns once it is whole, so only a
        // session's first save pages its machine for them.
        let args = json!({ "server": save.server, "sessionId": id });
        self.call_server(LOCAL.into(), "cloud_transcript", args, move |store, reply| {
            let mut save = save;
            let kept = parse::<Option<SessionSnapshot>>(reply).ok().flatten();
            let first = save.snapshot.events.first().map(|e| e.id.clone());
            match first.and_then(|first| over_kept(&first, kept?)) {
                Some(older) => {
                    save.snapshot.events.splice(0..0, older);
                    save.snapshot.older_before = None;
                    store.write_cloud(save);
                }
                None => {
                    let (events, before) = (std::mem::take(&mut save.snapshot.events), save.snapshot.older_before);
                    store.page_cloud(save, events, before);
                }
            }
        });
    }

    /// Pages the machine back to the first turn, `events` being what is read so far.
    fn page_cloud(&mut self, mut save: Save, events: Vec<AgentEvent>, before: Option<u64>) {
        let Some(before) = before else {
            (save.snapshot.events, save.snapshot.older_before) = (events, None);
            return self.write_cloud(save);
        };
        let id = &save.snapshot.index_item.session_id;
        let turns = if save.bot { PAGE_TURNS } else { WHOLE_TURNS };
        let mut args = json!({ "sessionId": id, "before": before, "turns": turns });
        if save.bot {
            args["bot"] = true.into();
        }
        self.call_server(save.server.clone(), "get_session_page", args, move |store, reply| {
            match parse::<SessionPage>(reply) {
                Ok(page) => {
                    let mut all = page.events;
                    all.extend(events);
                    store.page_cloud(save, all, page.older_before);
                }
                // The next look asks for the rest.
                Err(_) => {
                    let id = save.snapshot.index_item.session_id.clone();
                    store.cloud.written.remove(&id);
                    if save.over {
                        return store.saved(&id);
                    }
                    // What was read is still worth keeping.
                    (save.snapshot.events, save.snapshot.older_before) = (events, Some(before));
                    store.write_cloud(save);
                }
            }
        });
    }

    fn write_cloud(&mut self, mut save: Save) {
        let id = save.snapshot.index_item.session_id.clone();
        self.ask(Effect::Aside(Box::new(move || {
            save.snapshot.events.retain(|e| !unkept(e) && !is_provisional(e));
            let args = json!({ "server": save.server, "sessionId": id, "snapshot": save.snapshot });
            Box::new(move |store: &mut Store| {
                store.call_server(LOCAL.into(), "save_cloud_transcript", args, move |store, reply| {
                    if let Err(e) = reply {
                        log::warn!("could not keep a copy of {id}: {e}");
                        store.cloud.written.remove(&id);
                    }
                    store.saved(&id);
                });
            })
        })));
    }

    /// The copy kept of a task whose machine is stopped, `Null` where there is none.
    pub(crate) fn kept_cloud(
        &mut self,
        server: &str,
        id: &str,
        land: impl FnOnce(&mut Store, Option<Value>) + Send + 'static,
    ) {
        let args = json!({ "server": server, "sessionId": id });
        self.call_server(LOCAL.into(), "cloud_transcript", args, move |store, reply| {
            land(store, reply.ok().filter(|copy| !copy.is_null()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, asks, event_json, session_json};
    use crate::servers::Remote;

    fn ev(id: &str) -> Value {
        event_json("s", id, 0, json!({ "type": "assistant_text", "text": id }))
    }

    /// A turn opening on its prompt.
    fn turn(ids: &[&str]) -> Value {
        let mut turn: Vec<_> = ids.iter().copied().map(ev).collect();
        if let Some(first) = ids.first() {
            turn[0] = asks("s", first, 0);
        }
        turn.into()
    }

    fn snap(ids: &[&str], before: Option<u64>) -> Value {
        let mut snap = session_json("s", "s", "2026-01-01T00:00:00Z", json!({ "cwd": "dray://box/repo" }));
        snap["events"] = turn(ids);
        snap["olderBefore"] = before.into();
        snap
    }

    fn page(ids: &[&str], before: Option<u64>) -> Value {
        json!({ "events": turn(ids), "olderBefore": before })
    }

    /// Opens a cloud task whose tail is this, and answers the first save's call.
    fn opened(tail: Value) -> (Store, Asked) {
        let mut store = Store::default();
        let remote = Remote {
            name: "box".into(),
            connected: true,
            cloud: true,
            ..Remote::default()
        };
        store.servers.remotes.insert("box".into(), remote);
        store.servers.note("s", "box");
        store.ensure_loaded("s", true);
        Asked::next(&mut store).answers(&mut store, tail);
        let asked = in_time(&mut store);
        (store, asked)
    }

    fn in_time(store: &mut Store) -> Asked {
        let mut calls = Asked::in_time(store);
        assert_eq!(calls.len(), 1);
        calls.remove(0)
    }

    /// A finished call, cut as a first read has it.
    fn cut(id: &str) -> Value {
        let result =
            json!({ "text": "", "isError": false, "structured": { "_cut": true }, "exitCode": 0, "durationMs": 1 });
        event_json(
            "s",
            id,
            0,
            json!({ "type": "tool_call_completed", "callId": id, "result": result }),
        )
    }

    fn saved(asked: &Asked) -> String {
        assert_eq!(asked.cmd, "save_cloud_transcript");
        let copy = &asked.args["snapshot"];
        assert!(copy["olderBefore"].is_null());
        let ids = copy["events"].as_array().unwrap().iter();
        ids.map(|e| e["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_copy_that_reaches_the_first_turn_is_kept_as_it_is() {
        let (_, asked) = opened(snap(&["a", "b"], None));
        assert_eq!(saved(&asked), "ab");
    }

    #[test]
    fn the_first_save_pages_the_machine_back_to_the_first_turn() {
        let (mut store, asked) = opened(snap(&["e", "f"], Some(8)));
        asked.answers(&mut store, Value::Null);
        for (before, ids, next) in [(8, ["c", "d"], Some(4)), (4, ["a", "b"], None)] {
            let asked = Asked::next(&mut store);
            assert_eq!(
                (asked.cmd, asked.args["before"].as_u64()),
                ("get_session_page", Some(before))
            );
            asked.answers(&mut store, page(&ids, next));
        }
        assert_eq!(saved(&Asked::next(&mut store)), "abcdef");
    }

    #[test]
    fn a_whole_copy_on_disk_gives_the_older_turns_and_the_machine_is_asked_nothing() {
        let (mut store, asked) = opened(snap(&["c", "d", "e"], Some(8)));
        assert_eq!(asked.cmd, "cloud_transcript");
        asked.answers(&mut store, snap(&["a", "b", "c", "d"], None));
        assert_eq!(saved(&Asked::next(&mut store)), "abcde");
    }

    #[test]
    fn a_copy_on_disk_that_is_itself_a_tail_is_paged_again() {
        let (mut store, asked) = opened(snap(&["c", "d", "e"], Some(4)));
        asked.answers(&mut store, snap(&["c", "d"], Some(4)));
        Asked::next(&mut store).answers(&mut store, page(&["a", "b"], None));
        assert_eq!(saved(&Asked::next(&mut store)), "abcde");
    }

    #[test]
    fn a_cut_transcript_is_read_whole_once_and_then_only_what_is_new() {
        let mut tail = snap(&["c", "d"], Some(8));
        tail["events"][1] = cut("d");
        let (mut store, asked) = opened(tail);
        assert_eq!(asked.cmd, "cloud_transcript");
        asked.answers(&mut store, Value::Null);
        let asked = Asked::next(&mut store);
        assert_eq!(asked.cmd, "get_session_by_id");
        assert!(asked.args["lite"].is_null());
        asked.answers(&mut store, snap(&["c", "d"], Some(8)));
        Asked::next(&mut store).answers(&mut store, page(&["a", "b"], None));
        let asked = Asked::next(&mut store);
        assert_eq!(saved(&asked), "abcd");
        asked.answers(&mut store, Value::Null);

        // It went on somewhere this end only holds cut.
        store.event_from("box", "agent_event", &cut("e"));
        let asked = in_time(&mut store);
        assert_eq!(asked.cmd, "cloud_transcript");
        asked.answers(&mut store, snap(&["a", "b", "c", "d"], None));
        let asked = Asked::next(&mut store);
        assert_eq!(
            (asked.cmd, &asked.args["after"]),
            ("get_session_since", &json!(["a", "b", "c", "d"]))
        );
        asked.answers(&mut store, json!([ev("e")]));
        let asked = Asked::next(&mut store);
        assert_eq!(saved(&asked), "abcde");
        asked.answers(&mut store, Value::Null);

        // What came live came whole, and is not read a second time.
        store.event_from("box", "agent_event", &ev("f"));
        in_time(&mut store).answers(&mut store, snap(&["a", "b", "c", "d", "e"], None));
        assert_eq!(saved(&Asked::next(&mut store)), "abcdef");
    }

    #[test]
    fn a_stopped_machines_cut_rows_are_completed_off_the_disk() {
        let mut tail = snap(&["c", "d"], None);
        tail["events"][1] = cut("d");
        let (mut store, _) = opened(tail);
        store.servers.remotes.get_mut("box").unwrap().connected = false;
        store.complete_call("s", "d");
        let asked = in_time(&mut store);
        assert_eq!(asked.cmd, "cloud_transcript");
        let mut whole = snap(&["c", "d"], None);
        whole["events"][1] = cut("d");
        whole["events"][1]["payload"]["result"]["structured"] = json!({ "stdout": "all of it" });
        asked.answers(&mut store, whole);
        assert!(!is_cut(&store.chats["s"].events[1]));
    }

    #[test]
    fn a_stopped_machines_task_opens_from_both_its_copies() {
        for (on_disk, want) in [
            (&["a", "b", "c", "d"][..], "a b c d"),
            (&["a", "b"][..], "a b c"),
            (&["a"][..], "b c"),
        ] {
            let (mut store, _) = opened(snap(&["b", "c"], Some(8)));
            let chat = store.chats.remove("s").unwrap();
            store.kept.expect("s");
            store.kept.keep(crate::keep::Packed::chat(chat).unwrap());
            store.servers.remotes.get_mut("box").unwrap().connected = false;
            store.ensure_loaded("s", true);
            in_time(&mut store).answers(&mut store, snap(on_disk, None));
            assert_eq!(crate::fixture::ids(&store, "s"), want);
        }
    }

    #[test]
    fn a_copy_waits_for_what_the_chat_may_lack() {
        let (mut store, asked) = opened(snap(&["a"], None));
        asked.answers(&mut store, Value::Null);
        store.catch_up("s", None, true, true);
        let since = Asked::next(&mut store);
        assert_eq!(since.cmd, "get_session_since");
        store.event_from("box", "agent_event", &cut("c"));
        assert!(Asked::in_time(&mut store).is_empty(), "b is still on its way");
        since.answers(&mut store, json!([ev("b"), cut("c")]));
        assert_eq!(in_time(&mut store).cmd, "cloud_transcript");
    }

    #[test]
    fn a_settle_waits_for_no_copy_since_they_go_with_the_machine() {
        let (mut store, _saving) = opened(snap(&["c"], Some(8)));
        let mut row = session_json("s", "s", "2026-01-01T00:00:00Z", json!({ "cwd": "dray://box/repo" }));
        row["archived"] = true.into();
        store.event_from("box", "session_changed", &row);
        let asked = Asked::all(&mut store);
        assert!(asked.iter().any(|a| a.cmd == "list_session_index_items"));
    }

    #[test]
    fn a_read_that_breaks_off_keeps_what_it_has_and_never_over_a_whole_copy() {
        let mut tail = snap(&["c", "d"], Some(8));
        tail["events"][1] = cut("d");
        // Nothing on disk: what came is kept, with where the rest begins.
        let (mut store, asked) = opened(tail.clone());
        asked.answers(&mut store, Value::Null);
        Asked::next(&mut store).answers(&mut store, snap(&["c", "d"], Some(8)));
        Asked::next(&mut store).fails(&mut store, "lost the connection to box");
        let copy = &Asked::next(&mut store).args["snapshot"];
        assert_eq!(copy["events"].as_array().unwrap().len(), 2);
        assert_eq!(copy["olderBefore"], 8);

        // A whole copy that shares nothing with the log, as after a reset.
        let (mut store, asked) = opened(tail);
        asked.answers(&mut store, snap(&["a", "b"], None));
        Asked::next(&mut store).answers(&mut store, Value::Null);
        Asked::next(&mut store).answers(&mut store, snap(&["c", "d"], Some(8)));
        Asked::next(&mut store).fails(&mut store, "lost the connection to box");
        assert!(Asked::all(&mut store).is_empty(), "it stays as it is");
        store.keep_cloud("s");
        assert_eq!(in_time(&mut store).cmd, "cloud_transcript", "and is asked about again");
    }

    #[test]
    fn a_hover_that_left_a_stopped_machines_task_leaves_the_held_copy() {
        let (mut store, _) = opened(snap(&["b", "c"], Some(8)));
        let chat = store.chats.remove("s").unwrap();
        store.kept.expect("s");
        store.kept.keep(crate::keep::Packed::chat(chat).unwrap());
        store.servers.remotes.get_mut("box").unwrap().connected = false;
        let ticket = store.hover("s").unwrap();
        store.unhover("s", ticket);
        in_time(&mut store).answers(&mut store, snap(&["a", "b"], None));
        assert!(store.kept.follows("s") && !store.catching_up("s"));
        store.ensure_loaded("s", true);
        in_time(&mut store).answers(&mut store, snap(&["a", "b"], None));
        assert_eq!(crate::fixture::ids(&store, "s"), "a b c");
    }

    #[test]
    fn an_unchanged_transcript_is_written_once_and_a_failed_write_again() {
        let (mut store, asked) = opened(snap(&["a"], None));
        store.keep_cloud("s");
        assert!(Asked::all(&mut store).is_empty());
        asked.fails(&mut store, "disk full");
        store.keep_cloud("s");
        assert_eq!(saved(&Asked::next(&mut store)), "a");
    }
}
