//! fx's sessions: `~/.fx/sessions/v2/<id>/log.jsonl`, one record per line,
//! each closed by a `crc` over the line before it. A `session_created` record
//! names the id and workspace; then `set` records (prefs, title) and `item`s
//! numbered by turn, each turn ending `turn_committed` or `turn_interrupted`.
//! Big tool results sit in `blobs/` beside the log, named in `artifact_ref`.

use super::{jsonl_files, modified, read_head, read_lines, Converted, Found, Transcript};
use crate::events::AgentEventPayload;
use crate::harness::fx::history::{kind_of, saved_result};
use crate::harness::fx::mapper::{tool_input, tool_type};
use crate::harness::Harness;
use crate::models::Effort;
use anyhow::Result;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// A stored result read whole up to this, else its cut preview.
const MAX_BLOB: u64 = 1 << 20;

pub(super) fn scan(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for path in jsonl_files(root, 1) {
        if path.file_name().is_none_or(|n| n != "log.jsonl") {
            continue;
        }
        let (mut created, mut prompted) = (None, false);
        read_head(&path, |line| {
            match line.get("kind").and_then(Value::as_str) {
                Some("session_created") if created.is_none() => created = Some(line.clone()),
                Some("item") => prompted |= line.get("type").and_then(Value::as_str) == Some("user"),
                _ => {}
            }
            prompted
        });
        let Some(created) = created.filter(|_| prompted) else { continue };
        // A subagent's own log resumes only through its parent.
        if created.get("role").and_then(Value::as_str).is_some_and(|r| r != "root") {
            continue;
        }
        let str_of = |key: &str| created.get(key).and_then(Value::as_str).map(str::to_string);
        let (Some(id), Some(cwd)) = (str_of("id"), str_of("workspace")) else { continue };
        out.push(Found { harness: Harness::Fx, id, cwd, modified: modified(&path), path });
    }
    out
}

pub(super) fn convert(path: &Path) -> Result<Converted> {
    let lines = read_lines(path)?;
    let blobs = path.with_file_name("blobs");
    // fx drops a turn that never committed or was interrupted from what a
    // resume replays (a killed process's), so the import drops it too.
    let ended: HashSet<u64> = lines
        .iter()
        .filter(|l| matches!(l.get("kind").and_then(Value::as_str), Some("turn_committed" | "turn_interrupted")))
        .filter_map(|l| l.get("turn").and_then(Value::as_u64))
        .collect();

    let mut t = Transcript::default();
    let (mut title, mut prefs_model, mut ran_on, mut effort, mut fast) = (None, None, None, None, false);
    // A turn whose last model call failed ends interrupted with no
    // `interruption` of its own: that is a failure, where Stop is not.
    let (mut call_failed, mut stopped) = (false, false);
    let mut last_text: Option<String> = None;
    for line in &lines {
        let ts = line
            .get("ts")
            .and_then(Value::as_i64)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let value = line.get("value").unwrap_or(&Value::Null);
        match (line.get("kind").and_then(Value::as_str), line.get("key").and_then(Value::as_str)) {
            (Some("set"), Some("prefs")) => {
                prefs_model = value.get("model").and_then(Value::as_str).map(str::to_string);
                effort = value.get("effort").and_then(Value::as_str).and_then(Effort::from_arg);
                fast = value.get("fast_mode").and_then(Value::as_bool).unwrap_or(false);
            }
            (Some("set"), Some("title")) => title = value.as_str().map(str::to_string),
            (Some("turn_interrupted"), _) if call_failed && !stopped => t.failed(None),
            (Some("item"), _) => {
                if !line.get("turn").and_then(Value::as_u64).is_some_and(|n| ended.contains(&n)) {
                    continue;
                }
                let data = line.get("data").unwrap_or(&Value::Null);
                let str_of = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                match line.get("type").and_then(Value::as_str) {
                    Some("user") => {
                        (call_failed, stopped, last_text) = (false, false, None);
                        let text = str_of("text");
                        if !text.trim().is_empty() {
                            t.prompt(ts, text);
                        }
                    }
                    Some("model_call") => {
                        call_failed = data.get("outcome").and_then(Value::as_str) == Some("failed");
                        if !call_failed {
                            ran_on = data.get("model").and_then(Value::as_str).map(str::to_string).or(ran_on);
                        }
                    }
                    Some("assistant") => {
                        for thought in reasoning(data) {
                            t.reasoning(ts.clone(), thought);
                        }
                        let text = str_of("text");
                        t.text(ts, text.clone());
                        last_text = Some(text);
                    }
                    Some("tool_call") => {
                        let name = str_of("tool_name");
                        let kind = kind_of(&name);
                        let raw = data.get("arguments_json").and_then(Value::as_str).and_then(|s| serde_json::from_str(s).ok());
                        t.push(
                            ts,
                            AgentEventPayload::ToolCallStarted {
                                call_id: str_of("call_id"),
                                tool_type: tool_type(kind, &name),
                                input: tool_input(kind, raw),
                                name,
                                raw_input: None,
                                title: None,
                            },
                        );
                    }
                    Some("tool_result") => {
                        let output = stored(&blobs, data).unwrap_or_else(|| str_of("preview"));
                        let result = saved_result(kind_of(&str_of("tool_name")), &output, str_of("status") != "success");
                        t.push(ts, AgentEventPayload::ToolCallCompleted { call_id: str_of("call_id"), result });
                    }
                    // Stop mid-reply keeps what was said so far only here.
                    Some("interruption") => {
                        stopped = true;
                        let partial = str_of("partial_text");
                        if last_text.as_deref() != Some(partial.as_str()) {
                            t.text(ts, partial);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let mut out = t.finish();
    out.title = title;
    // `fx ask --model` answers on a model its prefs never record, so the
    // model a call last answered on wins.
    out.model = ran_on.or(prefs_model);
    out.effort = effort;
    out.fast = fast;
    Ok(out)
}

/// The reasoning an assistant record kept in the clear: the provider's own
/// parts, where an encrypted one carries empty text.
fn reasoning(data: &Value) -> Vec<String> {
    let Some(parts) = data.pointer("/provider_replay/parts_json").and_then(Value::as_str) else { return vec![] };
    let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(parts) else { return vec![] };
    parts
        .iter()
        .filter(|p| p.get("type").and_then(Value::as_str) == Some("reasoning"))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// A result's stored copy in `blobs/`, whole where its preview is cut at 4 KiB
/// mid-JSON. `artifact_ref` is `result-<hash>.txt`; the blob is `<hash>`.
fn stored(blobs: &Path, data: &Value) -> Option<String> {
    let name = data.get("artifact_ref")?.as_str()?.strip_prefix("result-")?.strip_suffix(".txt")?;
    if !crate::archive::safe_name(name) {
        return None;
    }
    let path = blobs.join(name);
    if std::fs::metadata(&path).ok()?.len() > MAX_BLOB {
        return None;
    }
    std::fs::read_to_string(path).ok()
}
