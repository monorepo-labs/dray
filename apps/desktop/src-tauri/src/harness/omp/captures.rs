//! omp's captured stdio read through the pi family's parser, mapper and
//! dialog code in omp's dialect, so a turn boundary or a card that only omp
//! draws is pinned against what omp actually said. See `fixtures/README.md`.

use crate::events::{AgentEvent, AgentEventPayload, TurnStatus};
use crate::harness::pi::{dialog, mapper::Mapper, parser, rpc::Dialect};
use serde::Deserialize;
use serde_json::Value;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

#[derive(Deserialize)]
struct Record {
    dir: String,
    line: String,
}

fn out_lines(fixture: &str) -> Vec<String> {
    fixture
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Record>(l).expect("fixture record"))
        .filter(|r| r.dir == "out")
        .map(|r| r.line)
        .collect()
}

fn mapped(fixture: &str) -> Vec<AgentEvent> {
    let mut mapper = Mapper::with_dialect("s".into(), Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)), Dialect::Omp);
    out_lines(fixture)
        .iter()
        .filter_map(|l| parser::parse_line(l).ok())
        .flat_map(|e| mapper.map(e))
        .collect()
}

fn turns(events: &[AgentEvent]) -> Vec<(TurnStatus, Option<String>)> {
    events
        .iter()
        .filter_map(|e| match &e.payload {
            AgentEventPayload::TurnCompleted { status, stop_reason, .. } => Some((status.clone(), stop_reason.clone())),
            _ => None,
        })
        .collect()
}

const APPROVAL_TURN: &str = include_str!("fixtures/approval_turn.jsonl");
const STEER_ABORT: &str = include_str!("fixtures/resume_steer_abort.jsonl");
const SLASH: &str = include_str!("fixtures/slash_commands.jsonl");
const ASK: &str = include_str!("fixtures/ask_form.jsonl");
const TODO: &str = include_str!("fixtures/todo.jsonl");
const ABORT: &str = include_str!("fixtures/abort.jsonl");
const STREAM: &str = include_str!("fixtures/stream_frames.jsonl");
const SUBAGENT: &str = include_str!("fixtures/subagent.jsonl");

#[test]
fn every_captured_line_parses() {
    for fixture in [APPROVAL_TURN, STEER_ABORT, SLASH, ASK, TODO, ABORT, STREAM, SUBAGENT] {
        for line in out_lines(fixture) {
            if let Err(error) = parser::parse_line(&line) {
                panic!("{error}: {}", &line[..line.len().min(200)]);
            }
        }
    }
}

#[test]
fn a_turn_with_tools_closes_once() {
    let events = mapped(APPROVAL_TURN);
    assert_eq!(turns(&events), vec![(TurnStatus::Success, Some("stop".into()))]);
    assert!(events.iter().any(|e| matches!(&e.payload, AgentEventPayload::ToolCallCompleted { .. })));
}

#[test]
fn an_approval_is_a_card_on_its_tool_call() {
    let request = out_lines(APPROVAL_TURN)
        .iter()
        .filter_map(|l| parser::parse_line(l).ok())
        .find_map(|e| dialog::for_request(&e))
        .expect("an approval");
    let (_, pending, questions) = request;
    assert!(pending.tool_use_id.starts_with("toolu_") || pending.tool_use_id.starts_with("call"), "{}", pending.tool_use_id);
    assert_eq!(questions.len(), 1);
    assert!(questions[0].options.iter().any(|o| o.label == "Approve"));
}

#[test]
fn the_ask_tools_form_is_a_question_card() {
    let (_, pending, questions) = out_lines(ASK)
        .iter()
        .filter_map(|l| parser::parse_line(l).ok())
        .find_map(|e| dialog::for_request(&e))
        .expect("a form");
    assert!(questions.len() >= 1);
    assert!(pending.input.is_array(), "the parsed fields ride the entry for the answer");
}

#[test]
fn a_slash_command_answers_without_a_run() {
    let events = mapped(SLASH);
    assert!(events.iter().any(|e| matches!(&e.payload, AgentEventPayload::AssistantText { text, .. } if !text.is_empty())));
    assert!(!events.iter().any(|e| matches!(&e.payload, AgentEventPayload::TurnCompleted { status: TurnStatus::Error, .. })));
}

