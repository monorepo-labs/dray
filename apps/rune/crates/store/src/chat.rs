//! One open transcript: its events, and what is live around them.

use std::collections::HashSet;
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P, BlockRef, BlockType, DeltaEvent, ImageRef};
use dray_core::store::{SessionIndexItem, SessionPage, SessionSnapshot};

use crate::provisional::{Events, Handover, is_provisional, retire};
use crate::resync::{merge_events, merge_missed};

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
    /// Whether `text` holds more than whitespace.
    pub filled: bool,
}

/// What a preview draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    Text,
    Thinking,
    Tool,
}

/// A retry the harness is in the middle of. Its cause is often not said.
#[derive(Clone, Debug, PartialEq)]
pub struct Retry {
    pub attempt: u32,
    pub max_retries: u32,
    pub status: Option<u32>,
    pub reason: Option<String>,
    /// The harness's own line, drawn in place of the count.
    pub message: Option<String>,
}

/// A session's transcript, oldest first.
///
/// `version` moves with every change that could redraw it, so a row list keys
/// its cache on it; `streaming` growing alone moves only `stream_version`.
#[derive(Clone, Debug, Default)]
pub struct Chat {
    pub load: Load,
    pub events: Events,
    /// Pass to `get_session_page` for the page before these.
    pub older_before: Option<u64>,
    pub loading_older: bool,
    pub streaming: Option<Streaming>,
    /// The agent is busy with nothing to show for it: draws the working row.
    pub waiting: bool,
    /// How much the open thinking block holds, as far as the harness says.
    pub thinking_tokens: u64,
    /// The session as the read had it, for one neither list holds.
    pub item: Option<SessionIndexItem>,
    /// Its tool bodies came cut, and a row asks for its call when it needs one.
    pub lite: bool,
    /// A card has come or gone since the newest event here, and is not kept as
    /// one. It ends a retry as an event does.
    pub moved_on: bool,
    pub version: u64,
    pub stream_version: u64,
    ids: HashSet<String>,
    handover: Handover,
}

impl Chat {
    /// An empty one, loading, that counts its versions from `version`.
    pub(crate) fn at(version: u64) -> Chat {
        Chat {
            version,
            ..Chat::default()
        }
    }

    /// A first read, or one laid over what is held. A read of the tail over
    /// older pages keeps them, so the log starts where the earlier of the two did.
    pub fn land(&mut self, snapshot: SessionSnapshot) {
        let loaded = self.load == Load::Ready;
        // Cut bodies are no part of a transcript read whole: it stands on its own.
        if self.lite && !snapshot.lite {
            let read: HashSet<&str> = snapshot.events.iter().map(|e| e.id.as_str()).collect();
            if let Some(at) = self.events.iter().position(|e| read.contains(e.id.as_str())) {
                self.events.drain(..at);
                self.older_before = snapshot.older_before;
            }
        }
        self.older_before = match (self.older_before, snapshot.older_before) {
            (held, read) if loaded => held.zip(read).map(|(held, read)| held.min(read)),
            (_, read) => read,
        };
        self.load = Load::Ready;
        self.lite = snapshot.lite;
        self.item = Some(snapshot.index_item);
        let held = std::mem::take(&mut self.events);
        self.events = snapshot.events.into_iter().map(Arc::new).collect();
        merge_events(&mut self.events, &held, &mut self.handover);
        self.moved();
    }

    /// What a read would have said, or `None` for one no read has landed on.
    pub(crate) fn into_snapshot(self) -> Option<SessionSnapshot> {
        Some(SessionSnapshot {
            index_item: self.item?,
            events: self.events.into_iter().map(Arc::unwrap_or_clone).collect(),
            older_before: self.older_before,
            lite: self.lite,
        })
    }

    /// Lays events held for this session before it was here over what was read.
    pub(crate) fn drain(&mut self, early: &[AgentEvent]) {
        let early: Events = early.iter().cloned().map(Arc::new).collect();
        merge_events(&mut self.events, &early, &mut self.handover);
        self.moved();
    }

