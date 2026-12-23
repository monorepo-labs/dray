//! What an assistant's call passes through on both sides of the line between
//! the MCP service (`apps/mcp`) and a Dray server: the tool list
//! ([`catalog`]), the frames on the line ([`wire`]) and the signed permits
//! that let a call in ([`jwt`]). One copy, so neither side can offer or refuse
//! what the other doesn't.

pub mod catalog;
pub mod jwt;
pub mod wire;

use serde::{Deserialize, Serialize};

/// How much an assistant may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Full,
    Read,
}
