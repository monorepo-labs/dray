//! Grok Build's sessions: a folder each, `<GROK_HOME>/sessions/<cwd
//! percent-encoded>/<id>/`. `summary.json` is grok's index entry, naming the id,
//! cwd, model, effort and title. `updates.jsonl` is the ACP stream grok sent
//! its client, one notification a line, so it reads through the live parser and
//! mapper and each row draws as it did live.

use super::{modified, read_head, read_lines, Converted, Found, Transcript};
use crate::events::AgentEventPayload as P;
use crate::harness::grok::mapper::Mapper;
use crate::harness::grok::parser::{GrokEvent, GrokUpdate, PromptResponse, UpdateNotification};
use crate::harness::Harness;
use crate::models::{Effort, ModelId};
use anyhow::Result;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

const SUMMARY: &str = "summary.json";
const UPDATES: &str = "updates.jsonl";

pub(super) fn scan(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for group in std::fs::read_dir(root).into_iter().flatten().flatten() {
        // `session_search.sqlite` and `prompt_history.jsonl` sit beside these.
        let group = group.path();
        if !group.is_dir() {
            continue;
        }
        for session in std::fs::read_dir(&group).into_iter().flatten().flatten() {
            let dir = session.path();
            let updates = dir.join(UPDATES);
            if !updates.is_file() {
                continue;
            }
            let summary = read_summary(&dir);
            // A `spawn_subagent` child is a session of its own in the same
            // tree, and only its parent can carry it on.
            if summary.get("session_kind").and_then(Value::as_str) == Some("subagent") {
                continue;
            }
            let mut prompted = false;
            read_head(&updates, |line| {
                prompted |= prompt_chunk(line).is_some_and(|(_, text)| is_prompt(&text));
                prompted
            });
            if !prompted {
                continue;
            }
            let info = summary.get("info");
            let id = info
                .and_then(|i| i.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| session.file_name().to_string_lossy().into_owned());
            let Some(cwd) = info.and_then(|i| i.get("cwd")).and_then(Value::as_str).map(str::to_string).or_else(|| group_cwd(&group)) else {
                continue;
            };
            out.push(Found { harness: Harness::Grok, id, cwd, modified: modified(&updates), path: updates });
        }
    }
    out
}

/// The cwd a group folder stands for. A name too long for the file system is a
/// slug and a hash instead, with the path in a `.cwd` file inside.
fn group_cwd(group: &Path) -> Option<String> {
    if let Ok(cwd) = std::fs::read_to_string(group.join(".cwd")) {
        return Some(cwd.trim_end_matches(['\n', '\r']).to_string());
    }
    let name = group.file_name()?.to_string_lossy();
    name.starts_with("%2F").then(|| crate::harness::grok::decode_store_dir(&name))
}

