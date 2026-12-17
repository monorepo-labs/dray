//! Antigravity's ACP wire format, typed.
//!
//! Newline JSON-RPC 2.0, the envelope OpenCode, fx and grok speak, so
//! [`rpc`](crate::harness::codex::rpc) splits a line and this only names what
//! is inside. Every shape was read off a live `agy acp` (1.5.26) — see
//! `fixtures/README.md`.
//!
//! Plain ACP with three habits of agy's own: a `tool_call` opens with its whole
//! input and a `name`, `session_info_update` carries agy's title, and a request
//! to the client is numbered with a **string** id (`"1"`), which
//! [`numeric_request_id`] reads.

use serde::Deserialize;
use serde_json::Value;

use crate::harness::null_as_default;
pub use crate::harness::acp::{ContentBlock, PermissionChoice, ToolKind, ToolStatus};

/// A line the mapper acts on.
pub enum AgyEvent {
    Update(AgyUpdate),
    /// The answer to `session/prompt`, which is how a turn ends.
    PromptDone(Box<PromptResponse>),
    /// `session/prompt` answered with a JSON-RPC error. The turn never ran.
    PromptFailed { message: String },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNotification {
    #[serde(default)]
    pub session_id: String,
    pub update: AgyUpdate,
}

/// One streamed update, tagged on `sessionUpdate`. The unit variants are kinds
/// seen and drawn as nothing; naming them keeps [`Self::Unknown`] a signal.
#[derive(Debug, Deserialize)]
#[serde(tag = "sessionUpdate", rename_all = "snake_case")]
pub enum AgyUpdate {
    AgentMessageChunk {
        content: ContentBlock,
    },
    /// agy's thinking, sent at some levels and not others: none at Low on
    /// capture, a block at Medium in the app.
    AgentThoughtChunk {
        content: ContentBlock,
    },
    /// A call, opening with its whole input already: `status` is
    /// `in_progress`, or `failed` for one refused before it ran.
    ToolCall(ToolCall),
    /// The same call again: `pending` while a card is up, then `completed` or
    /// `failed` with the output. A Stop sends a bare `failed` with no input.
    ToolCallUpdate(ToolCall),
    /// The context ring's reading: `used` tokens of a `size` window.
    UsageUpdate {
        #[serde(default)]
        used: u64,
        #[serde(default)]
        size: u64,
    },
    /// agy's own title for the conversation, sent at the first prompt.
    SessionInfoUpdate {
        #[serde(default)]
        title: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    AvailableCommandsUpdate {
        #[serde(default, deserialize_with = "null_as_default")]
        available_commands: Vec<AvailableCommand>,
    },
    // Seen, and drawn as nothing: echoes of a setting Dray just made, and
    // `session/load`'s replay.
    ConfigOptionUpdate,
    CurrentModeUpdate,
    UserMessageChunk,
    Plan,
    #[serde(other)]
    Unknown,
}

/// A `tool_call` or `tool_call_update`, which agy sends whole each time.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool_call_id: String,
    /// agy's own tool name: `read_file`, `edit_file`, `run_command`.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<ToolStatus>,
    #[serde(default)]
    pub kind: Option<ToolKind>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub raw_input: Option<Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub content: Vec<ToolContent>,
    /// A string for a read or a refusal, `{output, exit_code}` for a command,
    /// `{}` for an edit.
    #[serde(default)]
    pub raw_output: Option<Value>,
}

/// What a tool call reports back. agy's `diff` carries both sides whole, which
/// the mapper turns into the row's diff.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolContent {
    Content {
        content: ContentBlock,
    },
    #[serde(rename_all = "camelCase")]
    Diff {
        #[serde(default)]
        path: String,
        #[serde(default)]
        old_text: Option<String>,
        #[serde(default)]
        new_text: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct AvailableCommand {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// The `session/prompt` response.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptResponse {
    /// `end_turn` or `cancelled` on capture.
    #[serde(default)]
    pub stop_reason: String,
    #[serde(default)]
    pub usage: PromptUsage,
}

/// This turn's token figures. Absent on a turn that never reached the model.
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cached_read_tokens: Option<u64>,
    #[serde(default)]
    pub thought_tokens: Option<u64>,
}

/// `session/request_permission`'s params. Options are agy's own (`allow`,
/// `deny`) and go back as they came.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    #[serde(default)]
    pub tool_call: ToolCall,
    #[serde(default)]
    pub options: Vec<PermissionChoice>,
}

/// Why a notification produced no update.
pub enum ParseOutcome {
    Unknown,
    Malformed(serde_json::Error),
}

pub fn parse_notification(method: &str, params: Value) -> Result<UpdateNotification, ParseOutcome> {
    match method {
        "session/update" => serde_json::from_value(params).map_err(ParseOutcome::Malformed),
        _ => Err(ParseOutcome::Unknown),
    }
}

/// A request to the client with agy's string id rewritten as the number it
/// spells, so [`RpcClient::accept`](crate::harness::codex::rpc::RpcClient::accept)
/// reads it as a request. agy numbers them `"1"`, `"2"` and takes a numeric
/// reply, measured; left alone, an id that is not an integer reads as a
/// notification and the ask is never answered, which hangs the turn.
pub fn numeric_request_id(line: &str) -> Option<String> {
    if !line.contains("\"method\"") {
        return None;
    }
    let mut value: Value = serde_json::from_str(line).ok()?;
    value.get("method")?;
    let id: i64 = value.get("id")?.as_str()?.parse().ok()?;
    value["id"] = Value::from(id);
    Some(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_string_request_id_reads_as_a_number() {
        let line = r#"{"jsonrpc":"2.0","method":"session/request_permission","params":{},"id":"1"}"#;
        let fixed: Value = serde_json::from_str(&numeric_request_id(line).unwrap()).unwrap();
        assert_eq!(fixed["id"], 1);
        assert!(numeric_request_id(r#"{"jsonrpc":"2.0","method":"x","id":3}"#).is_none());
        assert!(numeric_request_id(r#"{"jsonrpc":"2.0","result":{},"id":"1"}"#).is_none());
    }

    #[test]
    fn an_unmodelled_kind_is_unknown() {
        let note = parse_notification(
            "session/update",
            json!({"sessionId": "s", "update": {"sessionUpdate": "something_new", "x": 1}}),
        )
        .unwrap_or_else(|_| panic!("the envelope parses"));
        assert!(matches!(note.update, AgyUpdate::Unknown));
    }
}