    /// The turns before what is held, prepended in log order, never by `seq`.
    pub fn land_older(&mut self, page: SessionPage) {
        self.older_before = page.older_before;
        let fresh = page.events.into_iter().filter(|e| !self.ids.contains(&e.id));
        let older: Events = fresh.map(Arc::new).collect();
        self.events.splice(0..0, older);
        self.moved();
    }

    /// Lets go of everything before event `at`, whose own page starts at `start`.
    pub(crate) fn drop_before(&mut self, at: usize, start: u64) {
        self.events.drain(..at);
        self.older_before = Some(start);
        self.moved();
    }

    /// What a catch-up read brought, `held` being the ids it was asked after.
    pub(crate) fn caught_up(&mut self, held: &HashSet<String>, fresh: &[Arc<AgentEvent>]) {
        if merge_missed(&mut self.events, held, fresh, &mut self.handover) {
            self.moved();
        }
    }

    /// Lays whole events over the cut ones the transcript opened with.
    pub fn complete(&mut self, whole: Vec<AgentEvent>) {
        for event in whole {
            if let Some(cut) = self.events.iter_mut().find(|e| e.id == event.id) {
                *cut = Arc::new(event);
            }
        }
        self.version += 1;
    }

    /// Takes one event out: a send's own row, where something else answered it.
    pub(crate) fn remove(&mut self, id: &str) {
        self.events.retain(|e| e.id != id);
        self.moved();
    }

    /// One live event. A real prompt retires its provisional row, and an event a
    /// read already delivered is dropped, since the server lets a reply overtake
    /// one. A retry replaces the retry before it: fx restates its countdown
    /// every second.
    pub fn event(&mut self, event: AgentEvent) {
        match &event.payload {
            P::Delta(delta) => {
                // There is one preview, and a subagent's stream is not it.
                if event.subagent.is_none() {
                    self.delta(delta);
                }
                return;
            }
            P::UsageUpdate(_) | P::RepoChanged { .. } => return,
            _ => {}
        }
        self.supersede(&event);
        if self.ids.contains(&event.id) {
            return;
        }
        match &event.payload {
            P::ApiRetry { .. } => {
                if self
                    .events
                    .last()
                    .is_some_and(|e| matches!(e.payload, P::ApiRetry { .. }))
                {
                    self.events.pop();
                }
            }
            // A second send's own row answers nothing for the first's.
            P::UserMessage { .. } if !is_provisional(&event) => {
                if let Some(row) = retire(&mut self.events, &event) {
                    self.handover.take_over(&row, &event);
                }
            }
            _ => {}
        }
        self.moved_on = false;
        self.ids.insert(event.id.clone());
        self.events.push(Arc::new(event));
        self.version += 1;
    }

    /// A committed block takes its preview down. It comes a line before
    /// `block_stop`, so waiting for that drew both. So does the turn's end: a
    /// server leaves out the `block_stop` of a block cut short while the chat is
    /// not open, and the next turn would draw it.
    pub(crate) fn supersede(&mut self, event: &AgentEvent) {
        let retires = |open: &Streaming| match &event.payload {
            P::AssistantText { block, .. } | P::Reasoning { block, .. } => {
                block.as_ref().is_some_and(|b| b.index == open.block.index)
            }
            P::ToolCallStarted { call_id, .. } => {
                matches!(&open.kind, BlockType::ToolUse { id, .. } if id == call_id)
            }
            P::TurnCompleted { .. } => event.subagent.is_none(),
            _ => false,
        };
        if self.streaming.as_ref().is_some_and(retires) {
            self.retire_preview();
        }
    }

    /// Nothing is being written any more, whether or not the turn said so.
    pub fn stopped(&mut self) {
        self.streaming = None;
        self.version += 1;
    }

    /// Drops the preview: what it showed is being read back whole.
    pub(crate) fn retire_preview(&mut self) {
        self.version += u64::from(self.streaming.take().is_some());
    }

