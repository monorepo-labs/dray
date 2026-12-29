//! Open questions (#1937): what an agent asked the reader and is still waiting
//! on, pinned in the "Waiting on you" card until it is answered or dismissed,
//! so a question the chat scrolled past is not lost.
//!
//! Three ways in. The agent files one with `dray ask`. The harness's own
//! question tool (`AskUserQuestion` and its peers) files each question it
//! holds, so one stays open after its card is gone with the child. And a check
//! on the harness's cheapest model reads the agent's last message against the
//! reader's next one, filing a question that went unanswered and closing open
//! ones the reader settled. A second check at each turn's end moves the ones
//! the agent's newest message asks again onto it, and closes the ones it says
//! it decided or withdrew.
//!
//! A question still in the agent's latest message is on screen, so it is kept
//! back from clients (`in_view`) until a turn ends on a newer one.
//!
//! Kept on disk in `<home>/questions.json` rather than in the session log: a
//! transcript is paged from its end, so a question far up is exactly the one a
//! client has not loaded. Dismissing deletes the entry here, which is what
//! makes it final on every device.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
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
    /// Asked in the agent's latest message, so the reader is looking at it and
    /// no client is sent it. False on entries from before this existed, which
    /// were already on the card.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub in_view: bool,
}

/// Whether a client is sent `q`.
fn shown(q: &OpenQuestion) -> bool {
    !q.in_view
}

/// Emitted as `questions_changed` with a session's whole open list, so a client
/// replaces rather than merges. Never logged.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct QuestionsChanged {
    pub session_id: String,
    pub questions: Vec<OpenQuestion>,
    /// Those still in the agent's latest message, which the card leaves out and
    /// the Feed draws. Apart, so an older client goes on seeing the card's alone.
    #[serde(default)]
    pub in_view: Vec<OpenQuestion>,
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
                let its = state.kept.open.iter().filter(|q| q.session_id == session_id).cloned();
                let (questions, in_view) = its.partition(shown);
                QuestionsChanged { session_id, questions, in_view }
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

/// Every open question a client is sent, for its first read.
pub fn all() -> Vec<OpenQuestion> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).kept.open.iter().filter(|q| shown(q)).cloned().collect()
}

/// Every open question still in its agent's latest message, for a client's
/// first read of what [`QuestionsChanged::in_view`] carries after it.
pub fn in_view() -> Vec<OpenQuestion> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).kept.open.iter().filter(|q| q.in_view).cloned().collect()
}

/// One session's open questions, oldest first, those still in view included.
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
    file(session_id, text, source, request_id, None, app)
}

