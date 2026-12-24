//! One open transcript: its events, and what is live around them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P, BlockRef, BlockType, DeltaEvent};
use dray_core::store::{SessionPage, SessionSnapshot};
use ui_wire::resync::{is_provisional, provisional_of, retire_provisional};

/// Where a transcript's read stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load {
    #[default]
    Loading,
    Ready,
    Failed(String),
}

/// The one block being written now. A preview: the committed event replaces it.
#[derive(Clone, Debug, PartialEq)]
pub struct Streaming {
    pub block: BlockRef,
    pub kind: BlockType,
    /// Prose, or for a tool call the prefix of its JSON arguments.
    pub text: String,
}

/// A session's transcript, oldest first.
///
/// `version` moves with every change that could redraw it, so a row list keys
/// its cache on it; `streaming` growing alone moves only `stream_version`.
#[derive(Clone, Debug, Default)]
pub struct Chat {
    pub load: Load,
    pub events: Vec<Arc<AgentEvent>>,
    /// Pass to `get_session_page` for the page before these.
    pub older_before: Option<u64>,
    pub loading_older: bool,
    pub streaming: Option<Streaming>,
    /// Something has happened since the newest event here that is not kept as
    /// one: a request going out, a card. It is what ends a retry.
    pub moved_on: bool,
    pub version: u64,
    pub stream_version: u64,
    /// Prompts drawn here ahead of the server's word, counted: the view goes to
    /// its end as each arrives, and stays put as the real one replaces it.
    pub sent: u64,
    ids: HashSet<String>,
    /// A real prompt's id, and the row it took over.
    took_over: HashMap<String, String>,
}

impl Chat {
    /// An empty one, loading, that counts its versions from `version`.
    pub(crate) fn at(version: u64) -> Chat {
        Chat {
            version,
            ..Chat::default()
        }
    }

    /// A first read, or one after a reconnect. Events are matched by id, never
    /// `seq`, which a subagent restarts; what arrived live meanwhile stays.
    pub fn land(&mut self, snapshot: SessionSnapshot) {
        self.load = Load::Ready;
        let overlaps = snapshot.events.iter().any(|e| self.ids.contains(&e.id));
        let held = std::mem::take(&mut self.events);
        if overlaps {
            self.events = held;
            for event in snapshot.events {
                self.add(event);
            }
        } else {
            // The drop outlasted the tail just read, or this is the first read:
            // the tail is the transcript, with anything newer after it.
            self.ids.clear();
            self.older_before = snapshot.older_before;
            let last = snapshot
                .events
                .iter()
                .filter(|e| e.subagent.is_none())
                .map(|e| e.seq)
                .max();
            for event in snapshot.events {
                self.add(event);
            }
            // A prompt the read has no answer to is still on its way out.
            let answered =
                |p: &AgentEvent, log: &[Arc<AgentEvent>]| log.iter().any(|e| e.seq >= p.seq && provisional_of(p, e));
            for event in held {
                let newer = match is_provisional(&event) {
                    true => !answered(&event, &self.events),
                    false => last.is_none_or(|last| event.seq > last),
                };
                if newer && self.ids.insert(event.id.clone()) {
                    self.events.push(event);
                }
            }
        }
        self.streaming = None;
        self.version += 1;
    }

    pub fn land_older(&mut self, page: SessionPage) {
        self.loading_older = false;
        self.older_before = page.older_before;
        let fresh = page
            .events
            .into_iter()
            .filter(|e| self.ids.insert(e.id.clone()))
            .map(Arc::new);
        let older: Vec<_> = fresh.collect();
        self.events.splice(0..0, older);
        self.version += 1;
    }

    /// Whole events in place of the ones a first read cut short.
    pub fn complete(&mut self, events: Vec<AgentEvent>) {
        for whole in events {
            if let Some(cut) = self.events.iter_mut().find(|e| e.id == whole.id) {
                *cut = Arc::new(whole);
            }
        }
        self.version += 1;
    }

