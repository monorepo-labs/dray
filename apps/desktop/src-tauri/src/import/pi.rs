//! pi's sessions and omp's, which kept pi's format: a `session` header naming
//! the id and cwd, then entries chained by `parentId`. A file holds every
//! branch the reader took; the conversation is the chain back from the last.

use super::{content_text, jsonl_files, modified, read_head, read_lines, Converted, Found, Transcript};
use crate::events::AgentEventPayload;
use crate::harness::pi::mapper::tool_type;
use crate::harness::Harness;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

pub(super) fn scan(root: &Path, harness: Harness) -> Vec<Found> {
    let mut out = Vec::new();
    for path in jsonl_files(root, 1) {
        let (mut header, mut prompted) = (None, false);
        read_head(&path, |line| {
            match line.get("type").and_then(Value::as_str) {
                Some("session") if header.is_none() => header = Some(line.clone()),
                Some("message") => prompted |= prompt_of(line).is_some(),
                _ => {}
            }
            prompted
        });
        let Some(header) = header.filter(|_| prompted) else { continue };
        let (Some(id), Some(cwd)) = (header.get("id").and_then(Value::as_str), header.get("cwd").and_then(Value::as_str)) else {
            continue;
        };
        out.push(Found { harness, id: id.to_string(), cwd: cwd.to_string(), modified: modified(&path), path });
    }
    out
}

fn prompt_of(entry: &Value) -> Option<String> {
    let message = entry.get("message")?;
    if message.get("role").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let text = content_text(message.get("content")?);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(super) fn convert(path: &Path, harness: Harness) -> Result<Converted> {
    let lines = read_lines(path)?;
    let mut title = None;
    let mut by_id: HashMap<&str, &Value> = HashMap::new();
    let mut leaf = None;
    for line in &lines {
        match line.get("type").and_then(Value::as_str) {
            Some("title") => title = line.get("title").and_then(Value::as_str).map(str::to_string),
            Some("session_info") => title = line.get("name").and_then(Value::as_str).map(str::to_string),
            _ => {}
        }
        if let Some(id) = line.get("id").and_then(Value::as_str) {
            if line.get("type").and_then(Value::as_str) != Some("session") {
                by_id.insert(id, line);
                leaf = Some(id);
            }
        }
    }

    let mut chain = Vec::new();
    let mut at = leaf;
    while let Some(id) = at {
        let Some(entry) = by_id.remove(id) else { break };
        chain.push(entry);
        at = entry.get("parentId").and_then(Value::as_str);
    }
    chain.reverse();

    let mut t = Transcript::default();
    for entry in chain {
        match entry.get("type").and_then(Value::as_str) {
            // The level the reader picked, on this branch: `/thinking` or
            // `--thinking` both write one.
            Some("thinking_level_change") => {
                t.meta().effort = entry.get("thinkingLevel").and_then(Value::as_str).map(str::to_string);
                continue;
            }
            Some("message") => {}
            _ => continue,
        }
        let ts = entry.get("timestamp").and_then(Value::as_str).map(str::to_string);
        let message = entry.get("message").unwrap_or(&Value::Null);
        match message.get("role").and_then(Value::as_str) {
            Some("user") => {
                if let Some(prompt) = prompt_of(entry) {
                    t.prompt(ts, prompt);
                }
            }
            Some("assistant") => {
                // Read as the live mapper reads them: an `error` stop fails the
                // turn with its sentence, and omp fails an aborted one too.
                match message.get("stopReason").and_then(Value::as_str) {
                    Some("error") => t.failed(message.get("errorMessage").and_then(Value::as_str).map(str::to_string)),
                    Some("aborted") if harness == Harness::Omp => t.failed(None),
                    _ => {}
                }
                if let (Some(provider), Some(model)) =
                    (message.get("provider").and_then(Value::as_str), message.get("model").and_then(Value::as_str))
                {
                    t.meta().model = Some(format!("{provider}/{model}"));
                }
                for block in message.get("content").and_then(Value::as_array).into_iter().flatten() {
                    let str_of = |key: &str| block.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => t.text(ts.clone(), str_of("text")),
                        Some("thinking") => t.reasoning(ts.clone(), str_of("thinking")),
                        Some("toolCall") => {
                            let name = str_of("name");
                            let args = block.get("arguments").filter(|a| a.is_object()).cloned().unwrap_or_else(|| json!({}));
                            t.push(
                                ts.clone(),
                                AgentEventPayload::ToolCallStarted {
                                    call_id: str_of("id"),
                                    tool_type: tool_type(&name),
                                    name,
                                    input: args,
                                    raw_input: None,
                                    title: None,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
            Some("toolResult") => {
                let call_id = message.get("toolCallId").and_then(Value::as_str).unwrap_or_default().to_string();
                let text = content_text(message.get("content").unwrap_or(&Value::Null));
                let is_error = message.get("isError").and_then(Value::as_bool).unwrap_or(false);
                t.result(ts, call_id, text, is_error, None);
            }
            _ => {}
        }
    }
    let mut out = t.finish();
    out.title = title;
    Ok(out)
}
