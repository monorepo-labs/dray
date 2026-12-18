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

#[test]
fn every_captured_line_parses() {
    for fixture in [APPROVAL_TURN, STEER_ABORT, SLASH, ASK, TODO, ABORT, STREAM] {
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
