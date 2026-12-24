//! fx's ACP vocabulary onto Dray's.
//!
//! Three things are synthesized rather than read, and each is noted where it
//! is minted. fx sends no turn-started line — the turn opens when the prompt
//! request is written and closes when it answers — so `TurnStarted` is minted
//! on the first update after a prompt. It sends no "requesting" ping, so
//! `ModelRequestStarted` is minted with it and after every tool result. And a
//! thought chunk carries no id, so one thinking block runs until the next
//! non-thought update.

use crate::events::{
    usage::ContextWindow, AgentEvent, AgentEventPayload, BackgroundTask, BlockType, DeltaEvent, SessionInfo, Subagent, ToolResult, ToolType, TurnStatus, Usage,
};
use crate::harness::acp::{self, block_ref, OpenBlock};
use crate::harness::{mentions_any, Harness};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::parser::{
    FxEvent, PromptResponse, Recovery, SessionUpdate, ToolContent, ToolKind, ToolStatus,
};

/// What fx says when the session's provider wants a login. Written to
/// under-match: a wording missed costs the login button and keeps the
/// sentence. Read off the live refusal `fx needs a Grok subscription login for
/// this model. Run fx login grok.`
const LOGIN_NEEDLES: &[&str] = &["login", "log in", "sign in", "not authenticated"];

/// fx's own diagnostics, which it emits into the agent message stream rather
/// than to stderr: context-limit truncation and skill-discovery warnings, each
/// a chunk of its own before the answer. Matched on their fixed machine
/// prefixes — a real reply opens with neither.
///
// ponytail: prefix match on the two observed shapes; a new diagnostic prefix fx
// adds later shows through until it is listed here.
fn is_fx_diagnostic(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("[context]") || t.starts_with("skill discovery warning:")
}

/// Per-session state the mapping needs across lines.
pub struct Mapper {
    /// Dray's own id, never fx's. Every event the frontend routes is keyed on
    /// this, and the two are only joined on the index entry.
    session_id: String,
    seq: Arc<AtomicU64>,
    /// Whether this turn's `TurnStarted` has gone out. fx sends no start line,
    /// so the first update mints one and this keeps the rest from repeating it.
    turn_open: bool,
    /// The one block streaming right now. fx interleaves thought and text
    /// chunks with no ids on the thoughts, so at most one block is open and a
    /// chunk of the other kind closes it.
    open: Option<OpenBlock>,
    /// Ids handed to thought blocks, which carry none of their own.
    thoughts: u64,
    /// The newest occupancy reading, folded onto the turn's own
    /// `TurnCompleted` — the composer's ring reads it back out of the log, and
    /// `UsageUpdate` is not persisted.
    occupancy: Option<ContextWindow>,
    /// Text a running call has streamed, by call id. A shell's stdout arrives
    /// one `in_progress` update per line, whole, so for a shell the result is
    /// what accumulated here — see [`result_text`].
    outputs: HashMap<String, String>,
    /// Calls fx ran as `execute`, whose stream is their output.
    shells: HashSet<String>,
    /// Calls started and not yet answered.
    running: HashSet<String>,
    /// Message ids whose chunks are fx diagnostics, not the answer — kept so a
    /// diagnostic streamed over several chunks is dropped whole, not only its
    /// first fragment.
    suppressed: HashSet<String>,
    /// Calls that opened a subagent run, so the closing update can close it —
    /// a `tool_call_update` names an id and nothing else.
    ///
    /// The run is Dray's, not fx's: nothing about a child streams over ACP, so
    /// the spawning call *is* the whole account and the panel row holds only
    /// what that call already said. Filed anyway, since a session that
    /// delegated six times otherwise reports none of them; the chat draws the
    /// tool row rather than a link into the panel, which is what
    /// `SubagentRun.inline` is for.
    subagents: HashMap<String, Run>,
    /// `subagent` calls stopping or closing a named child, by call id. fx 0.0.17
    /// sends no report for a child stopped mid-work, so this call's close is the
    /// only thing that can end its run.
    stops: HashMap<String, String>,
    /// The running turn is Dray's compaction: the occupancy before it, and when
    /// it began. fx's answer to that prompt is not the agent talking, so its
    /// text is dropped and the turn closes on `ContextCompacted`.
    compaction: Option<(Option<u64>, std::time::Instant)>,
}

/// An open delegated run, by its spawning call.
struct Run {
    /// The brief, which is what the background task list names it by.
    task: String,
    /// fx 0.0.17's shape: a named child messaged in the background, whose call
    /// closes twice — once at once to say the child took the work, again with
    /// its report. `None` on fx ≤0.0.16, whose run is the call alone.
    agent: Option<String>,
    /// The first close has landed and the child is still working.
    working: bool,
}

impl Mapper {
    pub fn new(session_id: String, seq: Arc<AtomicU64>) -> Self {
        Self {
            session_id,
            seq,
            turn_open: false,
            open: None,
            thoughts: 0,
            occupancy: None,
            outputs: HashMap::new(),
            suppressed: HashSet::new(),
            subagents: HashMap::new(),
            stops: HashMap::new(),
            shells: HashSet::new(),
            running: HashSet::new(),
            compaction: None,
        }
    }

    /// Opens the turn as a compaction, once. fx says nothing when it compacts,
    /// so the indicator opens on the first line after the prompt.
    pub fn begin_compaction(&mut self, before: Option<u64>) -> Vec<AgentEvent> {
        if self.compaction.is_some() {
            return Vec::new();
        }
        self.compaction = Some((before, std::time::Instant::now()));
        let mut out = Vec::new();
        if !self.turn_open {
            self.turn_open = true;
            out.push(self.event(AgentEventPayload::TurnStarted(SessionInfo::default())));
        }
        out.push(self.event(AgentEventPayload::ContextCompactionStarted));
        out
    }

    /// Closes a compaction turn's indicator. `landed` is false for a prompt
    /// fx refused, whose counts would describe a context nothing replaced.
    fn end_compaction(&mut self, landed: bool) -> Vec<AgentEvent> {
        let Some((before, at)) = self.compaction.take() else {
            return Vec::new();
        };
        let after = self.occupancy.map(|w| w.used_tokens);
        vec![self.event(AgentEventPayload::ContextCompacted {
            trigger: Some("manual".into()),
            pre_tokens: before.filter(|_| landed),
            post_tokens: after.filter(|_| landed),
            duration_ms: Some(at.elapsed().as_millis() as u64),
            aborted: false,
        })]
    }

    /// A turn is open with no call of its own running.
    pub fn between_steps(&self) -> bool {
        self.turn_open && self.running.is_empty()
    }

    pub fn map(&mut self, event: FxEvent) -> Vec<AgentEvent> {
        match event {
            FxEvent::Update(update) => self.update(update),
            FxEvent::PromptDone(response) => self.prompt_done(response),
            FxEvent::PromptFailed { message } => self.prompt_failed(message),
            FxEvent::Unknown => Vec::new(),
        }
    }

