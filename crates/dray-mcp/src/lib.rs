//! What an assistant's call passes through on both sides of the line between
//! the MCP service (`apps/mcp`) and a Dray server: the protocol ([`protocol`]),
//! the tool list ([`catalog`]), the frames on the line ([`wire`]) and the
//! signed permits that let a call in ([`jwt`]). One copy, so neither side can
//! offer or refuse what the other doesn't.

pub mod catalog;
pub mod jwt;
pub mod protocol;
pub mod wire;

use serde::{Deserialize, Serialize};

/// How much an assistant may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Full,
    Read,
}

/// The assistants that run in a browser tab or say which site they act for.
/// Any other page's `Origin` is refused, against DNS rebinding; most clients
/// are servers and send none.
pub const ASSISTANT_ORIGINS: [&str; 6] = [
    "https://claude.ai",
    "https://claude.com",
    "https://chatgpt.com",
    "https://grok.com",
    "https://www.cursor.com",
    "https://cursor.com",
];
