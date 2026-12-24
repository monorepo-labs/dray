//! Antigravity's ACP vocabulary onto Dray's.
//!
//! OpenCode's reading of the same protocol, simpler where agy is: a call opens
//! with its whole input, so its row is drawn at once, and nothing runs in the
//! background past a turn. Synthesized here: `TurnStarted` on the first update
//! after a prompt, `ModelRequestStarted` with it and after every tool result,
//! and block ids, since a chunk carries none.

use crate::events::{
    usage::ContextWindow, AgentEvent, AgentEventPayload, BlockType, DeltaEvent, SessionInfo, ToolResult, ToolType,
    TurnStatus, Usage,
};
use crate::harness::acp::{self, block_ref, OpenBlock};
use crate::harness::{mentions_any, Harness};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::parser::{AgyEvent, AgyUpdate, PromptResponse, ToolCall, ToolContent, ToolKind, ToolStatus};

/// What agy says when the account is the problem, read off live captures: a
/// Google account that has not passed Antigravity's eligibility check gets
/// "⚠ Verification Required" as the turn's text over ACP and "Eligibility
/// check failed … Verify your account" in print mode; a signed-out one
/// "authentication required". Written to under-match, [`mentions_any`]'s rule.
const LOGIN_NEEDLES: &[&str] = &[
    "verification required",
    "eligibility check failed",
    "verify your account",
    "authentication required",
];

/// The turn's text read as an account refusal: agy's own one-line notice,
/// never a reply that merely mentions signing in.
const REFUSAL_TEXT: &[&str] = &["verification required", "eligibility check failed"];

/// Per-session state the mapping needs across lines.
pub struct Mapper {
    session_id: String,
    seq: Arc<AtomicU64>,
    turn_open: bool,
    open: Option<OpenBlock>,
    blocks: u64,
    /// The newest `usage_update`, folded onto the turn's `TurnCompleted`.
    occupancy: Option<ContextWindow>,
    /// Every drawn call not yet closed, with its input for a card to show.
    running: HashMap<String, Value>,
    /// Calls this turn already closed, so a Stop's late second `failed` for
    /// one is not drawn again.
    closed: HashSet<String>,
    /// The turn's own text, all of it, to tell an account refusal from a reply.
    said: String,
}

impl Mapper {
    pub fn new(session_id: String, seq: Arc<AtomicU64>) -> Self {
        Self {
            session_id,
            seq,
            turn_open: false,
            open: None,
            blocks: 0,
            occupancy: None,
            running: HashMap::new(),
            closed: HashSet::new(),
            said: String::new(),
        }
    }

    /// The input a running call was drawn with, for a card on it.
    pub fn running_input(&self, call_id: &str) -> Option<&Value> {
        self.running.get(call_id)
    }

    /// A turn is open with no call of its own running.
    pub fn between_steps(&self) -> bool {
        self.turn_open && self.running.is_empty()
    }

    pub fn map(&mut self, event: AgyEvent) -> Vec<AgentEvent> {
        match event {
            AgyEvent::Update(update) => self.update(update),
            AgyEvent::PromptDone(response) => self.prompt_done(*response),
            AgyEvent::PromptFailed { message } => self.prompt_failed(message),
        }
    }

    fn update(&mut self, update: AgyUpdate) -> Vec<AgentEvent> {
        match update {
            AgyUpdate::AgentMessageChunk { content } => match content.text() {
                Some(text) => {
                    self.said.push_str(text);
                    self.chunk(BlockType::Text, text)
                }
                None => Vec::new(),
            },
            AgyUpdate::AgentThoughtChunk { content } => match content.text() {
                Some(text) => self.chunk(BlockType::Thinking, text),
                None => Vec::new(),
            },
            AgyUpdate::ToolCall(call) | AgyUpdate::ToolCallUpdate(call) => self.tool(call),
            AgyUpdate::UsageUpdate { used, size } => {
                if used > 0 && size > 0 {
                    self.occupancy = Some(ContextWindow {
                        used_tokens: used,
                        max_tokens: size,
                    });
                }
                Vec::new()
            }
            // Read by the read loop, which records the title.
            AgyUpdate::SessionInfoUpdate { .. }
            | AgyUpdate::AvailableCommandsUpdate { .. }
            | AgyUpdate::ConfigOptionUpdate
            | AgyUpdate::CurrentModeUpdate
            | AgyUpdate::UserMessageChunk
            | AgyUpdate::Plan
            | AgyUpdate::Unknown => Vec::new(),
        }
    }