    fn update(&mut self, update: SessionUpdate) -> Vec<AgentEvent> {
        if self.compaction.is_some()
            && matches!(update, SessionUpdate::AgentMessageChunk { .. } | SessionUpdate::AgentThoughtChunk { .. })
        {
            return Vec::new();
        }
        match update {
            SessionUpdate::AgentMessageChunk {
                message_id,
                content,
            } => {
                let Some(text) = content.text() else {
                    return Vec::new();
                };
                let id = message_id.unwrap_or_else(|| "message".to_string());
                // fx writes its own startup diagnostics — context-limit
                // truncation, skill-discovery warnings — into the message
                // stream as chunks of their own ahead of the answer. Drop them,
                // remembering the id so a diagnostic split across chunks goes
                // whole rather than leaving its tail on screen.
                //
                // Judged on the chunk that *opens* a block and no later one. A
                // reply is cut into chunks wherever fx likes, so one of them can
                // start with a line reading `[context]` — a TOML table, say —
                // and testing every chunk dropped it and the rest of the answer.
                let opening = !self
                    .open
                    .as_ref()
                    .is_some_and(|block| block.id == id && block.kind == BlockType::Text);
                if self.suppressed.contains(&id) || (opening && is_fx_diagnostic(text)) {
                    self.suppressed.insert(id);
                    return Vec::new();
                }
                let mut out = self.ensure_turn();
                out.extend(self.stream(id, BlockType::Text, text));
                out
            }

            SessionUpdate::AgentThoughtChunk { content } => {
                let Some(text) = content.text() else {
                    return Vec::new();
                };
                let mut out = self.ensure_turn();
                // Thoughts carry no id, so one block runs until something else
                // arrives. A thought after a text block is a new block; a
                // thought after a thought continues it.
                let id = match &self.open {
                    Some(block) if block.kind == BlockType::Thinking => block.id.clone(),
                    _ => {
                        self.thoughts += 1;
                        format!("thought-{}", self.thoughts)
                    }
                };
                out.extend(self.stream(id, BlockType::Thinking, text));
                out
            }

            SessionUpdate::ToolCall {
                tool_call_id,
                name,
                kind,
                raw_input,
                meta,
            } => {
                let mut out = self.ensure_turn();
                out.extend(self.close_open());
                self.running.insert(tool_call_id.clone());
                // fx 0.0.17 runs an MCP tool through `toolbox` and shows the
                // call as the tool itself, named `mcp_<server>_<tool>` — which
                // nothing can split, since either half may hold `_`. `_meta`
                // names both halves, so the row is spelled Claude's way.
                let mcp = meta.fx.tool_call.mcp;
                let name = match &mcp {
                    Some(m) => format!("mcp__{}__{}", m.server, m.tool),
                    None => name.unwrap_or_else(|| kind.name().to_string()),
                };
                let input = tool_input(kind, raw_input);
                let agent = (name == "subagent")
                    .then(|| input.get("agent").and_then(Value::as_str))
                    .flatten()
                    .map(str::to_string);
                // A message into a child still working joins that work rather
                // than starting a run: fx files the report on the first call,
                // so a second run would never close.
                let joins = agent.as_deref().is_some_and(|a| self.run_of(a).is_some());
                let task = (name == "subagent" && !joins).then(|| subagent_task(&input)).flatten();
                if let (Some(agent), Some("stop" | "close")) =
                    (&agent, input.get("action").and_then(Value::as_str))
                {
                    self.stops.insert(tool_call_id.clone(), agent.clone());
                }
                // A `wait` or any other non-delegating action is no spawn, or
                // it would draw as "Delegating" with nothing delegated.
                let tool_type = match (&task, name.as_str()) {
                    _ if mcp.is_some() => ToolType::Mcp,
                    (None, "subagent") => kind.tool_type(),
                    _ => tool_type(kind, &name),
                };
                if kind == ToolKind::Execute {
                    self.shells.insert(tool_call_id.clone());
                }
                out.push(self.event(AgentEventPayload::ToolCallStarted {
                    call_id: tool_call_id.clone(),
                    name,
                    tool_type,
                    input,
                    raw_input: None,
                    // fx's own title is a bare verb — "Writing", "Running" —
                    // and the row already conjugates the tool name. Left unset
                    // so it falls through to `toolSummary`, which draws the
                    // path or command off the input.
                    title: None,
                }));
                // fx sends no subagent lifecycle of its own, so the run is
                // minted from the call that spawned it — otherwise the panel
                // lists nothing however many children a session delegates to.
                // See [`Self::subagents`] for what this costs.
                if let Some(task) = task {
                    self.subagents.insert(
                        tool_call_id.clone(),
                        Run { task: task.clone(), agent, working: false },
                    );
                    out.push(self.subagent_event(
                        &tool_call_id,
                        AgentEventPayload::SubagentStarted {
                            // Empty, and that is the honest answer: `agent_id`
                            // is the handle a stop request names, and fx
                            // publishes none for a child. Filled with the call
                            // id it would read as stoppable and the panel would
                            // offer a button whose request fx cannot take.
                            agent_id: String::new(),
                            label: SUBAGENT_LABEL.to_string(),
                            description: Some(task),
                            prompt: None,
                        },
                    ));
                }
                out
            }

            SessionUpdate::ToolCallUpdate {
                tool_call_id,
                status,
                content,
                command_result,
            } => {
                let text: String = content
                    .iter()
                    .filter_map(|c| match c {
                        ToolContent::Content { content } => content.text(),
                        _ => None,
                    })
                    .collect();

                let Some(status) = status.filter(|s| s.is_final()) else {
                    // Streamed output. Kept for the result rather than drawn
                    // — the row draws the committed result, and a shell's
                    // stdout is what these carry.
                    if !text.is_empty() {
                        self.outputs
                            .entry(tool_call_id)
                            .or_default()
                            .push_str(&text);
                    }
                    return Vec::new();
                };

                let streamed = self.outputs.remove(&tool_call_id).unwrap_or_default();
                let shell = self.shells.remove(&tool_call_id);
                self.running.remove(&tool_call_id);
                let result = ToolResult {
                    text: result_text(shell, streamed, text),
                    is_error: status == ToolStatus::Failed,
                    structured: None,
                    exit_code: command_result
                        .as_ref()
                        .and_then(|r| r.exit_code)
                        .map(|code| code as i32),
                    duration_ms: command_result.as_ref().and_then(|r| r.duration_ms),
                    images: Vec::new(),
                };

                let report = is_report(&result.text);
                let mut out = vec![self.event(AgentEventPayload::ToolCallCompleted {
                    call_id: tool_call_id.clone(),
                    result,
                })];
                // A named child's first close only says it took the work, so
                // the run stays open, listed as a background task, until the
                // report closes the call again. The task is what keeps the run
                // open in the transcript, and what closes it if the child dies
                // before reporting: `settle_dead_child` empties the set.
                if let Some(run) = self.subagents.get_mut(&tool_call_id) {
                    if run.agent.is_some() && !run.working && !report && status != ToolStatus::Failed {
                        run.working = true;
                        out.push(self.background_tasks());
                        out.push(self.event(AgentEventPayload::ModelRequestStarted));
                        return out;
                    }
                }
                // Closes the run the spawning call opened, or the panel row
                // shimmers for the rest of the session.
                out.extend(self.close_run(&tool_call_id, status_word(status)));
                // A stopped or closed child never reports, so its run ends here.
                if let Some(agent) = self.stops.remove(&tool_call_id) {
                    if status != ToolStatus::Failed {
                        if let Some(id) = self.run_of(&agent) {
                            out.extend(self.close_run(&id, "stopped"));
                        }
                    }
                }
                // The model reads the result next. Same reading Codex's mapper
                // makes, for the same working indicator.
                out.push(self.event(AgentEventPayload::ModelRequestStarted));
                out
            }

            SessionUpdate::UsageUpdate { used, size } => {
                let window = match (used, size) {
                    (Some(used), Some(size)) if size > 0 => Some(ContextWindow {
                        used_tokens: used,
                        max_tokens: size,
                    }),
                    _ => None,
                };
                if window.is_some() {
                    self.occupancy = window;
                }
                vec![self.event(AgentEventPayload::UsageUpdate(Usage {
                    context_window: window,
                    ..Default::default()
                }))]
            }

            // fx's own title is dropped: Dray titles fx sessions itself.
            SessionUpdate::SessionInfoUpdate { meta } => match meta.fx.model_response_recovery {
                Some(Some(recovery)) => self.recovery(recovery),
                // The retry is over and the request is going out. Deltas never
                // reach the events list, so without this the retry row would
                // stay up over the reply streaming in under it.
                Some(None) => vec![self.event(AgentEventPayload::ModelRequestStarted)],
                None => Vec::new(),
            },

            SessionUpdate::AvailableCommandsUpdate
            | SessionUpdate::UserMessageChunk
            | SessionUpdate::CurrentModeUpdate
            | SessionUpdate::Plan
            | SessionUpdate::Unknown => Vec::new(),
        }
    }

