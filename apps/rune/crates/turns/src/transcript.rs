//! A session's log, split into the main thread and its subagents, with every
//! call joined to what it returned.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::LazyLock;

use dray_core::events::{AgentEventPayload as P, FileEdit, ToolResult, Usage};
use dray_core::harness::Harness;

use crate::{Event, Item, Turn, thin::is_cut, tools, turn};

/// A subagent or background shell.
#[derive(Clone, Debug)]
pub struct Run {
    /// The spawning call's id.
    pub id: String,
    /// The harness's own handle, which is what `stop_task` names. Not `id`:
    /// stopping by that answers success and stops nothing.
    pub task_id: Option<String>,
    pub label: Option<String>,
    pub description: Option<String>,
    /// The latest progress line.
    pub status: Option<String>,
    pub last_tool: Option<String>,
    pub done: bool,
    /// The spawning call answered while the run went on. A dev server started
    /// this way never ends, so its row must not read as a call stuck.
    pub background: bool,
    pub usage: Option<Usage>,
    /// Its own work, without the lifecycle events.
    pub events: Vec<Event>,
    /// The chat draws the spawning tool row, not a link: an older fx reports
    /// nothing about a child, so the call is the whole run.
    pub inline: bool,
    /// Nothing to show until it ends, as fx saves a child only then.
    pub opens_when_done: bool,
    /// The `tool_call_started` that spawned it, which holds a shell's command
    /// and an agent's prompt.
    pub spawn: Option<Event>,
    /// When it last filed anything.
    pub last_at: Option<String>,
}

impl Run {
    fn new(id: &str, event: &Event) -> Self {
        Run {
            id: id.into(),
            task_id: None,
            label: None,
            description: None,
            status: None,
            last_tool: None,
            done: false,
            background: false,
            usage: None,
            events: Vec::new(),
            inline: event.harness == Harness::Fx,
            opens_when_done: false,
            spawn: None,
            last_at: None,
        }
    }

    /// The id its live task goes by: fx names no handle, so its task is listed
    /// under the spawning call.
    fn handle(&self) -> &str {
        self.task_id.as_deref().unwrap_or(&self.id)
    }

    /// A background shell rather than an agent with a conversation.
    pub fn is_shell(&self) -> bool {
        let spawned = self.spawn.as_ref().and_then(|e| match &e.payload {
            P::ToolCallStarted { name, .. } => Some(name.as_str()),
            _ => None,
        });
        matches!(spawned, Some("Bash" | "Monitor")) || matches!(self.label.as_deref(), Some("local_bash" | "bash"))
    }

    /// Whether it has a conversation to open as a tab.
    pub fn has_tab(&self) -> bool {
        !self.inline && !self.is_shell()
    }

    /// Whether that tab can open now.
    pub fn can_open(&self) -> bool {
        self.has_tab() && (!self.opens_when_done || self.done)
    }
}

/// The runs the More tab lists: every subagent, and the shells still running.
/// The one the reader has open stays, or it would vanish as it finished.
pub fn listed_runs<'a>(runs: impl IntoIterator<Item = &'a Run>, open: Option<&str>) -> Vec<&'a Run> {
    runs.into_iter()
        .filter(|r| !r.done || open == Some(&r.id) || !r.is_shell())
        .collect()
}

/// What a call came back with.
#[derive(Clone, Debug)]
pub enum CallResult {
    Landed(Event),
    /// Nothing can finish it: the process it belonged to is gone.
    Abandoned,
}

/// Not an error: nothing went wrong with the call, so its row must not turn red.
static ABANDONED: LazyLock<ToolResult> = LazyLock::new(|| ToolResult {
    text: "No result — the session ended before this call finished.".into(),
    is_error: false,
    structured: None,
    exit_code: None,
    duration_ms: None,
    images: Vec::new(),
});

impl CallResult {
    fn get(&self) -> &ToolResult {
        match self {
            CallResult::Landed(e) => match &e.payload {
                P::ToolCallCompleted { result, .. } => result,
                _ => &ABANDONED,
            },
            CallResult::Abandoned => &ABANDONED,
        }
    }
}

/// Everything a chat draws of one session.
#[derive(Clone, Debug, Default)]
pub struct Transcript {
    /// The main thread, in order.
    pub events: Vec<Event>,
    pub turns: Vec<Turn>,
    /// Permission, question, secret and vault cards still open, oldest first.
    /// Kept out of the turns: a subagent's has no turn, and a fold must not hide one.
    pub asks: Vec<Event>,
    /// Its first turn is only the newest part of one, the rest still to be read.
    pub begins_inside: bool,
    runs: Vec<Run>,
    run_at: HashMap<String, usize>,
    results: HashMap<String, CallResult>,
    edits: HashMap<String, Event>,
    /// A call started twice: the id it is drawn under, and the newest event's.
    restarted: HashMap<String, String>,
}

