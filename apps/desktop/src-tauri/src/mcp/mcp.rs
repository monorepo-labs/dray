//! Remote MCP (#858): letting Claude, ChatGPT, Grok or Codex start and follow
//! sessions here. Every server a person has sits behind one address,
//! `mcp.drayhq.com` (`apps/mcp`); this server holds a line to it ([`link`]) and
//! runs the tools ([`tools`]). [`account`] lists and signs out the assistants
//! on the account this app is signed in to. See MCP-PLAN.md.

pub mod account;
mod commands;
pub mod link;
mod tools;

pub use tools::for_machine;