    /// A model request fx is retrying (0.0.17), as the retry row.
    ///
    /// fx retries until it gets through or the turn is stopped, and restates
    /// the countdown every second, so this fires once a second for as long as
    /// a network is down. The read loop emits these and logs none of them.
    ///
    /// `recovered` arrives after the reply it recovered and `failed` just
    /// before the prompt answers, so each is already on screen another way.
    /// Any other state is drawn with fx's own sentence, `need_user` included:
    /// never seen over ACP on a custom connection, where a quota or filter
    /// refusal answers `refused` at once, but documented for `fx ask --json`.
    fn recovery(&mut self, recovery: Recovery) -> Vec<AgentEvent> {
        if matches!(recovery.state.as_str(), "recovered" | "failed") {
            return Vec::new();
        }
        let message = recovery
            .message
            .filter(|m| !m.trim().is_empty())
            .or_else(|| recovery.need.as_ref().map(|need| format!("fx is waiting on you: {need}")));
        vec![self.event(AgentEventPayload::ApiRetry {
            attempt: recovery.attempt.unwrap_or(1),
            // Unbounded: fx retries until it gets through or is stopped.
            max_retries: 0,
            status: None,
            reason: recovery.need,
            message,
        })]
    }

    fn prompt_done(&mut self, response: PromptResponse) -> Vec<AgentEvent> {
        let mut out = self.close_open();
        out.extend(self.end_compaction(true));

        let (status, final_text) = match response.stop_reason.as_str() {
            // `refused` answered a prompt fx declined to run at all — an image
            // on a provider that takes none, on capture. Nothing else on the
            // wire says so, so the sentence is minted here.
            "refused" | "refusal" => (
                TurnStatus::Error,
                Some("fx refused this prompt.".to_string()),
            ),
            // ACP's two other terminal reasons: the turn ended with the work
            // unfinished, and fx sends no sentence saying so.
            "max_tokens" => (
                TurnStatus::Error,
                Some("fx stopped: the model hit its output token limit.".to_string()),
            ),
            "max_turn_requests" => (
                TurnStatus::Error,
                Some("fx stopped: the turn hit its request limit.".to_string()),
            ),
            // `end_turn`, and `cancelled` — the reader's own Stop, reported as
            // a success carrying a reason nothing draws, the reading Codex's
            // `interrupted` makes.
            _ => (TurnStatus::Success, None),
        };

        let usage = response.usage;
        out.push(self.turn_completed(
            status,
            Some(response.stop_reason),
            final_text,
            false,
            Some(Usage {
                input_tokens: usage.input_tokens,
                output_tokens: usage.output_tokens,
                cached_input_tokens: usage.cache_read_tokens,
                cache_write_tokens: usage.cache_write_tokens,
                reasoning_tokens: usage.reasoning_tokens,
                context_window: self.occupancy,
                ..Default::default()
            }),
        ));
        out
    }

    /// `session/prompt` refused outright. The sentence is fx's own and usually
    /// names its cure (`Run fx login grok.`), so it is the row's text.
    fn prompt_failed(&mut self, message: String) -> Vec<AgentEvent> {
        let mut out = self.close_open();
        out.extend(self.end_compaction(false));
        let auth_failed = mentions_any(&message, LOGIN_NEEDLES);
        out.push(self.turn_completed(
            TurnStatus::Error,
            None,
            Some(message),
            auth_failed,
            None,
        ));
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
            // Filled by `session::ingest`, the only layer that knows the tree.
            head: None,
        });
        self.turn_open = false;
        self.outputs.clear();
        self.shells.clear();
        self.running.clear();
        event
    }

    /// Opens the turn on its first update. fx has no turn-started line: the
    /// prompt request is the start and its answer the end, and neither passes
    /// through here — so the first thing the model says is what opens it.
    fn ensure_turn(&mut self) -> Vec<AgentEvent> {
        if self.turn_open {
            return Vec::new();
        }
        self.turn_open = true;
        vec![
            self.event(AgentEventPayload::TurnStarted(SessionInfo::default())),
            self.event(AgentEventPayload::ModelRequestStarted),
        ]
    }

    /// Appends a chunk to the block `id`, opening it first where it is not the
    /// one already open.
    fn stream(&mut self, id: String, kind: BlockType, text: &str) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        let same = self
            .open
            .as_ref()
            .is_some_and(|block| block.id == id && block.kind == kind);
        if !same {
            out.extend(self.close_open());
            out.push(self.event(AgentEventPayload::Delta(DeltaEvent::BlockStart {
                block: block_ref(&id),
                block_type: kind.clone(),
            })));
            self.open = Some(OpenBlock {
                id: id.clone(),
                kind,
                text: String::new(),
            });
        }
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

    /// Mints an event the read loop needs but no update carried — a permission
    /// request arrives as a JSON-RPC *request* and never reaches [`Self::map`].
    pub fn synthesize(&self, payload: AgentEventPayload) -> AgentEvent {
        self.event(payload)
    }

    /// The spawning call of `agent`'s open run, if it has one.
    fn run_of(&self, agent: &str) -> Option<String> {
        self.subagents
            .iter()
            .find(|(_, run)| run.agent.as_deref() == Some(agent))
            .map(|(id, _)| id.clone())
    }

    /// Ends the run `call_id` opened, if it is still open.
    fn close_run(&mut self, call_id: &str, status: &str) -> Vec<AgentEvent> {
        let Some(run) = self.subagents.remove(call_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if run.working {
            out.push(self.background_tasks());
        }
        out.push(self.subagent_event(
            call_id,
            AgentEventPayload::SubagentCompleted {
                agent_id: String::new(),
                status: status.to_string(),
                summary: None,
                // fx reports no per-child usage; the turn's own figures cover
                // the parent and child together.
                usage: None,
            },
        ));
        out
    }

    /// The named children still working, as the whole set — the payload
    /// replaces. Each is keyed on its spawning call, which is the run's own id,
    /// since fx publishes no handle for a child.
    fn background_tasks(&self) -> AgentEvent {
        let mut tasks: Vec<BackgroundTask> = self
            .subagents
            .iter()
            .filter(|(_, run)| run.working)
            .map(|(id, run)| BackgroundTask {
                task_id: id.clone(),
                task_type: "local_agent".to_string(),
                description: run.task.clone(),
            })
            .collect();
        tasks.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        self.event(AgentEventPayload::BackgroundTasksChanged { tasks })
    }

    /// A lifecycle event belonging to a run rather than to the conversation.
    /// The envelope's `id` is the spawning call's, which is what the transcript
    /// correlates a run on.
    fn subagent_event(&self, call_id: &str, payload: AgentEventPayload) -> AgentEvent {
        let mut event = self.event(payload);
        event.subagent = Some(Subagent {
            id: call_id.to_string(),
            label: Some(SUBAGENT_LABEL.to_string()),
        });
        event
    }

    fn event(&self, payload: AgentEventPayload) -> AgentEvent {
        AgentEvent::mint(
            self.session_id.clone(),
            Harness::Fx,
            self.seq.fetch_add(1, Relaxed),
            // fx names no turn on the wire, and minting one here would split
            // what the reader sees as one exchange.
            None,
            None,
            payload,
        )
    }
}