impl Transcript {
    /// Builds a transcript from a log. `live` is whether a turn is running, and
    /// `tasks` the background tasks the agent still holds: a call with no result
    /// is only pending while one of the two could still answer it.
    pub fn build(log: &[Event], live: bool, tasks: &HashSet<String>) -> Transcript {
        let mut events = log.to_vec();
        if !log.is_sorted_by_key(|e| e.seq) {
            events.sort_by_key(|e| e.seq);
        }

        let mut out = Transcript::default();
        let mut calls: HashMap<&str, &Event> = HashMap::new();
        let mut open: HashSet<&str> = HashSet::new();
        let mut abandoned: HashSet<&str> = HashSet::new();
        let mut asks: Vec<(&str, &Event)> = Vec::new();
        for event in &events {
            match &event.payload {
                P::ToolCallStarted { call_id, .. } => {
                    open.insert(call_id);
                    calls.insert(call_id, event);
                }
                P::ToolCallCompleted { call_id, .. } => {
                    open.remove(call_id.as_str());
                    out.results.insert(call_id.clone(), CallResult::Landed(event.clone()));
                }
                P::FileEdits { call_id: Some(id), .. } if !id.is_empty() => {
                    out.edits.insert(id.clone(), event.clone());
                }
                // A new prompt ends whatever the main thread left open; a queued
                // one joins the turn those calls are still running in. A
                // subagent's calls are judged with its run: its `seq` restarts at
                // 0, so this walk cannot place them.
                P::UserMessage { queued: false, .. } => open.retain(|id| {
                    let main = calls.get(id).is_none_or(|e| e.subagent.is_none());
                    if main {
                        abandoned.insert(id);
                    }
                    !main
                }),
                P::PermissionRequested { request_id, .. }
                | P::QuestionsAsked { request_id, .. }
                | P::SecretRequested {
                    request_id, bot: false, ..
                }
                | P::VaultUnlockRequested { request_id, .. } => {
                    match asks.iter_mut().find(|(id, _)| id == request_id) {
                        Some(ask) => ask.1 = event,
                        None => asks.push((request_id, event)),
                    }
                }
                // Retires only the asks before it: a respawned Codex numbers its
                // requests from 0 again (#301).
                P::PermissionDecided { request_id, .. } | P::SecretAnswered { request_id, .. } => {
                    asks.retain(|(id, _)| id != request_id);
                }
                _ => {}
            }
        }
        if !live {
            abandoned.extend(open.iter().copied());
        }

        for event in &events {
            out.file_run(event);
        }
        for run in &mut out.runs {
            run.spawn = calls.get(run.id.as_str()).map(|e| Event::clone(e));
            run.background = !run.done && out.results.contains_key(&run.id);
            // fx 0.0.17 names its child, whose conversation can be read back. Its
            // call answers at once, so that answer is not a backgrounded run.
            let named = run.spawn.as_ref().is_some_and(|e| match &e.payload {
                P::ToolCallStarted { input, .. } => tools::subagent_brief(input)
                    .and_then(|b| b.agent)
                    .is_some_and(|a| !a.is_empty()),
                _ => false,
            });
            if run.inline && named {
                run.inline = false;
                run.opens_when_done = true;
                run.background = false;
            }
        }
        // After the runs, whose task ids say which calls are still held, and only
        // where nothing answered: a background subagent reports after its turn.
        for id in &abandoned {
            let held = out.run(id).is_some_and(|r| tasks.contains(r.handle()));
            if !held && !out.results.contains_key(*id) {
                out.results.insert(id.to_string(), CallResult::Abandoned);
            }
        }
        // A run the agent no longer holds is over whether or not it said so: only
        // a child still alive could send the notice.
        for run in &mut out.runs {
            if !run.done && !tasks.contains(run.handle()) {
                run.done = out.results.contains_key(&run.id);
            }
        }
        // A subagent's open call is pending exactly as long as its run is.
        for id in &open {
            let run = calls.get(id).and_then(|e| e.subagent.as_ref());
            if run.and_then(|s| out.run(&s.id)).is_some_and(|r| r.done) && !out.results.contains_key(*id) {
                out.results.insert(id.to_string(), CallResult::Abandoned);
            }
        }

        out.asks = asks.into_iter().map(|(_, e)| e.clone()).collect();
        let spawned: HashSet<&str> = out.run_at.keys().map(String::as_str).collect();
        out.events = events.iter().filter(|e| e.subagent.is_none()).cloned().collect();
        out.turns = turn::turns(&out.events, &spawned, &mut out.restarted);
        out
    }