    pub(crate) fn fail(&mut self, why: String) {
        self.load = Load::Failed(why);
        self.version += 1;
    }

    pub(crate) fn wait(&mut self, tokens: Option<u64>) {
        let now = (tokens.is_some(), tokens.unwrap_or(0));
        // The count draws from the store's own, and would rebuild a long chat at each step.
        self.version += u64::from(now.0 != self.waiting);
        (self.waiting, self.thinking_tokens) = now;
    }

    /// The key a row is drawn under, which a prompt keeps once the real one
    /// takes over the row drawn at the send.
    pub fn row_id<'a>(&'a self, event: &'a AgentEvent) -> &'a str {
        self.handover.row_id(event)
    }

    /// The picture already held for an archived attachment, so a prompt just
    /// sent never blanks while its copy loads.
    pub fn carried_preview(&self, path: &str) -> Option<&str> {
        self.handover.preview(path)
    }

    pub(crate) fn carry(&mut self, images: &[ImageRef], to: &AgentEvent) {
        self.handover.carry(images, to);
    }

    /// Which preview is drawn. An empty text or thinking block draws none and
    /// leaves the working row up.
    pub fn preview(&self) -> Option<Preview> {
        let open = self.streaming.as_ref()?;
        match &open.kind {
            BlockType::ToolUse { name, .. } => (!name.is_empty()).then_some(Preview::Tool),
            _ if !open.filled => None,
            BlockType::Thinking => Some(Preview::Thinking),
            BlockType::Text => Some(Preview::Text),
        }
    }

    /// Whether a compaction is running. Only meaningful during a turn: a killed
    /// session leaves one open in its log for good.
    pub fn compacting(&self) -> bool {
        self.newest(|p| match p {
            P::ContextCompacted { .. } => Some(false),
            P::ContextCompactionStarted => Some(true),
            _ => None,
        })
        .unwrap_or(false)
    }

    /// The retry in flight, during a turn. The harness never says one ended, so
    /// any event after it is the proof that it did.
    pub fn retrying(&self) -> Option<Retry> {
        if self.moved_on {
            return None;
        }
        match &self.events.last()?.payload {
            P::ApiRetry {
                attempt,
                max_retries,
                status,
                reason,
                message,
            } => Some(Retry {
                attempt: *attempt,
                max_retries: *max_retries,
                status: *status,
                reason: reason.clone(),
                message: message.clone(),
            }),
            _ => None,
        }
    }

    /// How full the model's context is, `(used, max)`. The two come from
    /// different events: a compaction says what it kept, never how large the
    /// window is, and nothing before one still counts.
    pub fn context(&self) -> Option<(u64, u64)> {
        let mut used = None;
        let mut max = None;
        for event in self.events.iter().rev() {
            match &event.payload {
                P::ContextCompacted {
                    post_tokens,
                    aborted: false,
                    ..
                } => {
                    used.get_or_insert(*post_tokens);
                }
                P::TurnCompleted { usage: Some(usage), .. } => {
                    if let Some(window) = &usage.context_window {
                        used.get_or_insert(Some(window.used_tokens));
                        max.get_or_insert(window.max_tokens);
                    }
                }
                _ => {}
            }
            if used.is_some() && max.is_some() {
                break;
            }
        }
        used.flatten().zip(max)
    }

    /// What the harness said about fast mode on the newest turn.
    pub fn fast_note(&self) -> Option<&str> {
        self.newest(|p| match p {
            P::FastModeNotice { text } => Some(Some(text.as_str())),
            P::TurnStarted(_) => Some(None),
            _ => None,
        })
        .flatten()
    }

    fn newest<'a, T>(&'a self, of: impl Fn(&'a P) -> Option<T>) -> Option<T> {
        self.events.iter().rev().find_map(|e| of(&e.payload))
    }

    fn moved(&mut self) {
        self.ids = self.events.iter().map(|e| e.id.clone()).collect();
        self.version += 1;
    }

