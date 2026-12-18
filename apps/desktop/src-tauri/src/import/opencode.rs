//! OpenCode's sessions. OpenCode 2 keeps them in its own SQLite database and
//! serves them through its background server, so they are asked for rather
//! than read off disk: `GET /api/session` lists every project's, and
//! `opencode session export <id>` answers one whole, as JSON. That export is
//! also what crosses to another machine, where `opencode session import`
//! takes it in under the same id. OpenCode 1 is not read.

use super::{Converted, Found, Transcript};
use crate::events::AgentEventPayload;
use crate::harness::acp::ToolKind;
use crate::harness::opencode::mapper::{file_edits, tool_input, tool_type};
use crate::harness::opencode::models::opencode;
use crate::harness::opencode::parser::RawOutput;
use crate::harness::Harness;
use anyhow::{Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Sessions asked for at a time, newest first.
const PAGE: usize = 500;
/// Pages read at most: the newest 20 per project lie well inside them.
const PAGES: usize = 4;

/// Whether this machine runs an OpenCode whose sessions can be read and
/// resumed here.
pub(super) async fn available() -> bool {
    crate::binpath::agent_available(Harness::OpenCode).await && crate::binpath::opencode_v2().await
}

/// Every top-level, unarchived OpenCode session that ran, newest first. None
/// where OpenCode can't say.
pub(super) async fn scan() -> Vec<Found> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..PAGES {
        let mut path = format!("/api/session?limit={PAGE}&parentID=null&archived=false");
        if let Some(cursor) = &cursor {
            path.push_str(&format!("&cursor={cursor}"));
        }
        let page = match opencode(&["api", "GET", &path]).await {
            Ok(body) => serde_json::from_str::<Value>(&body).unwrap_or_default(),
            Err(e) => {
                eprintln!("[import] could not list OpenCode's sessions: {e:#}");
                break;
            }
        };
        let rows = page.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        out.extend(rows.iter().filter_map(found));
        cursor = page.pointer("/cursor/next").and_then(Value::as_str).map(str::to_string);
        if rows.len() < PAGE || cursor.is_none() {
            break;
        }
    }
    out
}

/// One row of the session list, where it is a session the reader ran.
pub(super) fn found(row: &Value) -> Option<Found> {
    // A child resumes only through its parent; the filter already asked for
    // roots, so this is for a server that ignored it.
    if row.get("parentID").is_some_and(|p| !p.is_null()) {
        return None;
    }
    let time = row.get("time")?;
    if time.get("archived").is_some_and(|a| !a.is_null()) {
        return None;
    }
    // Never prompted: a spare Dray opened and could not delete, say.
    let tokens = |key: &str| row.pointer(&format!("/tokens/{key}")).and_then(Value::as_u64).unwrap_or(0);
    if time.get("busy").is_none() && tokens("input") + tokens("output") == 0 {
        return None;
    }
    let id = row.get("id").and_then(Value::as_str)?;
    let cwd = row.pointer("/location/directory").and_then(Value::as_str)?;
    let updated = time.get("updated").or_else(|| time.get("created")).and_then(Value::as_u64).unwrap_or(0);
    Some(Found {
        harness: Harness::OpenCode,
        id: id.to_string(),
        // Nothing on disk until an export is written for a carry.
        path: PathBuf::new(),
        cwd: cwd.to_string(),
        modified: SystemTime::UNIX_EPOCH + Duration::from_millis(updated),
    })
}

/// The session's export: the file a carry brought, else asked of OpenCode.
pub(super) async fn export(found: &Found) -> Result<Value> {
    let body = if found.path.is_file() {
        tokio::fs::read_to_string(&found.path).await?
    } else {
        opencode(&["session", "export", &found.id]).await?
    };
    serde_json::from_str(&body).context("OpenCode's export is not JSON")
}

/// Writes the session's export to `to`, for a pack.
pub(super) async fn export_to(found: &Found, to: &Path) -> Result<()> {
    let body = opencode(&["session", "export", &found.id]).await?;
    tokio::fs::write(to, body).await?;
    Ok(())
}

/// Whether OpenCode here already holds session `id`.
pub(super) async fn holds(id: &str) -> bool {
    opencode(&["api", "GET", &format!("/api/session/{id}")]).await.is_ok()
}

/// Takes an export into OpenCode here, landing it in `cwd`.
pub(super) async fn take_in(file: &Path, cwd: &str) -> Result<()> {
    let file = file.to_string_lossy();
    opencode(&["session", "import", "--directory", cwd, &file]).await?;
    Ok(())
}

