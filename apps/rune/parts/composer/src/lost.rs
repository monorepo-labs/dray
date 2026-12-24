//! A send whose server never answered may have landed all the same, so the same
//! words sent again ask that server first (`lib/lostSends.ts`, #2494).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};

/// How long a session with no prompt in its log may still be starting.
const STARTING_MS: i64 = 60_000;

pub const STARTING: &str = "The task is still starting. Try again in a moment.";

/// A prompt waiting on a turn: its id and its text.
pub type Queued = (String, String);

#[derive(Default)]
pub struct Lost {
    messages: HashMap<String, Message>,
    start: Option<Start>,
}

struct Message {
    words: String,
    held: HashSet<String>,
    queued: Vec<Queued>,
}

/// The last task started here. Its words name the prompt, the place and the
/// agent, never the model or worktree: a pick changed meanwhile must not run the
/// same words twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    words: String,
    pub server: String,
    pub session: String,
    at: i64,
}

/// What its server says of a start that was never answered.
#[derive(Debug, PartialEq)]
pub enum Landed {
    Made,
    /// Nothing was made. Sent again under the same id, which its server starts once.
    Again,
    /// A row with no prompt, long past starting: another id is wanted.
    Dead,
    Starting,
}

/// What tells one send from another: its text and what is attached.
pub fn words_of(text: &str, paths: &[String]) -> String {
    let mut words = text.to_string();
    for path in paths {
        words.push('\n');
        words.push_str(path);
    }
    words
}

/// Whether a call failed without its server being heard from.
pub fn unreached(error: &str) -> bool {
    let said = [
        "is not connected",
        "lost the connection to",
        "connection closed before the server answered",
    ];
    said.iter().any(|s| error.contains(s))
}

impl Lost {
    /// Remembers a message as it goes out, with the ids of the events and the
    /// queued prompts held then, which tell this send from an older one.
    pub fn sending(
        &mut self,
        session: &str,
        words: String,
        held: impl IntoIterator<Item = String>,
        queued: Vec<Queued>,
    ) {
        let held = held.into_iter().collect();
        self.messages.insert(session.into(), Message { words, held, queued });
    }

    pub fn starting(&mut self, words: String, server: &str, session: &str, now: i64) {
        self.start = Some(Start {
            words,
            server: server.into(),
            session: session.into(),
            at: now,
        });
    }

    /// Forgets a session's send once its server has answered. A refusal is an
    /// answer too: its log may hold the words, written before the agent takes them.
    pub fn answered(&mut self, session: &str, error: Option<&str>) {
        if error.is_some_and(unreached) {
            return;
        }
        self.messages.remove(session);
        self.start.take_if(|s| s.session == session);
    }

    /// Whether the last message to `session` was these words and never answered.
    pub fn unsure(&self, session: &str, words: &str) -> bool {
        self.messages.get(session).is_some_and(|m| m.words == words)
    }

    /// Whether that message landed: queued there, or logged after what was held.
    /// `files` are the names of what was attached.
    pub fn landed(
        &self,
        session: &str,
        text: &str,
        files: &[String],
        queued: &[Queued],
        logged: &[Arc<AgentEvent>],
    ) -> bool {
        let Some(last) = self.messages.get(session) else {
            return false;
        };
        let older: HashSet<&str> = last
            .queued
            .iter()
            .filter(|q| q.1 == text)
            .map(|q| q.0.as_str())
            .collect();
        if queued.iter().any(|q| q.1 == text && !older.contains(q.0.as_str())) {
            return true;
        }
        // The same words queued before it are logged under a new id once they go.
        let gone = older.len() - queued.iter().filter(|q| older.contains(q.0.as_str())).count();
        let since = logged
            .iter()
            .rposition(|e| last.held.contains(&e.id))
            .map_or(0, |i| i + 1);
        let found = logged[since..].iter().filter(|e| names(e, text, files)).count();
        found > gone
    }

    /// The last start, where it was these words and was never answered.
    pub fn unsure_start(&self, words: &str) -> Option<&Start> {
        self.start.as_ref().filter(|s| s.words == words)
    }
}

impl Start {
    /// Reads the server's word on it. The row alone proves nothing, written
    /// before the agent starts: only the log does.
    pub fn read(&self, made: Option<(bool, &[Arc<AgentEvent>])>, now: i64) -> Landed {
        let Some((running, events)) = made else {
            return Landed::Again;
        };
        if events.iter().any(|e| matches!(e.payload, P::UserMessage { .. })) {
            Landed::Made
        } else if running || now - self.at < STARTING_MS {
            Landed::Starting
        } else {
            Landed::Dead
        }
    }
}