    /// One live event.
    pub fn event(&mut self, event: AgentEvent) {
        let main = event.subagent.is_none();
        match &event.payload {
            P::Delta(delta) => {
                if main {
                    self.delta(delta);
                }
                return;
            }
            P::ModelRequestStarted => {
                self.moved_on = true;
                self.version += 1;
                return;
            }
            P::UsageUpdate(_) | P::RepoChanged { .. } => return,
            P::AssistantText { block, .. } | P::Reasoning { block, .. } if main => {
                let of = block.as_ref().map(|b| b.index);
                if self
                    .streaming
                    .as_ref()
                    .is_some_and(|s| of.is_none() || of == Some(s.block.index))
                {
                    self.streaming = None;
                }
            }
            P::ToolCallStarted { call_id, .. } => {
                let open = |s: &Streaming| matches!(&s.kind, BlockType::ToolUse { id, .. } if id == call_id);
                if self.streaming.as_ref().is_some_and(open) {
                    self.streaming = None;
                }
            }
            P::TurnCompleted { .. } if main => self.stopped(),
            _ => {}
        }
        if self.add(event) {
            self.version += 1;
        }
    }

    /// Draws a prompt before the server has said it back. Its id opens with
    /// `ui_wire::resync::PROVISIONAL_PREFIX`; the real one takes its row over.
    pub fn say(&mut self, prompt: AgentEvent) {
        if self.ids.insert(prompt.id.clone()) {
            self.moved_on = false;
            self.events.push(Arc::new(prompt));
            self.sent += 1;
            self.version += 1;
        }
    }

    /// Takes such a prompt back: it was queued, or never went. Whether it was here.
    pub fn unsay(&mut self, id: &str) -> bool {
        let held = self.events.len();
        self.events.retain(|e| e.id != id);
        let was = self.events.len() < held;
        if was {
            self.ids.remove(id);
            self.version += 1;
        }
        was
    }

    /// The `seq` for a prompt said now, past the whole main thread. A subagent
    /// counts its own from 0, so its events say nothing of it.
    pub fn next_seq(&self) -> u64 {
        let main = self.events.iter().filter(|e| e.subagent.is_none());
        main.map(|e| e.seq + 1).max().unwrap_or(0)
    }

