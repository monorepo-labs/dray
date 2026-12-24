//! Any ACP agent's `session/update` stream onto Dray's events.
//!
//! Written to the protocol rather than to one agent: a call is drawn once it
//! has something to show (its input, a diff, a running status or a card), its
//! fields merged across `tool_call_update`s since the spec lets an agent send
//! them piecemeal, and the common spellings of a path, a command or an edit's
//! two sides are renamed to the ones the transcript's rows read.

use crate::events::{
    usage::ContextWindow, AgentEvent, AgentEventPayload, BlockType, DeltaEvent, FileChange, FileEdit, SessionInfo,
    ToolResult, ToolType, TurnStatus, Usage,
};
use crate::harness::acp::{block_ref, ContentBlock, OpenBlock, ToolKind, ToolStatus};
use crate::harness::{null_as_default, Harness};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// A line the mapper acts on.
pub enum AcpEvent {
    Update(Update),
    /// The answer to `session/prompt`, which is how a turn ends.
    PromptDone(Box<PromptResponse>),
    /// `session/prompt` answered with an error. `auth` where the agent said it
    /// needs signing in (ACP's `auth_required`).
    PromptFailed { message: String, auth: bool },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNotification {
    #[serde(default)]
    pub session_id: String,
    pub update: Update,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "sessionUpdate", rename_all = "snake_case")]