    /// One `tool_call` or `tool_call_update`: the row is drawn the first time a
    /// call is seen, and closed on its first final status.
    fn tool(&mut self, call: ToolCall) -> Vec<AgentEvent> {
        let id = call.tool_call_id.clone();
        if self.closed.contains(&id) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if !self.running.contains_key(&id) {
            // A bare update for a call never drawn — a Stop's `failed` landing
            // after the turn closed — has nothing to draw.
            if call.raw_input.is_none() && call.name.is_none() {
                return out;
            }
            out.extend(self.ensure_turn());
            out.extend(self.close_open());
            let kind = call.kind.unwrap_or_default();
            let name = call.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| kind.name().to_string());
            let input = tool_input(call.raw_input.clone());
            self.running.insert(id.clone(), input.clone());
            out.push(self.event(AgentEventPayload::ToolCallStarted {
                call_id: id.clone(),
                tool_type: tool_type(&name, kind),
                input,
                name,
                raw_input: None,
                title: None,
            }));
        }

        let Some(status) = call.status.filter(|s| s.is_final()) else {
            return out;
        };
        self.running.remove(&id);
        self.closed.insert(id.clone());
        out.push(self.event(AgentEventPayload::ToolCallCompleted {
            call_id: id,
            result: ToolResult {
                text: result_text(&call),
                is_error: status == ToolStatus::Failed,
                structured: None,
                exit_code: call
                    .raw_output
                    .as_ref()
                    .and_then(|o| o.get("exit_code"))
                    .and_then(Value::as_i64)
                    .map(|c| c as i32),
                duration_ms: None,
                images: Vec::new(),
            },
        }));
        // The model reads the result next.
        out.push(self.event(AgentEventPayload::ModelRequestStarted));
        out
    }

    fn chunk(&mut self, kind: BlockType, text: &str) -> Vec<AgentEvent> {
        let mut out = self.ensure_turn();
        out.extend(self.stream(kind, text));
        out
    }

    fn prompt_done(&mut self, response: PromptResponse) -> Vec<AgentEvent> {
        // agy ends a turn its account was refused with that sentence as the
        // turn's only text, and `end_turn`.
        let refused = self.running.is_empty() && mentions_any(&self.said, REFUSAL_TEXT) && self.said.len() < 400;
        let mut out = self.ensure_turn();
        out.extend(self.close_open());
        let (status, final_text) = match response.stop_reason.as_str() {
            _ if refused => (
                TurnStatus::Error,
                Some("Antigravity needs this Google account verified. Open agy in a terminal to finish it.".to_string()),
            ),
            "refusal" => (TurnStatus::Error, Some("The model refused this prompt.".to_string())),
            "max_tokens" => (
                TurnStatus::Error,
                Some("Antigravity stopped: the model hit its output token limit.".to_string()),
            ),
            "max_turn_requests" => (
                TurnStatus::Error,
                Some("Antigravity stopped: the turn hit its request limit.".to_string()),
            ),
            _ => (TurnStatus::Success, None),
        };
        let usage = response.usage;
        out.push(self.turn_completed(
            status,
            Some(response.stop_reason),
            final_text,
            refused,
            Some(Usage {
                input_tokens: usage.input_tokens,
                output_tokens: usage.output_tokens,
                cached_input_tokens: usage.cached_read_tokens,
                reasoning_tokens: usage.thought_tokens,
                context_window: self.occupancy,
                ..Default::default()
            }),
        ));
        out
    }

    /// `session/prompt` refused outright. The sentence is agy's own.
    fn prompt_failed(&mut self, message: String) -> Vec<AgentEvent> {
        let mut out = self.ensure_turn();
        out.extend(self.close_open());
        let auth_failed = mentions_any(&message, LOGIN_NEEDLES);
        out.push(self.turn_completed(TurnStatus::Error, None, Some(message), auth_failed, None));
        out
    }

    fn turn_completed(
        &mut self,
        status: TurnStatus,
        stop_reason: Option<String>,
        final_text: Option<String>,
        auth_failed: bool,
        usage: Option<Usage>,
    ) -> AgentEvent {
        let event = self.event(AgentEventPayload::TurnCompleted {
            status,
            stop_reason,
            auth_failed,
            final_text,
            usage: usage.or_else(|| {
                self.occupancy.map(|window| Usage {
                    context_window: Some(window),
                    ..Default::default()
                })
            }),
            duration_ms: None,
            head: None,
        });
        self.turn_open = false;
        // A call still open never answered — a Stop — and the transcript's own
        // stand-in closes it. Its late `failed` is dropped as closed.
        let open: Vec<String> = self.running.drain().map(|(id, _)| id).collect();
        self.closed.extend(open);
        self.said.clear();
        event
    }

    fn ensure_turn(&mut self) -> Vec<AgentEvent> {
        if self.turn_open {
            return Vec::new();
        }
        self.turn_open = true;
        self.closed.clear();
        vec![
            self.event(AgentEventPayload::TurnStarted(SessionInfo::default())),
            self.event(AgentEventPayload::ModelRequestStarted),
        ]
    }

    fn stream(&mut self, kind: BlockType, text: &str) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        let id = match &self.open {
            Some(block) if block.kind == kind => block.id.clone(),
            _ => {
                out.extend(self.close_open());
                self.blocks += 1;
                let id = format!("block-{}", self.blocks);
                out.push(self.event(AgentEventPayload::Delta(DeltaEvent::BlockStart {
                    block: block_ref(&id),
                    block_type: kind.clone(),
                })));
                self.open = Some(OpenBlock {
                    id: id.clone(),
                    kind,
                    text: String::new(),
                });
                id
            }
        };
        if let Some(block) = &mut self.open {
            block.text.push_str(text);
        }
        out.push(self.event(AgentEventPayload::Delta(DeltaEvent::TextDelta {
            block: block_ref(&id),
            text: text.to_string(),
        })));
        out
    }

    fn close_open(&mut self) -> Vec<AgentEvent> {
        match self.open.take() {
            Some(block) => acp::commit(block, |payload| self.event(payload)),
            None => Vec::new(),
        }
    }

    /// Mints an event no update carried — a permission request arrives as a
    /// JSON-RPC request and never reaches [`Self::map`].
    pub fn synthesize(&self, payload: AgentEventPayload) -> AgentEvent {
        self.event(payload)
    }

    fn event(&self, payload: AgentEventPayload) -> AgentEvent {
        AgentEvent::mint(
            self.session_id.clone(),
            Harness::Antigravity,
            self.seq.fetch_add(1, Relaxed),
            None,
            None,
            payload,
        )
    }
}

