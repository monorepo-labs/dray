//! A cloud task's transcript kept on this machine, whole, so it opens and
//! scrolls back while its machine is stopped: looking at one never wakes it.
//! Written whenever a loaded one stops changing outside a turn.

use std::collections::HashMap;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::store::{SessionPage, SessionSnapshot, SessionStatus};
use serde_json::{Value, json};

use crate::load::parse;
use crate::servers::{LOCAL, server_of};
use crate::{FIRST_TURNS, Store};

const PAGE_TURNS: u32 = 64;

#[derive(Default)]
pub(crate) struct Cloud {
    /// What was last written per session, so an unchanged transcript costs nothing.
    written: HashMap<String, String>,
    /// One save at a time per session, each replacing the file through one temp
    /// path, with the newest copy asked for meanwhile.
    saving: HashMap<String, Option<Save>>,
    /// The bots' chats kept without being opened, by when they last moved.
    chats: HashMap<String, String>,
}

struct Save {
    server: String,
    snapshot: SessionSnapshot,
    /// How its pages are asked for: a bot's chat as the conversation alone, or
    /// its copy would carry every tool call its chat never draws.
    bot: bool,
}

/// `loaded` with what `kept`, the copy on disk, has above it. `None` where that
/// copy does not reach the first turn itself, or shares nothing with this one.
fn over_kept(loaded: &SessionSnapshot, kept: SessionSnapshot) -> Option<Vec<AgentEvent>> {
    let first = &loaded.events.first()?.id;
    let at = kept.events.iter().position(|e| e.id == *first)?;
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

impl Store {
    /// Keeps an open cloud transcript, unless its turn is running.
    pub(crate) fn keep_cloud(&mut self, id: &str) {
        let server = self.servers.of(id).to_string();
        if !self.servers.is_cloud(&server) || self.status_of(id) == SessionStatus::InProgress || !self.loaded(id) {
            return;
        }
        // One opened from a copy with its tool bodies cut is being read whole.
        let Some(chat) = self.chats.get(id).filter(|c| !c.lite) else {
            return;
        };
        let last = chat.events.last().map_or("", |e| &e.id);
        let title = chat.item.as_ref().map_or("", |i| &i.title);
        let mark = format!("{}:{last}:{title}", chat.events.len());
        if self.cloud.written.get(id) == Some(&mark) {
            return;
        }
        if let Some(snapshot) = chat.clone().into_snapshot() {
            let bot = self.bot_at(&snapshot.index_item.cwd).is_some();
            self.cloud.written.insert(id.into(), mark);
            self.save_cloud(Save { server, snapshot, bot });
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
            match kept.and_then(|kept| over_kept(&save.snapshot, kept)) {
                Some(older) => {
                    save.snapshot.events.splice(0..0, older);
                    save.snapshot.older_before = None;
                    store.write_cloud(save);
                }
                None => {
                    let (events, before) = (save.snapshot.events.clone(), save.snapshot.older_before);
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
        let mut args = json!({ "sessionId": id, "before": before, "turns": PAGE_TURNS });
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
                // The machine may be gone by now, and what was loaded is still
                // worth keeping.
                Err(_) => store.write_cloud(save),
            }
        });
    }

    fn write_cloud(&mut self, mut save: Save) {
        save.snapshot.events.retain(|e| !unkept(e));
        let id = save.snapshot.index_item.session_id.clone();
        let args = json!({ "server": save.server, "sessionId": id, "snapshot": save.snapshot });
        self.call_server(LOCAL.into(), "save_cloud_transcript", args, move |store, reply| {
            if let Err(e) = reply {
                log::warn!("could not keep a copy of {id}: {e}");
                store.cloud.written.remove(&id);
            }
            if let Some(next) = store.cloud.saving.remove(&id).flatten() {
                store.save_cloud(next);
            }
        });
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
    use crate::fixture::{Asked, event_json, session_json};
    use crate::servers::Remote;

    fn ev(id: &str) -> Value {
        event_json("s", id, 0, json!({ "type": "assistant_text", "text": id }))
    }

    fn snap(ids: &[&str], before: Option<u64>) -> Value {
        let mut snap = session_json("s", "s", "2026-01-01T00:00:00Z", json!({ "cwd": "dray://box/repo" }));
        snap["events"] = ids.iter().copied().map(ev).collect();
        snap["olderBefore"] = before.into();
        snap
    }

    fn page(ids: &[&str], before: Option<u64>) -> Value {
        json!({ "events": ids.iter().copied().map(ev).collect::<Vec<_>>(), "olderBefore": before })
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
        let asked = Asked::next(&mut store);
        (store, asked)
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
    fn an_unchanged_transcript_is_written_once_and_a_failed_write_again() {
        let (mut store, asked) = opened(snap(&["a"], None));
        store.keep_cloud("s");
        assert!(Asked::all(&mut store).is_empty());
        asked.fails(&mut store, "disk full");
        store.keep_cloud("s");
        assert_eq!(saved(&Asked::next(&mut store)), "a");
    }
}