/// `/compact` on a session too small to compact: omp ends it `skipped`, and
/// the chat says so in omp's words rather than drawing "Compacted".
#[test]
fn a_skipped_compaction_draws_no_compacted_row() {
    let events = mapped(SLASH);
    assert!(events.iter().any(|e| matches!(&e.payload, AgentEventPayload::ContextCompactionStarted)));
    assert!(!events.iter().any(|e| matches!(&e.payload, AgentEventPayload::ContextCompacted { .. })));
    assert!(events.iter().any(|e| matches!(&e.payload, AgentEventPayload::AssistantText { text, .. } if text.contains("Nothing to compact"))));
}

#[test]
fn steering_and_stop_close_each_run_once() {
    let closed = turns(&mapped(STEER_ABORT));
    // The first prompt's run; the second's, which the steer joined and
    // which yields on a bash the steer backgrounded; then the promptless run
    // omp opens to hand that bash's result back, as Claude Code's task
    // notification does.
    let stop = (TurnStatus::Success, Some("stop".to_string()));
    assert_eq!(closed, vec![stop.clone(), stop.clone(), stop]);
}

#[test]
fn stop_closes_its_run_as_aborted_not_failed() {
    assert_eq!(turns(&mapped(ABORT)), vec![(TurnStatus::Error, Some("aborted".to_string()))]);
}

#[test]
fn the_todo_list_rides_each_result() {
    let events = mapped(TODO);
    let lists: Vec<&Value> = events
        .iter()
        .filter_map(|e| match &e.payload {
            AgentEventPayload::ToolCallCompleted { result, .. } => result.structured.as_ref(),
            _ => None,
        })
        .filter(|s| s["details"]["phases"].is_array())
        .collect();
    assert_eq!(lists.len(), 2);
}

/// omp's `toolcall_start` names the call only inside `partial`, so the
/// row's header is drawn off that rather than the frame dropping.
#[test]
fn a_streamed_tool_call_is_named_off_its_partial() {
    use crate::events::{BlockType, DeltaEvent};
    let started = mapped(STREAM).into_iter().find_map(|e| match e.payload {
        AgentEventPayload::Delta(DeltaEvent::BlockStart { block_type: BlockType::ToolUse { id, name }, .. }) => Some((id, name)),
        _ => None,
    });
    let (id, name) = started.expect("a tool call's block start");
    assert!(!id.is_empty());
    assert_eq!(name, "todo");
}

/// A detached `task` subagent: filed under its `task` call, its own bash
/// call drawn inside the run, listed as a background task while it runs, and
/// none of its turn edges reaching the session's.
#[test]
fn a_task_subagent_is_a_run_under_its_call() {
    let events = mapped(SUBAGENT);
    let call = events
        .iter()
        .find_map(|e| match &e.payload {
            AgentEventPayload::ToolCallStarted { call_id, name, tool_type, .. } if name == "task" && e.subagent.is_none() => {
                assert_eq!(*tool_type, crate::events::ToolType::SubagentSpawn);
                Some(call_id.clone())
            }
            _ => None,
        })
        .expect("the task call");

    let in_run: Vec<&AgentEvent> = events.iter().filter(|e| e.subagent.as_ref().is_some_and(|s| s.id == call)).collect();
    assert!(matches!(
        &in_run[0].payload,
        AgentEventPayload::SubagentStarted { agent_id, prompt: Some(prompt), .. } if agent_id == "NavalNewt" && prompt.contains("notes.txt")
    ));
    assert!(in_run.iter().any(|e| matches!(&e.payload, AgentEventPayload::ToolCallStarted { name, .. } if name == "bash")));
    assert!(in_run.iter().any(|e| matches!(&e.payload, AgentEventPayload::SubagentProgress { last_tool: Some(tool), .. } if tool == "bash")));
    assert!(matches!(
        &in_run.last().unwrap().payload,
        AgentEventPayload::SubagentCompleted { status, .. } if status == "completed"
    ));
    assert!(!events.iter().any(|e| e.subagent.is_some()
        && matches!(e.payload, AgentEventPayload::TurnStarted(_) | AgentEventPayload::TurnCompleted { .. })));

    let tasks: Vec<usize> = events
        .iter()
        .filter_map(|e| match &e.payload {
            AgentEventPayload::BackgroundTasksChanged { tasks } => Some(tasks.len()),
            _ => None,
        })
        .collect();
    assert_eq!(tasks, [1, 0]);
    assert_eq!(turns(&events).len(), 1, "the main turn closes once");
}