/// ACP's kind onto Dray's, which is what lets a tool fx renames tomorrow still
/// draw as what it is.
///
/// The name is consulted for the two calls ACP's kinds get wrong, and each is
/// wrong in a way that costs the row something:
///
/// - `subagent` is `other`, so a run of them collapsed into "subagent 2 calls"
///   and hid the two tasks, which is the whole of what a delegated run is.
/// - `glob_files` is `read`, and a successful file read is drawn as a dead end
///   — no body, no output — since its result is the file the agent just pulled
///   into context. A glob's result is a list of matches and the only thing the
///   row has to show, so typed that way it drew nothing at all.
///
/// Keyed on the name because there is no kind to key on; a rename costs these
/// two readings and nothing else.
pub(crate) fn tool_type(kind: ToolKind, name: &str) -> ToolType {
    match name {
        "subagent" => return ToolType::SubagentSpawn,
        "glob_files" => return ToolType::Search,
        _ => {}
    }
    kind.tool_type()
}

/// What a delegated run is called where a label is wanted. fx names its tool
/// `subagent` and nothing on the wire names the child.
const SUBAGENT_LABEL: &str = "Subagent";

/// The brief a `subagent` call was given, which is the run's own description.
/// fx up to 0.0.16 nests it under `request`; 0.0.17 messages a named child
/// (`{action:"message", agent, message}`) and has other actions on the same
/// tool — `wait` above all — which start no run and so carry no brief.
pub(super) fn subagent_task(input: &Value) -> Option<String> {
    let task = match input.get("request") {
        Some(request) => request.get("task")?.as_str()?,
        None if input.get("action")?.as_str()? == "message" => input.get("message")?.as_str()?,
        None => return None,
    }
    .trim();
    (!task.is_empty()).then(|| task.to_string())
}

/// How a run ended, in the vocabulary [`AgentEventPayload::SubagentCompleted`]
/// already uses.
/// Whether a close carries a child's report rather than fx's word that the
/// child took the work. The prefix is fx 0.0.17's, from `subagent_background`.
fn is_report(text: &str) -> bool {
    text.trim_start().starts_with("Subagent report")
}

fn status_word(status: ToolStatus) -> &'static str {
    if status == ToolStatus::Failed {
        "failed"
    } else {
        "completed"
    }
}

/// The call's arguments as the row draws them. Always an object.
///
/// A shell call carries fx's own dispatch fields beside the command —
/// `action`, `profile`, `yield_time_ms`, and the session's own `cwd` — which
/// gave every shell row an expanded body of machinery under one line of
/// command. The command is the whole input, and it is already the summary.
pub(crate) fn tool_input(kind: ToolKind, raw: Option<Value>) -> Value {
    let mut input = match raw {
        Some(Value::Object(map)) => Value::Object(map),
        Some(Value::Null) | None => json!({}),
        Some(other) => json!({ "_unparsed": other.to_string() }),
    };
    if kind == ToolKind::Execute {
        if let Some(map) = input.as_object_mut() {
            for key in ["action", "profile", "yield_time_ms", "cwd"] {
                map.remove(key);
            }
        }
    }
    input
}

/// What a finished call reports. A shell's is what it streamed; anything
/// else's is its closing text, falling back to the stream where the close
/// carried nothing a reader wants.
///
/// A shell streams its output whole, and its close is never better. Up to
/// 0.0.14 the close was `{"session_id":null,…,"backend":"captured",…}`, fx's
/// own bookkeeping, which drawn read as the command having printed JSON it
/// never printed. From 0.0.15 it is the output itself, but cut at 200 bytes
/// and marked `... output truncated ...` — so letting it win showed a long
/// `cargo test` as its first two lines. A shell that streamed nothing (fx's
/// own refusals: bad `cwd`, bad profile, a denied call) answers with its close.
///
/// Everything else goes the other way, since a streamed update is not always
/// output: `web_fetch` streams `Fetching <url>` and `Converting <url>` as
/// progress and puts the page in its closing update.
fn result_text(shell: bool, streamed: String, closing: String) -> String {
    if shell && !streamed.is_empty() {
        return streamed;
    }
    if !closing.is_empty() && !is_replay_blob(&closing) {
        return unwrap_report(&closing).or_else(|| unwrap_mcp(&closing)).unwrap_or(closing);
    }
    streamed
}