    fn file_run(&mut self, event: &Event) {
        let Some(by) = &event.subagent else { return };
        let at = *self.run_at.entry(by.id.clone()).or_insert_with(|| {
            self.runs.push(Run::new(&by.id, event));
            self.runs.len() - 1
        });
        let run = &mut self.runs[at];
        // Some events carry no label, the completion among them.
        run.label = run.label.take().or_else(|| by.label.clone());
        if !event.ts.is_empty() {
            run.last_at = Some(event.ts.clone());
        }
        // An empty id is a harness that names no handle: nothing to stop by.
        let handle = |id: &String| Some(id.clone()).filter(|id| !id.is_empty());
        match &event.payload {
            // A start after an end is the run brought back, as omp does.
            P::SubagentStarted {
                agent_id,
                label,
                description,
                ..
            } => {
                run.task_id = handle(agent_id);
                run.label.get_or_insert_with(|| label.clone());
                run.description = description.clone().or(run.description.take());
                run.done = false;
            }
            P::SubagentProgress {
                agent_id,
                description,
                last_tool,
                ..
            } => {
                run.task_id = handle(agent_id);
                run.status = description.clone();
                run.last_tool = last_tool.clone();
            }
            P::SubagentCompleted { agent_id, usage, .. } => {
                run.task_id = handle(agent_id);
                run.done = true;
                run.usage = usage.clone();
            }
            _ => run.events.push(event.clone()),
        }
    }

    /// What a call returned, or `None` while it can still answer.
    pub fn result(&self, call_id: &str) -> Option<&ToolResult> {
        self.results.get(call_id).map(CallResult::get)
    }

    /// The edits a call made, which its row opens onto.
    pub fn edits(&self, call_id: &str) -> Option<&[FileEdit]> {
        match &self.edits.get(call_id)?.payload {
            P::FileEdits { edits, .. } => Some(edits),
            _ => None,
        }
    }

    /// The run a call spawned.
    pub fn run(&self, call_id: &str) -> Option<&Run> {
        self.run_at.get(call_id).map(|&at| &self.runs[at])
    }

    /// Every run, newest first.
    pub fn runs(&self) -> impl DoubleEndedIterator<Item = &Run> {
        self.runs.iter().rev()
    }

    /// A number that moves only when a row would draw something new: what a
    /// memoised row is keyed on, so one event redraws one row and not the chat.
    pub fn item_stamp(&self, item: &Item) -> u64 {
        let mut h = DefaultHasher::new();
        self.stamp(item, &mut h);
        h.finish()
    }

    /// The same for a whole turn.
    pub fn turn_stamp(&self, turn: &Turn) -> u64 {
        let mut h = DefaultHasher::new();
        turn.key.hash(&mut h);
        turn.prompt.as_ref().map(|e| &e.id).hash(&mut h);
        turn.completed.as_ref().map(|e| &e.id).hash(&mut h);
        turn.final_text.hash(&mut h);
        turn.cards.iter().for_each(|e| e.id.hash(&mut h));
        turn.work.len().hash(&mut h);
        turn.work.iter().for_each(|i| self.stamp(i, &mut h));
        h.finish()
    }

    fn stamp(&self, item: &Item, h: &mut DefaultHasher) {
        item.key().hash(h);
        for event in item.events() {
            event.id.hash(h);
            let P::ToolCallStarted { call_id, input, .. } = &event.payload else {
                continue;
            };
            self.restarted.get(&event.id).hash(h);
            is_cut(input).hash(h);
            match self.results.get(call_id) {
                Some(CallResult::Landed(e)) => (1, &e.id).hash(h),
                Some(CallResult::Abandoned) => 2.hash(h),
                None => 0.hash(h),
            }
            let cut = |r: &ToolResult| r.structured.as_ref().is_some_and(is_cut);
            self.result(call_id).is_some_and(cut).hash(h);
            self.edits.get(call_id).map(|e| &e.id).hash(h);
            if let Some(run) = self.run(call_id) {
                (&run.task_id, &run.label, &run.description, &run.status, &run.last_tool).hash(h);
                (run.done, run.background, run.inline, run.opens_when_done).hash(h);
                (run.events.len(), run.events.last().map(|e| &e.id), &run.last_at).hash(h);
            }
        }
    }
}

/// The secret asks one card draws, led by `ask`: its whole group where it is the
/// group's first, none where another leads.
pub fn secret_card<'a>(asks: &'a [Event], ask: &'a Event) -> Vec<&'a Event> {
    let group_of = |e: &'a Event| match &e.payload {
        P::SecretRequested { group, .. } => group.as_deref().filter(|g| !g.is_empty()),
        _ => None,
    };
    let Some(group) = group_of(ask) else {
        return vec![ask];
    };
    let all: Vec<_> = asks.iter().filter(|e| group_of(e) == Some(group)).collect();
    if all.first().is_some_and(|first| first.id == ask.id) {
        all
    } else {
        Vec::new()
    }
}
