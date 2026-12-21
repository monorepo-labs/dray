//! Claude Code's sessions: `<config>/projects/<cwd as dashes>/<id>.jsonl`, one
//! line per message block. The file's name is the id `--resume` takes.

use super::{content_text, jsonl_files, modified, read_head, read_lines, Converted, Found, Transcript};
use crate::events::AgentEventPayload;
use crate::harness::claude_code::mapper::{strip_image_bytes, tool_type};
use crate::harness::Harness;
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

pub(super) fn scan(root: &Path) -> Vec<Found> {
    let Ok(dirs) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out = Vec::new();
    for dir in dirs.flatten() {
        // Top level only: subagents' sidechains live in folders beside them,
        // and older builds wrote them as `agent-<id>.jsonl`.
        for path in jsonl_files(&dir.path(), 0) {
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            if id.starts_with("agent-") || uuid::Uuid::parse_str(&id).is_err() {
                continue;
            }
            if let Some(cwd) = head(&path) {
                out.push(Found { harness: Harness::ClaudeCode, id, modified: modified(&path), path, cwd });
            }
        }
    }
    out
}

/// The session's cwd, where it holds a prompt of the reader's own.
fn head(path: &Path) -> Option<String> {
    let (mut cwd, mut prompted, mut sidechain) = (None, false, false);
    read_head(path, |line| {
        if cwd.is_none() {
            cwd = line.get("cwd").and_then(Value::as_str).map(str::to_string);
        }
        if line.get("type").and_then(Value::as_str) == Some("user") {
            sidechain |= line.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
            prompted |= prompt_of(line).is_some();
        }
        cwd.is_some() && (prompted || sidechain)
    })?;
    if sidechain && !prompted {
        return None;
    }
    cwd.filter(|_| prompted)
}

pub(super) fn convert(path: &Path) -> Result<Converted> {
    let mut t = Transcript::default();
    let mut custom_title = None;
    let mut summary = None;
    // The level on the newest reply, where the build writes one there.
    let mut replied_at = None;
    // Else each request's model and effort, newest last, matched to the model
    // the replies name, so a side request on another model never sets it.
    let mut requests: Vec<(String, Option<String>)> = Vec::new();
    for line in read_lines(path)? {
        let ts = line.get("timestamp").and_then(Value::as_str).map(str::to_string);
        match line.get("type").and_then(Value::as_str) {
            Some("custom-title") => custom_title = line.get("customTitle").and_then(Value::as_str).map(str::to_string),
            Some("summary") if summary.is_none() => {
                summary = line.get("summary").and_then(Value::as_str).map(str::to_string)
            }
            // 2.1.3xx logs each request it sends; `output_config.effort` is the
            // level, absent on a model that takes none.
            Some("api-request") if !skipped(&line) => {
                if let Some(model) = line.pointer("/params/model").and_then(Value::as_str) {
                    let effort = line.pointer("/params/output_config/effort").and_then(Value::as_str);
                    requests.push((model.to_string(), effort.map(str::to_string)));
                }
            }
            Some("user") if !skipped(&line) => {
                if t.meta().branch.is_none() {
                    t.meta().branch = line.get("gitBranch").and_then(Value::as_str).filter(|b| !b.is_empty()).map(str::to_string);
                }
                if let Some(prompt) = prompt_of(&line) {
                    t.prompt(ts, prompt);
                    continue;
                }
                let blocks = line.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
                for block in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")) {
                    let call_id = block.get("tool_use_id").and_then(Value::as_str).unwrap_or_default().to_string();
                    let text = content_text(block.get("content").unwrap_or(&Value::Null));
                    let is_error = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                    let structured = line.get("toolUseResult").cloned().map(strip_image_bytes);
                    t.result(ts.clone(), call_id, text, is_error, structured);
                }
            }
            Some("assistant") if !skipped(&line) => {
                if let Some(model) = line.pointer("/message/model").and_then(Value::as_str) {
                    if !model.starts_with('<') {
                        t.meta().model = Some(model.to_string());
                        // `effort` is the session's level, `perTurnEffort` the
                        // one this turn ran at where a keyword raised it.
                        replied_at = ["effort", "perTurnEffort"]
                            .iter()
                            .find_map(|k| line.get(*k).and_then(Value::as_str))
                            .map(str::to_string);
                    }
                }
                let blocks = line.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
                for block in blocks {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => t.text(ts.clone(), str_of(&block, "text")),
                        Some("thinking") => t.reasoning(ts.clone(), str_of(&block, "thinking")),
                        Some("tool_use") => {
                            let name = str_of(&block, "name");
                            t.push(
                                ts.clone(),
                                AgentEventPayload::ToolCallStarted {
                                    call_id: str_of(&block, "id"),
                                    tool_type: tool_type(&name),
                                    name,
                                    input: block.get("input").filter(|i| i.is_object()).cloned().unwrap_or_else(|| serde_json::json!({})),
                                    raw_input: None,
                                    title: None,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = t.finish();
    out.title = custom_title.or(summary);
    out.effort = replied_at.or_else(|| {
        let model = out.model.as_deref()?;
        requests.into_iter().rev().find(|(m, _)| m.split('[').next() == Some(model))?.1
    });
    Ok(out)
}

fn str_of(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Lines that are the CLI's own bookkeeping, not the conversation.
fn skipped(line: &Value) -> bool {
    ["isSidechain", "isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"]
        .iter()
        .any(|k| line.get(*k).and_then(Value::as_bool).unwrap_or(false))
}

/// The reader's prompt on a `user` line, or None for a tool result, an
/// interrupt notice or the CLI's echo of a local command.
pub(super) fn prompt_of(line: &Value) -> Option<String> {
    if skipped(line) {
        return None;
    }
    let content = line.pointer("/message/content")?;
    if let Some(blocks) = content.as_array() {
        if blocks.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")) {
            return None;
        }
    }
    let text = content_text(content);
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(name) = between(text, "<command-name>", "</command-name>") {
        let args = between(text, "<command-args>", "</command-args>").unwrap_or_default();
        return Some(format!("{name} {args}").trim().to_string());
    }
    if let Some(command) = between(text, "<bash-input>", "</bash-input>") {
        return Some(format!("!{command}"));
    }
    const NOT_PROMPTS: [&str; 8] = [
        "<local-command-",
        "<bash-stdout>",
        "<bash-stderr>",
        "<task-notification>",
        "<system-reminder>",
        "[Request interrupted",
        "Caveat: The messages below",
        "<command-message>",
    ];
    (!NOT_PROMPTS.iter().any(|p| text.starts_with(p))).then(|| text.to_string())
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].trim())
}