fn read_summary(dir: &Path) -> Value {
    std::fs::read(dir.join(SUMMARY)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// A `user_message_chunk`'s prompt index and text.
fn prompt_chunk(line: &Value) -> Option<(Option<u64>, String)> {
    let update = line.get("params")?.get("update")?;
    if update.get("sessionUpdate").and_then(Value::as_str) != Some("user_message_chunk") {
        return None;
    }
    let content = update.get("content")?;
    let text = (content.get("type").and_then(Value::as_str) == Some("text"))
        .then(|| content.get("text").and_then(Value::as_str))
        .flatten()
        .unwrap_or_default();
    let index = update.get("_meta").and_then(|m| m.get("promptIndex")).and_then(Value::as_u64);
    Some((index, text.to_string()))
}

/// grok files its own turns as user chunks too: a subagent finishing while
/// the session sat idle opens one with a `<system-reminder>`.
fn is_prompt(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !text.starts_with("<system-reminder>")
}

/// The line's time, from the microseconds grok writes beside each one.
fn ts_of(line: &Value) -> Option<String> {
    let micros = line.get("timestamp_us").and_then(Value::as_i64)?;
    let at = chrono::DateTime::from_timestamp_micros(micros)?;
    Some(at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub(super) fn convert(path: &Path) -> Result<Converted> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let summary = read_summary(dir);
    let id = summary
        .get("info")
        .and_then(|i| i.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();

    let mut mapper = Mapper::new(id.clone(), Arc::new(AtomicU64::new(0)), 0);
    let mut t = Transcript::default();
    // A prompt can arrive as several chunks, a text block and an image say,
    // all under one `promptIndex`.
    let mut pending: Option<(Option<u64>, Option<String>, String)> = None;
    let mut first_model = None;

    for line in read_lines(path)? {
        let ts = ts_of(&line);
        let Some(params) = line.get("params") else { continue };
        if params.get("sessionId").and_then(Value::as_str).is_some_and(|s| s != id) {
            continue;
        }
        if let Some((index, text)) = prompt_chunk(&line) {
            if first_model.is_none() {
                first_model = params.pointer("/update/_meta/modelId").and_then(Value::as_str).map(str::to_string);
            }
            match &mut pending {
                Some((at, _, body)) if *at == index => {
                    if !text.is_empty() {
                        if !body.is_empty() {
                            body.push('\n');
                        }
                        body.push_str(&text);
                    }
                }
                _ => {
                    open_prompt(&mut t, &mut mapper, pending.take());
                    pending = Some((index, ts, text));
                }
            }
            continue;
        }
        open_prompt(&mut t, &mut mapper, pending.take());

        let Ok(note) = serde_json::from_value::<UpdateNotification>(params.clone()) else { continue };
        let events = match note.update {
            // Written where live the reply to `session/prompt` closes the turn,
            // so it is read as that reply: a refusal or a limit fails the turn.
            GrokUpdate::TurnCompleted { stop_reason } => {
                mapper.map(GrokEvent::PromptDone(Box::new(PromptResponse { stop_reason, ..Default::default() })))
            }
            update => mapper.map(GrokEvent::Update(update)),
        };
        for event in events {
            keep(&mut t, ts.clone(), event.payload);
        }
    }
    open_prompt(&mut t, &mut mapper, pending.take());
    for event in mapper.flush() {
        keep(&mut t, None, event.payload);
    }

    let mut out = t.finish();
    let str_of = |key: &str| summary.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    out.title = str_of("generated_title").or_else(|| str_of("session_summary"));
    out.model = str_of("current_model_id").or(first_model);
    out.effort = str_of("reasoning_effort");
    Ok(out)
}

/// Opens the turn a buffered prompt starts, once its last chunk is in. The
/// mapper's open block is the last turn's, so it is committed there first.
fn open_prompt(t: &mut Transcript, mapper: &mut Mapper, pending: Option<(Option<u64>, Option<String>, String)>) {
    let Some((_, ts, text)) = pending.filter(|(_, _, text)| is_prompt(text)) else { return };
    for event in mapper.flush() {
        keep(t, ts.clone(), event.payload);
    }
    t.prompt(ts, text.trim().to_string());
}

/// What a log keeps of the live mapper's output. Previews and the turn's own
/// markers go, since the transcript closes each turn itself; so do subagent
/// runs, whose envelope a re-minted event would lose.
fn keep(t: &mut Transcript, ts: Option<String>, payload: P) {
    match payload {
        P::AssistantText { text, .. } => t.text(ts, text),
        P::Reasoning { text, .. } => t.reasoning(ts, text),
        P::TurnCompleted { status: crate::events::TurnStatus::Error, final_text, .. } => t.failed(final_text),
        P::ToolCallStarted { .. } | P::ToolCallCompleted { .. } | P::ContextCompacted { .. } | P::Notice { .. } => t.push(ts, payload),
        _ => {}
    }
}

/// The model and effort to record, and whether it ran fast: grok's fast tier is
/// a twin id, so `grok-4.7-build-fast` is `grok-4.7` with fast on. A model the
/// installed grok no longer lists falls back to its default, and an effort its
/// ladder lacks to none, so the first send never asks for what grok refuses.
pub(super) async fn model_of(native: Option<&str>, effort: Option<&str>) -> (ModelId, Option<Effort>, bool) {
    use crate::harness::grok::models;
    let native = native.filter(|m| !m.is_empty());
    let fast = native.is_some_and(models::is_fast_twin);
    let found = match native {
        Some(native) => models::id_for_arg(models::without_fast(native)).await,
        None => None,
    };
    let id = match found {
        Some(id) => id,
        None => models::default_model().await,
    };
    let model = models::find(&id).await;
    let effort = effort
        .and_then(Effort::from_arg)
        .filter(|e| model.as_ref().is_some_and(|m| m.efforts.contains(e)));
    let fast = fast && model.as_ref().is_some_and(|m| m.supports_fast);
    (id, effort, fast)
}