/// Whether a logged event is this prompt, sent by hand.
fn names(event: &AgentEvent, said: &str, files: &[String]) -> bool {
    let P::UserMessage {
        text,
        images,
        from: None,
        ..
    } = &event.payload
    else {
        return false;
    };
    if text == said {
        return files.is_empty() || !images.is_empty();
    }
    // The server names a file on a line after the words, or alone.
    let words = if said.trim().is_empty() {
        String::new()
    } else {
        format!("{said}\n")
    };
    let rest = text.strip_prefix(&words);
    rest.is_some_and(|rest| files.iter().any(|f| rest.contains(f.as_str())))
}

/// `lostSends.test.ts`, case for case.
#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::json;
    use ui_base::store::fixture::event_json;

    const LOST: &str = "lost the connection to box";

    fn prompt(id: &str, text: &str, images: usize) -> Arc<AgentEvent> {
        let image = json!({ "path": null, "url": null, "mimeType": null });
        let payload = json!({ "type": "user_message", "text": text, "images": vec![image; images] });
        Arc::new(serde_json::from_value(event_json("s", id, 0, payload)).expect("a prompt"))
    }

    fn queued(id: &str, text: &str) -> Queued {
        (id.into(), text.into())
    }

    #[test]
    fn a_message_is_asked_after_only_where_the_server_never_answered() {
        let mut lost = Lost::default();
        lost.sending("s", "hi".into(), [], vec![]);
        assert!(!lost.unsure("s", "other"));
        lost.answered("s", Some(LOST));
        assert!(lost.unsure("s", "hi"));
        lost.answered("s", Some("This task is settled."));
        assert!(!lost.unsure("s", "hi"));
        lost.sending("s", "hi".into(), [], vec![]);
        lost.answered("s", None);
        assert!(!lost.unsure("s", "hi"));
    }

    #[test]
    fn it_landed_where_the_log_holds_it_after_what_was_held_or_the_queue_does() {
        let mut lost = Lost::default();
        lost.sending("s", "ok".into(), ["old".into()], vec![queued("q1", "ok")]);
        let landed = |logged: &[Arc<AgentEvent>], waiting: &[Queued]| lost.landed("s", "ok", &[], waiting, logged);
        let old = prompt("old", "ok", 0);
        let new = prompt("new", "ok", 0);
        let went = prompt("q1 sent", "ok", 0);
        assert!(!landed(std::slice::from_ref(&old), &[]));
        assert!(landed(&[old.clone(), new.clone()], &[queued("q1", "ok")]));
        assert!(
            !landed(&[old.clone(), went.clone()], &[]),
            "the older one, sent meanwhile"
        );
        assert!(landed(&[old.clone(), went, new], &[]));
        assert!(!landed(&[old, prompt("new", "ok then", 0)], &[]));
        assert!(!landed(&[], &[queued("q1", "ok")]));
        assert!(landed(&[], &[queued("q2", "ok")]));
    }

    #[test]
    fn one_with_a_file_is_known_by_its_words_and_the_file_beside_them() {
        let mut lost = Lost::default();
        lost.sending("s", words_of("look", &["/a.png".into()]), [], vec![]);
        assert!(!lost.unsure("s", "look"));
        let landed = |text: &str, file: &str, logged| lost.landed("s", text, &[file.into()], &[], &[logged]);
        assert!(!landed("look", "a.png", prompt("n", "look", 0)));
        assert!(landed("look", "a.png", prompt("n", "look", 1)));
        assert!(landed("look", "a.txt", prompt("n", "look\n@/up/a.txt", 0)));
        assert!(!landed("look", "a.txt", prompt("n", "look at a.txt", 0)));
        assert!(landed("", "a.txt", prompt("n", "@/up/a.txt", 0)));
        assert!(!landed("", "a.txt", prompt("n", "something else", 0)));
        assert!(landed("", "a.png", prompt("n", "", 1)));
    }

    #[test]
    fn a_start_is_read_off_its_log_and_never_its_row() {
        let mut lost = Lost::default();
        lost.starting("w".into(), "box", "id", 0);
        lost.answered("id", Some(LOST));
        assert!(lost.unsure_start("x").is_none());
        let start = lost.unsure_start("w").unwrap().clone();
        assert_eq!(start.read(None, 1), Landed::Again);
        assert_eq!(start.read(Some((true, &[prompt("p", "w", 0)])), 1), Landed::Made);
        assert_eq!(start.read(Some((false, &[])), 1), Landed::Starting);
        assert_eq!(start.read(Some((false, &[])), 61_000), Landed::Dead);
        assert_eq!(start.read(Some((true, &[])), 61_000), Landed::Starting);
        lost.answered("id", Some("no such branch"));
        assert!(lost.unsure_start("w").is_none());
    }
}
