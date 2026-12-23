//! The line a server holds open to the MCP service: a WebSocket it dials, one
//! JSON message each way. The service asks, the server answers under the same
//! `id`, in any order. Nothing else crosses it.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a server dials in, under the service's address.
pub const PATH: &str = "/v1/server";
/// How often a server pings.
pub const HEARTBEAT: Duration = Duration::from_secs(10);
/// Silence after which either side gives the line up.
pub const IDLE: Duration = Duration::from_secs(30);
/// The largest message: a screenshot in base64, with room.
pub const MAX_MESSAGE: usize = 16 << 20;
/// Where a tool's answer carries a picture, given to the assistant as one
/// rather than as text.
pub const IMAGE: &str = "_image";

/// What the service sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    /// Run one tool for the person `permit` names.
    Call { id: u64, permit: String, tool: String, args: Value },
    /// Whether this server has what a call is about, so one that names no
    /// server lands on the right one.
    Find { id: u64, permit: String, what: What },
}

/// What a call can be about.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Session(String),
    Bot(String),
    Project(String),
    /// Another machine it reaches.
    Machine(String),
}

/// What a server sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Tell {
    Answer { id: u64, reply: Reply },
    /// A fresh ticket, before the last one lapses.
    Ticket { ticket: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(Value),
    /// The tool's own failure, for the model to read.
    Failed(String),
    /// To a find: whether it is here, and which machines it reaches have it.
    Found { here: bool, on: Vec<String> },
    /// A server older than the tool.
    UnknownTool,
    /// The permit wasn't good. The call never ran.
    Refused(String),
}