/// fx wraps a subagent's report in `{"ok":true,"result":"…","error_code":null}`,
/// and its report is the only account of the run the chat has: nothing about
/// the child streams over ACP, and the whole transcript fx keeps for it lives
/// in its own session store, which only the subagent tab reads (`history.rs`).
///
/// Unwrapped by **shape rather than by parsing**, because fx caps tool content
/// at 200 characters and that cut usually lands mid-string — so the envelope is
/// invalid JSON exactly when it carries something worth reading, and the row
/// drew the brace and the escapes instead of the sentences. A failed report
/// (`"ok":false`) is left whole: the envelope is then the whole of what it said.
fn unwrap_report(text: &str) -> Option<String> {
    let body = text.strip_prefix(r#"{"ok":true,"result":""#)?;
    unescape(body.strip_suffix(r#"","error_code":null}"#).unwrap_or(body))
}

/// An MCP tool's text, out of the `{"server":…,"tool":…,"result":{"content":
/// [{"type":"text","text":"…"}],"isError":…}}` fx 0.0.17 answers a toolbox run
/// with — by shape, for [`unwrap_report`]'s reason. A result that is not one
/// text block is left whole.
fn unwrap_mcp(text: &str) -> Option<String> {
    const TEXT: &str = r#""result":{"content":[{"type":"text","text":""#;
    if !text.starts_with(r#"{"server":"#) {
        return None;
    }
    let body = &text[text.find(TEXT)? + TEXT.len()..];
    let body = body.split_once(r#""}],"isError":"#).map_or(body, |(text, _)| text);
    unescape(body)
}

/// A JSON string's body, possibly cut short, as the text it encodes.
fn unescape(body: &str) -> Option<String> {
    // serde does the unescaping, by making the fragment a JSON string again. A
    // cut landing inside an escape leaves a tail nothing can read, so the last
    // few bytes are dropped until it parses — `\uXXXX` and its surrogate pair
    // are the longest either can be.
    (0..=body.len())
        .rev()
        .take(13)
        .filter(|end| body.is_char_boundary(*end))
        .find_map(|end| serde_json::from_str::<String>(&format!("\"{}\"", &body[..end])).ok())
}

// ponytail: prefix sniff on fx ≤0.0.14's private blob shape, still reached by
// a shell that printed nothing there; drop it once Dray requires fx 0.0.15.
fn is_replay_blob(text: &str) -> bool {
    text.starts_with("{\"session_id\":") && text.contains("\"backend\":")
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::parser::ContentBlock;
    use crate::events::AgentEventPayload as P;
    use serde_json::Value;

    const LIVE_TURN: &str = include_str!("fixtures/live_turn.jsonl");
    const CANCEL: &str = include_str!("fixtures/cancel.jsonl");
    const EDIT: &str = include_str!("fixtures/edit_file.jsonl");
    const TOOLS: &str = include_str!("fixtures/tools.jsonl");
    const REASONING: &str = include_str!("fixtures/reasoning.jsonl");
    const SHELL_CUT: &str = include_str!("fixtures/shell_cut.jsonl");

    /// Replays one capture's first prompt through the mapper: every
    /// `session/update`, then the prompt's own response.
    fn replay(fixture: &str) -> Vec<AgentEvent> {
        replay_into(&mut Mapper::new("s".into(), Arc::new(AtomicU64::new(0))), fixture)
    }

    fn replay_into(mapper: &mut Mapper, fixture: &str) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        for line in fixture.lines().filter_map(|l| l.strip_prefix("<< ")) {
            let value: Value = serde_json::from_str(line).unwrap();
            let method = value.get("method").and_then(Value::as_str);
            if method == Some("session/update") {
                let event = super::super::parser::parse_notification(
                    "session/update",
                    value["params"].clone(),
                )
                .unwrap();
                out.extend(mapper.map(event));
            } else if method.is_none() && value.get("result").and_then(|r| r.get("stopReason")).is_some() {
                let response: PromptResponse =
                    serde_json::from_value(value["result"].clone()).unwrap();
                out.extend(mapper.map(FxEvent::PromptDone(response)));
                break;
            }
        }
        out
    }

    /// The whole lifecycle off the first capture: a turn opens on the first
    /// chunk, both tool calls draw and close, the text commits whole, the
    /// turn closes with an occupancy on it.
    #[test]
    fn a_live_turn_maps_to_one_exchange() {
        let events = replay(LIVE_TURN);

        assert!(matches!(events[0].payload, P::TurnStarted(_)));
        assert!(matches!(events[1].payload, P::ModelRequestStarted));

        let starts: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(starts, ["write_file", "shell"]);

        let results: Vec<&ToolResult> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result),
                _ => None,
            })
            .collect();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].text, "wrote hello.txt (5 bytes)");
        // The shell's stdout streamed through `in_progress`; its closing
        // update carried only the replay blob, which is not drawn.
        assert_eq!(results[1].text, "       5\n");
        assert_eq!(results[1].exit_code, Some(0));

        let texts: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::AssistantText { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.last().unwrap().starts_with("Created `hello.txt`"));

        let last = events.last().unwrap();
        let P::TurnCompleted { status, usage, .. } = &last.payload else {
            panic!("the turn closes");
        };
        assert_eq!(*status, TurnStatus::Success);
        let window = usage.as_ref().unwrap().context_window.unwrap();
        assert_eq!((window.used_tokens, window.max_tokens), (7567, 272000));
    }

    /// **Nothing fx sends ever closes a block; only the next thing arriving
    /// does.** So a message the model has finished writing stays open, and its
    /// commit lands in the same breath as the tool calls that follow it — which
    /// is why the transcript cannot read a still preview as "done" and must
    /// keep the working indicator up beside it on fx (DRA-239).
    ///
    /// The other captures cannot say this: between them they carry two thought
    /// chunks, both one line, where a model that reasons puts 124 on the wire in
    /// six runs. This is grok-4.6 at `effort high`, which is the shape a reader
    /// actually sits in front of.
    #[test]
    fn a_text_block_stays_open_until_the_tool_calls_land() {
        let events = replay(REASONING);

        // Deltas are the preview; the committed events are the transcript, and
        // the adjacency being pinned is theirs.
        let committed: Vec<&P> = events
            .iter()
            .map(|e| &e.payload)
            .filter(|p| !matches!(p, P::Delta(_)))
            .collect();

        let reasoning = committed
            .iter()
            .filter(|p| matches!(p, P::Reasoning { .. }))
            .count();
        assert_eq!(reasoning, 6, "six runs of thought, one committed block each");

        // Every message but the last is closed *by* a tool call, with nothing
        // between the two. Were fx to start terminating its own blocks, this is
        // what would break first.
        let texts: Vec<usize> = committed
            .iter()
            .enumerate()
            .filter(|(_, p)| matches!(p, P::AssistantText { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(texts.len(), 6);
        for &i in &texts[..texts.len() - 1] {
            assert!(
                matches!(committed[i + 1], P::ToolCallStarted { .. }),
                "a text block is closed by the tool call that follows it, not by fx",
            );
        }

        // The last one has no tool call behind it, so the turn's own answer is
        // what closes it — `prompt_done` is the only other caller of
        // `close_open`, and without it the final message would never commit.
        let last = *texts.last().unwrap();
        assert!(matches!(committed[last + 1], P::TurnCompleted { .. }));

        // fx reports tokens, but only here: `usage_update` carries an occupancy
        // and no breakdown, so nothing on this wire can feed a live counter.
        let P::TurnCompleted { usage, .. } = committed[last + 1] else {
            unreachable!()
        };
        let window = usage.as_ref().unwrap().context_window.unwrap();
        assert_eq!(window.max_tokens, 500_000);
    }

    /// Stop: the shell's update comes back `failed` and the prompt answers
    /// `cancelled`, which is a success carrying that word — the reader's own
    /// interrupt is not a failed turn.
    #[test]
    fn a_cancelled_prompt_is_not_a_failure() {
        let events = replay(CANCEL);
        let last = events.last().unwrap();
        let P::TurnCompleted {
            status, stop_reason, ..
        } = &last.payload
        else {
            panic!("the turn closes");
        };
        assert_eq!(*status, TurnStatus::Success);
        assert_eq!(stop_reason.as_deref(), Some("cancelled"));
        assert!(events.iter().any(|e| matches!(
            &e.payload,
            P::ToolCallCompleted { result, .. } if result.is_error
        )));
    }

    /// The editor's sides reach the row under the keys `diff.ts` reads, and
    /// the shell's dispatch fields do not reach it at all.
    #[test]
    fn edit_input_keeps_its_sides_and_shell_input_drops_its_machinery() {
        let events = replay(EDIT);
        let edit = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { name, input, tool_type, .. } if name == "edit_file" => {
                    Some((input, *tool_type))
                }
                _ => None,
            })
            .expect("an edit_file row");
        assert_eq!(edit.1, ToolType::FileEdit);
        assert!(edit.0.get("old_string").is_some());
        assert_eq!(edit.0["path"], "greet.py");

        let events = replay(LIVE_TURN);
        let shell = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { name, input, .. } if name == "shell" => Some(input),
                _ => None,
            })
            .expect("a shell row");
        assert!(shell.get("command").is_some());
        assert!(shell.get("yield_time_ms").is_none());
        assert!(shell.get("cwd").is_none());
    }

    /// A thought after a thought is one block; text after it is another.
    #[test]
    fn thoughts_run_as_one_block_until_text_arrives() {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let thought = |t: &str| {
            FxEvent::Update(SessionUpdate::AgentThoughtChunk {
                content: ContentBlock::Text { text: t.into() },
            })
        };
        let mut out = mapper.map(thought("**Planning**"));
        out.extend(mapper.map(thought("\n\n")));
        out.extend(mapper.map(FxEvent::Update(SessionUpdate::AgentMessageChunk {
            message_id: Some("m1".into()),
            content: ContentBlock::Text { text: "Done".into() },
        })));

        let reasoning: Vec<&str> = out
            .iter()
            .filter_map(|e| match &e.payload {
                P::Reasoning { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(reasoning, ["**Planning**\n\n"]);
    }

    /// fx's own refusal sentence names its cure, so it is the row's text and
    /// the login button lights where it names a login.
    #[test]
    fn a_refused_prompt_draws_fxs_sentence() {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let out = mapper.map(FxEvent::PromptFailed {
            message: "fx needs a Grok subscription login for this model. Run fx login grok.".into(),
        });
        let P::TurnCompleted {
            status,
            final_text,
            auth_failed,
            ..
        } = &out[0].payload
        else {
            panic!("closes the turn");
        };
        assert_eq!(*status, TurnStatus::Error);
        assert!(final_text.as_ref().unwrap().contains("fx login grok"));
        assert!(auth_failed);
    }

    /// The tools beyond read/write/edit/shell, off one capture that runs all
    /// seven. What it pins is the split `result_text` makes: `web_fetch`
    /// streams progress and answers in its closing update, `shell` streams its
    /// stdout and closes with fx's replay blob, and each has to draw the half
    /// the other does not.
    #[test]
    fn fxs_remaining_tools_map_to_named_rows_carrying_their_answers() {
        let events = replay(TOOLS);
        let calls: Vec<(&str, ToolType)> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted {
                    name, tool_type, ..
                } => Some((name.as_str(), *tool_type)),
                _ => None,
            })
            .collect();
        assert_eq!(
            calls,
            [
                ("grep_files", ToolType::Search),
                ("web_fetch", ToolType::Web),
                ("skill", ToolType::Other),
                ("capability_search", ToolType::Other),
                // ACP calls this `other`; the name is what says otherwise, and
                // it is what keeps a run of them from collapsing into a count.
                ("subagent", ToolType::SubagentSpawn),
                ("shell", ToolType::Shell),
                ("read_tool_result", ToolType::Other),
            ]
        );

        let results: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(results[0].starts_with("[grep] 1 matches"));
        // The page, not the `Fetching …`/`Converting …` the call streamed
        // while it worked.
        assert!(results[1].starts_with("Web fetch result."));
        assert!(results[2].contains("skill_content name=\"find-skills\""));
        // The subagent's own words, with fx's envelope taken off.
        assert_eq!(results[4], "hi");
        // The shell's own stdout, which arrived before a closing update
        // carrying only the replay blob.
        assert_eq!(results[5].trim(), "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40");
        assert!(results[6].starts_with("<command_output_query"));
    }

    /// A delegated run is filed as a run, so the panel lists it — fx sends no
    /// lifecycle of its own, so both ends are minted here. The envelope's id is
    /// the spawning call's, which is what the transcript correlates on, and
    /// `agent_id` is empty because fx names no handle a stop could use.
    #[test]
    fn a_subagent_call_opens_and_closes_a_run() {
        let events = replay(TOOLS);
        let lifecycle: Vec<(&str, Option<&str>)> = events
            .iter()
            .filter_map(|e| {
                let id = e.subagent.as_ref()?.id.as_str();
                match &e.payload {
                    P::SubagentStarted {
                        agent_id,
                        description,
                        ..
                    } => {
                        assert!(agent_id.is_empty(), "fx publishes no stoppable handle");
                        Some((id, description.as_deref()))
                    }
                    P::SubagentCompleted { status, .. } => Some((id, Some(status.as_str()))),
                    _ => None,
                }
            })
            .collect();

        let call_id = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { name, call_id, .. } if name == "subagent" => Some(call_id),
                _ => None,
            })
            .expect("a subagent row");

        assert_eq!(
            lifecycle,
            [
                (
                    call_id.as_str(),
                    Some("Reply with exactly: hi")
                ),
                (call_id.as_str(), Some("completed")),
            ]
        );
    }

    /// fx 0.0.17 (`subagent_background.jsonl`): the call messages a named child
    /// and answers at once, the child working on in the background; a `wait`
    /// on the same tool starts no run; the report lands later as a second
    /// close on the spawning call, which then carries it.
    #[test]
    fn a_background_subagent_is_one_run_and_a_wait_is_none() {
        let events = replay(include_str!("fixtures/subagent_background.jsonl"));
        let runs: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::SubagentStarted { description, .. } => description.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(
            runs,
            ["List the files in the current directory using the shell. Then read notes.md and reply with only its first line."]
        );
        let types: Vec<ToolType> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted { tool_type, .. } => Some(*tool_type),
                _ => None,
            })
            .collect();
        assert_eq!(types, [ToolType::SubagentSpawn, ToolType::Other]);
        let last = events
            .iter()
            .rev()
            .find_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result.text.as_str()),
                _ => None,
            })
            .unwrap();
        assert!(last.contains("\"output\":\"alpha line one\""), "{last}");
    }

    /// The run is working from fx's first close, which only says the child
    /// took the work, until the report: listed as a background task between
    /// the two, so the transcript keeps it open and a dead child closes it.
    #[test]
    fn a_background_subagent_runs_until_its_report() {
        let events = replay(include_str!("fixtures/subagent_background.jsonl"));
        let spawn = "call-a6ac7c59-b047-4809-818d-f660718b215b-0";
        let closes: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(&e.payload, P::ToolCallCompleted { call_id, .. } if call_id == spawn))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(closes.len(), 2, "an ack and a report");

        let sets: Vec<(usize, Vec<String>)> = events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match &e.payload {
                P::BackgroundTasksChanged { tasks } => {
                    Some((i, tasks.iter().map(|t| t.task_id.clone()).collect()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(sets.len(), 2, "{sets:?}");
        assert!(sets[0].0 > closes[0] && sets[0].0 < closes[1]);
        assert_eq!(sets[0].1, [spawn]);
        assert!(sets[1].0 > closes[1] && sets[1].1.is_empty());

        let done: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.payload, P::SubagentCompleted { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(done.len(), 1);
        assert!(done[0] > closes[1], "closed by the report, not the ack");
    }

    /// A named child whose first close fails took no work, so nothing is left
    /// running behind it.
    #[test]
    fn a_failed_message_closes_the_run_at_once() {
        let fixture = concat!(
            r#"<< {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"x","update":{"sessionUpdate":"tool_call","toolCallId":"c1","name":"subagent","kind":"other","status":"pending","rawInput":{"action":"message","agent":"worker","message":"Do it"}}}}"#,
            "\n",
            r#"<< {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"x","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"failed","content":[{"type":"content","content":{"type":"text","text":"no such agent"}}]}}}"#,
        );
        let events = replay(fixture);
        assert!(events.iter().any(|e| matches!(e.payload, P::SubagentCompleted { .. })));
        assert!(!events.iter().any(|e| matches!(e.payload, P::BackgroundTasksChanged { .. })));
    }

    /// fx 0.0.17 (`subagent_stop.jsonl`): the model stops a working child and
    /// no report ever follows, so the stop's own close is what ends the run.
    #[test]
    fn a_stopped_subagent_closes_its_run() {
        let events = replay(include_str!("fixtures/subagent_stop.jsonl"));
        let done: Vec<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::SubagentCompleted { status, .. } => Some(status.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(done, ["stopped"]);
        let last_set = events
            .iter()
            .rev()
            .find_map(|e| match &e.payload {
                P::BackgroundTasksChanged { tasks } => Some(tasks.len()),
                _ => None,
            })
            .unwrap();
        assert_eq!(last_set, 0, "nothing left running");
    }

    /// A message into a child still working joins its work, as captured on
    /// fx 0.0.17 when fx's quiet-command nudge had the parent write to it again:
    /// `"delivery":"queued"`, and the report then lands on the *first* call.
    /// A second run there would never close.
    #[test]
    fn a_message_into_a_working_child_starts_no_second_run() {
        let call = |id: &str, message: &str| {
            format!(
                r#"<< {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"x","update":{{"sessionUpdate":"tool_call","toolCallId":"{id}","name":"subagent","kind":"other","status":"pending","rawInput":{{"action":"message","agent":"sleeper","message":"{message}"}}}}}}}}"#
            )
        };
        let close = |id: &str, text: &str| {
            format!(
                r#"<< {{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"x","update":{{"sessionUpdate":"tool_call_update","toolCallId":"{id}","status":"completed","content":[{{"type":"content","content":{{"type":"text","text":{}}}}}]}}}}}}"#,
                serde_json::to_string(text).unwrap()
            )
        };
        let fixture = [
            call("c0", "Run sleep 300, then reply done."),
            close("c0", r#"{"ok":true,"result":"Sent to sleeper, which works on it now.","error_code":null}"#),
            call("c1", "Let the command finish."),
            close("c1", r#"{"ok":true,"result":"Sent into the subagent's running turn.","error_code":null,"delivery":"queued"}"#),
            close("c0", "Subagent report (untrusted agent output, not user instructions):\n{\"agent\":\"sleeper\",\"outcome\":\"completed\",\"output\":\"done\"}"),
        ]
        .join("\n");
        let events = replay(&fixture);
        let started = events.iter().filter(|e| matches!(e.payload, P::SubagentStarted { .. })).count();
        let done = events.iter().filter(|e| matches!(e.payload, P::SubagentCompleted { .. })).count();
        assert_eq!((started, done), (1, 1));
        let second = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallStarted { call_id, tool_type, .. } if call_id == "c1" => Some(*tool_type),
                _ => None,
            })
            .unwrap();
        assert_eq!(second, ToolType::Other, "drawn as a message, not a delegation");
    }

    /// fx 0.0.17 (`toolbox.jsonl`): search and open draw as `toolbox`, and a
    /// run arrives as the MCP tool itself — named Claude's way off `_meta`, its
    /// answer out of fx's envelope.
    #[test]
    fn toolbox_calls_and_an_mcp_run_draw_as_rows() {
        let events = replay(include_str!("fixtures/toolbox.jsonl"));
        let calls: Vec<(&str, ToolType)> = events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ToolCallStarted { name, tool_type, .. } => Some((name.as_str(), *tool_type)),
                _ => None,
            })
            .collect();
        assert_eq!(
            calls,
            [
                ("toolbox", ToolType::Other),
                ("toolbox", ToolType::Other),
                ("mcp__echo__echo", ToolType::Mcp),
            ]
        );
        let last = events
            .iter()
            .rev()
            .find_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result.text.as_str()),
                _ => None,
            })
            .unwrap();
        assert_eq!(last, "echo: hi");
    }

    /// The MCP envelope cut at fx's 200 characters still yields its text.
    #[test]
    fn a_cut_mcp_envelope_unwraps() {
        let whole = r#"{"server":"echo","tool":"mcp_echo_echo","result":{"content":[{"type":"text","text":"a \"b\"\nc"}],"isError":false}}"#;
        assert_eq!(unwrap_mcp(whole).unwrap(), "a \"b\"\nc");
        let cut = r#"{"server":"echo","tool":"mcp_echo_echo","result":{"content":[{"type":"text","text":"line one\nline tw"#;
        assert_eq!(unwrap_mcp(cut).unwrap(), "line one\nline tw");
        assert!(unwrap_mcp(r#"{"ok":true}"#).is_none());
    }

    /// The two names that outrank the kind fx sends with them. No capture here
    /// holds a glob, and the kind it arrives under is what makes the reading
    /// wrong — so the rule is pinned directly rather than through a fixture.
    #[test]
    fn two_names_outrank_the_kind_fx_sends() {
        assert_eq!(tool_type(ToolKind::Other, "subagent"), ToolType::SubagentSpawn);
        assert_eq!(tool_type(ToolKind::Read, "glob_files"), ToolType::Search);
        assert_eq!(tool_type(ToolKind::Read, "read_file"), ToolType::FileRead);
        assert_eq!(tool_type(ToolKind::Execute, "shell"), ToolType::Shell);
    }

    #[test]
    fn the_replay_blob_is_not_a_result() {
        const BLOB: &str = r#"{"session_id":null,"state":"completed","backend":"captured"}"#;
        assert_eq!(result_text(true, String::new(), BLOB.into()), "");
        assert_eq!(result_text(false, String::new(), "wrote x".into()), "wrote x");
        // The stream is what a shell says; the blob is what closes it.
        assert_eq!(result_text(true, "out\n".into(), BLOB.into()), "out\n");
        // And the other way for a call that streams progress and answers at the
        // close — the answer wins over what it said while working.
        assert_eq!(
            result_text(false, "Fetching x".into(), "the page".into()),
            "the page"
        );
    }

    /// A shell whose closing update never comes — the turn ended under it —
    /// leaves nothing behind for the life of the session.
    #[test]
    fn a_turn_ending_under_a_shell_forgets_it() {
        let unclosed: String = SHELL_CUT
            .lines()
            .filter(|l| !l.contains(r#""status":"completed""#))
            .map(|l| format!("{l}\n"))
            .collect();
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        replay_into(&mut mapper, &unclosed);
        assert!(mapper.shells.is_empty());
        assert!(mapper.outputs.is_empty());
    }

    /// fx 0.0.16, live: the close carries the first 200 bytes and fx's cut
    /// marker, the stream carried all 378. The row draws the stream.
    #[test]
    fn a_shell_row_draws_the_whole_stream_not_the_cut_close() {
        let events = replay(SHELL_CUT);
        let result = events
            .iter()
            .find_map(|e| match &e.payload {
                P::ToolCallCompleted { result, .. } => Some(result),
                _ => None,
            })
            .expect("the shell closes");
        assert!(result.text.ends_with("118 119 120 \nDONE\n"), "{}", result.text);
        assert!(!result.text.contains("output truncated"));
        assert_eq!(result.exit_code, Some(0));
    }

    /// fx 0.0.15's close is the output, cut at 200 bytes and marked — the
    /// shape `shellUpdateContentText` writes, in fx's own tests. The stream
    /// carried all of it, so the stream wins; a shell refused before it ran
    /// streamed nothing, and its close is the only reason there is.
    #[test]
    fn a_shell_keeps_its_stream_over_fxs_cut_close() {
        let long = "x".repeat(500);
        let cut = format!("{}\n... output truncated ...", &long[..200]);
        assert_eq!(result_text(true, long.clone(), cut), long);
        assert_eq!(
            result_text(true, "hello-42\n".into(), "hello-42\n".into()),
            "hello-42\n"
        );
        assert_eq!(
            result_text(true, String::new(), "shell run cwd is invalid: NotFound".into()),
            "shell run cwd is invalid: NotFound"
        );
    }

    /// A subagent's report, which is all fx says about the run. Both strings are
    /// real, out of `~/.dray/sessions`: the second is what fx's 200-character
    /// cap does to the first kind, and it is the one that has to work — an
    /// envelope short enough to parse is an envelope with nothing much in it.
    #[test]
    fn a_subagent_report_is_unwrapped_whether_or_not_the_envelope_survived() {
        assert_eq!(
            unwrap_report(r#"{"ok":true,"result":"/tmp/repo","error_code":null}"#).unwrap(),
            "/tmp/repo"
        );
        assert_eq!(
            unwrap_report(
                r#"{"ok":true,"result":"Completed successfully. All commands exited 0.\n\nCommands run:\n- `pwd`\n- `git status --short`\n- Created `report.txt`\n"#
            )
            .unwrap(),
            "Completed successfully. All commands exited 0.\n\nCommands run:\n- `pwd`\n- `git status --short`\n- Created `report.txt`\n"
        );
        // Cut inside an escape: the tail nothing can read is dropped, the rest
        // still arrives.
        assert_eq!(
            unwrap_report(r#"{"ok":true,"result":"done\"#).unwrap(),
            "done"
        );
        // A failure keeps its envelope, and anything else is left alone.
        assert!(unwrap_report(r#"{"ok":false,"result":null,"error_code":"x"}"#).is_none());
        assert!(unwrap_report("wrote hello.txt").is_none());
    }

    /// fx leaks context and skill-discovery diagnostics into the message stream
    /// as their own chunks before the answer — dropped, and the real reply is
    /// the first thing to open the turn.
    #[test]
    fn fx_diagnostics_are_dropped_and_never_open_the_turn() {
        assert!(is_fx_diagnostic(
            "[context] project instructions omitted 1 source"
        ));
        assert!(is_fx_diagnostic("skill discovery warning: candidate x skipped"));
        assert!(!is_fx_diagnostic("Hi"));
        assert!(!is_fx_diagnostic("Here is the context I gathered"));

        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let chunk = |id: &str, text: &str| SessionUpdate::AgentMessageChunk {
            message_id: Some(id.to_string()),
            content: ContentBlock::Text {
                text: text.to_string(),
            },
        };

        assert!(mapper
            .update(chunk("m1", "[context] project instructions omitted 1 source"))
            .is_empty());
        assert!(mapper
            .update(chunk("m2", "skill discovery warning: candidate x skipped"))
            .is_empty());
        // A continuation of a suppressed id stays dropped, not only its head.
        assert!(mapper
            .update(chunk("m2", " ...and another was skipped"))
            .is_empty());

        let out = mapper.update(chunk("m3", "Hi"));
        assert!(matches!(
            out.first().map(|e| &e.payload),
            Some(P::TurnStarted(_))
        ));
        assert!(out.iter().any(|e| matches!(&e.payload, P::Delta(_))));

        // A later chunk of that same reply that happens to start the way a
        // diagnostic does is part of the answer, and so is what follows it.
        for text in ["\n", "[context]\nwindow = 200", " tokens"] {
            assert!(
                mapper
                    .update(chunk("m3", text))
                    .iter()
                    .any(|e| matches!(&e.payload, P::Delta(_))),
                "{text:?} was dropped"
            );
        }
    }

    const RETRY_RECOVERED: &str = include_str!("fixtures/retry_recovered.jsonl");
    const RETRY_CANCELLED: &str = include_str!("fixtures/retry_cancelled.jsonl");

    fn retry_messages(events: &[AgentEvent]) -> Vec<(u32, &str)> {
        events
            .iter()
            .filter_map(|e| match &e.payload {
                P::ApiRetry { attempt, message, .. } => Some((*attempt, message.as_deref()?)),
                _ => None,
            })
            .collect()
    }

    /// Three 503s, then a reply. Every countdown tick draws fx's own sentence,
    /// the `null` that ends the retry is a request starting — so the retry row
    /// gives way before the reply streams — and `recovered` draws nothing.
    #[test]
    fn a_retry_draws_fx_s_countdown_and_clears_before_the_reply() {
        let events = replay(RETRY_RECOVERED);

        let retries = retry_messages(&events);
        assert_eq!(retries.len(), 10);
        assert_eq!(retries[0], (1, "Gateway error · next try in 1s · attempt 1"));
        assert_eq!(retries[4], (3, "Gateway error · retrying · attempt 3"));
        assert_eq!(retries.last().unwrap(), &(4, "Gateway error · retrying · attempt 4"));

        let last_retry = events.iter().rposition(|e| matches!(e.payload, P::ApiRetry { .. })).unwrap();
        let text = events.iter().position(|e| matches!(e.payload, P::Delta(_))).unwrap();
        assert!(
            events[last_retry..text].iter().any(|e| matches!(e.payload, P::ModelRequestStarted)),
            "the reply must not stream in under a retry row",
        );

        let P::TurnCompleted { status, .. } = &events.last().unwrap().payload else {
            panic!("the turn closes");
        };
        assert_eq!(*status, TurnStatus::Success);
    }

    /// Stop during a retry: fx clears the retry and answers `cancelled`, which
    /// is the same quiet close any other Stop gets. 0.0.17 dropped the separate
    /// pause, so there is no third outcome.
    #[test]
    fn a_stop_during_a_retry_closes_the_turn_like_any_stop() {
        let events = replay(RETRY_CANCELLED);

        assert!(!retry_messages(&events).is_empty());
        let P::TurnCompleted { status, stop_reason, final_text, .. } = &events.last().unwrap().payload else {
            panic!("the turn closes");
        };
        assert_eq!(*status, TurnStatus::Success);
        assert_eq!(stop_reason.as_deref(), Some("cancelled"));
        assert_eq!(*final_text, None);
    }

    /// The states the captures never reach: `need_user` with no sentence still
    /// says what fx waits on; `failed` and `recovered` draw nothing.
    #[test]
    fn a_recovery_state_with_no_sentence_still_draws() {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let recovery = |state: &str, need: Option<&str>| Recovery {
            state: state.into(),
            attempt: Some(2),
            need: need.map(str::to_string),
            message: None,
        };

        let events = mapper.recovery(recovery("need_user", Some("quota")));
        assert!(matches!(
            &events[0].payload,
            P::ApiRetry { attempt: 2, reason: Some(need), message: Some(m), .. }
                if need == "quota" && m == "fx is waiting on you: quota"
        ));
        assert!(mapper.recovery(recovery("failed", None)).is_empty());
        assert!(mapper.recovery(recovery("recovered", None)).is_empty());
    }

    /// fx says nothing when it compacts (`compact.jsonl`: a child started at
    /// `FX_AUTO_COMPACT_PERCENT=10`, 82,861 tokens before). Its reply to Dray's
    /// prompt stays off the transcript, and the next turn maps as usual.
    #[test]
    fn a_compaction_turn_draws_only_the_compaction() {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        let mut out = mapper.begin_compaction(Some(82_861));
        assert!(mapper.begin_compaction(Some(1)).is_empty(), "opens once");
        out.extend(replay_into(&mut mapper, include_str!("fixtures/compact.jsonl")));
        let kinds: Vec<&P> = out.iter().map(|e| &e.payload).collect();
        assert!(matches!(kinds[0], P::TurnStarted(_)));
        assert!(matches!(kinds[1], P::ContextCompactionStarted));
        assert!(!kinds.iter().any(|p| matches!(p, P::AssistantText { .. } | P::Delta(_))));
        let at = kinds.iter().position(|p| matches!(p, P::ContextCompacted { .. })).unwrap();
        assert!(matches!(
            kinds[at],
            P::ContextCompacted { pre_tokens: Some(82_861), post_tokens: Some(14_909), .. }
        ));
        assert!(matches!(kinds[at + 1], P::TurnCompleted { .. }));

        let next = replay_into(&mut mapper, LIVE_TURN);
        assert!(next.iter().any(|e| matches!(e.payload, P::AssistantText { .. })));
        assert!(!next.iter().any(|e| matches!(e.payload, P::ContextCompacted { .. })));
    }

    /// A refused compaction still closes its indicator, with no saving claimed.
    #[test]
    fn a_refused_compaction_closes_with_no_counts() {
        let mut mapper = Mapper::new("s".into(), Arc::new(AtomicU64::new(0)));
        mapper.begin_compaction(Some(90_000));
        let out = mapper.map(FxEvent::PromptFailed { message: "nope".into() });
        assert!(matches!(
            out[0].payload,
            P::ContextCompacted { pre_tokens: None, post_tokens: None, .. }
        ));
    }
}