    /// The row a prompt is drawn under: the one it took over, else its own.
    pub fn row_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.took_over.get(id).map_or(id, String::as_str)
    }

    /// Nothing is being written any more, whether or not the turn said so.
    pub fn stopped(&mut self) {
        self.streaming = None;
        self.version += 1;
    }

    fn delta(&mut self, delta: &DeltaEvent) {
        match delta {
            DeltaEvent::BlockStart { block, block_type } => {
                self.streaming = Some(Streaming {
                    block: block.clone(),
                    kind: block_type.clone(),
                    text: String::new(),
                });
                self.version += 1;
            }
            DeltaEvent::TextDelta { block, text }
            | DeltaEvent::InputDelta {
                block,
                partial_json: text,
            } => {
                let Some(open) = self.streaming.as_mut().filter(|s| s.block.index == block.index) else {
                    return;
                };
                // Whether the preview draws at all turns on its first text.
                if open.text.is_empty() {
                    self.version += 1;
                }
                open.text.push_str(text);
                self.stream_version += 1;
            }
            // The committed event retires the preview, or the row blinks out between the two.
            DeltaEvent::BlockStop { .. } => {}
        }
    }

    fn add(&mut self, event: AgentEvent) -> bool {
        if !self.ids.insert(event.id.clone()) {
            return false;
        }
        self.moved_on = false;
        let event = Arc::new(event);
        if matches!(event.payload, P::UserMessage { .. })
            && let Some(took) = retire_provisional(&mut self.events, &event)
        {
            self.ids.remove(&took.provisional.id);
            self.took_over.insert(event.id.clone(), took.provisional.id.clone());
        }
        // The server lets a reply overtake an event, so one can arrive a step late.
        let mut at = self.events.len();
        if event.subagent.is_none() {
            while at > 0 && self.events[at - 1].subagent.is_none() && self.events[at - 1].seq > event.seq {
                at -= 1;
            }
        }
        self.events.insert(at, event);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::event;
    use serde_json::{Value, json};

    fn said(id: &str, seq: u64) -> AgentEvent {
        event(id, seq, json!({ "type": "assistant_text", "text": id }))
    }

    fn delta(kind: &str, more: Value) -> AgentEvent {
        let mut payload = json!({ "type": "delta", "delta": kind, "block": { "messageId": "m", "index": 1 } });
        payload
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        event("", 0, payload)
    }

    fn snapshot(events: Vec<AgentEvent>, older_before: Option<u64>) -> SessionSnapshot {
        let index_item = crate::fixture::session("s", "s", "2026-01-01T00:00:00Z");
        SessionSnapshot {
            index_item,
            events,
            older_before,
            lite: false,
        }
    }

    fn ids(chat: &Chat) -> Vec<&str> {
        chat.events.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn a_reread_after_a_drop_adds_only_what_was_missed() {
        let mut chat = Chat::default();
        chat.land(snapshot(vec![said("a", 1), said("b", 2)], Some(9)));
        chat.event(said("d", 4));
        chat.land(snapshot(
            vec![said("b", 2), said("c", 3), said("d", 4), said("e", 5)],
            Some(40),
        ));
        assert_eq!(ids(&chat), ["a", "b", "c", "d", "e"]);
        assert_eq!(
            chat.older_before,
            Some(9),
            "the older cursor still belongs to the oldest event held"
        );
    }

    #[test]
    fn a_tail_past_everything_held_replaces_it() {
        let mut chat = Chat::default();
        chat.land(snapshot(vec![said("a", 1)], None));
        chat.land(snapshot(vec![said("x", 50), said("y", 51)], Some(40)));
        assert_eq!(ids(&chat), ["x", "y"]);
        assert_eq!(chat.older_before, Some(40));
    }

    #[test]
    fn an_event_before_the_first_read_survives_it() {
        let mut chat = Chat::default();
        chat.event(said("live", 9));
        chat.land(snapshot(vec![said("a", 1)], None));
        assert_eq!(ids(&chat), ["a", "live"]);
    }

    #[test]
    fn a_reply_that_overtook_an_event_leaves_the_log_in_order() {
        let mut chat = Chat::default();
        chat.event(said("a", 1));
        chat.event(said("c", 3));
        chat.event(said("b", 2));
        chat.event(said("b", 2));
        assert_eq!(ids(&chat), ["a", "b", "c"]);
    }

    fn prompt(id: &str, seq: u64, text: &str) -> AgentEvent {
        event(id, seq, json!({ "type": "user_message", "text": text }))
    }

    #[test]
    fn a_prompt_said_here_gives_its_row_to_the_real_one() {
        let mut chat = Chat::default();
        chat.land(snapshot(vec![said("a", 41)], None));
        assert_eq!(chat.next_seq(), 42);
        chat.say(prompt("provisional:1", 42, "go on"));
        chat.say(prompt("provisional:2", 43, "and then"));
        assert_eq!(
            (ids(&chat), chat.sent),
            (vec!["a", "provisional:1", "provisional:2"], 2)
        );
        chat.event(prompt("real", 42, "go on"));
        assert_eq!(ids(&chat), ["a", "real", "provisional:2"]);
        assert_eq!((chat.row_of("real"), chat.row_of("a")), ("provisional:1", "a"));
        assert!(chat.unsay("provisional:2") && !chat.unsay("provisional:2"));
        assert_eq!((ids(&chat), chat.sent), (vec!["a", "real"], 2));
    }

    #[test]
    fn a_read_keeps_a_prompt_still_on_its_way_out() {
        let mut chat = Chat::default();
        chat.say(prompt("provisional:1", 0, "hello"));
        chat.land(snapshot(vec![said("a", 1)], None));
        assert_eq!(ids(&chat), ["a", "provisional:1"]);
        chat.land(snapshot(vec![said("a", 1), prompt("real", 2, "hello")], None));
        assert_eq!(ids(&chat), ["a", "real"]);

        let mut chat = Chat::default();
        chat.say(prompt("provisional:1", 0, "hello"));
        chat.land(snapshot(vec![prompt("real", 0, "hello")], None));
        assert_eq!(ids(&chat), ["real"]);
    }

    #[test]
    fn a_committed_block_takes_its_preview_with_it() {
        let mut chat = Chat::default();
        chat.event(delta("block_start", json!({ "blockType": { "type": "text" } })));
        chat.event(delta("text_delta", json!({ "text": "hel" })));
        chat.event(delta("text_delta", json!({ "text": "lo" })));
        assert_eq!(chat.streaming.as_ref().unwrap().text, "hello");
        assert!(chat.events.is_empty());
        chat.event(event(
            "t",
            2,
            json!({
                "type": "assistant_text", "text": "hello", "block": { "messageId": "m", "index": 1 }
            }),
        ));
        assert!(chat.streaming.is_none());
        assert_eq!(ids(&chat), ["t"]);
    }
}