/// agy's tool name onto Dray's row type, ACP's kind as the fallback.
pub(crate) fn tool_type(name: &str, kind: ToolKind) -> ToolType {
    match name {
        "run_command" => ToolType::Shell,
        "read_file" | "view_file" => ToolType::FileRead,
        "edit_file" | "write_file" | "write_to_file" | "replace_file_content" | "multi_replace_file_content"
        | "sed_file" => ToolType::FileEdit,
        "grep_search" | "find_by_name" | "list_dir" => ToolType::Search,
        "search_web" | "read_url_content" => ToolType::Web,
        _ => kind.tool_type(),
    }
}

/// The call's arguments as the row draws them, always an object.
///
/// agy spells its fields PascalCase (`Path`, `Target`, `CommandLine`), and the
/// frontend's diff and summary readers take Claude Code's snake spelling, so
/// the ones that matter are renamed here once.
pub(crate) fn tool_input(raw: Option<Value>) -> Value {
    const RENAMES: [(&str, &str); 12] = [
        ("Path", "file_path"),
        ("AbsolutePath", "file_path"),
        ("TargetFile", "file_path"),
        ("Target", "old_string"),
        ("TargetContent", "old_string"),
        ("Replacement", "new_string"),
        ("ReplacementContent", "new_string"),
        ("Content", "content"),
        ("CodeContent", "content"),
        ("CommandLine", "command"),
        ("toolSummary", "description"),
        ("Query", "pattern"),
    ];
    let mut map = match raw {
        Some(Value::Object(map)) => map,
        Some(Value::Null) | None => Map::new(),
        Some(other) => return json!({ "_unparsed": other.to_string() }),
    };
    for (from, to) in RENAMES {
        if let Some(value) = map.remove(from) {
            map.entry(to.to_string()).or_insert(value);
        }
    }
    Value::Object(map)
}

