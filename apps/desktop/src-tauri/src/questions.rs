//! Open questions (#1937): what an agent asked the reader and is still waiting
//! on, pinned in the "Waiting on you" card until it is answered or dismissed,
//! so a question the chat scrolled past is not lost.
//!
//! Three ways in. The agent files one with `dray ask`. The harness's own
//! question tool (`AskUserQuestion` and its peers) files each question it
//! holds, so one stays open after its card is gone with the child. And a check
//! on the harness's cheapest model reads the agent's last message against the
//! reader's next one, filing a question that went unanswered and closing open
//! ones the reader settled.
//!
//! Kept on disk in `<home>/questions.json` rather than in the session log: a
//! transcript is paged from its end, so a question far up is exactly the one a
//! client has not loaded. Dismissing deletes the entry here, which is what
//! makes it final on every device.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::events::{AgentEvent, AgentEventPayload, ReplyRef};
use crate::harness::Harness;
use crate::sink::Sink;
use crate::Fail;

/// How a question reached the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum QuestionSource {
    /// `dray ask`.
    Filed,
    /// The harness's own question tool.
    Tool,
    /// The check after the reader's next message.
    Detected,
}

/// One question a session is waiting on the reader for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct OpenQuestion {
    pub id: String,
    pub session_id: String,
    /// The question itself, which the card's row draws.
    pub text: String,
    /// The whole message it was asked in, which an expanded row draws.
    #[serde(default)]
    pub context: Option<String>,
    /// That message's event, which a reply quotes and jumps to.
    #[serde(default)]
    pub event_id: Option<String>,
    /// The tool card's request, while a harness's question tool holds it: the
    /// card answers it, so the row stays hidden until the card is gone.
    #[serde(default)]
    pub request_id: Option<String>,
    pub source: QuestionSource,
    pub asked_at: String,
}

/// Emitted as `questions_changed` with a session's whole open list, so a client
/// replaces rather than merges. Never logged.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct QuestionsChanged {
    pub session_id: String,
    pub questions: Vec<OpenQuestion>,
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    open: Vec<OpenQuestion>,
}

/// The kept list and where it lives, filled by [`init`]. Plain data behind a
/// plain mutex, so `live_state`, which is built under a lock of its own, reads
/// it without awaiting.
struct State {
    kept: Kept,
    path: Option<PathBuf>,
}

static STATE: Mutex<State> = Mutex::new(State { kept: Kept { open: Vec::new() }, path: None });

/// Reads the kept list. Once, at server start; anything filed before it lands
/// is merged in rather than lost.
pub async fn init() {
    let path = match crate::store::get_home_app_dir().await {
        Ok(home) => home.join("questions.json"),
        Err(e) => {
            eprintln!("[questions err] {e:#}");
            return;
        }
    };
    let read: Kept = crate::store::read_json(&path).await.unwrap_or_default();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let early = std::mem::take(&mut state.kept.open);
    state.kept = read;
    state.kept.open.extend(early);
    state.path = Some(path);
}

/// Held across an edit and its events, so two edits' lists reach clients in
/// the order they were made, a list replacing whatever came before it.
static EMITTING: Mutex<()> = Mutex::new(());

/// Changes the list, writes it and tells every client about each session
/// whose list moved. `edit` answers the sessions it touched.
fn edit<R>(app: &Sink, edit: impl FnOnce(&mut Vec<OpenQuestion>) -> (R, Vec<String>)) -> R {
    let _order = EMITTING.lock().unwrap_or_else(|e| e.into_inner());
    let (out, changed) = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let (out, touched) = edit(&mut state.kept.open);
        if touched.is_empty() {
            return out;
        }
        if let Some(path) = &state.path {
            // Synchronous and under the lock, so two writes can never land out
            // of order. The file is a few kilobytes.
            if let Err(e) = write(path, &state.kept) {
                eprintln!("[questions err] {e:#}");
            }
        }
        let changed: Vec<QuestionsChanged> = dedup(touched)
            .into_iter()
            .map(|session_id| {
                let questions = state.kept.open.iter().filter(|q| q.session_id == session_id).cloned().collect();
                QuestionsChanged { session_id, questions }
            })
            .collect();
        (out, changed)
    };
    // Emitted with `STATE` let go: on the server an emit takes the hub's live
    // state, and a client connecting holds that while it reads `all()` here,
    // so emitting under `STATE` took the two locks in opposite orders.
    for event in changed {
        let _ = app.emit("questions_changed", &event);
    }
    out
}