    fn delta(&mut self, delta: &DeltaEvent) {
        match delta {
            DeltaEvent::BlockStart { block, block_type } => {
                self.streaming = Some(Streaming {
                    block: block.clone(),
                    kind: block_type.clone(),
                    text: String::new(),
                    filled: false,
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
                if !open.filled && !text.trim().is_empty() {
                    open.filled = true;
                    self.version += 1;
                }
                open.text.push_str(text);
                self.stream_version += 1;
            }
            DeltaEvent::BlockStop { .. } => self.retire_preview(),
        }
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
    fn an_event_before_the_first_read_survives_it() {
        let mut chat = Chat::default();
        chat.event(said("live", 9));
        chat.land(snapshot(vec![said("a", 1)], None));
        assert_eq!(ids(&chat), ["a", "live"]);
    }

    #[test]
    fn a_live_event_a_read_already_brought_is_dropped() {
        let mut chat = Chat::default();
        chat.land(snapshot(vec![said("a", 1), said("b", 2)], None));
        let version = chat.version;
        chat.event(said("b", 2));
        assert_eq!(chat.version, version);
        chat.event(said("c", 3));
        assert_eq!(ids(&chat), ["a", "b", "c"]);
    }

    fn retry(id: &str, attempt: u32) -> AgentEvent {
        let payload =
            json!({ "type": "api_retry", "attempt": attempt, "maxRetries": 10, "status": 529, "reason": null });
        event(id, u64::from(attempt), payload)
    }

    #[test]
    fn a_retry_takes_the_one_before_its_place_and_any_other_event_ends_it() {
        let mut chat = Chat::default();
        for event in [said("a", 1), retry("r1", 2), retry("r2", 3)] {
            chat.event(event);
        }
        assert_eq!(ids(&chat), ["a", "r2"]);
        assert_eq!(chat.retrying().unwrap().attempt, 3);
        chat.event(said("b", 4));
        assert_eq!(chat.retrying(), None);
        chat.event(retry("r3", 5));
        assert_eq!(ids(&chat), ["a", "r2", "b", "r3"]);
    }

    fn block(kind: Value, texts: &[&str]) -> Chat {
        let mut chat = Chat::default();
        chat.event(delta("block_start", json!({ "blockType": kind })));
        for text in texts {
            chat.event(delta("text_delta", json!({ "text": text })));
        }
        chat
    }

    #[test]
    fn a_turns_end_takes_down_a_block_that_never_said_it_closed() {
        let mut chat = Chat::default();
        chat.event(delta("block_start", json!({ "blockType": { "type": "text" } })));
        chat.event(delta("text_delta", json!({ "text": "cut sh" })));
        let over = json!({ "type": "turn_completed", "status": "success" });
        let mut inner = event("sub", 2, over.clone());
        inner.subagent = Some(dray_core::events::Subagent {
            id: "t".into(),
            label: None,
        });
        chat.event(inner);
        assert!(chat.streaming.is_some(), "a subagent's own turn");
        chat.event(event("end", 3, over));
        assert!(chat.streaming.is_none());
    }

    #[test]
    fn a_block_opened_again_replaces_the_copy_held() {
        let mut chat = Chat::default();
        for text in ["half", "half and the rest"] {
            chat.event(delta("block_start", json!({ "blockType": { "type": "text" } })));
            chat.event(delta("text_delta", json!({ "text": text })));
        }
        assert_eq!(chat.streaming.unwrap().text, "half and the rest");
    }

    #[test]
    fn a_block_holds_text_once_there_is_more_than_space() {
        let mut chat = block(json!({ "type": "text" }), &[" \n"]);
        assert_eq!(chat.preview(), None, "the working row stays up");
        chat.event(delta("text_delta", json!({ "text": "Hi" })));
        let version = chat.version;
        chat.event(delta("text_delta", json!({ "text": " " })));
        assert_eq!(chat.preview(), Some(Preview::Text));
        assert_eq!(chat.streaming.as_ref().unwrap().text, " \nHi ");
        assert_eq!(chat.version, version, "growth moves its own version alone");
        assert_eq!(
            block(json!({ "type": "thinking" }), &["a"]).preview(),
            Some(Preview::Thinking)
        );
        let tool = json!({ "type": "tool_use", "id": "t", "name": "Write" });
        assert_eq!(block(tool, &[]).preview(), Some(Preview::Tool), "before any argument");
    }

    #[test]
    fn a_committed_block_takes_its_preview_with_it() {
        let mut chat = block(json!({ "type": "text" }), &["hel", "lo"]);
        assert!(chat.events.is_empty());
        chat.event(said("other", 1));
        assert!(chat.streaming.is_some(), "it names no block");
        let block = json!({ "messageId": "m", "index": 1 });
        chat.event(event(
            "t",
            2,
            json!({ "type": "assistant_text", "text": "hello", "block": block }),
        ));
        assert!(chat.streaming.is_none());
        assert_eq!(ids(&chat), ["other", "t"]);
    }

    #[test]
    fn context_is_the_newest_turns_and_what_a_compaction_left() {
        let turn = |id: &str, used: u64| {
            let window = json!({ "usedTokens": used, "maxTokens": 200 });
            event(
                id,
                0,
                json!({ "type": "turn_completed", "status": "success", "usage": { "contextWindow": window } }),
            )
        };
        let compacted = |id: &str, left: Value, aborted: bool| {
            event(
                id,
                0,
                json!({ "type": "context_compacted", "postTokens": left, "aborted": aborted }),
            )
        };
        let context = |events: Vec<AgentEvent>| {
            let mut chat = Chat::default();
            events.into_iter().for_each(|e| chat.event(e));
            chat.context()
        };
        assert_eq!(context(vec![turn("a", 10), turn("b", 90)]), Some((90, 200)));
        assert_eq!(
            context(vec![turn("a", 90), compacted("c", json!(20), false)]),
            Some((20, 200))
        );
        assert_eq!(
            context(vec![turn("a", 90), compacted("c", Value::Null, false)]),
            None,
            "an unsaid count is not the old one"
        );
        assert_eq!(
            context(vec![turn("a", 90), compacted("c", Value::Null, true)]),
            Some((90, 200))
        );
        assert_eq!(
            context(vec![compacted("c", json!(20), false)]),
            None,
            "nothing said how large it is"
        );
    }

    #[test]
    fn a_second_send_leaves_the_first_ones_row_up() {
        let own = |id: &str| {
            let id = format!("{}{id}", crate::provisional::provisional_id());
            event(&id, 5, json!({ "type": "user_message", "text": "go" }))
        };
        let mut chat = Chat::default();
        chat.event(own("a"));
        chat.event(own("b"));
        assert_eq!(chat.events.len(), 2);
        chat.event(event("real", 5, json!({ "type": "user_message", "text": "go" })));
        assert_eq!(chat.events.len(), 2, "one real prompt takes one row");
    }

    #[test]
    fn a_word_on_fast_mode_stands_until_a_turn_that_says_nothing() {
        const REFUSED: &str = "Fast mode disabled · usage credits exhausted";
        let note = |kinds: &str| {
            let mut chat = Chat::default();
            for (at, kind) in kinds.split(' ').enumerate() {
                let payload = match kind {
                    "notice" => json!({ "type": "fast_mode_notice", "text": REFUSED }),
                    "turn" => json!({ "type": "turn_started" }),
                    "compacted" => json!({ "type": "context_compacted", "postTokens": 1318, "aborted": false }),
                    _ => json!({ "type": "assistant_text", "text": "hi" }),
                };
                chat.event(event(&at.to_string(), at as u64, payload));
            }
            chat.fast_note().map(str::to_string)
        };
        assert_eq!(note("turn text"), None);
        assert_eq!(note("turn notice text").as_deref(), Some(REFUSED));
        assert_eq!(note("turn notice text turn text"), None);
        assert_eq!(note("turn notice turn notice").as_deref(), Some(REFUSED));
        assert_eq!(
            note("turn notice compacted turn text"),
            None,
            "a compaction opens a fresh turn"
        );
    }
}
