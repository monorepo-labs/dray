//! Sends whose server never answered. One may have landed all the same, so
//! sending its words again asks that server first.

use std::collections::{HashMap, HashSet};

use dray_core::events::{AgentEvent, AgentEventPayload as P, ReplyRef};
use dray_core::session::QueuedMessage;
use dray_core::store::{SessionSnapshot, SessionStatus};
use serde_json::{Value, json};

use crate::servers::{LOCAL, ServerId};
use crate::{FIRST_TURNS, Prompt, Store};

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;

/// How long a message that left may take to reach the log, its agent having to
/// start again first.
const LANDING_MS: i64 = 10_000;

/// Where a task is started from. Each place remembers its last start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartFrom {
    Task,
    Issue,
    Pr,
}

struct Message {
    /// The send's own row, which names it.
    row: String,
    text: String,
    files: Vec<String>,
    reply_to: Option<ReplyRef>,
    pressed: bool,
    /// The events and queued prompts held as it went, which tell it from an older one.
    held: HashSet<String>,
    queued: Vec<(String, String)>,
    sent_at: i64,
    /// Whether it left this app at all.
    left: bool,
    /// When it failed with no answer. `None` while it is out.
    back: Option<u64>,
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
    /// Oldest first.
    messages: HashMap<String, Vec<Message>>,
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
    /// Remembers a message as it goes out. `at` is when it was sent, by the
    /// count `back` is in, and `now` by the clock.
    pub(crate) fn sending(
        &mut self,
        (session, row): (&str, &str),
        prompt: &Prompt,
        (at, now): (u64, i64),
        held: HashSet<String>,
        queued: &[QueuedMessage],
    ) {
        let messages = self.messages.entry(session.into()).or_default();
        // One back in the box before this left it has been asked after, or its
        // words were taken out. A button's prompt never emptied the box.
        messages.retain(|m| !m.back.is_some_and(|back| back < at) || (prompt.pressed && !m.pressed));
        messages.push(Message {
            row: row.into(),
            text: prompt.text.clone(),
            files: prompt.attachments.iter().map(|a| a.path.clone()).collect(),
            reply_to: prompt.reply_to.clone(),
            pressed: prompt.pressed,
            held,
            queued: queued.iter().map(|q| (q.id.clone(), q.text.clone())).collect(),
            sent_at: now,
            left: true,
            back: None,
        });
    }

    /// A message is over: kept, as failed at `now`, only where nothing answered it.
    pub(crate) fn over(&mut self, session: &str, row: &str, error: Option<&str>, now: u64) {
        let Some(messages) = self.messages.get_mut(session) else {
            return;
        };
        match messages.iter_mut().find(|m| m.row == row) {
            Some(message) if error.is_some_and(unreached) => {
                message.back = Some(now);
                message.left = !error.is_some_and(|e| e.contains("is not connected"));
            }
            _ => messages.retain(|m| m.row != row),
        }
        if messages.is_empty() {
            self.messages.remove(session);
        }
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

    /// Forgets a start its server has answered. A refusal is an answer too: the
    /// log may hold the words, written before the agent takes them.
    pub(crate) fn answered(&mut self, session: &str, error: Option<&str>) {
        if !error.is_some_and(unreached) {
            self.starts.retain(|_, start| start.session != session);
        }
    }

    /// Whether `prompt`, sent at `at`, holds a message to `session` that came
    /// back before it with no answer.
    pub(crate) fn unsure(&self, session: &str, prompt: &Prompt, at: u64) -> bool {
        let messages = self.messages.get(session).into_iter().flatten();
        messages.into_iter().any(|m| m.held_by(prompt, at))
    }

    /// What was held as each such message went, bar the ones found already.
    pub(crate) fn unsure_held<'a>(
        &'a self,
        session: &str,
        asking: &'a Asking,
    ) -> impl Iterator<Item = &'a HashSet<String>> {
        let messages = self.messages.get(session).into_iter().flatten();
        messages.filter(|m| asking.after(m)).map(|m| &m.held)
    }

    /// Takes out of what is sent each such message that landed after all, by its
    /// server's queue and log. Answers how long to wait before reading them
    /// again, where one may still be on its way, or `None` once all is known.
    pub(crate) fn take_landed(
        &mut self,
        session: &str,
        asking: &mut Asking,
        now: i64,
        queued: &[QueuedMessage],
        logged: &[AgentEvent],
    ) -> Option<u64> {
        let messages = self.messages.get(session).map_or(&[][..], Vec::as_slice);
        let unsure: Vec<&Message> = messages.iter().filter(|m| asking.after(m)).collect();
        let mut landing = 0;
        for message in unsure {
            if message.landed(queued, logged, &mut asking.claimed) {
                asking.there.insert(message.row.clone());
                message.leave(&mut asking.prompt);
            } else if message.left {
                landing = landing.max(message.sent_at + LANDING_MS - now);
            }
        }
        let more = messages.iter().any(|m| asking.after(m));
        if landing > 0 && more {
            return Some(landing.min(1000) as u64);
        }
        // Forgotten only now: a read that fails leaves the reader with every
        // word, the landed ones too, and the next try has to find them again.
        for row in &asking.there {
            self.over(session, row, None, 0);
        }
        None
    }
}

