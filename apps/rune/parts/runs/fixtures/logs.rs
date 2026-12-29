//! Sessions' logs with runs in them, for the tests and the snapshots.

use ui_base::store::fixture::event_json;
use ui_base::{App, Value, json};

/// A log being written, one event a line.
pub struct Log {
    session: &'static str,
    harness: &'static str,
    events: Vec<Value>,
}

impl Log {
    pub fn new(session: &'static str, harness: &'static str) -> Log {
        Log {
            session,
            harness,
            events: Vec::new(),
        }
    }

    pub fn add(&mut self, by: Option<&str>, payload: Value) -> &mut Self {
        let seq = self.events.len() as u64;
        let mut event = event_json(self.session, &format!("{}-{seq}", self.session), seq, payload);
        event["harness"] = json!(self.harness);
        event["ts"] = json!("2026-01-01T11:48:00Z");
        if let Some(by) = by {
            event["subagent"] = json!({ "id": by, "label": null });
        }
        self.events.push(event);
        self
    }

    pub fn call(&mut self, by: Option<&str>, id: &str, name: &str, kind: &str, input: Value) -> &mut Self {
        self.add(
            by,
            json!({ "type": "tool_call_started", "callId": id, "name": name, "toolType": kind,
                "input": input, "rawInput": null, "title": null }),
        )
    }

    pub fn answer(&mut self, by: Option<&str>, id: &str, text: &str) -> &mut Self {
        self.add(
            by,
            json!({ "type": "tool_call_completed", "callId": id, "result": { "text": text, "isError": false,
                "structured": null, "exitCode": null, "durationMs": null, "images": [] } }),
        )
    }

    pub fn say(&mut self, by: Option<&str>, text: &str) -> &mut Self {
        self.add(by, json!({ "type": "assistant_text", "block": null, "text": text }))
    }

    /// Its lifecycle's start, which names the task `task-<id>`.
    pub fn start(&mut self, id: &str, label: &str, about: &str) -> &mut Self {
        self.add(
            Some(id),
            json!({ "type": "subagent_started", "agentId": format!("task-{id}"), "label": label,
                "description": about, "prompt": null }),
        )
    }

    pub fn step(&mut self, id: &str, doing: &str) -> &mut Self {
        self.add(
            Some(id),
            json!({ "type": "subagent_progress", "agentId": format!("task-{id}"), "description": doing,
                "lastTool": "Read", "usage": null }),
        )
    }

    pub fn end(&mut self, id: &str) -> &mut Self {
        self.add(
            Some(id),
            json!({ "type": "subagent_completed", "agentId": format!("task-{id}"), "status": "completed",
                "summary": null, "usage": null }),
        )
    }

    /// A subagent spawned with a brief, and started.
    pub fn agent(&mut self, id: &str, about: &str, prompt: &str) -> &mut Self {
        let input = json!({ "description": about, "prompt": prompt, "subagent_type": "Explore" });
        self.call(None, id, "Agent", "subagent_spawn", input)
            .start(id, "Explore", about)
    }

    /// A shell put in the background, which answers at once and runs on.
    pub fn shell(&mut self, id: &str, name: &str, about: &str, command: &str) -> &mut Self {
        let input = json!({ "command": command, "description": about, "run_in_background": true });
        self.call(None, id, name, "shell", input)
            .start(id, "local_bash", about)
            .answer(None, id, "Command running in background")
    }

    /// An fx child, which files its start and end alone.
    pub fn child(&mut self, id: &str, name: &str, brief: &str) -> &mut Self {
        let input = json!({ "action": "message", "agent": name, "message": brief });
        self.call(None, id, "subagent", "subagent_spawn", input).add(
            Some(id),
            json!({ "type": "subagent_started", "agentId": "", "label": name, "description": brief, "prompt": null }),
        )
    }

    pub fn child_done(&mut self, id: &str, report: &str) -> &mut Self {
        self.answer(None, id, report).add(
            Some(id),
            json!({ "type": "subagent_completed", "agentId": "", "status": "completed", "summary": null, "usage": null }),
        )
    }

    /// Puts the log on `app` as its session's transcript, with `tasks` still held.
    pub fn land(&self, app: &mut App, tasks: &[&str]) {
        let mut item = serde_json::to_value(app.store.session(self.session)).expect("an entry");
        item["events"] = json!(self.events);
        item["olderBefore"] = Value::Null;
        app.store.land_transcript(self.session, Ok(item));
        let tasks: Vec<_> = tasks
            .iter()
            .map(|t| json!({ "taskId": t, "taskType": "local_agent", "description": "" }))
            .collect();
        let held = json!({ "type": "background_tasks_changed", "tasks": tasks });
        app.store
            .event("agent_event", &event_json(self.session, "tasks", 0, held));
    }

    /// The events alone, as a command answers them.
    pub fn events(&self) -> Value {
        json!(self.events)
    }
}

/// `demo/runRows.tsx`'s first scenario: subagents and shells, some finished.
pub fn mixed(app: &mut App) {
    Log::new("working", "claude_code")
        .agent("c4", "Write the fixture for a refused effort level and pin the reply shape with a hand-written test beside it", "Write it")
        .end("c4")
        .agent("c3", "Check the grok mapper against the captured wire", "Check it")
        .end("c3")
        .shell("s2", "Monitor", "Wait for the window to launch", "tail -f /tmp/dev.log | grep --line-buffered 'target/debug/dray'")
        .agent("c2", "Trace why the subagent panel keeps shimmering after an effort change respawns the child that held the task", "Trace it")
        .step("c2", "Running cargo test transcript::")
        .shell("s1", "Bash", "Start the dev app", "DISPLAY=:0 pnpm tauri dev > /tmp/dev.log 2>&1")
        .agent("c1", "Find every place the effort ladder is read", "Search the whole repo")
        .step("c1", "Reading harness/fx/catalog.rs")
        .land(app, &["task-s2", "task-c2", "task-s1", "task-c1"]);
}

/// The same demo's fx one: a child working, and two that ended.
pub fn fx(app: &mut App) {
    Log::new("working", "fx")
        .child("f3", "writer", "Draft the harnesses.md section on background runs, the new message/wait call shape and why a run reads done as soon as its call returns")
        .child_done("f3", "Drafted.")
        .child("f2", "reviewer", "Review history.rs against the saved fx session --json output")
        .child_done("f2", "It matches.")
        .child("f1", "scout", "Map every caller of fx_subagent_events")
        .land(app, &["f1"]);
}