/// [`file_question`], with the message it was asked in where known. A tool's
/// question lives in its card, not a message, so it is never in view; any
/// other is until the end of a turn whose last message is a newer one
/// ([`settle_turn`]).
fn file(
    session_id: &str,
    text: &str,
    source: QuestionSource,
    request_id: Option<String>,
    asked_in: Option<(String, String)>,
    app: &Sink,
) -> OpenQuestion {
    let text = text.trim().to_string();
    edit(app, |open| {
        if let Some(same) = open.iter().find(|q| q.session_id == session_id && same_question(&q.text, &text)) {
            return (same.clone(), vec![]);
        }
        let in_view = source != QuestionSource::Tool;
        let q = OpenQuestion {
            id: uuid::Uuid::now_v7().to_string(),
            session_id: session_id.to_string(),
            text,
            context: asked_in.as_ref().map(|(_, text)| capped(text)),
            event_id: asked_in.map(|(event, _)| event),
            request_id,
            source,
            asked_at: chrono::Utc::now().to_rfc3339(),
            in_view,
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
    CHECKS.lock().unwrap_or_else(|e| e.into_inner()).remove(session_id);
}

/// One check at a time per session, so the turn-end check sees the question
/// the check on the reader's message filed, however long that one took.
static CHECKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);

fn checks(session_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    CHECKS.lock().unwrap_or_else(|e| e.into_inner()).entry(session_id.to_string()).or_default().clone()
}

/// What the agent is told ahead of the reader's words when they reply: the
/// message's id, never its text (#2020). The agent wrote it and usually still
/// has it; where unsure, `dray session message` reads it back by that id.
pub fn quote_for_agent(reply: &ReplyRef) -> Option<String> {
    if let Some(task) = &reply.task_id {
        let need = reply.need.as_deref().map(|n| format!(", which needs: {n}")).unwrap_or_default();
        return Some(format!("[The user is replying about your task \"{}\" (session {task}){need}]", reply.text.trim()));
    }
    // A question's own id where it has one: its text is the question alone,
    // where the message's would be everything around it too.
    let (lead, id) = match (&reply.question_id, &reply.event_id) {
        (Some(q), _) => ("Answering your question", q.as_str()),
        (None, Some(e)) => ("Replying to message", e.as_str()),
        (None, None) => return None,
    };
    Some(format!("[{lead} {id}; `dray session message {id}` prints it]"))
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
        // Even with nothing open: the check on the reader's message may be
        // about to file one, and this waits for it.
        AgentEventPayload::TurnCompleted { .. } => {
            let (session_id, harness, app) = (session_id.to_string(), event.harness, app.clone());
            tokio::spawn(async move {
                if let Err(e) = settle_turn(&session_id, harness, &app).await {
                    eprintln!("[questions] {session_id}: {e:#}");
                }
            });
        }
        _ => {}
    }
}

/// A turn's end: questions filed in it get the message they were asked in, the
/// ones its last message asks again move onto it, and what is left from
/// an earlier message goes on the card. All here and in that order, so a
/// question the agent re-asks never shows for the seconds the check takes.
/// After any check on the reader's message, which may file one.
async fn settle_turn(session_id: &str, harness: Harness, app: &Sink) -> Result<()> {
    let _one = checks(session_id).lock_owned().await;
    if for_session(session_id).is_empty() {
        return Ok(());
    }
    if for_session(session_id).iter().any(|q| q.event_id.is_none()) {
        match last_said(session_id, None).await {
            Some((event_id, text)) => attach_context(session_id, &event_id, &text, app),
            None => out_of_view(session_id, app),
        }
    }
    let Some((newest, text)) = latest_said(session_id).await else { return Ok(()) };
    let reasked = check_reasked(session_id, harness, &newest, &text, app).await;
    off_screen(session_id, &newest, app);
    reasked
}

/// Shows the questions asked before `newest`, the agent's latest message.
fn off_screen(session_id: &str, newest: &str, app: &Sink) {
    edit(app, |open| {
        let mut touched = vec![];
        for q in open.iter_mut() {
            let earlier = q.event_id.as_ref().is_some_and(|e| e != newest);
            if q.session_id == session_id && q.in_view && earlier {
                q.in_view = false;
                touched.push(session_id.to_string());
            }
        }
        ((), touched)
    });
}

/// Gives questions with no message yet the one they were asked in, which is
/// the agent's latest and so keeps them in view.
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

/// A turn that said nothing after the reader's message: questions filed in it
/// are in no message, so nothing on screen shows them.
fn out_of_view(session_id: &str, app: &Sink) {
    edit(app, |open| {
        let mut touched = vec![];
        for q in open.iter_mut().filter(|q| q.session_id == session_id && q.event_id.is_none() && q.in_view) {
            q.in_view = false;
            touched.push(session_id.to_string());
        }
        ((), touched)
    });
}

/// A question the agent's own later message can close by asking it again or
/// replacing it. A tool's question lives in its card, which answers it.
fn reaskable(q: &OpenQuestion) -> bool {
    q.source != QuestionSource::Tool && q.request_id.is_none()
}

/// The agent's newest main-thread message, whoever spoke after it.
async fn latest_said(session_id: &str) -> Option<(String, String)> {
    crate::store::find_newest(session_id, |events| {
        events.iter().rev().find_map(|e| match &e.payload {
            AgentEventPayload::AssistantText { text, .. } if e.subagent.is_none() && !text.trim().is_empty() => {
                Some((e.id.clone(), text.clone()))
            }
            _ => None,
        })
    })
    .await
    .ok()
    .flatten()
}

/// Reads the open questions against the agent's newest message: one it asks
/// again moves onto that message, held back while it is on screen, and one it
/// decided or withdrew itself closes. Moving rather than closing is the point:
/// a bot's "still waiting on X" closed X, and the card lost it (#2022).
/// Skipped, at no cost, where none was asked before it.
async fn check_reasked(session_id: &str, harness: Harness, newest: &str, text: &str, app: &Sink) -> Result<()> {
    let open: Vec<OpenQuestion> = for_session(session_id)
        .into_iter()
        .filter(|q| reaskable(q) && q.event_id.as_ref().is_some_and(|e| e != newest))
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    let started = Instant::now();
    let answer = ask_cheap(harness, &reask_prompt(&open, text), "checking for re-asked questions").await?;
    let v = json(&answer).with_context(|| format!("no verdict in {answer:?}"))?;
    let (asked, settled) = (list(&v, "asked_again"), list(&v, "settled"));
    eprintln!(
        "[questions] {session_id}: asked again {asked:?}, settled {settled:?} on {} in {}ms",
        harness.label(),
        started.elapsed().as_millis()
    );
    let pick = |ns: &[usize]| -> Vec<String> {
        ns.iter().filter_map(|n| n.checked_sub(1).and_then(|i| open.get(i))).map(|q| q.id.clone()).collect()
    };
    let (asked, settled) = (pick(&asked), pick(&settled));
    move_to(session_id, &asked, newest, text, app);
    // Asked again wins over settled: a model naming one question in both is
    // unsure, and keeping a question open is the cheaper mistake.
    let settled: Vec<String> = settled.into_iter().filter(|id| !asked.contains(id)).collect();
    if !settled.is_empty() {
        close_where(session_id, app, |q| settled.contains(&q.id));
    }
    Ok(())
}

/// Points questions at the message that asks them again, which keeps them off
/// the card while that message is on screen.
fn move_to(session_id: &str, ids: &[String], event_id: &str, text: &str, app: &Sink) {
    edit(app, |open| {
        let mut touched = vec![];
        for q in open.iter_mut().filter(|q| q.session_id == session_id && ids.contains(&q.id)) {
            q.event_id = Some(event_id.to_string());
            q.context = Some(capped(text));
            q.in_view = true;
            touched.push(session_id.to_string());
        }
        ((), touched)
    });
}

fn reask_prompt(open: &[OpenQuestion], newest: &str) -> String {
    format!(
        "A coding agent asked its user these questions earlier. The user has not answered them yet. Numbered:\n{}\n\n\
         The agent's newest message:\n<<<\n{}\n>>>\n\n\
         Sort the numbered questions:\n\
         - asked_again: the newest message asks it again or reminds the user of it, in any words \
         (\"What should I work on?\" and \"What's on your mind?\" ask the same thing). It is still waiting on the answer.\n\
         - settled: the newest message says outright that it no longer needs the user's answer: \
         it made the decision itself, or it withdrew the question.\n\
         Leave out every other question, including any the message does not mention. \
         A message about other things leaves them all out. When unsure, leave a question out.\n\n\
         Reply with only this JSON: {{\"asked_again\": [numbers], \"settled\": [numbers]}}",
        numbered(open),
        clip(newest, 3000)
    )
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
    let _one = checks(session_id).lock_owned().await;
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
    let started = Instant::now();
    let answer = ask_cheap(harness, &prompt, "checking for open questions").await?;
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
    // A message whose questions are already open was read when they were
    // filed or moved there; reading it again filed them a second time, merged
    // into one row, since the model ignores "already in the open list".
    let tracked = |(event, _): &(String, String)| open.iter().any(|q| q.event_id.as_ref() == Some(event));
    if let (Some(question), Some(asked_in)) = (verdict.unanswered, last.filter(|l| !tracked(l))) {
        file(session_id, &question, QuestionSource::Detected, None, Some(asked_in), app);
    }
    Ok(())
}

/// One prompt on the harness's cheapest model, answering its text.
async fn ask_cheap(harness: Harness, prompt: &str, what: &str) -> Result<String> {
    if std::env::var("DRAY_DEBUG_QUESTIONS").is_ok_and(|v| v == "log") {
        eprintln!("[questions] {what} prompt:\n{prompt}");
    }
    let mut cmd = crate::title::cheap_command(harness, prompt, SYSTEM).await?;
    if harness == Harness::ClaudeCode {
        cmd.args(["--output-format", "json"]);
    }
    let ran = crate::title::run_cheap(cmd, harness, DEADLINE, what).await?;
    let answer = match harness {
        Harness::ClaudeCode => claude_result(&ran.stdout)?,
        _ => ran.stdout,
    };
    if std::env::var("DRAY_DEBUG_QUESTIONS").is_ok_and(|v| v == "log") {
        eprintln!("[questions] {what} answer: {answer}");
    }
    Ok(answer)
}

fn numbered(open: &[OpenQuestion]) -> String {
    open.iter().enumerate().map(|(i, q)| format!("{}. {}", i + 1, q.text)).collect::<Vec<_>>().join("\n")
}

fn prompt(open: &[OpenQuestion], last: Option<&str>, reply: &str) -> String {
    let open = match open.is_empty() {
        true => "(none)".to_string(),
        false => numbered(open),
    };
    let last = last.map(|t| clip(t, 3000)).unwrap_or_else(|| "(it asked nothing)".into());
    format!(
        "A coding agent is working for its user. Decide two things.\n\n\
         Questions the agent asked earlier that are still open, numbered:\n{open}\n\n\
         The agent's last message:\n<<<\n{last}\n>>>\n\n\
         The user's reply:\n<<<\n{}\n>>>\n\n\
         A reply settles a question when it takes that question up, not only by a yes, a no or one of the offered options: \
         deciding, declining, a counter-proposal or a different choice on the same subject, \
         or a fact that makes the question or its options moot. A reply that does not touch the question's subject leaves it open: \
         a greeting, thanks, a question back, or a request about something else, however much work it asks for. \
         Settling one question settles no other. When unsure, leave it open.\n\n\
         1. Which numbered open questions does the reply settle?\n\
         2. Did the agent's last message ask the user something they must answer or decide before the work can go the right way, which the reply does not settle? Ignore questions the reply settles, questions already in the open list, rhetorical questions, and offers like \"Anything else?\" that need no decision. If so, write that question in the agent's own words, as one sentence ending with \"?\".\n\n\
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
fn json(answer: &str) -> Option<serde_json::Value> {
    let (start, end) = (answer.find('{')?, answer.rfind('}')?);
    serde_json::from_str(answer.get(start..=end)?).ok()
}

fn list(v: &serde_json::Value, key: &str) -> Vec<usize> {
    v[key].as_array().map(|a| a.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect()).unwrap_or_default()
}

fn verdict(answer: &str) -> Option<Verdict> {
    let v = json(answer)?;
    let answered = list(&v, "answered");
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

    fn sent(session: &str) -> Vec<String> {
        all().into_iter().filter(|q| q.session_id == session).map(|q| q.text).collect()
    }

    #[test]
    fn a_question_waits_for_a_turn_ending_on_a_newer_message() {
        let sink = Sink::new(|_, _| {});
        let s = "held-back-session";
        file(s, "Which one?", QuestionSource::Detected, None, Some(("asked".into(), "Which one?".into())), &sink);
        assert!(sent(s).is_empty(), "still on screen");
        off_screen(s, "asked", &sink);
        assert!(sent(s).is_empty(), "still the latest message");
        off_screen(s, "a-later-message", &sink);
        assert_eq!(sent(s), ["Which one?"]);
    }

    #[test]
    fn a_question_in_view_is_sent_apart_from_the_cards() {
        let heard = Arc::new(Mutex::new(vec![]));
        let hears = heard.clone();
        let sink = Sink::new(move |_, payload| hears.lock().unwrap().push(payload.clone()));
        let s = "in-view-session";
        let ours = |list: Vec<OpenQuestion>| list.into_iter().filter(|q| q.session_id == s).count();
        file(s, "Which one?", QuestionSource::Detected, None, Some(("asked".into(), "Which one?".into())), &sink);
        assert_eq!((ours(all()), ours(in_view())), (0, 1));
        off_screen(s, "a-later-message", &sink);
        assert_eq!((ours(all()), ours(in_view())), (1, 0));
        let heard = heard.lock().unwrap();
        let counts = |key: &str| heard.iter().map(|e| e[key].as_array().unwrap().len()).collect::<Vec<_>>();
        assert_eq!((counts("questions"), counts("inView")), (vec![0, 1], vec![1, 0]));
    }

    #[test]
    fn a_filed_question_takes_its_turns_last_message() {
        let sink = Sink::new(|_, _| {});
        let s = "filed-session";
        file_question(s, "Keep the cap?", QuestionSource::Filed, None, &sink);
        attach_context(s, "asked", "Keep the cap?", &sink);
        off_screen(s, "asked", &sink);
        assert!(sent(s).is_empty());
        off_screen(s, "a-later-message", &sink);
        assert_eq!(sent(s), ["Keep the cap?"]);
    }

    #[test]
    fn a_filed_question_in_no_message_shows() {
        let sink = Sink::new(|_, _| {});
        let s = "silent-session";
        file_question(s, "Keep the cap?", QuestionSource::Filed, None, &sink);
        out_of_view(s, &sink);
        assert_eq!(sent(s), ["Keep the cap?"]);
    }

    #[test]
    fn a_tool_question_is_never_held_back() {
        let sink = Sink::new(|_, _| {});
        let s = "tool-session";
        file_question(s, "Pick a colour?", QuestionSource::Tool, Some("r1".into()), &sink);
        assert_eq!(sent(s), ["Pick a colour?"]);
    }

    #[test]
    fn reads_a_reask_verdict() {
        let v = json("Sure: {\"asked_again\": [1, 3], \"settled\": [\"2\"]}").unwrap();
        assert_eq!(list(&v, "asked_again"), [1, 3]);
        assert!(list(&v, "settled").is_empty(), "a number as a string is no number");
    }

    #[test]
    fn a_reasked_question_moves_and_stays_open() {
        let sink = Sink::new(|_, _| {});
        let s = "reasked-session";
        file(s, "Keep the cap?", QuestionSource::Filed, None, Some(("asked".into(), "Keep the cap?".into())), &sink);
        off_screen(s, "a-later-message", &sink);
        assert_eq!(sent(s), ["Keep the cap?"]);
        let id = for_session(s)[0].id.clone();
        move_to(s, &[id], "reminder", "Still waiting on the cap.", &sink);
        assert!(sent(s).is_empty(), "held back while the reminder is on screen");
        assert_eq!(for_session(s).len(), 1, "still open");
        off_screen(s, "after-the-reminder", &sink);
        assert_eq!(sent(s), ["Keep the cap?"]);
    }

    #[test]
    fn same_question_ignores_case_and_punctuation() {
        assert!(same_question("Keep the 10k cap?", "keep the 10k  cap"));
        assert!(!same_question("Keep the cap?", "Drop the cap?"));
    }

    #[test]
    fn a_reply_names_its_message_by_id() {
        let question = ReplyRef {
            event_id: Some("e1".into()),
            text: "Keep it?\nOr drop it?".into(),
            question_id: Some("q1".into()),
            ..Default::default()
        };
        assert_eq!(quote_for_agent(&question).unwrap(), "[Answering your question q1; `dray session message q1` prints it]");
        let message = ReplyRef { event_id: Some("e1".into()), text: "x".repeat(2000), ..Default::default() };
        assert_eq!(quote_for_agent(&message).unwrap(), "[Replying to message e1; `dray session message e1` prints it]");
        let task = ReplyRef { text: "Dark mode".into(), task_id: Some("t1".into()), need: Some("Pick a default".into()), ..Default::default() };
        assert_eq!(quote_for_agent(&task).unwrap(), "[The user is replying about your task \"Dark mode\" (session t1), which needs: Pick a default]");
    }
}
