//! Antigravity's conversations. agy 1.6 keeps each in `conversations/<id>.db`,
//! SQLite over protobuf, and logs it beside that as plain JSONL, one step a
//! line: `brain/<id>/.system_generated/logs/transcript_full.jsonl`, which is
//! what is read. The folder a conversation ran in is kept only in agy's own
//! database, so the list comes from agy itself (`session/list`).
//!
//! A step names no tool call id. A `PLANNER_RESPONSE` carries the model's
//! calls in order and the `GENERIC` steps after it are their results, in the
//! same order.

use super::{read_head, read_lines, Converted, Found, Transcript};
use crate::events::AgentEventPayload;
use crate::harness::acp::ToolKind;
use crate::harness::antigravity::mapper::{tool_input, tool_type};
use crate::harness::antigravity::models::split_level;
use crate::harness::antigravity::Listed;
use crate::harness::Harness;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Where a conversation's log sits inside its `brain/<id>/` folder.
const TRANSCRIPT: &str = ".system_generated/logs/transcript_full.jsonl";

/// Whether this machine has an agy to list conversations and resume them.
pub(super) async fn available() -> bool {
    crate::binpath::agent_available(Harness::Antigravity).await
}

/// What agy lists, or nothing where it can't say: signed out, or too old to
/// list.
pub(super) async fn listed() -> Vec<Listed> {
    crate::harness::antigravity::list_conversations().await.unwrap_or_else(|e| {
        eprintln!("[import] Antigravity listed nothing: {e:#}");
        Vec::new()
    })
}

/// A conversation's `brain/<id>/` folder under agy's home `root`.
pub(super) fn brain(root: &Path, id: &str) -> PathBuf {
    root.join("brain").join(id)
}

/// Its database and the write-ahead log beside it, where there is one: agy's
/// resume reads the conversation out of these, not the transcript.
pub(super) fn databases(root: &Path, id: &str) -> Vec<PathBuf> {
    let dir = root.join("conversations");
    [format!("{id}.db"), format!("{id}.db-wal")].into_iter().map(|f| dir.join(f)).filter(|p| p.is_file()).collect()
}

/// Every conversation in `listed` with a log here holding a prompt of the
/// reader's own.
pub(super) fn scan(root: &Path, listed: &[Listed]) -> Vec<Found> {
    let mut out = Vec::new();
    for conversation in listed {
        let path = brain(root, &conversation.id).join(TRANSCRIPT);
        if !path.is_file() {
            continue;
        }
        let mut prompted = false;
        read_head(&path, |step| {
            prompted |= prompt_of(step).is_some();
            prompted
        });
        if prompted {
            out.push(Found {
                harness: Harness::Antigravity,
                id: conversation.id.clone(),
                cwd: conversation.cwd.clone(),
                modified: super::modified(&path),
                path,
            });
        }
    }
    out
}

/// The reader's own words in a step: agy wraps a prompt in `<USER_REQUEST>`
/// and adds its own metadata after it.
fn prompt_of(step: &Value) -> Option<String> {
    if step.get("type").and_then(Value::as_str) != Some("USER_INPUT")
        || step.get("source").and_then(Value::as_str) != Some("USER_EXPLICIT")
    {
        return None;
    }
    let content = step.get("content").and_then(Value::as_str)?;
    let text = match content.split_once("<USER_REQUEST>") {
        Some((_, rest)) => rest.split_once("</USER_REQUEST>").map_or(rest, |(request, _)| request),
        None => content,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// A tool's result as the model was handed it, less the two timestamp lines
/// agy puts at its head.
fn result_text(content: &str) -> String {
    let mut rest = content;
    for prefix in ["Created At: ", "Completed At: "] {
        if let Some(after) = rest.strip_prefix(prefix) {
            rest = after.split_once('\n').map_or("", |(_, next)| next);
        }
    }
    rest.to_string()
}

pub(super) fn convert(path: &Path) -> Result<Converted> {
    // Call ids are minted per conversation, which the folder is named for.
    let conversation = path.ancestors().nth(3).and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut t = Transcript::default();
    let mut awaiting: VecDeque<(String, bool)> = VecDeque::new();
    // A failed model request is retried, and logged each time; only one the
    // turn never got past fails it.
    let mut error: Option<String> = None;
    let mut slug: Option<String> = None;
    for step in read_lines(path)? {
        let ts = step.get("created_at").and_then(Value::as_str).map(str::to_string);
        let str_of = |key: &str| step.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        match step.get("type").and_then(Value::as_str) {
            Some("USER_INPUT") => {
                if let Some(prompt) = prompt_of(&step) {
                    if let Some(error) = error.take() {
                        t.failed(Some(error));
                    }
                    awaiting.clear();
                    t.prompt(ts, prompt);
                }
            }
            Some("PLANNER_RESPONSE") => {
                error = None;
                if let Some(model) = step.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                    slug = Some(model.to_string());
                }
                t.reasoning(ts.clone(), str_of("thinking"));
                t.text(ts.clone(), str_of("content"));
                let index = step.get("step_index").and_then(Value::as_i64).unwrap_or_default();
                for (n, call) in step.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate() {
                    let name = call.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                    let call_id = format!("{conversation}-{index}-{n}");
                    let tool_type = tool_type(&name, ToolKind::Other);
                    let input = tool_input(Some(call.get("args").filter(|a| a.is_object()).cloned().unwrap_or_else(|| json!({}))));
                    awaiting.push_back((call_id.clone(), name == "run_command"));
                    t.push(ts.clone(), AgentEventPayload::ToolCallStarted { call_id, tool_type, name, input, raw_input: None, title: None });
                }
            }
            Some("GENERIC") => {
                let Some((call_id, command)) = awaiting.pop_front() else { continue };
                let text = result_text(&str_of("content"));
                let exit_code = step.get("exit_code").and_then(Value::as_i64).map(|c| c as i32);
                if command && exit_code.is_some() {
                    t.command_result(ts, call_id, text, exit_code);
                } else {
                    let is_error = !matches!(step.get("status").and_then(Value::as_str), None | Some("DONE"));
                    t.result(ts, call_id, text, is_error, None);
                }
            }
            Some("ERROR_MESSAGE") => error = Some(str_of("error")),
            _ => {}
        }
    }
    if let Some(error) = error {
        t.failed(Some(error));
    }
    let mut out = t.finish();
    // agy names a model and level as one slug, `gemini-3.6-flash-low`.
    if let Some(slug) = slug {
        let (base, level) = split_level(&slug);
        out.model = Some(base.to_string());
        out.effort = level.map(|l| l.as_arg().to_string());
    }
    Ok(out)
}