/// What a finished call reports: the text the model was handed, or nothing for
/// an edit, whose diff the row draws from its input.
fn result_text(call: &ToolCall) -> String {
    if call.content.iter().any(|c| matches!(c, ToolContent::Diff { .. })) {
        return String::new();
    }
    match &call.raw_output {
        Some(Value::String(text)) => return text.clone(),
        Some(Value::Object(out)) => {
            if let Some(text) = out.get("output").and_then(Value::as_str) {
                return text.to_string();
            }
        }
        _ => {}
    }
    call.content
        .iter()
        .filter_map(|c| match c {
            ToolContent::Content { content } => content.text(),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::AgentEventPayload as P;
    use crate::harness::antigravity::parser::{parse_notification, AgyEvent};

    /// Replays a capture's `<<` lines through the parser and mapper, as the
    /// read loop does; the prompt is the request with the highest id.
    fn replay(fixture: &str) -> Vec<AgentEvent> {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let lines: Vec<Value> = fixture
            .lines()
            .filter_map(|l| l.strip_prefix("<< "))
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let prompts: Vec<i64> = fixture
            .lines()
            .filter_map(|l| l.strip_prefix(">> "))
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["method"] == "session/prompt")
            .filter_map(|v| v["id"].as_i64())
            .collect();
        let mut out = Vec::new();
        for line in lines {
            if let Some(method) = line["method"].as_str() {
                if line.get("id").is_some() {
                    continue;
                }
                if let Ok(note) = parse_notification(method, line["params"].clone()) {
                    out.extend(mapper.map(AgyEvent::Update(note.update)));
                }
            } else if line["id"].as_i64().is_some_and(|id| prompts.contains(&id)) {
                let response = serde_json::from_value(line["result"].clone()).unwrap_or_default();
                out.extend(mapper.map(AgyEvent::PromptDone(Box::new(response))));
            }
        }
        out
    }

    fn starts(events: &[AgentEvent]) -> Vec<(&str, ToolType, &Value)> {
        events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted { name, tool_type, input, .. } => Some((name.as_str(), tool_type.clone(), input)),
                _ => None,
            })
            .collect()
    }

    fn results(events: &[AgentEvent]) -> Vec<&ToolResult> {
        events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result),
                _ => None,
            })
            .collect()
    }

    /// Read, edit, write and a shell, one exchange: every row drawn with Claude
    /// Code's spelling of its input, the edit's sides ready for the diff.
    #[test]
    fn a_live_turn_maps_to_one_exchange() {
        let events = replay(include_str!("fixtures/live_turn.jsonl"));
        let rows = starts(&events);
        assert_eq!(
            rows.iter().map(|(n, t, _)| (*n, t.clone())).collect::<Vec<_>>(),
            [
                ("read_file", ToolType::FileRead),
                ("edit_file", ToolType::FileEdit),
                ("write_file", ToolType::FileEdit),
                ("run_command", ToolType::Shell),
            ]
        );
        assert_eq!(rows[1].2["file_path"], "/tmp/agycap/notes.txt");
        assert_eq!(rows[1].2["old_string"], "apple");
        assert_eq!(rows[1].2["new_string"], "pear");
        assert_eq!(rows[2].2["content"], "print(\"hi\")\n");
        assert!(rows[3].2["command"].as_str().unwrap().starts_with("ls -1"));

        let done = results(&events);
        assert_eq!(done.len(), 4);
        assert!(done[0].text.contains("1: one apple"));
        assert_eq!(done[1].text, "", "an edit's result is its diff");
        assert_eq!(done[3].exit_code, Some(0));
        assert!(done[3].text.contains("hi"));

        let turns = events.iter().filter(|e| matches!(e.payload, P::TurnStarted(_))).count();
        assert_eq!(turns, 1);
        let text: String = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::AssistantText { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(text.starts_with("Updated [notes.txt]"));
        match &events.last().unwrap().payload {
            P::TurnCompleted { status, usage, .. } => {
                assert_eq!(*status, TurnStatus::Success);
                let usage = usage.as_ref().unwrap();
                assert_eq!(usage.input_tokens, Some(17284));
                assert_eq!(usage.context_window.unwrap().max_tokens, 1048576);
            }
            other => panic!("expected the turn closed, got {other:?}"),
        }
    }

    /// A Stop closes the running command `failed`, answers `cancelled`, then
    /// sends the same call's `failed` again whole — which draws nothing.
    #[test]
    fn a_cancelled_turn_closes_once() {
        let events = replay(include_str!("fixtures/cancel.jsonl"));
        assert_eq!(results(&events).len(), 1);
        assert!(results(&events)[0].is_error);
        let last = events.iter().rposition(|e| matches!(e.payload, P::TurnCompleted { .. })).unwrap();
        assert_eq!(last, events.len() - 1, "nothing is drawn after the turn closed");
    }

    /// A denied command closes `failed` with agy's own refusal as its text.
    #[test]
    fn a_denied_call_fails_with_agys_reason() {
        let events = replay(include_str!("fixtures/permission_deny.jsonl"));
        let done = results(&events);
        assert!(done[0].is_error);
        assert!(done[0].text.contains("user denied permission"));
    }

    /// An account that has not passed Antigravity's check gets one line of
    /// text and `end_turn`, which is a login failure, not a reply.
    #[test]
    fn an_unverified_account_is_a_login_failure() {
        let events = replay(include_str!("fixtures/verification_required.jsonl"));
        match &events.last().unwrap().payload {
            P::TurnCompleted { status, auth_failed, .. } => {
                assert_eq!(*status, TurnStatus::Error);
                assert!(*auth_failed);
            }
            other => panic!("expected the turn closed, got {other:?}"),
        }
    }
}
