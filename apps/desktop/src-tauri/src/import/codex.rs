//! Codex's rollouts: `<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-…-<thread>.jsonl`,
//! a `session_meta` line naming the thread, then `response_item`s — the
//! model's own history, which is what reads the same across Codex versions.

use super::{content_text, jsonl_files, modified, read_head, read_lines, Converted, Found, Transcript};
use crate::events::{AgentEventPayload, ToolType};
use crate::harness::Harness;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub(super) fn scan(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for path in jsonl_files(root, 3) {
        let (mut meta, mut prompted) = (None, false);
        read_head(&path, |line| {
            match line.get("type").and_then(Value::as_str) {
                Some("session_meta") if meta.is_none() => meta = line.get("payload").cloned(),
                Some("response_item") => prompted |= prompt_of(line.get("payload").unwrap_or(&Value::Null)).is_some(),
                _ => {}
            }
            prompted
        });
        let Some(meta) = meta.filter(|_| prompted).filter(|m| !is_subagent(m)) else { continue };
        let (Some(id), Some(cwd)) = (meta.get("id").and_then(Value::as_str), meta.get("cwd").and_then(Value::as_str)) else {
            continue;
        };
        out.push(Found { harness: Harness::Codex, id: id.to_string(), cwd: cwd.to_string(), modified: modified(&path), path });
    }
    out
}

/// A thread another thread spawned, which resumes only through its parent.
fn is_subagent(meta: &Value) -> bool {
    let source_is_subagent = match meta.get("source") {
        Some(Value::Object(source)) => source.contains_key("subagent"),
        Some(Value::String(source)) => source.contains("subagent"),
        _ => false,
    };
    let thread_source = meta.get("thread_source").and_then(Value::as_str).unwrap_or("user");
    source_is_subagent || thread_source != "user"
}

/// The reader's prompt in a `response_item`, or None. Codex files its own
/// context — the environment, AGENTS.md, permissions — as user messages too,
/// each a tagged block or AGENTS.md's heading.
fn prompt_of(item: &Value) -> Option<String> {
    if item.get("type").and_then(Value::as_str) != Some("message") || item.get("role").and_then(Value::as_str) != Some("user") {
        return None;
    }
    let text = content_text(item.get("content")?);
    let text = text.trim();
    let context = (text.starts_with('<') && text.ends_with('>')) || text.starts_with("# AGENTS.md");
    (!text.is_empty() && !context).then(|| text.to_string())
}

pub(super) fn convert(path: &Path) -> Result<Converted> {
    let mut t = Transcript::default();
    for line in read_lines(path)? {
        let ts = line.get("timestamp").and_then(Value::as_str).map(str::to_string);
        let payload = line.get("payload").cloned().unwrap_or(Value::Null);
        match line.get("type").and_then(Value::as_str) {
            Some("session_meta") => {
                if t.meta().branch.is_none() {
                    t.meta().branch = payload.pointer("/git/branch").and_then(Value::as_str).map(str::to_string);
                }
            }
            Some("turn_context") => {
                if let Some(model) = payload.get("model").and_then(Value::as_str) {
                    t.meta().model = Some(model.to_string());
                    // Absent where the turn ran at the model's own default.
                    t.meta().effort = payload.get("effort").and_then(Value::as_str).map(str::to_string);
                }
            }
            Some("response_item") => item(&mut t, ts, &payload),
            _ => {}
        }
    }
    Ok(t.finish())
}

fn item(t: &mut Transcript, ts: Option<String>, item: &Value) {
    let str_of = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    match item.get("type").and_then(Value::as_str) {
        Some("message") => match item.get("role").and_then(Value::as_str) {
            Some("user") => {
                if let Some(prompt) = prompt_of(item) {
                    t.prompt(ts, prompt);
                }
            }
            Some("assistant") => t.text(ts, content_text(item.get("content").unwrap_or(&Value::Null))),
            _ => {}
        },
        Some("reasoning") => {
            let summary = item.get("summary").map(content_text).unwrap_or_default();
            t.reasoning(ts, summary);
        }
        Some("function_call") => {
            let name = str_of("name");
            let args: Value = serde_json::from_str(&str_of("arguments")).unwrap_or_else(|_| json!({}));
            let call_id = str_of("call_id");
            match shell_command(&name, &args) {
                Some(command) => t.push(ts, shell(call_id, command)),
                None if name == "apply_patch" => {
                    let patch = args.get("input").and_then(Value::as_str).unwrap_or_default();
                    t.push(ts, patch_call(call_id, patch));
                }
                None => t.push(
                    ts,
                    AgentEventPayload::ToolCallStarted {
                        call_id,
                        tool_type: if name.contains("__") { ToolType::Mcp } else { ToolType::Other },
                        name,
                        input: if args.is_object() { args } else { json!({}) },
                        raw_input: None,
                        title: None,
                    },
                ),
            }
        }
        Some("local_shell_call") => {
            let command = item.pointer("/action/command").map(command_text).unwrap_or_default();
            t.push(ts, shell(str_of("call_id"), command));
        }
        Some("custom_tool_call") => {
            let call_id = str_of("call_id");
            let name = str_of("name");
            let input = str_of("input");
            match name.as_str() {
                "apply_patch" => t.push(ts, patch_call(call_id, &input)),
                _ if exec_command(&input).is_some() => t.push(ts, shell(call_id, exec_command(&input).unwrap_or_default())),
                _ => t.push(
                    ts,
                    AgentEventPayload::ToolCallStarted {
                        call_id,
                        tool_type: ToolType::Other,
                        name,
                        input: json!({"input": input}),
                        raw_input: None,
                        title: None,
                    },
                ),
            }
        }
        Some("function_call_output") | Some("custom_tool_call_output") => {
            let output = match item.get("output") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.get("content").map(content_text).unwrap_or_else(|| content_text(other)),
                None => String::new(),
            };
            let (output, exit_code) = with_exit_code(output);
            t.command_result(ts, str_of("call_id"), output, exit_code);
        }
        _ => {}
    }
}