pub enum Update {
    AgentMessageChunk {
        content: ContentBlock,
    },
    AgentThoughtChunk {
        content: ContentBlock,
    },
    ToolCall(ToolCall),
    ToolCallUpdate(ToolCall),
    UsageUpdate {
        #[serde(default)]
        used: u64,
        #[serde(default)]
        size: u64,
    },
    SessionInfoUpdate {
        #[serde(default)]
        title: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    AvailableCommandsUpdate {
        #[serde(default, deserialize_with = "null_as_default")]
        available_commands: Vec<Value>,
    },
    #[serde(rename_all = "camelCase")]
    ConfigOptionUpdate {
        #[serde(default)]
        config_options: Value,
    },
    #[serde(rename_all = "camelCase")]
    CurrentModeUpdate {
        #[serde(default)]
        current_mode_id: String,
    },
    // Seen and drawn as nothing: `session/load`'s replay of the reader's own
    // words, and a plan Dray has no row for.
    UserMessageChunk,
    Plan,
    #[serde(other)]
    Unknown,
}

/// A `tool_call` or `tool_call_update`. Every field may be absent on an
/// update, which carries only what changed.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool_call_id: String,
    /// Not in the spec, but omp and agy both name their tool here.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub kind: Option<ToolKind>,
    #[serde(default)]
    pub status: Option<ToolStatus>,
    #[serde(default)]
    pub raw_input: Option<Value>,
    #[serde(default)]
    pub raw_output: Option<Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub content: Option<Vec<ToolContent>>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub locations: Option<Vec<Location>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolContent {
    Content {
        content: ContentBlock,
    },
    #[serde(rename_all = "camelCase")]
    Diff {
        #[serde(default)]
        path: String,
        #[serde(default)]
        old_text: Option<String>,
        #[serde(default)]
        new_text: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Location {
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptResponse {
    #[serde(default)]
    pub stop_reason: String,
    #[serde(default)]
    pub usage: Option<PromptUsage>,
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cached_read_tokens: Option<u64>,
    #[serde(default)]
    pub thought_tokens: Option<u64>,
}

/// A call as merged so far, and whether its row is on screen.
struct Call {
    merged: ToolCall,
    drawn: bool,
    /// Whether the row's input already carries the diff. A row drawn first
    /// (for a permission card) gets a late one as `FileEdits`, since a drawn
    /// row's input never changes.
    diffed: bool,
}

pub struct Mapper {
    session_id: String,
    harness: Harness,
    label: &'static str,
    seq: Arc<AtomicU64>,
    turn_open: bool,
    open: Option<OpenBlock>,
    blocks: u64,
    occupancy: Option<ContextWindow>,
    calls: HashMap<String, Call>,
    closed: HashSet<String>,
}

impl Mapper {
    pub fn new(session_id: String, harness: Harness, seq: Arc<AtomicU64>) -> Self {
        Self {
            session_id,
            harness,
            label: harness.label(),
            seq,
            turn_open: false,
            open: None,
            blocks: 0,
            occupancy: None,
            calls: HashMap::new(),
            closed: HashSet::new(),
        }
    }

    /// The input a call is drawn with, for a card on it.
    pub fn running_input(&self, call_id: &str) -> Option<Value> {
        self.calls.get(call_id).map(|c| tool_input(&c.merged))
    }

    /// A turn is open with no call of its own running.
    pub fn between_steps(&self) -> bool {
        self.turn_open && self.calls.is_empty()
    }

    pub fn map(&mut self, event: AcpEvent) -> Vec<AgentEvent> {
        match event {
            AcpEvent::Update(update) => self.update(update),
            AcpEvent::PromptDone(response) => self.prompt_done(*response),
            AcpEvent::PromptFailed { message, auth } => {
                let mut out = self.ensure_turn();
                out.extend(self.close_open());
                let text = if auth {
                    format!("{} isn't signed in. Sign in, then send again.", self.label)
                } else {
                    message
                };
                out.push(self.turn_completed(TurnStatus::Error, None, Some(text), auth, None));
                out
            }
        }
    }

    /// Draws a call a permission card is about to name, whatever it has so
    /// far, so the card sits under its row.
    pub fn draw_for_card(&mut self, call: ToolCall) -> Vec<AgentEvent> {
        self.tool(call, true)
    }

    fn update(&mut self, update: Update) -> Vec<AgentEvent> {
        match update {
            Update::AgentMessageChunk { content } => match content.text() {
                Some(text) if !text.is_empty() => self.chunk(BlockType::Text, text),
                _ => Vec::new(),
            },
            Update::AgentThoughtChunk { content } => match content.text() {
                Some(text) if !text.is_empty() => self.chunk(BlockType::Thinking, text),
                _ => Vec::new(),
            },
            Update::ToolCall(call) | Update::ToolCallUpdate(call) => self.tool(call, false),
            Update::UsageUpdate { used, size } => {
                if used > 0 && size > 0 {
                    self.occupancy = Some(ContextWindow {
                        used_tokens: used,
                        max_tokens: size,
                    });
                }
                Vec::new()
            }
            Update::SessionInfoUpdate { .. }
            | Update::AvailableCommandsUpdate { .. }
            | Update::ConfigOptionUpdate { .. }
            | Update::CurrentModeUpdate { .. }
            | Update::UserMessageChunk
            | Update::Plan
            | Update::Unknown => Vec::new(),
        }
    }

    fn tool(&mut self, call: ToolCall, force: bool) -> Vec<AgentEvent> {
        let id = call.tool_call_id.clone();
        if id.is_empty() || self.closed.contains(&id) {
            return Vec::new();
        }
        let entry = self.calls.entry(id.clone()).or_insert_with(|| Call {
            merged: ToolCall {
                tool_call_id: id.clone(),
                ..Default::default()
            },
            drawn: false,
            diffed: false,
        });
        merge(&mut entry.merged, call);
        let status = entry.merged.status;
        let kind = entry.merged.kind.unwrap_or_default();
        // A drawn row's input is final, and an edit's row is its file and its
        // diff. omp sends its own patch language up front and the path and
        // diff only with the result, so an edit waits for a path.
        let ready = if tool_type(&tool_name(&entry.merged, kind), kind) == ToolType::FileEdit {
            force || tool_input(&entry.merged).get("file_path").is_some()
        } else {
            force
                || has_input(&entry.merged)
                || entry.merged.content.iter().flatten().any(|c| matches!(c, ToolContent::Diff { .. }))
                || matches!(status, Some(ToolStatus::InProgress | ToolStatus::Completed | ToolStatus::Failed))
        };

        let has_diff = entry.merged.content.iter().flatten().any(|c| matches!(c, ToolContent::Diff { .. }));
        let late = (entry.drawn && !entry.diffed && has_diff).then(|| file_edits(&entry.merged));
        entry.diffed |= late.is_some();
        let mut out = Vec::new();
        if let Some(edits) = late {
            out.push(self.event(AgentEventPayload::FileEdits { call_id: Some(id.clone()), edits }));
        }
        let Some(entry) = self.calls.get_mut(&id) else { return out };
        if !entry.drawn && ready {
            entry.drawn = true;
            entry.diffed = has_diff;
            let merged = entry.merged.clone();
            out.extend(self.ensure_turn());
            out.extend(self.close_open());
            let kind = merged.kind.unwrap_or_default();
            let name = tool_name(&merged, kind);
            out.push(self.event(AgentEventPayload::ToolCallStarted {
                call_id: id.clone(),
                tool_type: tool_type(&name, kind),
                input: tool_input(&merged),
                name,
                raw_input: None,
                title: None,
            }));
        }

        let Some(status) = status.filter(|s| s.is_final()) else {
            return out;
        };
        let Some(call) = self.calls.remove(&id) else { return out };
        self.closed.insert(id.clone());
        if !call.drawn {
            // Finished before it had anything to show: drawn and closed at once.
            out.extend(self.ensure_turn());
            out.extend(self.close_open());
            let kind = call.merged.kind.unwrap_or_default();
            let name = tool_name(&call.merged, kind);
            out.push(self.event(AgentEventPayload::ToolCallStarted {
                call_id: id.clone(),
                tool_type: tool_type(&name, kind),
                input: tool_input(&call.merged),
                name,
                raw_input: None,
                title: None,
            }));
        }
        out.push(self.event(AgentEventPayload::ToolCallCompleted {
            call_id: id,
            result: ToolResult {
                text: result_text(&call.merged),
                is_error: status == ToolStatus::Failed,
                structured: None,
                exit_code: exit_code(call.merged.raw_output.as_ref()),
                duration_ms: None,
                images: Vec::new(),
            },
        }));
        out.push(self.event(AgentEventPayload::ModelRequestStarted));
        out
    }

    fn chunk(&mut self, kind: BlockType, text: &str) -> Vec<AgentEvent> {
        let mut out = self.ensure_turn();
        out.extend(self.stream(kind, text));
        out
    }

    fn prompt_done(&mut self, response: PromptResponse) -> Vec<AgentEvent> {
        let mut out = self.ensure_turn();
        out.extend(self.close_open());
        let label = self.label;
        let (status, final_text) = match response.stop_reason.as_str() {
            "refusal" => (TurnStatus::Error, Some(format!("{label} refused this prompt."))),
            "max_tokens" => (TurnStatus::Error, Some(format!("{label} stopped: the model hit its output token limit."))),
            "max_turn_requests" => (TurnStatus::Error, Some(format!("{label} stopped: the turn hit its request limit."))),
            _ => (TurnStatus::Success, None),
        };
        let usage = response.usage.map(|u| Usage {
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
            cached_input_tokens: u.cached_read_tokens,
            reasoning_tokens: u.thought_tokens,
            context_window: self.occupancy,
            ..Default::default()
        });
        out.push(self.turn_completed(status, Some(response.stop_reason), final_text, false, usage));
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
        // stand-in closes it. A late `failed` for it is dropped as closed.
        let open: Vec<String> = self.calls.drain().map(|(id, _)| id).collect();
        self.closed.extend(open);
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
            Some(block) => crate::harness::acp::commit(block, |payload| self.event(payload)),
            None => Vec::new(),
        }
    }

    pub fn synthesize(&self, payload: AgentEventPayload) -> AgentEvent {
        self.event(payload)
    }

    fn event(&self, payload: AgentEventPayload) -> AgentEvent {
        AgentEvent::mint(self.session_id.clone(), self.harness, self.seq.fetch_add(1, Relaxed), None, None, payload)
    }
}

/// Folds an update onto what is known of its call: a field present replaces
/// the old one, a field absent leaves it.
fn merge(into: &mut ToolCall, from: ToolCall) {
    if from.name.is_some() {
        into.name = from.name;
    }
    if from.title.is_some() {
        into.title = from.title;
    }
    if from.kind.is_some() {
        into.kind = from.kind;
    }
    if from.status.is_some() {
        into.status = from.status;
    }
    if from.raw_input.as_ref().is_some_and(|v| !v.is_null()) {
        into.raw_input = from.raw_input;
    }
    if from.raw_output.is_some() {
        into.raw_output = from.raw_output;
    }
    if from.content.is_some() {
        into.content = from.content;
    }
    if from.locations.as_ref().is_some_and(|l| !l.is_empty()) {
        into.locations = from.locations;
    }
}

fn has_input(call: &ToolCall) -> bool {
    match &call.raw_input {
        Some(Value::Object(map)) => !map.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

fn tool_name(call: &ToolCall, kind: ToolKind) -> String {
    call.name
        .clone()
        .filter(|n| !n.is_empty())
        .or_else(|| call.title.clone().filter(|t| !t.is_empty() && t.len() <= 40))
        .unwrap_or_else(|| kind.name().to_string())
}

/// The common tool names onto Dray's row types, ACP's kind as the fallback.
fn tool_type(name: &str, kind: ToolKind) -> ToolType {
    match name.to_ascii_lowercase().as_str() {
        "bash" | "shell" | "run_command" | "run_shell_command" | "exec" | "execute" | "terminal" => ToolType::Shell,
        "read" | "read_file" | "view" | "view_file" | "cat" => ToolType::FileRead,
        "write" | "write_file" | "edit" | "edit_file" | "multi_edit" | "multiedit" | "replace" | "patch"
        | "apply_patch" | "str_replace" | "create_file" => ToolType::FileEdit,
        "grep" | "glob" | "find" | "search" | "ls" | "list" | "list_dir" => ToolType::Search,
        "fetch" | "web_fetch" | "web_search" | "websearch" | "webfetch" => ToolType::Web,
        _ => kind.tool_type(),
    }
}

/// The call's arguments as the row draws them: Claude Code's spelling of a
/// path, a command and an edit's two sides, read off the many spellings ACP
/// agents use, and an edit's `diff` content where the agent sent one.
pub fn tool_input(call: &ToolCall) -> Value {
    const RENAMES: [(&str, &str); 17] = [
        ("path", "file_path"),
        ("filePath", "file_path"),
        ("filepath", "file_path"),
        ("file", "file_path"),
        ("filename", "file_path"),
        ("absolute_path", "file_path"),
        ("target_file", "file_path"),
        ("cmd", "command"),
        ("oldText", "old_string"),
        ("old_text", "old_string"),
        ("old_str", "old_string"),
        ("oldString", "old_string"),
        ("newText", "new_string"),
        ("new_text", "new_string"),
        ("new_str", "new_string"),
        ("newString", "new_string"),
        ("query", "pattern"),
    ];
    let mut map = match call.raw_input.clone() {
        Some(Value::Object(map)) => map,
        Some(Value::Null) | None => Map::new(),
        Some(other) => return json!({ "_unparsed": other.to_string() }),
    };
    for (from, to) in RENAMES {
        if let Some(value) = map.remove(from) {
            map.entry(to.to_string()).or_insert(value);
        }
    }
    if let Some(Value::Array(parts)) = map.get("command").cloned() {
        let words: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
        map.insert("command".into(), Value::String(words.join(" ")));
    }
    for content in call.content.iter().flatten() {
        if let ToolContent::Diff { path, old_text, new_text } = content {
            if !path.is_empty() {
                map.insert("file_path".into(), Value::String(path.clone()));
            }
            match old_text {
                Some(old) => {
                    map.insert("old_string".into(), Value::String(old.clone()));
                    map.insert("new_string".into(), Value::String(new_text.clone().unwrap_or_default()));
                }
                None => {
                    map.entry("content".to_string())
                        .or_insert_with(|| Value::String(new_text.clone().unwrap_or_default()));
                }
            }
            break;
        }
    }
    // A relative path reads better as the absolute one the agent located.
    let located = call
        .locations
        .iter()
        .flatten()
        .map(|l| l.path.as_str())
        .find(|p| std::path::Path::new(p).is_absolute());
    match (map.get("file_path").and_then(Value::as_str), located) {
        (Some(path), Some(abs)) if !std::path::Path::new(path).is_absolute() && abs.ends_with(path) => {
            map.insert("file_path".into(), Value::String(abs.to_string()));
        }
        (None, Some(abs)) if call.kind.is_some_and(|k| matches!(k, ToolKind::Read | ToolKind::Edit | ToolKind::Delete)) => {
            map.insert("file_path".into(), Value::String(abs.to_string()));
        }
        _ => {}
    }
    if !map.contains_key("description") {
        // A title that only repeats the tool's name says nothing ("Edited edit").
        let named = call.name.as_deref().unwrap_or_default();
        if let Some(title) = call.title.as_deref().filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case(named)) {
            map.insert("description".into(), Value::String(title.to_string()));
        }
    }
    Value::Object(map)
}

/// A call's diffs as whole-hunk unified diffs: every old line out, every new
/// line in. The fragments an edit carries are small, so no line matching.
fn file_edits(call: &ToolCall) -> Vec<FileEdit> {
    call.content
        .iter()
        .flatten()
        .filter_map(|content| {
            let ToolContent::Diff { path, old_text, new_text } = content else { return None };
            let lines = |text: &str, mark: char| text.lines().map(|l| format!("{mark}{l}")).collect::<Vec<_>>();
            let old = old_text.as_deref().map(|t| lines(t, '-')).unwrap_or_default();
            let new = lines(new_text.as_deref().unwrap_or_default(), '+');
            let head = format!("@@ -{},{} +{},{} @@", usize::from(!old.is_empty()), old.len(), usize::from(!new.is_empty()), new.len());
            let diff = std::iter::once(head).chain(old).chain(new).collect::<Vec<_>>().join("\n");
            Some(FileEdit {
                path: path.clone(),
                change: if old_text.is_none() { FileChange::Add } else { FileChange::Update },
                unified_diff: Some(diff),
            })
        })
        .collect()
}

/// What a finished call reports: an edit's diff is drawn from its input, so
/// it reports nothing; anything else its output text.
fn result_text(call: &ToolCall) -> String {
    if call.content.iter().flatten().any(|c| matches!(c, ToolContent::Diff { .. })) {
        return String::new();
    }
    match &call.raw_output {
        Some(Value::String(text)) => return text.clone(),
        Some(Value::Object(out)) => {
            for key in ["output", "stdout", "text", "result"] {
                if let Some(text) = out.get(key).and_then(Value::as_str) {
                    return text.to_string();
                }
            }
            if let Some(Value::Array(parts)) = out.get("content") {
                let text: String = parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect();
                if !text.is_empty() {
                    return text;
                }
            }
        }
        _ => {}
    }
    call.content
        .iter()
        .flatten()
        .filter_map(|c| match c {
            ToolContent::Content { content } => content.text(),
            _ => None,
        })
        .collect()
}

fn exit_code(output: Option<&Value>) -> Option<i32> {
    let out = output?;
    ["exit_code", "exitCode"]
        .iter()
        .find_map(|k| out.get(k).and_then(Value::as_i64))
        .map(|c| c as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::AgentEventPayload as P;

    fn replay(fixture: &str) -> Vec<AgentEvent> {
        let harness = Harness::Acp("omp");
        let mut mapper = Mapper::new("s".into(), harness, Arc::new(AtomicU64::new(0)));
        let mut out = Vec::new();
        for line in fixture.lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if v.get("method").and_then(Value::as_str) == Some("session/update") {
                let note: UpdateNotification = serde_json::from_value(v["params"].clone()).unwrap();
                out.extend(mapper.map(AcpEvent::Update(note.update)));
            } else if v.get("result").is_some() && v["id"] == 4 {
                let done: PromptResponse = serde_json::from_value(v["result"].clone()).unwrap();
                out.extend(mapper.map(AcpEvent::PromptDone(Box::new(done))));
            }
        }
        out
    }

    /// omp's real turn: thinking, a write it ran unasked, a shell command it
    /// asked for, a reply, one close.
    #[test]
    fn an_omp_turn_maps_to_one_exchange() {
        let events = replay(include_str!("fixtures/omp_turn.jsonl"));
        let starts: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted { name, tool_type, input, .. } => Some((name.clone(), tool_type.clone(), input.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0].0, "write");
        assert_eq!(starts[0].1, ToolType::FileEdit);
        assert_eq!(starts[0].2["file_path"], "/tmp/acpcap/notes.txt");
        assert_eq!(starts[0].2["content"], "hello");
        assert_eq!(starts[1].1, ToolType::Shell);
        assert_eq!(starts[1].2["command"], "ls -la");

        let results: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 2);
        assert!(results[1].text.contains("notes.txt"));
        assert!(!results[1].is_error);

        let turns = events.iter().filter(|e| matches!(e.payload, P::TurnStarted(_))).count();
        let closes = events.iter().filter(|e| matches!(e.payload, P::TurnCompleted { .. })).count();
        assert_eq!((turns, closes), (1, 1));
        assert!(events.iter().any(|e| matches!(&e.payload, P::AssistantText { text, .. } if text.contains("notes.txt"))));
        assert!(events.iter().any(|e| matches!(&e.payload, P::Reasoning { text, .. } if !text.is_empty())));
    }

    /// omp's edit arrives as its own patch language with no path, and the
    /// path and diff only with the result: drawn once, as an edit of the file.
    #[test]
    fn an_omp_edit_waits_for_its_diff() {
        let events = replay(include_str!("fixtures/omp_edit.jsonl"));
        let input = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { input, .. } => Some(input.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(input["file_path"], "/tmp/acpcap/hello.txt");
        assert_eq!(input["old_string"], "hi\n");
        assert_eq!(input["new_string"], "hi\nthere\n");
        assert!(input.get("description").is_none(), "{input}");
    }

    /// A call announced bare is held until something worth drawing arrives,
    /// and a diff draws it as an edit of both sides.
    #[test]
    fn a_bare_call_waits_for_its_input() {
        let mut mapper = Mapper::new("s".into(), Harness::Acp("x"), Arc::new(AtomicU64::new(0)));
        let bare: ToolCall = serde_json::from_value(json!({"toolCallId": "t", "title": "Edit", "kind": "edit", "status": "pending"})).unwrap();
        assert!(mapper.map(AcpEvent::Update(Update::ToolCall(bare))).is_empty());
        let diff: ToolCall = serde_json::from_value(json!({
            "toolCallId": "t",
            "content": [{"type": "diff", "path": "/a/b.rs", "oldText": "x", "newText": "y"}]
        }))
        .unwrap();
        let out = mapper.map(AcpEvent::Update(Update::ToolCallUpdate(diff)));
        let input = out
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { input, .. } => Some(input.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(input["file_path"], "/a/b.rs");
        assert_eq!(input["old_string"], "x");
        assert_eq!(input["new_string"], "y");
    }

    /// A row drawn for its permission card before the diff came still shows
    /// the diff, as `FileEdits` on its call, ahead of its result.
    #[test]
    fn a_late_diff_reaches_a_drawn_row() {
        let mut mapper = Mapper::new("s".into(), Harness::Acp("x"), Arc::new(AtomicU64::new(0)));
        let asked: ToolCall = serde_json::from_value(json!({"toolCallId": "t", "title": "Edit", "kind": "edit"})).unwrap();
        assert!(mapper.draw_for_card(asked).iter().any(|e| matches!(e.payload, P::ToolCallStarted { .. })));
        let done: ToolCall = serde_json::from_value(json!({
            "toolCallId": "t",
            "status": "completed",
            "content": [{"type": "diff", "path": "/a/b.rs", "oldText": "x\ny", "newText": "z"}]
        }))
        .unwrap();
        let out = mapper.map(AcpEvent::Update(Update::ToolCallUpdate(done)));
        let edits = out.iter().position(|e| matches!(e.payload, P::FileEdits { .. })).expect("no edits");
        let result = out.iter().position(|e| matches!(e.payload, P::ToolCallCompleted { .. })).unwrap();
        assert!(edits < result);
        let P::FileEdits { call_id, edits } = &out[edits].payload else { unreachable!() };
        assert_eq!(call_id.as_deref(), Some("t"));
        assert_eq!(edits[0].path, "/a/b.rs");
        assert_eq!(edits[0].unified_diff.as_deref(), Some("@@ -1,2 +1,1 @@\n-x\n-y\n+z"));
    }

    #[test]
    fn an_auth_failure_says_so() {
        let mut mapper = Mapper::new("s".into(), Harness::Acp("x"), Arc::new(AtomicU64::new(0)));
        let out = mapper.map(AcpEvent::PromptFailed {
            message: "Authentication required".into(),
            auth: true,
        });
        assert!(out.iter().any(|e| matches!(&e.payload, P::TurnCompleted { auth_failed: true, .. })));
    }
}
