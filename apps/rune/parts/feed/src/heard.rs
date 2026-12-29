//! The last words of each chat with something unread, read off its server.
//! Nothing here is stored: a restart reads them again.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use ui_base::dray_core::events::{AgentEvent, AgentEventPayload as P};
use ui_base::{App, error_text, json};

use crate::State;

#[derive(Default)]
pub struct Heard {
    chats: HashMap<String, Chat>,
    /// Turns that ended while the app watched, by chat.
    ends: HashMap<String, u64>,
    /// Moves with anything [`Heard::said`] answers.
    pub version: u64,
}

/// What a chat's words were read for: its entry as last written, and its turns.
type Stamp = (String, u64);

#[derive(Default)]
struct Chat {
    asked: Stamp,
    reading: bool,
    failed: bool,
    said: Vec<Said>,
}

/// What the last message of a turn said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub event: String,
    pub at: String,
    pub text: String,
    /// The task whose news the turn was about, by id and title.
    pub about: Option<(String, String)>,
    /// The reader has dealt with it here.
    pub through: bool,
}

/// A chat to hear from.
pub struct Unread {
    pub id: String,
    pub modified: String,
    pub bot: bool,
}

impl Heard {
    /// The turns of `chat` the reader has not dealt with, oldest first.
    pub fn said(&self, chat: &str) -> impl Iterator<Item = &Said> {
        let all = self.chats.get(chat).map_or(&[][..], |c| &c.said);
        all.iter().filter(|s| !s.through)
    }

    /// A message of `chat`, dealt with or not.
    pub fn message(&self, chat: &str, event: &str) -> Option<&Said> {
        self.chats.get(chat)?.said.iter().find(|s| s.event == event)
    }

    /// Notes whether the reader has dealt with a message, and answers whether
    /// that leaves nothing of its chat's.
    pub fn deal(&mut self, chat: &str, event: &str, through: bool) -> bool {
        let Some(chat) = self.chats.get_mut(chat) else {
            return through;
        };
        if let Some(said) = chat.said.iter_mut().find(|s| s.event == event) {
            self.version += u64::from(said.through != through);
            said.through = through;
        }
        chat.said.iter().all(|s| s.through)
    }

    /// A turn of `chat` ended, so it has new last words.
    pub fn ended(&mut self, chat: &str) {
        *self.ends.entry(chat.into()).or_default() += 1;
        self.version += 1;
    }

    /// Reads that failed are worth another try.
    pub fn retry(&mut self) {
        let failed = self.chats.values_mut().filter(|c| c.failed);
        failed.for_each(|c| c.asked = Stamp::default());
        self.version += 1;
    }
}

/// How many chats are read at once, or a morning's worth would all be asked for together.
const AT_ONCE: usize = 4;

/// Reads the words of every chat in `unread` that has said more since, the
/// newest first, and lets go of the rest.
pub fn follow(app: &mut App, mut unread: Vec<Unread>) {
    unread.sort_by(|a, b| b.modified.cmp(&a.modified));
    let heard = &mut app.part_mut::<State>().heard;
    let still: HashSet<&str> = unread.iter().map(|u| u.id.as_str()).collect();
    let held = heard.chats.len();
    heard.chats.retain(|id, _| still.contains(id.as_str()));
    heard.version += u64::from(heard.chats.len() != held);
    for chat in unread {
        let heard = &mut app.part_mut::<State>().heard;
        let ends = heard.ends.get(&chat.id).copied().unwrap_or_default();
        let stamp = (chat.modified, ends);
        if heard.chats.values().filter(|c| c.reading).count() >= AT_ONCE {
            return;
        }
        let held = heard.chats.entry(chat.id.clone()).or_default();
        if held.asked == stamp {
            continue;
        }
        (held.asked, held.reading) = (stamp.clone(), true);
        let args = match chat.bot {
            true => json!({ "sessionId": chat.id, "turns": 2, "bot": true }),
            false => json!({ "sessionId": chat.id, "turns": 2, "lite": true }),
        };
        app.call("get_session_by_id", args, move |app, reply, _| {
            let heard = &mut app.part_mut::<State>().heard;
            // Another read may be waiting for this one's place.
            heard.version += 1;
            // Read since, or another turn of it is on its way.
            let Some(held) = heard.chats.get_mut(&chat.id).filter(|c| c.asked == stamp) else {
                return;
            };
            (held.failed, held.reading) = (reply.is_err(), false);
            match reply {
                Ok(snapshot) => {
                    let news = last_words(&events(&snapshot));
                    let news = news.filter(|s| held.said.iter().all(|had| had.event != s.event));
                    held.said.extend(news);
                }
                Err(e) => log::warn!("could not read a chat for the Feed: {}", error_text(&e)),
            }
        });
    }
}