fn write(path: &std::path::Path, kept: &Kept) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(kept)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn dedup(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids.dedup();
    ids
}

/// Every open question on this server, for a client's first read.
pub fn all() -> Vec<OpenQuestion> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).kept.open.clone()
}

/// One session's open questions, oldest first.
pub fn for_session(session_id: &str) -> Vec<OpenQuestion> {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .kept
        .open
        .iter()
        .filter(|q| q.session_id == session_id)
        .cloned()
        .collect()
}

/// A question as `dray ask` prints it.
pub fn summary(q: &OpenQuestion) -> dray_proto::QuestionSummary {
    let source = match q.source {
        QuestionSource::Filed => "filed",
        QuestionSource::Tool => "tool",
        QuestionSource::Detected => "detected",
    };
    dray_proto::QuestionSummary { id: q.id.clone(), text: q.text.clone(), source: source.into(), asked_at: q.asked_at.clone() }
}

/// Files a question for `session_id`, or answers the one already open that
/// asks the same thing, so a question filed and then caught again is one row.
pub fn file_question(
    session_id: &str,
    text: &str,
    source: QuestionSource,
    request_id: Option<String>,
    app: &Sink,
) -> OpenQuestion {
    let text = text.trim().to_string();
    edit(app, |open| {
        if let Some(same) = open.iter().find(|q| q.session_id == session_id && same_question(&q.text, &text)) {
            return (same.clone(), vec![]);
        }
        let q = OpenQuestion {
            id: uuid::Uuid::now_v7().to_string(),
            session_id: session_id.to_string(),
            text,
            context: None,
            event_id: None,
            request_id,
            source,
            asked_at: chrono::Utc::now().to_rfc3339(),
        };
        open.push(q.clone());
        (q, vec![session_id.to_string()])
    })
}

/// Whether two questions ask the same thing, by their words alone.
fn same_question(a: &str, b: &str) -> bool {
    let words = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    words(a) == words(b)
}

/// Closes the questions `which` picks in `session_id`, answering how many.
fn close_where(session_id: &str, app: &Sink, which: impl Fn(&OpenQuestion) -> bool) -> usize {
    edit(app, |open| {
        let before = open.len();
        open.retain(|q| !(q.session_id == session_id && which(q)));
        let closed = before - open.len();
        (closed, if closed > 0 { vec![session_id.to_string()] } else { vec![] })
    })
}

/// Closes one question; false where it was not open.
pub fn close_question(session_id: &str, id: &str, app: &Sink) -> bool {
    close_where(session_id, app, |q| q.id == id) > 0
}

/// The reader putting a question away for good, from any client.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn dismiss_question(session_id: String, id: String, sink: Sink) -> Result<(), Fail> {
    close_question(&session_id, &id, &sink);
    Ok(())
}

/// Every open question on this server.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn open_questions() -> Result<Vec<OpenQuestion>, Fail> {
    Ok(all())
}

/// Drops a deleted session's questions, so no card outlives its chat.
pub fn forget_session(session_id: &str, app: &Sink) {
    close_where(session_id, app, |_| true);
}

