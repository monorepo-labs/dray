//! What a transcript draws, worked out from its events. No drawing, so every
//! rule here is testable on its own.
//!
//! [`Transcript::build`] cuts a session's log into [`Turn`]s, joins calls to
//! their results and files each subagent's events under its [`Run`].

pub mod media;
pub mod queue;
pub mod relay;
#[cfg(test)]
mod tests;
pub mod thin;
pub mod tools;
mod transcript;
mod turn;

pub use transcript::{CallResult, Run, Transcript, listed_runs, secret_card};
pub use turn::{GROUP_MIN, Item, Segment, ToolGroup, Turn, draws_failure, draws_row, draws_secret_answer};

/// One committed event, shared with the store's own copy of the log.
pub type Event = std::sync::Arc<dray_core::events::AgentEvent>;

/// Turns a transcript's first read holds; older ones are read a page at a time.
pub const FIRST_TURNS: usize = 8;
