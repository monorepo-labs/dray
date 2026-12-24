//! What a transcript draws, worked out from its events (`lib/transcript.ts`).
//! No drawing, so every rule here is testable on its own.
//!
//! A flat list so far: one row per prompt, reply, thought and tool call. Turns,
//! folds, tool groups, subagent runs and the abandoned call are the
//! `transcript` part's first piece (PARTS.md), with `transcript.test.ts`'s cases.

use std::collections::HashMap;
use std::sync::Arc;

use dray_core::events::{AgentEvent, AgentEventPayload as P, TurnStatus};

type Event = Arc<AgentEvent>;

#[derive(Clone, Debug)]
pub enum Row {
    Prompt(Event),
    Reply(Event),
    /// Reasoning that carries text. An empty one draws no row.
    Thought(Event),
    /// A call, and its result once there is one.
    Tool(Event, Option<Event>),
    /// Any other event a part may have a row for.
    Other(Event),
    /// The harness's own sentence for a turn that failed.
    Failed(Event, String),
}

impl Row {
    /// The same row's key from one build to the next.
    pub fn key(&self) -> &str {
        let (Row::Prompt(e) | Row::Reply(e) | Row::Thought(e) | Row::Tool(e, _) | Row::Other(e) | Row::Failed(e, _)) =
            self;
        &e.id
    }
}

/// The rows of a session's main thread, oldest first.
pub fn rows(events: &[Event]) -> Vec<Row> {
    let main = || events.iter().filter(|e| e.subagent.is_none());
    let results: HashMap<&str, &Event> = main()
        .filter_map(|e| match &e.payload {
            P::ToolCallCompleted { call_id, .. } => Some((call_id.as_str(), e)),
            _ => None,
        })
        .collect();
    main()
        .filter_map(|e| {
            Some(match &e.payload {
                P::UserMessage { .. } => Row::Prompt(e.clone()),
                P::AssistantText { text, .. } if !text.trim().is_empty() => Row::Reply(e.clone()),
                P::Reasoning { text, .. } if !text.trim().is_empty() => Row::Thought(e.clone()),
                P::ToolCallStarted { call_id, .. } => {
                    Row::Tool(e.clone(), results.get(call_id.as_str()).map(|r| Event::clone(r)))
                }
                P::TurnCompleted {
                    status: TurnStatus::Error,
                    final_text,
                    ..
                } => {
                    let said = final_text.clone().filter(|t| !t.trim().is_empty());
                    Row::Failed(e.clone(), said.unwrap_or_else(|| "Turn failed".into()))
                }
                P::SecretRequested { .. } | P::VaultUnlockRequested { .. } | P::ContextCompacted { .. } => {
                    Row::Other(e.clone())
                }
                _ => return None,
            })
        })
        .collect()
}