/// The events of a transcript that can tell what was said last. One a newer
/// server writes some other way is left out.
fn events(snapshot: &Value) -> Vec<AgentEvent> {
    const TOLD: [&str; 3] = ["user_message", "assistant_text", "turn_completed"];
    let all = snapshot["events"].as_array().into_iter().flatten();
    all.filter(|e| e["payload"]["type"].as_str().is_some_and(|t| TOLD.contains(&t)))
        .filter_map(|e| serde_json::from_value(e.clone()).ok())
        .collect()
}

/// What the last turn that ended said last. None where it ended without words.
fn last_words(events: &[AgentEvent]) -> Option<Said> {
    let main: Vec<&AgentEvent> = events.iter().filter(|e| e.subagent.is_none()).collect();
    let ends = |e: &&AgentEvent| matches!(e.payload, P::TurnCompleted { .. });
    let end = main.iter().rposition(ends)?;
    let start = main[..end].iter().rposition(ends).map_or(0, |at| at + 1);
    let turn = &main[start..end];
    let (event, text) = turn.iter().rev().find_map(|e| match &e.payload {
        P::AssistantText { text, .. } if !text.trim().is_empty() => Some((e.id.clone(), text.clone())),
        _ => None,
    })?;
    let asked = turn.iter().rev().find_map(|e| match &e.payload {
        P::UserMessage { from, .. } => Some(from.as_ref()),
        _ => None,
    });
    // Another bot's message, or a routine's, is no task.
    let task = asked
        .flatten()
        .filter(|f| f.bot_id.is_none() && f.routine != Some(true));
    Some(Said {
        event,
        at: main[end].ts.clone(),
        text,
        about: task.map(|f| (f.session_id.clone(), f.title.clone())),
        through: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::event_json;

    fn told(payloads: &[Value]) -> Option<Said> {
        let event = |(i, p): (usize, &Value)| event_json("s", &format!("e{i}"), i as u64, p.clone());
        let all: Vec<Value> = payloads.iter().enumerate().map(event).collect();
        last_words(&events(&json!({ "events": all })))
    }

    fn says(text: &str) -> Value {
        json!({ "type": "assistant_text", "text": text })
    }

    fn asks(from: Value) -> Value {
        json!({ "type": "user_message", "text": "go", "from": from })
    }

    fn ends() -> Value {
        json!({ "type": "turn_completed", "status": "success", "stopReason": null, "finalText": null, "usage": null, "durationMs": null })
    }

    #[test]
    fn the_last_message_of_the_last_turn_that_ended() {
        let turn = [
            says("Old."),
            ends(),
            asks(json!(null)),
            says("Looking."),
            says("Done."),
            ends(),
            asks(json!(null)),
            says("More to come."),
        ];
        let said = told(&turn).unwrap();
        assert_eq!(
            (said.text.as_str(), said.event.as_str(), said.about),
            ("Done.", "e4", None)
        );
    }

    #[test]
    fn a_turn_that_ended_without_words_says_nothing() {
        assert_eq!(told(&[says("Old."), ends(), asks(json!(null)), ends()]), None);
        assert_eq!(told(&[says("Still at it.")]), None);
        assert_eq!(told(&[]), None);
    }

    #[test]
    fn it_names_the_task_that_woke_it_and_no_bot_or_routine() {
        let about = |from| told(&[asks(from), says("Done."), ends()]).unwrap().about;
        assert_eq!(
            about(json!({ "sessionId": "t", "title": "Retry uploads" })),
            Some(("t".into(), "Retry uploads".into()))
        );
        assert_eq!(
            about(json!({ "sessionId": "b", "title": "Designer", "botId": "d" })),
            None
        );
        assert_eq!(
            about(json!({ "sessionId": "r", "title": "Daily", "routine": true })),
            None
        );
    }
}
