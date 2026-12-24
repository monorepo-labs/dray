//! Sends whose server never answered. One may have landed all the same, so the
//! same words sent again ask that server first.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P};
use dray_core::session::QueuedMessage;
use dray_core::store::{SessionSnapshot, SessionStatus};
use serde_json::{Value, json};

use crate::servers::{LOCAL, ServerId};
use crate::{FIRST_TURNS, Store};

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;

/// Where a task is started from. Each place remembers its last start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartFrom {
    Task,
    Issue,
    Pr,
}

struct Message {
    words: String,
    /// The events and queued prompts held as it went, which tell it from an older one.
    held: HashSet<String>,
    queued: Vec<(String, String)>,
}

#[derive(Clone)]
pub(crate) struct Start {
    pub(crate) words: String,
    pub(crate) server: ServerId,
    pub(crate) session: String,
    at: i64,
}

#[derive(Default)]
pub(crate) struct Lost {
    messages: HashMap<String, Message>,
    starts: HashMap<StartFrom, Start>,
}

/// What tells one send from another. Never the model or worktree: a pick
/// changed meanwhile must not run the same words twice.
pub fn words_of(text: &str, paths: &[String]) -> String {
    std::iter::once(text)
        .chain(paths.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether an error says the server never answered, rather than what it answered.
pub fn unreached(error: &str) -> bool {
    [
        "is not connected",
        "lost the connection to",
        "connection closed before the server answered",
    ]
    .iter()
    .any(|sign| error.contains(sign))
}

/// Whether being offline is all an error says: the words a call to a server out
/// of reach fails with, and the network stack's under them.
pub(crate) fn offline_explains(error: &str) -> bool {
    let error = error.to_lowercase();
    [
        "lost the connection to",
        "is not connected",
        "could not reach",
        "error sending request",
        "dns error",
        "failed to lookup address",
        "network is unreachable",
        "error connecting to",
    ]
    .iter()
    .any(|sign| error.contains(sign))
}

impl Lost {
    pub(crate) fn sending(&mut self, session: &str, words: &str, held: HashSet<String>, queued: &[QueuedMessage]) {
        let queued = queued.iter().map(|q| (q.id.clone(), q.text.clone())).collect();
        let words = words.to_string();
        self.messages.insert(session.into(), Message { words, held, queued });
    }

    pub(crate) fn starting(&mut self, from: StartFrom, words: &str, server: &str, session: &str, now: i64) {
        let start = Start {
            words: words.into(),
            server: server.into(),
            session: session.into(),
            at: now,
        };
        self.starts.insert(from, start);
    }

    /// Forgets a send its server has answered. A refusal is an answer too: the
    /// log may hold the words, written before the agent takes them.
    pub(crate) fn answered(&mut self, session: &str, error: Option<&str>) {
        if !error.is_some_and(unreached) {
            self.messages.remove(session);
            self.starts.retain(|_, start| start.session != session);
        }
    }

    /// Whether the last message to `session` was these words and never answered.
    pub(crate) fn unsure(&self, session: &str, words: &str) -> bool {
        self.messages.get(session).is_some_and(|m| m.words == words)
    }

    /// Whether that message landed: queued, or logged after what was held.
    /// `files` are the names of what was attached.
    pub(crate) fn landed(
        &self,
        session: &str,
        text: &str,
        files: &[&str],
        queued: &[QueuedMessage],
        logged: &[Arc<AgentEvent>],
    ) -> bool {
        let Some(last) = self.messages.get(session) else {
            return false;
        };
        let older: HashSet<&str> = last
            .queued
            .iter()
            .filter(|(_, t)| t == text)
            .map(|(id, _)| id.as_str())
            .collect();
        if queued.iter().any(|q| q.text == text && !older.contains(q.id.as_str())) {
            return true;
        }
        // The same words queued before it are logged under a new id once they go.
        let gone = older.len() - queued.iter().filter(|q| older.contains(q.id.as_str())).count();
        let since = logged
            .iter()
            .rposition(|e| last.held.contains(&e.id))
            .map_or(0, |at| at + 1);
        let same = |event: &&Arc<AgentEvent>| match &event.payload {
            P::UserMessage {
                text: said,
                images,
                from: None,
                ..
            } => {
                if said == text {
                    return files.is_empty() || !images.is_empty();
                }
                // The core names a file on a line after the words, or alone.
                let names = if text.trim().is_empty() {
                    String::new()
                } else {
                    format!("{text}\n")
                };
                said.strip_prefix(&names)
                    .is_some_and(|rest| files.iter().any(|f| rest.contains(f)))
            }
            _ => false,
        };
        logged[since..].iter().filter(same).count() > gone
    }
}

/// What came of asking after a start.
pub(crate) enum Landed {
    /// It made this session.
    Made(Box<SessionSnapshot>),
    /// It made none, so it goes again under the id it had: a server answers a
    /// second start of one id with the first's session.
    Again(String),
    /// Its row is there and it never ran.
    Fresh,
}

/// How a start by [`Store::start_once`] came out.
pub enum Started {
    /// An earlier try had made it after all.
    Already(Box<SessionSnapshot>),
    Answered(Value),
}

impl Store {
    /// The last start from `from`, where it was these words, never answered, and
    /// its server can be asked.
    pub(crate) fn unsure_start(&self, from: StartFrom, words: &str) -> Option<Start> {
        let start = self.sends.lost.starts.get(&from).filter(|s| s.words == words)?;
        let reachable = match start.server.as_str() {
            LOCAL => self.link == crate::Link::Up,
            server => self.servers.reaches(server),
        };
        reachable.then(|| start.clone())
    }

    /// Asks whether that start landed. The row alone proves nothing, written
    /// before the agent starts: only the log does.
    pub(crate) fn landed_start(
        &mut self,
        start: Start,
        then: impl FnOnce(&mut Store, Result<Landed, String>) + Send + 'static,
    ) {
        let args = json!({ "sessionId": start.session, "turns": FIRST_TURNS });
        self.call_server(start.server, "get_session_by_id", args, move |store, reply| {
            let made =
                reply.and_then(|r| serde_json::from_value::<Option<SessionSnapshot>>(r).map_err(|e| e.to_string()));
            let landed = made.and_then(|made| {
                let Some(made) = made else {
                    return Ok(Landed::Again(start.session));
                };
                if made.events.iter().any(|e| matches!(e.payload, P::UserMessage { .. })) {
                    return Ok(Landed::Made(Box::new(made)));
                }
                let running = made.index_item.status == SessionStatus::InProgress;
                match running || store.now - start.at < STARTING_MS {
                    true => Err("The task is still starting. Try again in a moment.".into()),
                    false => Ok(Landed::Fresh),
                }
            });
            then(store, landed);
        });
    }

    /// Starts a task with `cmd`, unless the last start from this place was the
    /// same, went unanswered and landed: then that one's session is the answer.
    pub fn start_once(
        &mut self,
        from: StartFrom,
        words: String,
        server: ServerId,
        cmd: &'static str,
        args: Value,
        then: impl FnOnce(&mut Store, Result<Started, String>) + Send + 'static,
    ) {
        let unsure = self.unsure_start(from, &words);
        let go = move |store: &mut Store, landed: Result<Landed, String>| {
            let again = match landed {
                Err(e) => return then(store, Err(e)),
                Ok(Landed::Made(made)) => {
                    store.sends.lost.answered(&made.index_item.session_id, None);
                    return then(store, Ok(Started::Already(made)));
                }
                Ok(Landed::Again(id)) => Some(id),
                Ok(Landed::Fresh) => None,
            };
            let session = again.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            let mut args = args;
            args["sessionId"] = session.clone().into();
            store.sends.lost.starting(from, &words, &server, &session, store.now);
            store.call_server(server, cmd, args, move |store, reply| {
                store
                    .sends
                    .lost
                    .answered(&session, reply.as_ref().err().map(String::as_str));
                then(store, reply.map(Started::Answered));
            });
        };
        match unsure {
            Some(start) => self.landed_start(start, go),
            None => go(self, Ok(Landed::Fresh)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Asked, event, session_json};

    const LOST: &str = "lost the connection to box";

    fn prompt(id: &str, text: &str, images: usize) -> Arc<AgentEvent> {
        let image = json!({ "path": null, "url": null, "mimeType": null });
        let said = json!({ "type": "user_message", "text": text, "images": vec![image; images] });
        Arc::new(event(id, 0, said))
    }

    fn queued(id: &str) -> QueuedMessage {
        let q = json!({ "id": id, "sessionId": "s", "text": "ok", "attachmentPaths": [] });
        serde_json::from_value(q).unwrap()
    }

    #[test]
    fn a_message_is_asked_after_only_where_the_server_never_answered() {
        let mut lost = Lost::default();
        lost.sending("s", "hi", HashSet::new(), &[]);
        assert!(!lost.unsure("s", "other"));
        lost.answered("s", Some(LOST));
        assert!(lost.unsure("s", "hi"));
        lost.answered("s", Some("This task is settled."));
        assert!(!lost.unsure("s", "hi"));
        lost.sending("s", "hi", HashSet::new(), &[]);
        lost.answered("s", None);
        assert!(!lost.unsure("s", "hi"));
    }

    #[test]
    fn it_landed_where_the_log_holds_it_after_what_was_held_or_the_queue_does() {
        let mut lost = Lost::default();
        lost.sending("s", "ok", HashSet::from(["old".into()]), &[queued("q1")]);
        let landed = |logged: &[Arc<AgentEvent>], q: &[QueuedMessage]| lost.landed("s", "ok", &[], q, logged);
        let old = prompt("old", "ok", 0);
        assert!(!landed(std::slice::from_ref(&old), &[]));
        assert!(landed(&[old.clone(), prompt("new", "ok", 0)], &[queued("q1")]));
        let sent = prompt("q1 sent", "ok", 0);
        assert!(
            !landed(&[old.clone(), sent.clone()], &[]),
            "the older one, sent meanwhile"
        );
        assert!(landed(&[old.clone(), sent, prompt("new", "ok", 0)], &[]));
        assert!(!landed(&[old, prompt("new", "ok then", 0)], &[]));
        assert!(!landed(&[], &[queued("q1")]));
        assert!(landed(&[], &[queued("q2")]));
    }

    #[test]
    fn one_with_a_file_is_known_by_its_words_and_the_file_beside_them() {
        let mut lost = Lost::default();
        lost.sending("s", &words_of("look", &["/a.png".into()]), HashSet::new(), &[]);
        assert!(!lost.unsure("s", "look"));
        let landed =
            |text, file: &str, said, images| lost.landed("s", text, &[file], &[], &[prompt("n", said, images)]);
        assert!(!landed("look", "a.png", "look", 0));
        assert!(landed("look", "a.png", "look", 1));
        assert!(landed("look", "a.txt", "look\n@/up/a.txt", 0));
        assert!(!landed("look", "a.txt", "look at a.txt", 0));
        assert!(landed("", "a.txt", "@/up/a.txt", 0));
        assert!(!landed("", "a.txt", "something else", 0));
        assert!(landed("", "a.png", "", 1));
    }

    /// Starts `words` from an issue, and answers what the store then asked.
    fn start(store: &mut Store, words: &str) -> Asked {
        store.start_once(
            StartFrom::Issue,
            words.into(),
            LOCAL.into(),
            "send_msg",
            json!({}),
            |store, out| {
                store.error = Some(match out {
                    Ok(Started::Already(made)) => format!("made {}", made.index_item.session_id),
                    Ok(Started::Answered(answer)) => answer.to_string(),
                    Err(e) => e,
                });
            },
        );
        Asked::next(store)
    }

    /// One whose reply was lost, and the id it went under.
    fn lose(store: &mut Store) -> String {
        let sent = start(store, "w");
        let id = sent.args["sessionId"].as_str().unwrap().to_string();
        sent.fails(store, LOST);
        id
    }

    fn up() -> Store {
        let mut store = Store::default();
        store.connected();
        store.take_effects();
        store
    }

    fn row(id: &str, events: Value) -> Value {
        let mut row = session_json(id, "One", "2026-01-01T00:00:00Z", Value::Null);
        row["events"] = events;
        row
    }

    #[test]
    fn a_lost_start_opens_the_task_it_made_rather_than_another() {
        let mut store = up();
        let lost = lose(&mut store);
        let asked = start(&mut store, "w");
        assert_eq!(
            (asked.cmd, asked.args["sessionId"].as_str()),
            ("get_session_by_id", Some(&*lost))
        );
        let said = crate::fixture::event_json(&lost, "p", 0, json!({ "type": "user_message", "text": "w" }));
        asked.answers(&mut store, row(&lost, json!([said])));
        assert_eq!(store.error.as_deref(), Some(&*format!("made {lost}")));
        assert!(store.take_effects().is_empty(), "nothing is sent");
        assert_eq!(start(&mut store, "w").cmd, "send_msg", "a third time is a new task");
    }

    #[test]
    fn a_lost_start_goes_again_under_its_first_id_where_nothing_was_made() {
        let mut store = up();
        let lost = lose(&mut store);
        start(&mut store, "w").answers(&mut store, Value::Null);
        let again = Asked::next(&mut store);
        assert_eq!(
            (again.cmd, again.args["sessionId"].as_str()),
            ("send_msg", Some(&*lost))
        );
        again.fails(&mut store, LOST);
        let other = start(&mut store, "x");
        assert_eq!(other.cmd, "send_msg", "other words are another task");
        other.fails(&mut store, "no such branch");
        assert!(
            store.unsure_start(StartFrom::Issue, "x").is_none(),
            "a refusal is an answer"
        );
    }

    #[test]
    fn a_start_whose_row_is_there_and_prompt_is_not_is_waited_for() {
        let mut store = up();
        let lost = lose(&mut store);
        start(&mut store, "w").answers(&mut store, row(&lost, json!([])));
        assert!(store.error.as_deref().unwrap().contains("still starting"));
        store.now += 61_000;
        start(&mut store, "w").answers(&mut store, row(&lost, json!([])));
        assert_eq!(Asked::next(&mut store).cmd, "send_msg");
    }

    #[test]
    fn a_start_is_not_asked_after_while_its_server_is_down() {
        let mut store = up();
        lose(&mut store);
        store.dropped("gone".into());
        assert!(store.unsure_start(StartFrom::Issue, "w").is_none());
    }

    #[test]
    fn being_offline_explains_a_server_out_of_reach_and_nothing_else() {
        let mut store = Store::default();
        store.say("could not reach ws://vps: IO error");
        assert!(store.error.is_some(), "there is a network");
        store.event("network_changed", &json!(true));
        assert_eq!(store.error, None, "the offline line says it");
        for why in ["Lost the connection to vps", "vps is not connected", "dns error: no"] {
            store.say(why);
            assert_eq!(store.error, None, "{why}");
        }
        store.say("Attach a project first.");
        assert!(store.error.is_some());
        store.event("network_changed", &json!(true));
        assert!(store.error.is_some());
        store.connected();
        let asked = Asked::all(&mut store).into_iter().find(|a| a.cmd == "network_offline");
        asked.unwrap().answers(&mut store, false.into());
        store.say(LOST);
        assert_eq!(store.error.as_deref(), Some(LOST));
    }
}