fn ts(ms: Option<u64>) -> Option<String> {
    let ms = i64::try_from(ms?).ok()?;
    chrono::DateTime::from_timestamp_millis(ms).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub(super) fn convert(export: &Value) -> Result<Converted> {
    let info = export.get("info").context("OpenCode's export has no info")?;
    let messages = export.get("messages").and_then(Value::as_array).context("OpenCode's export has no messages")?;
    let mut t = Transcript::default();
    // The session's own pick, which the newest reply overrides.
    let mut model = info.get("model");
    let mut children = Children::default();
    for message in messages {
        let at = message.pointer("/time/created").and_then(Value::as_u64);
        match message.get("type").and_then(Value::as_str) {
            // A child's report is a `synthetic` message naming the child: its
            // spawning call's answer, never a prompt. Other synthetic text is
            // OpenCode's own.
            Some("synthetic") => children.report(&mut t, message),
            Some("user") => {
                let text = message.get("text").and_then(Value::as_str).unwrap_or_default().trim();
                if !text.is_empty() {
                    t.prompt(ts(at), text.to_string());
                }
            }
            Some("assistant") => {
                model = message.get("model").or(model);
                for part in message.get("content").and_then(Value::as_array).into_iter().flatten() {
                    let at = ts(part.pointer("/time/created").and_then(Value::as_u64).or(at));
                    let text = || part.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => t.text(at, text()),
                        Some("reasoning") => t.reasoning(at, text()),
                        Some("tool") => tool(&mut t, at, part, &mut children),
                        _ => {}
                    }
                }
            }
            // A turn's end. A failed one draws OpenCode's sentence; an
            // interrupted one closes as any abort does, with nothing.
            Some("idle") if message.get("outcome").and_then(Value::as_str) == Some("failed") => {
                t.failed(message.pointer("/error/message").and_then(Value::as_str).map(str::to_string));
            }
            _ => {}
        }
    }
    children.answer(&mut t);
    let mut out = t.finish();
    out.title = info
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.starts_with("New session - "))
        .map(str::to_string);
    if let Some(model) = model {
        let field = |key: &str| model.get(key).and_then(Value::as_str);
        if let (Some(provider), Some(id)) = (field("providerID"), field("id")) {
            out.model = Some(format!("{provider}/{id}"));
        }
        out.effort = field("variant").and_then(crate::models::Effort::from_arg);
    }
    Ok(out)
}

/// OpenCode 2's `subagent` answers at once that its child runs in the
/// background; the child's report comes later, as a message of its own, and
/// is what the row answers with, as it does live.
#[derive(Default)]
struct Children {
    /// Child session id → the spawning call, its timestamp and the note it
    /// answered, in spawn order.
    running: Vec<(String, String, Option<String>, String)>,
}

impl Children {
    fn spawned(&mut self, child: String, call_id: String, at: Option<String>, note: String) {
        self.running.push((child, call_id, at, note));
    }

    /// Answers the spawning call with the report, where it lands. A child
    /// reports again after each later round of work; the first closes the row.
    fn report(&mut self, t: &mut Transcript, message: &Value) {
        let Some(child) = message.pointer("/metadata/childID").and_then(Value::as_str) else { return };
        let Some(at) = self.running.iter().position(|(id, ..)| id == child) else { return };
        let (_, call_id, _, _) = self.running.remove(at);
        let landed = message.pointer("/time/created").and_then(Value::as_u64);
        let text = unwrapped(message.get("text").and_then(Value::as_str).unwrap_or_default());
        let failed = matches!(message.pointer("/metadata/state").and_then(Value::as_str), Some("failed" | "error"));
        t.result(ts(landed), call_id, text, failed, None);
    }

    /// A child that never reported leaves its call the note it answered.
    fn answer(self, t: &mut Transcript) {
        for (_, call_id, at, note) in self.running {
            t.result(at, call_id, note, false, None);
        }
    }
}

/// A child's report without its `<background-result …>` wrapper.
fn unwrapped(text: &str) -> String {
    let text = text.trim();
    let Some(rest) = text.strip_prefix("<background-result") else { return text.to_string() };
    let body = rest.split_once('>').map_or(rest, |(_, body)| body);
    body.trim_end().strip_suffix("</background-result>").unwrap_or(body).trim().to_string()
}

/// One stored call and its answer, named and spelled as the live mapper draws
/// them.
fn tool(t: &mut Transcript, at: Option<String>, part: &Value, children: &mut Children) {
    let call_id = part.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let name = part.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let state = part.get("state").unwrap_or(&Value::Null);
    let tool_type = tool_type(&name, ToolKind::Other);
    let mut input = tool_input(state.get("input").cloned());
    // 2's file tools spell it `path`, which on a search is the folder.
    if matches!(tool_type, crate::events::ToolType::FileRead | crate::events::ToolType::FileEdit) && input.get("file_path").is_none() {
        if let Some(path) = input.get("path").cloned() {
            input["file_path"] = path;
        }
    }
    t.push(
        at.clone(),
        AgentEventPayload::ToolCallStarted { call_id: call_id.clone(), tool_type, name: name.clone(), input, raw_input: None, title: None },
    );
    let status = state.get("status").and_then(Value::as_str);
    if !matches!(status, Some("completed" | "error")) {
        return;
    }
    let done = ts(part.pointer("/time/completed").and_then(Value::as_u64)).or(at);
    let text = super::content_text(state.get("content").unwrap_or(&Value::Null));
    let text = match state.get("error").and_then(Value::as_str) {
        Some(error) if text.is_empty() => error.to_string(),
        _ => text,
    };
    let metadata = state.get("metadata");
    let background = metadata
        .filter(|m| m.get("status").and_then(Value::as_str) == Some("running"))
        .and_then(|m| m.get("sessionID"))
        .and_then(Value::as_str)
        .filter(|_| tool_type == crate::events::ToolType::SubagentSpawn);
    if let Some(child) = background {
        children.spawned(child.to_string(), call_id, done, text);
        return;
    }
    let exit = metadata.and_then(|m| m.get("exit")).and_then(Value::as_i64).map(|c| c as i32);
    if exit.is_some() {
        t.command_result(done.clone(), call_id.clone(), text, exit);
    } else {
        t.result(done.clone(), call_id.clone(), text, status == Some("error"), None);
    }
    // A `patch`'s input is patch text, so its diff lives only here. `edit`
    // and `write` draw theirs off the input, and would draw it twice.
    let edits = if name == "patch" { file_edits(&RawOutput { output: None, metadata: metadata.cloned() }) } else { Vec::new() };
    if !edits.is_empty() {
        t.push(done, AgentEventPayload::FileEdits { call_id: Some(call_id), edits });
    }
}