/// A tool's output and the exit code Codex recorded with it, in any of the
/// shapes it has used: a JSON envelope with `metadata.exit_code` (older shell
/// calls), an `Exit code: N` or `Process exited with code N` line, or code
/// mode's trailing `exit_code=N`.
pub(super) fn with_exit_code(output: String) -> (String, Option<i32>) {
    if let Ok(envelope) = serde_json::from_str::<Value>(&output) {
        if let (Some(text), Some(code)) = (
            envelope.get("output").and_then(Value::as_str),
            envelope.pointer("/metadata/exit_code").and_then(Value::as_i64),
        ) {
            return (text.to_string(), Some(code as i32));
        }
    }
    let code = output.lines().find_map(|line| {
        let line = line.trim();
        ["exit_code=", "Exit code: ", "Process exited with code "]
            .iter()
            .find_map(|lead| line.strip_prefix(lead))
            .and_then(|rest| rest.trim().parse::<i32>().ok())
    });
    (output, code)
}

/// The command a shell tool ran, across the names Codex has given it.
fn shell_command(name: &str, args: &Value) -> Option<String> {
    if !matches!(name, "shell" | "exec_command" | "local_shell" | "container.exec" | "shell_command") {
        return None;
    }
    args.get("cmd").or_else(|| args.get("command")).map(command_text)
}

/// The command of a code-mode `exec` (0.174) whose script runs one
/// `tools.exec_command({cmd: "…"})`: the JS string literal after `cmd:`.
fn exec_command(script: &str) -> Option<String> {
    if script.matches("exec_command(").count() != 1 {
        return None;
    }
    let after = &script[script.find("cmd:")? + 4..];
    let after = after.trim_start();
    let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut escaped = false;
    for (at, c) in after.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => {
                let literal = &after[1..at];
                return Some(match quote {
                    '"' => serde_json::from_str(&format!("\"{literal}\"")).unwrap_or_else(|_| literal.to_string()),
                    _ => literal.replace("\\'", "'"),
                });
            }
            _ => {}
        }
    }
    None
}

/// `["bash", "-lc", "ls"]` reads as `ls`, the way the live row titles it.
fn command_text(command: &Value) -> String {
    match command {
        Value::String(s) => s.clone(),
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            match words.as_slice() {
                [_, flag, script] if flag.starts_with('-') && flag.ends_with('c') => script.to_string(),
                words => words.join(" "),
            }
        }
        _ => String::new(),
    }
}

fn shell(call_id: String, command: String) -> AgentEventPayload {
    AgentEventPayload::ToolCallStarted {
        call_id,
        name: "shell".to_string(),
        tool_type: ToolType::Shell,
        input: json!({"command": command}),
        raw_input: None,
        title: Some(command),
    }
}

/// A patch drawn as the live mapper draws a file change: named for what it
/// did where it touched one file, titled by the file.
fn patch_call(call_id: String, patch: &str) -> AgentEventPayload {
    let files: Vec<(&str, &str)> = patch
        .lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("*** ")?;
            let (verb, path) = rest.split_once(" File: ")?;
            Some((verb, path.trim()))
        })
        .collect();
    let name = match files.as_slice() {
        [("Add", _)] => "create_file",
        [("Delete", _)] => "delete_file",
        _ => "apply_patch",
    };
    let (input, title) = match files.as_slice() {
        [(_, path)] => (
            json!({"file_path": path}),
            path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
        ),
        many => (json!({"paths": many.iter().map(|(_, p)| p).collect::<Vec<_>>()}), format!("{} files", many.len())),
    };
    AgentEventPayload::ToolCallStarted {
        call_id,
        name: name.to_string(),
        tool_type: ToolType::FileEdit,
        input,
        raw_input: None,
        title: Some(title),
    }
}