/// What the agent is told ahead of the reader's words when they reply. One
/// quoted block, capped, since a long message is the agent's own and it
/// already has it.
pub fn quote_for_agent(reply: &ReplyRef) -> String {
    const MAX: usize = 600;
    let text = reply.text.trim();
    let cut: String = text.chars().take(MAX).collect();
    let cut = if cut.len() < text.len() { format!("{cut}…") } else { cut };
    let quoted = cut.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n");
    if let Some(task) = &reply.task_id {
        let need = reply.need.as_deref().map(|n| format!(", which needs: {n}")).unwrap_or_default();
        return format!("[The user is replying about your task \"{text}\" (session {task}){need}]");
    }
    let lead = match reply.question_id {
        Some(_) => "[The user is answering your question:]",
        None => "[The user is replying to this message:]",
    };
    format!("{lead}\n{quoted}")
}

/// Watches a session's events for the harness's own question tool: each
/// question it asks is filed, and closed again once the reader answers the
/// card. A card the child took back, or one lost with the child, leaves its
/// questions open, which is the point. A turn's end gives questions filed
/// during it the message they were asked in.
pub fn note_event(session_id: &str, event: &AgentEvent, app: &Sink) {
    if event.subagent.is_some() {
        return;
    }
    match &event.payload {
        AgentEventPayload::QuestionsAsked { request_id, questions, .. } => {
            for q in questions {
                file_question(session_id, &q.question, QuestionSource::Tool, Some(request_id.clone()), app);
            }
        }
        AgentEventPayload::PermissionDecided { request_id, automatic: false, .. } => {
            close_where(session_id, app, |q| q.request_id.as_deref() == Some(request_id.as_str()));
        }
        AgentEventPayload::PermissionDecided { request_id, automatic: true, .. } => {
            // Taken back: the question stands, now answerable from the composer.
            edit(app, |open| {
                let mut touched = vec![];
                for q in open.iter_mut() {
                    if q.session_id == session_id && q.request_id.as_deref() == Some(request_id.as_str()) {
                        q.request_id = None;
                        touched.push(session_id.to_string());
                    }
                }
                ((), touched)
            });
        }
        AgentEventPayload::TurnCompleted { .. } => {
            let needs = STATE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .kept
                .open
                .iter()
                .any(|q| q.session_id == session_id && q.event_id.is_none());
            if needs {
                let (session_id, app) = (session_id.to_string(), app.clone());
                tokio::spawn(async move {
                    if let Some((event_id, text)) = last_said(&session_id, None).await {
                        attach_context(&session_id, &event_id, &text, &app);
                    }
                });
            }
        }
        _ => {}
    }
}

/// Gives questions with no message yet the one they were asked in.
fn attach_context(session_id: &str, event_id: &str, text: &str, app: &Sink) {
    edit(app, |open| {
        let mut touched = vec![];
        for q in open.iter_mut().filter(|q| q.session_id == session_id && q.event_id.is_none()) {
            q.event_id = Some(event_id.to_string());
            q.context = Some(capped(text));
            touched.push(session_id.to_string());
        }
        ((), touched)
    });
}