/// A send that holds words which came back with no answer, while its server is
/// asked after them.
pub(crate) struct Asking {
    /// What is left to send.
    pub(crate) prompt: Prompt,
    at: u64,
    /// The rows found to have landed.
    there: HashSet<String>,
    claimed: HashSet<String>,
}

impl Asking {
    pub(crate) fn new(prompt: Prompt, at: u64) -> Asking {
        Asking {
            prompt,
            at,
            there: HashSet::new(),
            claimed: HashSet::new(),
        }
    }

    /// Whether any of what was sent was there already.
    pub(crate) fn found(&self) -> bool {
        !self.there.is_empty()
    }

    fn after(&self, message: &Message) -> bool {
        !self.there.contains(&message.row) && message.held_by(&self.prompt, self.at)
    }
}

impl Message {
    fn held_by(&self, prompt: &Prompt, at: u64) -> bool {
        let has = |file: &String| prompt.attachments.iter().any(|a| a.path == *file);
        self.pressed == prompt.pressed
            && self.back.is_some_and(|back| back < at)
            && self.files.iter().all(has)
            && without(&prompt.text, &self.text).is_some()
    }

    fn leave(&self, prompt: &mut Prompt) {
        if let Some(rest) = without(&prompt.text, &self.text) {
            prompt.text = rest;
        }
        prompt.attachments.retain(|a| !self.files.contains(&a.path));
        if prompt.reply_to == self.reply_to {
            prompt.reply_to = None;
        }
    }

    /// Whether it is queued, or logged after what was held. Each place counts
    /// for one message alone, so two of the same words need two: it goes in `claimed`.
    fn landed(&self, queued: &[QueuedMessage], logged: &[AgentEvent], claimed: &mut HashSet<String>) -> bool {
        let text = self.text.as_str();
        let older: HashSet<&str> = self
            .queued
            .iter()
            .filter(|(_, t)| t == text)
            .map(|(id, _)| id.as_str())
            .collect();
        let waits = |q: &&QueuedMessage| q.text == text && !older.contains(q.id.as_str()) && !claimed.contains(&q.id);
        if let Some(waits) = queued.iter().find(waits) {
            claimed.insert(waits.id.clone());
            return true;
        }
        // The same words queued before it are logged under a new id once they go.
        let gone = older.len() - queued.iter().filter(|q| older.contains(q.id.as_str())).count();
        let since = logged
            .iter()
            .rposition(|e| self.held.contains(&e.id))
            .map_or(0, |at| at + 1);
        // By name: its path is another where the file was uploaded.
        let files = self.files.iter().map(|f| f.rsplit(['/', '\\']).next().unwrap_or(f));
        let same = |event: &&AgentEvent| match &event.payload {
            P::UserMessage {
                text: said,
                images,
                from: None,
                ..
            } => {
                if said == text {
                    return self.files.is_empty() || !images.is_empty();
                }
                // The core names a file on a line after the words, or alone.
                let names = if text.trim().is_empty() {
                    String::new()
                } else {
                    format!("{text}\n")
                };
                said.strip_prefix(&names)
                    .is_some_and(|rest| files.clone().any(|f| rest.contains(f)))
            }
            _ => false,
        };
        let mut found = logged[since..].iter().filter(|e| !claimed.contains(&e.id)).filter(same);
        let Some(own) = found.nth(gone) else { return false };
        claimed.insert(own.id.clone());
        true
    }
}

