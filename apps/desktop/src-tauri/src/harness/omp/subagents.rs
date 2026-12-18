//! omp's `task` subagents, read into the subagent panel's vocabulary.
//!
//! omp forwards them once asked (`set_subagent_subscription`, level `events`):
//! `subagent_lifecycle` as one starts and ends, `subagent_progress` with its
//! running tally, and `subagent_event` wrapping each of its own session events,
//! which are pi-shaped and so go through a [`Mapper`] of their own. Everything
//! is filed under the spawning `task` call's id, which is what the transcript
//! joins a run to its row on.
//!
//! omp runs them detached: the `task` call answers at once ("Spawned agent …")
//! and the model collects the result with `wait`. So each running one is also
//! reported as a background task, without which the panel reads the answered
//! call as the run being over.

use crate::events::{AgentEvent, AgentEventPayload, BackgroundTask, Subagent};
use crate::harness::pi::{mapper::Mapper, parser::PiEvent, rpc::Dialect};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

/// The task type a running subagent is listed under.
const TASK_TYPE: &str = "subagent";

pub struct Subagents {
    session_id: String,
    seq: Arc<AtomicU64>,
    /// By omp's own id for the run (`NavalNewt`).
    runs: HashMap<String, Run>,
    /// The ones still running, in start order, as the background task list.
    live: Vec<String>,
    /// Each `task` call's `tasks[]`, by call id, for a run's brief.
    calls: HashMap<String, Vec<Value>>,
}

struct Run {
    reference: Subagent,
    child: Mapper,
    brief: String,
    /// The last status line sent, so a tally that moved only its counters
    /// writes nothing.
    said: Option<(Option<String>, Option<String>)>,
}

impl Subagents {
    pub fn new(session_id: String, seq: Arc<AtomicU64>) -> Self {
        Self {
            session_id,
            seq,
            runs: HashMap::new(),
            live: Vec::new(),
            calls: HashMap::new(),
        }
    }

    /// Keeps a `task` call's arguments: its `tasks[]` are the runs' briefs,
    /// by the `index` each run reports.
    pub fn note_call(&mut self, call_id: &str, args: &Value) {
        if let Some(tasks) = args.get("tasks").and_then(Value::as_array) {
            self.calls.insert(call_id.to_string(), tasks.clone());
        }
    }

    pub fn lifecycle(&mut self, payload: &Value) -> Vec<AgentEvent> {
        let Some(id) = payload.get("id").and_then(Value::as_str) else {
            return Vec::new();
        };
        let status = payload
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("started");

        if status == "started" {
            if self.runs.contains_key(id) {
                return self.revive(id);
            }
            let reference = Subagent {
                id: self.reference_id(id, payload),
                label: Some(text(payload, "agent").unwrap_or_else(|| "Subagent".to_string())),
            };
            let brief = self.brief(payload);
            self.runs.insert(
                id.to_string(),
                Run {
                    reference: reference.clone(),
                    child: Mapper::with_dialect(
                        self.session_id.clone(),
                        self.seq.clone(),
                        Arc::new(AtomicU64::new(0)),
                        Dialect::Omp,
                    ),
                    brief: brief.clone(),
                    said: None,
                },
            );
            self.live.push(id.to_string());
            let started = self.filed(
                &reference,
                AgentEventPayload::SubagentStarted {
                    agent_id: id.to_string(),
                    label: reference.label.clone().unwrap_or_default(),
                    description: text(payload, "description").or_else(|| first_line(&brief)),
                    prompt: (!brief.is_empty()).then_some(brief),
                },
            );
            return vec![started, self.tasks()];
        }

        // completed, failed or aborted: a run ends once.
        let Some(run) = self.runs.get(id) else {
            return Vec::new();
        };
        if !self.live.iter().any(|live| live == id) {
            return Vec::new();
        }
        self.live.retain(|live| live != id);
        let reference = run.reference.clone();
        let ended = self.filed(
            &reference,
            AgentEventPayload::SubagentCompleted {
                agent_id: id.to_string(),
                status: status.to_string(),
                summary: None,
                usage: None,
            },
        );
        vec![ended, self.tasks()]
    }