/// A message kept as a question's context, cut where it would bloat the file.
fn capped(text: &str) -> String {
    const MAX: usize = 4000;
    let text = text.trim();
    match text.char_indices().nth(MAX) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

/// The agent's last message before the reader's next one: its event and text.
/// `None` where the reader spoke last, so a question is only ever read off the
/// message the reader is answering. `skip` is the reader's new message, which
/// is already in the log when this runs.
async fn last_said(session_id: &str, skip: Option<&str>) -> Option<(String, String)> {
    let skip = skip.map(str::to_string);
    crate::store::find_newest(session_id, move |events| {
        for e in events.iter().rev() {
            if e.subagent.is_some() || Some(&e.id) == skip.as_ref() {
                continue;
            }
            match &e.payload {
                AgentEventPayload::AssistantText { text, .. } if !text.trim().is_empty() => {
                    return Some(Some((e.id.clone(), text.clone())));
                }
                AgentEventPayload::UserMessage { kickoff: false, .. } => return Some(None),
                _ => {}
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .flatten()
}

/// What the reader's message settles, run right after it is logged. A reply
/// to an open question, or to the message holding one, closes it at once; the
/// rest is the cheap-model check, which nothing waits on.
pub fn after_user_message(
    session_id: &str,
    harness: Harness,
    event_id: &str,
    text: &str,
    reply: Option<&ReplyRef>,
    app: &Sink,
) {
    if let Some(reply) = reply {
        match (&reply.question_id, &reply.event_id) {
            (Some(id), _) => {
                close_question(session_id, id, app);
            }
            // Only where the message holds that one question: a reply to a
            // message asking several settles what it says, which the check
            // below reads.
            (None, Some(event)) => {
                let asked = |q: &OpenQuestion| q.event_id.as_deref() == Some(event.as_str());
                if for_session(session_id).iter().filter(|q| asked(q)).count() == 1 {
                    close_where(session_id, app, asked);
                }
            }
            (None, None) => {}
        }
    }
    let (session_id, event_id, text, app) = (session_id.to_string(), event_id.to_string(), text.to_string(), app.clone());
    tokio::spawn(async move {
        if let Err(e) = check(&session_id, harness, &event_id, &text, &app).await {
            eprintln!("[questions] {session_id}: {e:#}");
        }
    });
}

const SYSTEM: &str = "You track the questions a coding agent asked its user. You only ever reply with the one JSON object asked for.";

/// Kept well inside a turn: the reader's next message is often seconds away.
const DEADLINE: Duration = Duration::from_secs(40);

/// The cheap-model check after a reader's message: which open questions it
/// settled, and whether the message it answered ended on a question it left
/// unanswered. Skipped, at no cost, where there is nothing open and the last
/// message asked nothing.
async fn check(session_id: &str, harness: Harness, event_id: &str, reply: &str, app: &Sink) -> Result<()> {
    let open: Vec<OpenQuestion> = for_session(session_id).into_iter().filter(|q| q.request_id.is_none()).collect();
    let last = last_said(session_id, Some(event_id)).await;
    let asked = last.as_ref().is_some_and(|(_, text)| text.contains('?'));
    if open.is_empty() && !asked {
        return Ok(());
    }
    if cfg!(debug_assertions) && std::env::var("DRAY_DEBUG_QUESTIONS").is_ok_and(|v| v == "fail") {
        bail!("DRAY_DEBUG_QUESTIONS=fail");
    }
    let prompt = prompt(&open, last.as_ref().map(|(_, t)| t.as_str()).filter(|_| asked), reply);
    let mut cmd = crate::title::cheap_command(harness, &prompt, SYSTEM).await?;
    if harness == Harness::ClaudeCode {
        cmd.args(["--output-format", "json"]);
    }
    let started = Instant::now();
    let ran = crate::title::run_cheap(cmd, harness, DEADLINE, "checking for open questions").await?;
    let answer = match harness {
        Harness::ClaudeCode => claude_result(&ran.stdout)?,
        _ => ran.stdout,
    };
    let verdict = verdict(&answer).with_context(|| format!("no verdict in {answer:?}"))?;
    eprintln!(
        "[questions] {session_id}: settled {:?}, unanswered {:?} on {} in {}ms",
        verdict.answered,
        verdict.unanswered,
        harness.label(),
        started.elapsed().as_millis()
    );
    let settled: Vec<&str> =
        verdict.answered.iter().filter_map(|n| n.checked_sub(1).and_then(|i| open.get(i))).map(|q| q.id.as_str()).collect();
    if !settled.is_empty() {
        close_where(session_id, app, |q| settled.contains(&q.id.as_str()));
    }
    if let (Some(question), Some((event, text))) = (verdict.unanswered, last) {
        let q = file_question(session_id, &question, QuestionSource::Detected, None, app);
        if q.event_id.is_none() {
            edit(app, |open| {
                let mut touched = vec![];
                if let Some(q) = open.iter_mut().find(|o| o.id == q.id) {
                    q.event_id = Some(event);
                    q.context = Some(capped(&text));
                    touched.push(session_id.to_string());
                }
                ((), touched)
            });
        }
    }
    Ok(())
}

fn prompt(open: &[OpenQuestion], last: Option<&str>, reply: &str) -> String {
    let open = match open.is_empty() {
        true => "(none)".to_string(),
        false => open.iter().enumerate().map(|(i, q)| format!("{}. {}", i + 1, q.text)).collect::<Vec<_>>().join("\n"),
    };
    let last = last.map(|t| clip(t, 3000)).unwrap_or_else(|| "(it asked nothing)".into());
    format!(
        "A coding agent is working for its user. Decide two things.\n\n\
         Questions the agent asked earlier that are still open, numbered:\n{open}\n\n\
         The agent's last message:\n<<<\n{last}\n>>>\n\n\
         The user's reply:\n<<<\n{}\n>>>\n\n\
         1. Which numbered open questions does the reply answer or settle? Deciding, declining, or making one moot settles it.\n\
         2. Did the agent's last message ask the user something they must answer or decide before the work can go the right way, which the reply leaves unanswered? Ignore questions the reply answers, questions already in the open list, rhetorical questions, and offers like \"Anything else?\" that need no decision. If so, write that question in the agent's own words, as one sentence ending with \"?\".\n\n\
         Reply with only this JSON: {{\"answered\": [numbers], \"unanswered\": \"the question, or an empty string\"}}",
        clip(reply, 2000)
    )
}

fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

fn claude_result(stdout: &str) -> Result<String> {
    let line = stdout.lines().rev().find(|l| l.trim_start().starts_with('{')).context("no JSON from claude")?;
    let out: serde_json::Value = serde_json::from_str(line).context("claude's JSON did not parse")?;
    if out["is_error"].as_bool() == Some(true) {
        bail!("claude answered an error: {}", out["result"].as_str().unwrap_or_default());
    }
    Ok(out["result"].as_str().context("claude's JSON has no result")?.to_string())
}

#[derive(Debug, Default, PartialEq)]
struct Verdict {
    answered: Vec<usize>,
    unanswered: Option<String>,
}

/// The model's JSON, read leniently: it may wrap it in a fence or prose.
fn verdict(answer: &str) -> Option<Verdict> {
    let (start, end) = (answer.find('{')?, answer.rfind('}')?);
    let v: serde_json::Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    let answered = v["answered"].as_array().map(|a| a.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect()).unwrap_or_default();
    let unanswered = v["unanswered"].as_str().map(str::trim).filter(|q| q.len() > 3).map(String::from);
    Some(Verdict { answered, unanswered })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_fenced_verdict() {
        let v = verdict("```json\n{\"answered\": [2], \"unanswered\": \"Keep the cap?\"}\n```").unwrap();
        assert_eq!(v, Verdict { answered: vec![2], unanswered: Some("Keep the cap?".into()) });
        assert_eq!(verdict("{\"answered\": [], \"unanswered\": \"\"}").unwrap(), Verdict::default());
        assert!(verdict("no idea").is_none());
    }

    #[test]
    fn same_question_ignores_case_and_punctuation() {
        assert!(same_question("Keep the 10k cap?", "keep the 10k  cap"));
        assert!(!same_question("Keep the cap?", "Drop the cap?"));
    }

    #[test]
    fn quotes_a_reply_for_the_agent() {
        let reply = ReplyRef { text: "Keep it?\nOr drop it?".into(), question_id: Some("q".into()), ..Default::default() };
        assert_eq!(quote_for_agent(&reply), "[The user is answering your question:]\n> Keep it?\n> Or drop it?");
        let task = ReplyRef { text: "Dark mode".into(), task_id: Some("t1".into()), need: Some("Pick a default".into()), ..Default::default() };
        assert_eq!(quote_for_agent(&task), "[The user is replying about your task \"Dark mode\" (session t1), which needs: Pick a default]");
    }
}