/// `text` with the last whole lines that say `part` taken out. `None` where no
/// lines do: words edited since are another message.
fn without(text: &str, part: &str) -> Option<String> {
    if part.is_empty() {
        return Some(text.into());
    }
    let own_lines = |at: &usize| {
        let (before, after) = (&text[..*at], &text[at + part.len()..]);
        (before.is_empty() || before.ends_with('\n')) && (after.is_empty() || after.starts_with('\n'))
    };
    let at = text.rmatch_indices(part).map(|(at, _)| at).find(own_lines)?;
    let (before, after) = (text[..at].trim_end(), text[at + part.len()..].trim_start_matches('\n'));
    let join = if before.is_empty() || after.is_empty() {
        ""
    } else {
        "\n"
    };
    Some(format!("{before}{join}{after}"))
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

    fn prompt(id: &str, text: &str, images: usize) -> AgentEvent {
        let image = json!({ "path": null, "url": null, "mimeType": null });
        let said = json!({ "type": "user_message", "text": text, "images": vec![image; images] });
        event(id, 0, said)
    }

    fn queued(id: &str) -> QueuedMessage {
        let q = json!({ "id": id, "sessionId": "s", "text": "ok", "attachmentPaths": [] });
        serde_json::from_value(q).unwrap()
    }

    fn typed(text: &str, files: &[&str]) -> Prompt {
        let file = |path: &&str| {
            let of = json!({ "path": path, "name": path, "size": 1, "mime": null, "url": null, "isImage": false });
            serde_json::from_value(of).unwrap()
        };
        Prompt {
            text: text.into(),
            attachments: files.iter().map(file).collect(),
            ..Prompt::default()
        }
    }

    /// Those texts sent to `s` one by one, each back with no answer.
    fn lost(prompts: &[Prompt], held: &[&str], waiting: &[QueuedMessage]) -> Lost {
        let mut lost = Lost::default();
        for (prompt, row) in prompts.iter().zip(["0", "1", "2"]) {
            let held = held.iter().map(|id| id.to_string()).collect();
            lost.sending(("s", row), prompt, (0, 0), held, waiting);
        }
        for (_, row) in prompts.iter().zip(["0", "1", "2"]) {
            lost.over("s", row, Some(LOST), 1);
        }
        lost
    }

    /// What is left to send of `text`.
    fn left(mut lost: Lost, text: &str, logged: &[AgentEvent], waiting: &[QueuedMessage]) -> String {
        let mut asking = Asking::new(typed(text, &[]), 2);
        assert_eq!(lost.take_landed("s", &mut asking, LANDING_MS, waiting, logged), None);
        asking.prompt.text
    }

    #[test]
    fn a_message_is_asked_after_only_where_the_server_never_answered() {
        let hi = typed("hi", &[]);
        let mut out = Lost::default();
        out.sending(("s", "r"), &hi, (0, 0), HashSet::new(), &[]);
        assert!(!out.unsure("s", &hi, 9), "still out");
        out.over("s", "r", Some("This task is settled."), 1);
        assert!(!out.unsure("s", &hi, 2));
        out.sending(("s", "r"), &hi, (0, 0), HashSet::new(), &[]);
        out.over("s", "r", None, 1);
        assert!(!out.unsure("s", &hi, 2));

        let out = lost(std::slice::from_ref(&hi), &[], &[]);
        assert!(out.unsure("s", &hi, 2));
        assert!(!out.unsure("s", &hi, 0), "typed before the first came back");
        assert!(!out.unsure("t", &hi, 2));
        assert!(!out.unsure("s", &typed("other", &[]), 2));
        assert!(!out.unsure("s", &typed("hi there", &[]), 2), "edited since");
        assert!(out.unsure("s", &typed("typed since\nhi", &[]), 2));
        assert!(out.unsure("s", &typed("typed\nhi\nafter", &[]), 2));
        let button = Prompt {
            pressed: true,
            ..typed("hi", &[])
        };
        assert!(!out.unsure("s", &button, 2), "the box still holds it");
    }

    #[test]
    fn a_later_send_forgets_what_the_reader_took_out_of_the_box() {
        let (hi, other) = (typed("hi", &[]), typed("other", &[]));
        let button = Prompt {
            pressed: true,
            ..typed("commit", &[])
        };
        let mut out = lost(std::slice::from_ref(&hi), &[], &[]);
        out.sending(("s", "b"), &button, (2, 0), HashSet::new(), &[]);
        assert!(out.unsure("s", &hi, 3), "a button's prompt leaves the box as it is");
        out.sending(("s", "o"), &other, (0, 0), HashSet::new(), &[]);
        assert!(out.unsure("s", &hi, 3), "one in line behind it knew nothing of it");
        out.sending(("s", "p"), &other, (2, 0), HashSet::new(), &[]);
        assert!(!out.unsure("s", &hi, 3));
    }

    #[test]
    fn it_landed_where_the_log_holds_it_after_what_was_held_or_the_queue_does() {
        let landed = |logged: &[AgentEvent], waiting: &[QueuedMessage]| {
            let out = lost(&[typed("ok", &[])], &["old"], &[queued("q1")]);
            left(out, "ok", logged, waiting).is_empty()
        };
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
    fn only_what_landed_is_taken_out_of_what_is_sent() {
        let two = || lost(&[typed("one", &[]), typed("two\nlines", &[])], &[], &[]);
        let (one, both) = (prompt("1", "one", 0), prompt("2", "two\nlines", 0));
        let box_of = "typed since\none\ntwo\nlines";
        assert_eq!(left(two(), box_of, &[], &[]), box_of);
        assert_eq!(
            left(two(), box_of, std::slice::from_ref(&one), &[]),
            "typed since\ntwo\nlines"
        );
        assert_eq!(
            left(two(), box_of, std::slice::from_ref(&both), &[]),
            "typed since\none"
        );
        assert_eq!(left(two(), box_of, &[one.clone(), both.clone()], &[]), "typed since");
        assert_eq!(left(two(), "one\ntwo\nlines", &[one, both], &[]), "");
    }

    #[test]
    fn the_same_words_lost_twice_count_twice() {
        let twice = || lost(&[typed("ok", &[]), typed("ok", &[])], &[], &[]);
        let (one, two) = (prompt("1", "ok", 0), prompt("2", "ok", 0));
        assert_eq!(left(twice(), "ok\nok", std::slice::from_ref(&one), &[]), "ok");
        assert_eq!(left(twice(), "ok\nok", &[one.clone(), two], &[]), "");
        assert_eq!(left(twice(), "ok\nok", &[one], &[queued("q")]), "");
    }

    #[test]
    fn one_with_a_file_is_known_by_its_words_and_the_file_beside_them() {
        let landed = |text, file: &str, said, images| {
            let path = format!("/{file}");
            let mut out = lost(&[typed(text, &[&path])], &[], &[]);
            assert!(!out.unsure("s", &typed(text, &[]), 2), "without its file it is another");
            let mut asking = Asking::new(typed(text, &[&path, "/b.txt"]), 2);
            out.take_landed("s", &mut asking, LANDING_MS, &[], &[prompt("n", said, images)]);
            let (landed, sent) = (asking.found(), asking.prompt);
            let files: Vec<_> = sent.attachments.iter().map(|a| a.path.as_str()).collect();
            match landed {
                true => assert_eq!((&*sent.text, files), ("", vec!["/b.txt"])),
                false => assert_eq!((&*sent.text, files.len()), (text, 2)),
            }
            landed
        };
        assert!(!landed("look", "a.png", "look", 0));
        assert!(landed("look", "a.png", "look", 1));
        assert!(landed("look", "a.txt", "look\n@/up/a.txt", 0));
        assert!(!landed("look", "a.txt", "look at a.txt", 0));
        assert!(landed("", "a.txt", "@/up/a.txt", 0));
        assert!(!landed("", "a.txt", "something else", 0));
        assert!(landed("", "a.png", "", 1));
    }

    #[test]
    fn it_is_waited_for_a_moment_where_it_may_still_be_landing() {
        let slow = typed("slow", &[]);
        let mut out = lost(std::slice::from_ref(&slow), &[], &[]);
        let mut asking = Asking::new(slow, 2);
        assert_eq!(out.take_landed("s", &mut asking, 3000, &[], &[]), Some(1000));
        assert_eq!(out.take_landed("s", &mut asking, 9600, &[], &[]), Some(400));
        assert_eq!(
            out.take_landed("s", &mut asking, 9700, &[], &[prompt("n", "slow", 0)]),
            None
        );
        assert_eq!(asking.prompt.text, "");

        let gone = typed("gone", &[]);
        let mut out = Lost::default();
        out.sending(("s", "r"), &gone, (0, 0), HashSet::new(), &[]);
        out.over("s", "r", Some("box is not connected"), 1);
        let mut asking = Asking::new(gone, 2);
        assert_eq!(out.take_landed("s", &mut asking, 0, &[], &[]), None, "it never left");
        assert_eq!(asking.prompt.text, "gone");
    }

    #[test]
    fn words_the_server_is_asked_after_in_vain_are_asked_after_again_whole() {
        let mut out = lost(&[typed("one", &[]), typed("two", &[])], &[], &[]);
        let both = || Asking::new(typed("one\ntwo", &[]), 2);
        let logged = [prompt("n", "one", 0)];
        let mut asking = both();
        assert!(out.take_landed("s", &mut asking, 0, &[], &logged).is_some());
        assert_eq!(asking.prompt.text, "two");
        // The next read fails, so the reader has both again.
        let mut again = both();
        assert_eq!(out.take_landed("s", &mut again, LANDING_MS, &[], &logged), None);
        assert_eq!(again.prompt.text, "two");
        assert!(!out.unsure("s", &typed("one", &[]), 3), "forgotten once told");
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