    /// The run's status line: the tool it is in, with its argument.
    pub fn progress(&mut self, payload: &Value) -> Vec<AgentEvent> {
        let progress = payload.get("progress").unwrap_or(&Value::Null);
        let Some(id) = progress.get("id").and_then(Value::as_str) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if progress.get("status").and_then(Value::as_str) == Some("running") {
            out = self.revive(id);
        }
        let Some(run) = self.runs.get_mut(id) else {
            return out;
        };

        let current = text(progress, "currentTool");
        let last_tool = current.clone().or_else(|| {
            progress
                .get("recentTools")
                .and_then(Value::as_array)
                .and_then(|tools| tools.last())
                .and_then(|tool| tool.get("tool"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        let description = current.map(|tool| match text(progress, "currentToolArgs") {
            Some(args) => format!("{tool} {}", args.lines().next().unwrap_or_default()),
            None => tool,
        });

        let said = Some((description.clone(), last_tool.clone()));
        if run.said == said {
            return out;
        }
        run.said = said;
        let reference = run.reference.clone();
        out.push(self.filed(
            &reference,
            AgentEventPayload::SubagentProgress {
                agent_id: id.to_string(),
                description,
                last_tool,
                usage: None,
            },
        ));
        out
    }

    /// One of the run's own events, mapped as any omp line is and filed under
    /// the run. Its turn edges, previews and counters stay out: the session's
    /// status follows its own turn, and a child's closing would end it.
    pub fn event(&mut self, payload: &Value) -> Vec<AgentEvent> {
        let Some(id) = payload.get("id").and_then(Value::as_str) else {
            return Vec::new();
        };
        let Some(run) = self.runs.get_mut(id) else {
            return Vec::new();
        };
        let Some(event) = payload.get("event").cloned() else {
            return Vec::new();
        };
        let Ok(event) = serde_json::from_value::<PiEvent>(event) else {
            return Vec::new();
        };

        let reference = run.reference.clone();
        run.child
            .map(event)
            .into_iter()
            .filter(|event| draws_in_run(&event.payload))
            .map(|mut event| {
                event.subagent = Some(reference.clone());
                event
            })
            .collect()
    }

    /// A run that ended and is running again: omp keeps a finished subagent
    /// idle, and the model can message it back to work (`write agent://<id>`),
    /// which reports under the same id with no second start of its own.
    fn revive(&mut self, id: &str) -> Vec<AgentEvent> {
        if self.live.iter().any(|live| live == id) {
            return Vec::new();
        }
        let Some(run) = self.runs.get_mut(id) else {
            return Vec::new();
        };
        run.said = None;
        let reference = run.reference.clone();
        let brief = run.brief.clone();
        self.live.push(id.to_string());
        let started = self.filed(
            &reference,
            AgentEventPayload::SubagentStarted {
                agent_id: id.to_string(),
                label: reference.label.clone().unwrap_or_default(),
                description: first_line(&brief),
                prompt: None,
            },
        );
        vec![started, self.tasks()]
    }

    /// The `task` call's id for the first run it spawned, which is the run its
    /// row opens; any more get one of their own beside it.
    fn reference_id(&self, id: &str, payload: &Value) -> String {
        match text(payload, "parentToolCallId") {
            Some(call) if !self.runs.values().any(|run| run.reference.id == call) => call,
            Some(call) => format!("{call}/{id}"),
            None => id.to_string(),
        }
    }

    fn brief(&self, payload: &Value) -> String {
        let index = payload.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        text(payload, "parentToolCallId")
            .and_then(|call| self.calls.get(&call))
            .and_then(|tasks| tasks.get(index))
            .and_then(|task| text(task, "task").or_else(|| text(task, "description")))
            .unwrap_or_default()
    }

    fn tasks(&self) -> AgentEvent {
        let tasks = self
            .live
            .iter()
            .filter_map(|id| {
                let run = self.runs.get(id)?;
                Some(BackgroundTask {
                    task_id: id.clone(),
                    task_type: TASK_TYPE.to_string(),
                    description: first_line(&run.brief).unwrap_or_else(|| id.clone()),
                })
            })
            .collect();
        self.mint(AgentEventPayload::BackgroundTasksChanged { tasks })
    }

    fn filed(&self, reference: &Subagent, payload: AgentEventPayload) -> AgentEvent {
        let mut event = self.mint(payload);
        event.subagent = Some(reference.clone());
        event
    }

    fn mint(&self, payload: AgentEventPayload) -> AgentEvent {
        AgentEvent::mint(
            self.session_id.clone(),
            Dialect::Omp.harness(),
            self.seq.fetch_add(1, Relaxed),
            None,
            None,
            payload,
        )
    }
}

/// Whether a child's mapped event is work the run's tab draws.
fn draws_in_run(payload: &AgentEventPayload) -> bool {
    !matches!(
        payload,
        AgentEventPayload::TurnStarted(_)
            | AgentEventPayload::TurnCompleted { .. }
            | AgentEventPayload::ModelRequestStarted
            | AgentEventPayload::Delta(_)
            | AgentEventPayload::UsageUpdate(_)
            | AgentEventPayload::ContextCompactionStarted
            | AgentEventPayload::ContextCompacted { .. }
            | AgentEventPayload::BackgroundTasksChanged { .. }
            | AgentEventPayload::SubagentStarted { .. }
            | AgentEventPayload::SubagentProgress { .. }
            | AgentEventPayload::SubagentCompleted { .. }
    )
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(match line.char_indices().nth(120) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tasks(events: &[AgentEvent]) -> Vec<usize> {
        events
            .iter()
            .filter_map(|e| match &e.payload {
                AgentEventPayload::BackgroundTasksChanged { tasks } => Some(tasks.len()),
                _ => None,
            })
            .collect()
    }

    /// As in the dev app: a run stopped, then the model messaged it back to
    /// work, and omp reported its progress under the old id with no new start.
    #[test]
    fn a_run_messaged_back_to_work_is_running_again() {
        let mut runs = Subagents::new("s".into(), Arc::new(AtomicU64::new(0)));
        let life = |status: &str| json!({"id": "EagerDuck", "agent": "task", "parentToolCallId": "c1", "status": status, "index": 0});
        let progress = |status: &str| json!({"progress": {"id": "EagerDuck", "status": status, "currentTool": "bash", "currentToolArgs": "sleep 60"}});

        assert_eq!(tasks(&runs.lifecycle(&life("started"))), [1]);
        assert_eq!(tasks(&runs.lifecycle(&life("aborted"))), [0]);
        assert!(runs.progress(&progress("completed")).iter().all(|e| !matches!(e.payload, AgentEventPayload::SubagentStarted { .. })));

        let back = runs.progress(&progress("running"));
        assert!(matches!(&back[0].payload, AgentEventPayload::SubagentStarted { agent_id, .. } if agent_id == "EagerDuck"));
        assert_eq!(back[0].subagent.as_ref().map(|s| s.id.as_str()), Some("c1"));
        assert_eq!(tasks(&back), [1]);
        assert_eq!(tasks(&runs.lifecycle(&life("completed"))), [0]);
    }

    #[test]
    fn a_second_run_from_one_call_gets_its_own_reference() {
        let mut runs = Subagents::new("s".into(), Arc::new(AtomicU64::new(0)));
        runs.note_call("c1", &json!({"tasks": [{"task": "first"}, {"task": "second\nmore"}]}));
        let a = runs.lifecycle(&json!({"id": "A", "agent": "task", "parentToolCallId": "c1", "status": "started", "index": 0}));
        let b = runs.lifecycle(&json!({"id": "B", "agent": "task", "parentToolCallId": "c1", "status": "started", "index": 1}));
        assert_eq!(a[0].subagent.as_ref().unwrap().id, "c1");
        assert_eq!(b[0].subagent.as_ref().unwrap().id, "c1/B");
        assert!(matches!(&b[0].payload, AgentEventPayload::SubagentStarted { description: Some(d), .. } if d == "second"));
    }
}
