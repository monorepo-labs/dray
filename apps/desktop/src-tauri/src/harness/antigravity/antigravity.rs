//! Google Antigravity, spoken over `agy acp`.
//!
//! Plain ACP, the protocol OpenCode, fx and grok speak, and the framing is
//! [`rpc`](crate::harness::codex::rpc) as-is. A prompt is a request that blocks
//! for the turn, so the read loop settles the turn on that id's answer. What is
//! agy's own, each measured against 1.5.26:
//!
//! - **agy mints the conversation id**, so it rides the index's `thread_id`,
//!   and `session/resume` in a fresh process finds it with no replay.
//! - **A second `session/prompt` joins the running turn.** agy answers the
//!   first `end_turn` at once and carries on under the second, so a prompt
//!   typed mid-turn is sent straight through — see [`steer`].
//! - **Settings move in place.** `session/set_config_option` takes `model`,
//!   `thought_level` and `mode`. Bypass alone is a spawn flag,
//!   `--dangerously-skip-permissions`, so moving onto it or off it respawns.
//! - **Dray's rules ride `_meta.antigravity.systemPrompt.append`** on
//!   `session/new`, `resume` and `fork`, which agy advertises on `initialize`.
//! - **agy titles its conversations** and says so on the wire
//!   (`session_info_update.title`), which the read loop records.
//! - **A request to the client carries a string id**, read by
//!   [`parser::numeric_request_id`].

pub mod commands;
pub mod mapper;
pub mod models;
pub mod parser;

use crate::attachments::PreparedImage;
use crate::events::{AgentEventPayload, ApprovalPolicy};
use crate::harness::acp::{self, Heard, PermissionChoice};
use crate::harness::claude_code::permissions::{rpc_request_id, PendingPermissions};
use crate::harness::codex::rpc::{Incoming, RpcClient};
use crate::harness::rpc::AgentLines;
use crate::harness::{read_stderr, record_failure, record_unsupported_request, Harness::Antigravity};
use crate::models::{Effort, Model};
use crate::session::{QueuedMessages, Session, StatusTracker, Transport};
use crate::sink::Sink;
use crate::store::{self, next_seq_by_session_id};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::process::Stdio;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::Mutex,
};

/// Dray's rules. Each harness keeps its own copy, since each names the tools
/// its own agent has.
const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

/// The connection every write is addressed to. The read loop holds a clone,
/// since both halves have to agree which prompt is running.
#[derive(Clone, Debug)]
pub struct AgySession {
    pub client: RpcClient,
    /// agy's own conversation id, recorded on the index's `thread_id`.
    pub id: String,
    /// The JSON-RPC id of the `session/prompt` now running, or `None`.
    prompt_id: Arc<std::sync::Mutex<Option<i64>>>,
    /// Prompts a steer took the turn over from. agy answers each `end_turn`
    /// while the turn goes on, so their answers close nothing.
    superseded: Arc<std::sync::Mutex<HashSet<i64>>>,
}

/// Spawns a session's `agy acp`, handshakes it, opens, resumes or forks its
/// conversation and puts it on the reader's pick.
#[allow(clippy::too_many_arguments)]
pub async fn init(
    session_id: &str,
    model: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    cwd: &str,
    session_cwd: &str,
    is_new_session: bool,
    // On a fork's first send. Its index entry already holds the parent's id.
    fork_from: Option<&str>,
    app: &Sink,
) -> Result<Session> {
    // Off the log even for a new conversation: one an agent switch starts, or a
    // retry after a failed start, carries on this session's log.
    let seq_start = next_seq_by_session_id(session_id).await?;
    let open = if is_new_session {
        Open::New
    } else {
        let recorded = store::get_session_index_item(session_id)
            .await?
            .and_then(|item| item.thread_id)
            .context("this session has no Antigravity conversation to resume")?;
        match fork_from {
            Some(_) => Open::Fork(recorded),
            None => Open::Resume(recorded),
        }
    };
    let rules = crate::bots::system_prompt(SYSTEM_PROMPT, session_id, session_cwd, Antigravity).await;

    // The tree exists by now — Dray makes it before the spawn — and agy runs
    // its commands where it was started.
    let dir = if std::path::Path::new(session_cwd).is_dir() { session_cwd } else { cwd };
    let (mut child, client, stdout) = spawn(dir, permission_mode, session_id).await?;
    let reader = Reader::start(AgentLines::new(stdout), &client, session_id, session_cwd, seq_start, app);

    let opened = open_session(&client, Some(session_id), session_cwd, open, &rules, model, effort, permission_mode).await;
    let (id, effort) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            kill_tree(&mut child).await;
            return Err(error);
        }
    };
    let session = AgySession {
        client,
        id,
        prompt_id: Default::default(),
        superseded: Default::default(),
    };
    let _ = reader.ready.send(session.clone());
    Ok(Session {
        id: session_id.to_string(),
        child,
        stdin: Transport::Antigravity(session),
        harness: Antigravity,
        model: model.map(|m| m.id.clone()).unwrap_or_default(),
        effort,
        permission_mode,
        launch_stance: permission_mode,
        fast: false,
        seq: reader.seq,
        status: reader.status,
        pending_permissions: reader.pending,
        queued: reader.queued,
    })
}

/// Spawns `agy acp` in `dir`, Bypass's flag on where the stance is Bypass.
async fn spawn(dir: &str, permission_mode: ApprovalPolicy, dray_id: &str) -> Result<(Child, RpcClient, ChildStdout)> {
    let bin = crate::binpath::agy().await;
    let mut command = Command::new(&bin);
    if let Some(endpoint) = crate::orchestration::child_endpoint() {
        command.env("DRAY_ENDPOINT", endpoint);
    }
    command.arg("acp");
    if permission_mode == ApprovalPolicy::BypassPermissions {
        command.arg("--dangerously-skip-permissions");
    }
    let mut child = command
        .current_dir(dir)
        .env("DRAY_SESSION_ID", dray_id)
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("couldn't start agy")?;

    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
        kill_tree(&mut child).await;
        anyhow::bail!("couldn't take agy's pipes");
    };
    tokio::spawn(async move {
        if let Err(error) = read_stderr(Antigravity, stderr).await {
            eprintln!("Failed to read agy stderr: {error}");
        }
    });
    Ok((child, RpcClient::new(stdin), stdout))
}

/// A session's read loop, running, and the state it shares with the
/// [`Session`] it waits to be handed.
struct Reader {
    ready: tokio::sync::oneshot::Sender<AgySession>,
    pending: PendingPermissions,
    seq: Arc<AtomicU64>,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
}

impl Reader {
    /// Starts reading `lines` as `session_id`'s. Nothing is drawn until the
    /// session is sent on `ready`.
    fn start(
        lines: AgentLines,
        client: &RpcClient,
        session_id: &str,
        session_cwd: &str,
        seq_start: u64,
        app: &Sink,
    ) -> Reader {
        let (ready, ready_rx) = tokio::sync::oneshot::channel();
        let reader = Reader {
            ready,
            pending: Default::default(),
            seq: Arc::new(AtomicU64::new(seq_start)),
            status: Arc::new(Mutex::new(StatusTracker::default())),
            queued: Arc::new(Mutex::new(Vec::new())),
        };
        let handles = ReaderHandles {
            client: client.clone(),
            session_id: session_id.to_string(),
            session_cwd: session_cwd.to_string(),
            pending: reader.pending.clone(),
            app: app.clone(),
            status: reader.status.clone(),
            queued: reader.queued.clone(),
            seq: reader.seq.clone(),
        };
        tokio::spawn(async move {
            if let Err(error) = read_stdout(lines, handles, ready_rx).await {
                eprintln!("Failed to read agy stdout: {error}");
            }
        });
        reader
    }
}

/// How a spawn reaches its conversation.
enum Open {
    New,
    Resume(String),
    /// A fork's first send: the parent's id, copied onto the fork's entry.
    Fork(String),
}

/// `initialize`, then `session/new`, `resume` or `fork` carrying Dray's rules,
/// then the reader's model, level and stance. A new or forked conversation's
/// id is recorded on `record`'s index entry before anything is prompted.
#[allow(clippy::too_many_arguments)]
async fn open_session(
    client: &RpcClient,
    record: Option<&str>,
    session_cwd: &str,
    open: Open,
    rules: &str,
    model: Option<&Model>,
    effort: Option<Effort>,
    mode: ApprovalPolicy,
) -> Result<(String, Option<Effort>)> {
    client
        .request(
            "initialize",
            json!({
                "protocolVersion": 1,
                // No `fs` and no `terminal`: agy reads, writes and runs
                // commands through its own tools.
                "clientCapabilities": {},
                "clientInfo": {"name": "dray", "title": "Dray", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
        .await?;

    // MCP is agy's own config; Dray hands over nothing.
    let meta = json!({"antigravity": {"systemPrompt": {"append": rules}}});
    let params = |id: Option<&str>| {
        let mut params = json!({"cwd": session_cwd, "mcpServers": [], "_meta": meta});
        if let Some(id) = id {
            params["sessionId"] = json!(id);
        }
        params
    };
    let (id, mut config, minted) = match open {
        Open::Resume(id) => {
            let answer = client
                .request("session/resume", params(Some(&id)))
                .await
                .with_context(|| format!("couldn't resume Antigravity conversation {id}"))?;
            (id, answer, false)
        }
        Open::Fork(parent) => {
            let answer = client
                .request("session/fork", params(Some(&parent)))
                .await
                .with_context(|| format!("couldn't fork Antigravity conversation {parent}"))?;
            (minted_id(&answer, "session/fork")?, answer, true)
        }
        Open::New => {
            let answer = client.request("session/new", params(None)).await?;
            (minted_id(&answer, "session/new")?, answer, true)
        }
    };
    if minted {
        if let Some(session_id) = record {
            store::set_session_thread_id(session_id, &id).await?;
        }
    }

    if let Some(model) = model {
        if current(&config, "model") != Some(model.arg.as_str()) {
            config = set_config(client, &id, "model", &model.arg).await?;
        }
    }
    // After the model, since a ladder is per model.
    let effort = effort.filter(|level| offers(&config, LEVEL, level.as_arg()));
    if let Some(level) = effort {
        if current(&config, LEVEL) != Some(level.as_arg()) {
            set_config(client, &id, LEVEL, level.as_arg()).await?;
        }
    }
    let wanted = mode_offered(&config, stance_mode(mode));
    if current(&config, "mode") != Some(wanted) {
        set_config(client, &id, "mode", wanted).await?;
    }
    Ok((id, effort))
}

fn minted_id(answer: &Value, method: &str) -> Result<String> {
    answer
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .with_context(|| format!("{method} answered with no session id"))
}

/// agy's name for the effort option.
const LEVEL: &str = "thought_level";

/// The agy mode a stance runs in. Manual is agy's `default`, which asks before
/// commands and lets edits inside the workspace through; Bypass is Auto under
/// `--dangerously-skip-permissions`, which answers every ask itself.
fn stance_mode(mode: ApprovalPolicy) -> &'static str {
    match mode {
        ApprovalPolicy::Plan => "plan",
        ApprovalPolicy::Manual => "default",
        ApprovalPolicy::Auto | ApprovalPolicy::DontAsk | ApprovalPolicy::BypassPermissions => "auto",
    }
}

/// `wanted`, or `accept-edits` where agy offers no `auto`: 1.6 lists Auto only
/// where its OS terminal sandbox runs, and refuses it elsewhere with "Auto mode
/// is not available", which failed every Auto session's open.
fn mode_offered<'a>(config: &Value, wanted: &'a str) -> &'a str {
    if wanted == "auto" && options(config).is_some() && !offers(config, "mode", "auto") && offers(config, "mode", ACCEPT_EDITS) {
        return ACCEPT_EDITS;
    }
    wanted
}

const ACCEPT_EDITS: &str = "accept-edits";

/// The `currentValue` of one config option in a reply that lists them.
fn current<'a>(reply: &'a Value, option: &str) -> Option<&'a str> {
    options(reply)?.iter().find(|o| o["id"] == option)?.get("currentValue")?.as_str()
}

/// Whether one config option offers `value`.
fn offers(reply: &Value, option: &str, value: &str) -> bool {
    options(reply)
        .and_then(|opts| opts.iter().find(|o| o["id"] == option))
        .and_then(|o| o.get("options")?.as_array())
        .is_some_and(|values| values.iter().any(|v| v["value"] == value))
}

fn options(reply: &Value) -> Option<&Vec<Value>> {
    reply.get("configOptions")?.as_array()
}

/// `session/set_config_option`, which answers the session's whole option list.
async fn set_config(client: &RpcClient, id: &str, option: &str, value: &str) -> Result<Value> {
    client
        .request("session/set_config_option", json!({"sessionId": id, "configId": option, "value": value}))
        .await
}

/// Moves a live session onto another model, and answers the level it runs at
/// after: the reader's, sent again where the new model offers it.
pub async fn set_model(session: &AgySession, model: &Model, effort: Option<Effort>) -> Result<Option<Effort>> {
    let config = set_config(&session.client, &session.id, "model", &model.arg).await?;
    let effort = effort.filter(|level| offers(&config, LEVEL, level.as_arg()));
    if let Some(level) = effort {
        set_config(&session.client, &session.id, LEVEL, level.as_arg()).await?;
    }
    Ok(effort)
}

/// Moves a live session onto another thinking level.
pub async fn set_effort(session: &AgySession, effort: Effort) -> Result<()> {
    set_config(&session.client, &session.id, LEVEL, effort.as_arg()).await?;
    Ok(())
}

/// Moves a live session onto another stance, Bypass aside: see
/// [`stance_mode`].
pub async fn set_permission_mode(session: &AgySession, mode: ApprovalPolicy) -> Result<()> {
    let wanted = stance_mode(mode);
    if let Err(error) = set_config(&session.client, &session.id, "mode", wanted).await {
        // See [`mode_offered`]: no option list to read here, so the refusal is.
        if wanted != "auto" {
            return Err(error);
        }
        set_config(&session.client, &session.id, "mode", ACCEPT_EDITS).await?;
    }
    Ok(())
}

/// A conversation agy lists: its id and the folder it ran in.
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: String,
    pub cwd: String,
}

/// Pages of `session/list` read at most: the newest 20 per project lie well
/// inside them.
const LIST_PAGES: usize = 10;

/// Every conversation agy lists on this machine, every folder's, newest first.
/// Asked of a throwaway `agy acp`, since the folder a conversation ran in is
/// kept only in agy's own database. Fails where agy is signed out.
pub async fn list_conversations() -> Result<Vec<Listed>> {
    let bin = crate::binpath::agy().await;
    let dir = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
    let mut command = Command::new(&bin);
    command
        .arg("acp")
        .current_dir(&dir)
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::keyring::keep_quiet(&mut command).await;
    let mut child = command.spawn().context("couldn't start agy")?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        kill_tree(&mut child).await;
        anyhow::bail!("couldn't take agy's pipes");
    };
    let client = RpcClient::new(stdin);
    let reader = {
        let client = client.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Nothing is prompted, so nothing should ask; refuse anything
                // that does rather than leave it waiting.
                let line = parser::numeric_request_id(&line).unwrap_or(line);
                if let Incoming::Request { id, .. } = client.accept(&line).await {
                    let _ = client.respond_err(id, -32601, "not supported");
                }
            }
            client.fail_pending();
        })
    };
    let listed = list_pages(&client).await;
    client.close();
    kill_tree(&mut child).await;
    reader.abort();
    listed
}

async fn list_pages(client: &RpcClient) -> Result<Vec<Listed>> {
    client.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}})).await?;
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..LIST_PAGES {
        let mut params = json!({});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page = client.request("session/list", params).await.context("agy couldn't list its conversations")?;
        out.extend(listed(&page));
        cursor = page.get("nextCursor").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}

/// The conversations in one `session/list` answer.
fn listed(page: &Value) -> Vec<Listed> {
    page.get("sessions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = s.get("sessionId")?.as_str()?.to_string();
            let cwd = s.get("cwd")?.as_str().filter(|c| !c.is_empty())?.to_string();
            Some(Listed { id, cwd })
        })
        .collect()
}

/// Opens a turn with one prompt. Sent with no waiter: the answer is the turn's
/// end, and the read loop settles it on the id kept here.
pub async fn start_turn(session: &AgySession, text: &str, images: &[PreparedImage]) -> Result<()> {
    // Held across the send: an answer can land before this returns, and the
    // reader takes this same lock.
    let mut running = session.prompt_id.lock().expect("agy prompt id poisoned");
    let id = session
        .client
        .request_detached("session/prompt", json!({"sessionId": session.id, "prompt": prompt_blocks(text, images)}))?;
    *running = Some(id);
    Ok(())
}

/// Hands a prompt to the running turn: a second `session/prompt`, which agy
/// takes into the work under way, answering the first `end_turn` at once. That
/// answer is marked superseded so it closes nothing; the new prompt's closes
/// the turn. Where the first had already answered, this simply opens the next.
pub async fn steer(session: &AgySession, text: &str, images: &[PreparedImage]) -> Result<()> {
    let mut running = session.prompt_id.lock().expect("agy prompt id poisoned");
    let id = session
        .client
        .request_detached("session/prompt", json!({"sessionId": session.id, "prompt": prompt_blocks(text, images)}))?;
    if let Some(old) = running.replace(id) {
        session.superseded.lock().expect("agy superseded poisoned").insert(old);
    }
    Ok(())
}

fn prompt_blocks(text: &str, images: &[PreparedImage]) -> Vec<Value> {
    let mut prompt = vec![json!({"type": "text", "text": text})];
    prompt.extend(
        images
            .iter()
            .map(|image| json!({"type": "image", "mimeType": image.mime_type, "data": image.data})),
    );
    prompt
}

/// Stops the running turn. agy fails the running tool and answers the prompt
/// `cancelled`.
pub fn cancel(session: &AgySession) -> Result<()> {
    session.client.notify("session/cancel", json!({"sessionId": session.id}))
}

/// Kills the child and everything under it — the commands agy runs and its
/// language server.
pub async fn kill_tree(child: &mut Child) {
    if let Some(root) = child.id() {
        crate::local_servers::kill_descendants(root).await;
    }
    let _ = child.kill().await;
}

struct ReaderHandles {
    client: RpcClient,
    session_id: String,
    session_cwd: String,
    pending: PendingPermissions,
    app: Sink,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
    seq: Arc<AtomicU64>,
}

impl ReaderHandles {
    fn ingest<'a>(&'a self, transport: &'a Transport) -> crate::session::Ingest<'a> {
        crate::session::Ingest {
            session_id: &self.session_id,
            harness: Antigravity,
            session_cwd: &self.session_cwd,
            status: &self.status,
            queued: &self.queued,
            flush_seq: &self.seq,
            flush_transport: transport,
        }
    }
}

async fn read_stdout(
    mut lines: AgentLines,
    handles: ReaderHandles,
    ready: tokio::sync::oneshot::Receiver<AgySession>,
) -> Result<()> {
    let mut mapper = mapper::Mapper::new(handles.session_id.clone(), handles.seq.clone());
    let mut ready = Some(ready);
    let mut transport: Option<Transport> = None;

    loop {
        let promptless = || match &transport {
            Some(Transport::Antigravity(session)) => {
                mapper.between_steps()
                    && session.prompt_id.lock().expect("agy prompt id poisoned").is_none()
                    && handles.pending.lock().expect("pending permissions mutex poisoned").is_empty()
            }
            _ => false,
        };
        let line = match acp::hear(&mut lines, "agy", promptless()).await {
            Heard::Line(line) => line,
            Heard::Ended => break,
            // A steer handed it a prompt while it was quiet.
            Heard::Quiet if !promptless() => continue,
            Heard::Quiet => {
                let done = parser::AgyEvent::PromptDone(Box::new(parser::PromptResponse {
                    stop_reason: "end_turn".into(),
                    ..Default::default()
                }));
                if let Some(transport) = transport.as_ref() {
                    let ingest = handles.ingest(transport);
                    for agent_event in mapper.map(done) {
                        crate::session::ingest(&ingest, agent_event, &handles.app).await;
                    }
                }
                continue;
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        let line = parser::numeric_request_id(&line).unwrap_or(line);

        if transport.is_none() {
            if let Some(rx) = &mut ready {
                match rx.try_recv() {
                    Ok(session) => {
                        transport = Some(Transport::Antigravity(session));
                        ready = None;
                    }
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => ready = None,
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                }
            }
        }
        let session = match &transport {
            Some(Transport::Antigravity(session)) => Some(session),
            _ => None,
        };

        // The prompt's own answer, read ahead of the demux: nothing waits on
        // it, so `accept` would file it as stray.
        let event = match session.and_then(|s| prompt_answer(s, &line)) {
            Some(Answer::Turn(done)) => done,
            Some(Answer::Superseded) => continue,
            None => match handles.client.accept(&line).await {
                Incoming::Notification { method, params } => match parser::parse_notification(&method, params) {
                    Ok(note) => {
                        let ours = session.is_some_and(|s| note.session_id == s.id);
                        match note.update {
                            // Per folder, and kept whichever session published.
                            parser::AgyUpdate::AvailableCommandsUpdate { available_commands } => {
                                commands::remember(&handles.session_cwd, available_commands);
                                continue;
                            }
                            _ if !ours => continue,
                            parser::AgyUpdate::SessionInfoUpdate { title: Some(title) } => {
                                note_title(&handles, &title).await;
                                continue;
                            }
                            parser::AgyUpdate::Unknown => {
                                let kind = serde_json::from_str::<Value>(&line)
                                    .ok()
                                    .and_then(|v| v.pointer("/params/update/sessionUpdate")?.as_str().map(str::to_string))
                                    .unwrap_or_default();
                                record_failure(Antigravity, &handles.session_id, "unknown_subtype", &kind, &line).await;
                                continue;
                            }
                            update => parser::AgyEvent::Update(update),
                        }
                    }
                    Err(parser::ParseOutcome::Unknown) => {
                        record_failure(Antigravity, &handles.session_id, "unknown_method", &method, &line).await;
                        continue;
                    }
                    Err(parser::ParseOutcome::Malformed(err)) => {
                        record_failure(Antigravity, &handles.session_id, "map", &err.to_string(), &line).await;
                        continue;
                    }
                },

                // Every request blocks the turn until it is answered.
                Incoming::Request { id, method, params } => {
                    answer_request(&handles, &mapper, id, &method, params, &line).await;
                    continue;
                }
                Incoming::Response { id, matched: false } => {
                    let detail = format!("no caller waiting on id {id}");
                    record_failure(Antigravity, &handles.session_id, "stray_response", &detail, &line).await;
                    continue;
                }
                Incoming::Response { .. } | Incoming::Foreign => continue,
                Incoming::Malformed => {
                    record_failure(Antigravity, &handles.session_id, "parse", "not a JSON-RPC message", &line).await;
                    continue;
                }
            },
        };

        let Some(transport) = transport.as_ref() else {
            continue;
        };
        let ingest = handles.ingest(transport);
        for agent_event in mapper.map(event) {
            crate::session::ingest(&ingest, agent_event, &handles.app).await;
        }
    }

    handles.client.fail_pending();

    // A prompt still in flight will never be answered, so its turn is closed
    // as a failure — after the queue is stranded, so the closing turn's flush
    // hands the dead child nothing.
    if let Some(transport @ Transport::Antigravity(session)) = transport.as_ref() {
        let outstanding = session.prompt_id.lock().expect("agy prompt id poisoned").take().is_some();
        crate::session::strand_queue_on_exit(&handles.session_id, Antigravity, &handles.queued, &handles.seq, &handles.app)
            .await;
        if outstanding {
            let ingest = handles.ingest(transport);
            let failed = parser::AgyEvent::PromptFailed {
                message: "Antigravity exited before finishing this turn.".to_string(),
            };
            for agent_event in mapper.map(failed) {
                crate::session::ingest(&ingest, agent_event, &handles.app).await;
            }
        }
    }

    crate::session::settle_dead_child(
        &handles.session_id,
        Antigravity,
        &handles.seq,
        &handles.status,
        &handles.queued,
        "Antigravity stopped before the turn finished",
        &handles.app,
    )
    .await;
    Ok(())
}

/// Records agy's title for this conversation and tells the sidebar. A name the
/// reader typed wins over it in the store.
async fn note_title(handles: &ReaderHandles, title: &str) {
    let title = title.trim();
    if title.is_empty() {
        return;
    }
    match store::set_session_title(&handles.session_id, title).await {
        Ok(Some(_)) => {
            let payload = json!({"sessionId": handles.session_id, "title": title, "titleLocked": false});
            if let Err(err) = handles.app.emit("session_title", payload) {
                eprintln!("[agy title emit err] {err}");
            }
        }
        Ok(None) => {}
        Err(err) => eprintln!("[agy title write err] {err}"),
    }
}

enum Answer {
    Turn(parser::AgyEvent),
    /// A prompt a steer took over from: its answer closes nothing.
    Superseded,
}

/// The running prompt's answer, where `line` is it. Clears the id, so a Stop
/// pressed after the answer names nothing.
fn prompt_answer(session: &AgySession, line: &str) -> Option<Answer> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("method").is_some() {
        return None;
    }
    let id = value.get("id").and_then(Value::as_i64)?;
    if session.superseded.lock().expect("agy superseded poisoned").remove(&id) {
        return Some(Answer::Superseded);
    }
    let mut running = session.prompt_id.lock().expect("agy prompt id poisoned");
    if *running != Some(id) {
        return None;
    }
    *running = None;

    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Antigravity could not run this prompt")
            .to_string();
        return Some(Answer::Turn(parser::AgyEvent::PromptFailed { message }));
    }
    let response = value
        .get("result")
        .cloned()
        .and_then(|r| serde_json::from_value(r).ok())
        .unwrap_or_default();
    Some(Answer::Turn(parser::AgyEvent::PromptDone(Box::new(response))))
}

/// Answers one client-bound request: a permission becomes a card, and anything
/// else is refused so the turn moves on.
async fn answer_request(
    handles: &ReaderHandles,
    mapper: &mapper::Mapper,
    rpc_id: i64,
    method: &str,
    params: Value,
    line: &str,
) {
    match method {
        "session/request_permission" => {
            if let Err(err) = raise_permission(handles, mapper, rpc_id, params) {
                record_unsupported_request(Antigravity, &handles.session_id, method, &err.to_string(), line).await;
                let _ = handles.client.respond(rpc_id, json!({"outcome": {"outcome": "cancelled"}}));
            }
        }
        _ => {
            record_unsupported_request(Antigravity, &handles.session_id, method, "", line).await;
            let _ = handles
                .client
                .respond_err(rpc_id, -32601, "This client cannot answer that request yet.");
        }
    }
}

/// Holds a permission request and draws its card. Registered before it is
/// emitted, so a button pressed the instant the card draws finds it waiting.
fn raise_permission(handles: &ReaderHandles, mapper: &mapper::Mapper, rpc_id: i64, params: Value) -> Result<()> {
    let request: parser::PermissionRequest = serde_json::from_value(params)?;
    let call = &request.tool_call;
    let choices: Vec<PermissionChoice> = request.options.clone();
    let kind = call.kind.unwrap_or_default();
    let name = call.name.clone().unwrap_or_else(|| kind.name().to_string());
    let (pending, options) = acp::pending_for("antigravity", &call.tool_call_id, &name, &choices, rpc_id);

    let input = mapper
        .running_input(&call.tool_call_id)
        .cloned()
        .unwrap_or_else(|| json!({}));
    let path = input.get("file_path").and_then(Value::as_str).map(str::to_string);
    let request_id = rpc_request_id();
    handles
        .pending
        .lock()
        .expect("pending permissions mutex poisoned")
        .insert(request_id.clone(), pending);

    let event = mapper.synthesize(AgentEventPayload::PermissionRequested {
        request_id,
        tool_use_id: call.tool_call_id.clone(),
        tool_name: name,
        display_name: None,
        // agy's own summary of the call (`toolSummary`, "Create notes.txt").
        // Its `title` restates the command the card already draws.
        title: input.get("description").and_then(Value::as_str).map(str::to_string),
        description: None,
        input,
        blocked_path: path,
        decision_reason: None,
        decision_reason_type: None,
        agent_id: None,
        options,
    });
    // Emitted, never logged — only the child that asked can answer.
    handles.app.emit("agent_event", &event)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers(fixture: &str) -> Vec<Value> {
        fixture
            .lines()
            .filter_map(|l| l.strip_prefix("<< "))
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Every stance lands on one of agy's modes; Bypass is Auto, its flag
    /// doing the rest.
    #[test]
    fn every_stance_lands_on_a_mode() {
        assert_eq!(stance_mode(ApprovalPolicy::Plan), "plan");
        assert_eq!(stance_mode(ApprovalPolicy::Manual), "default");
        assert_eq!(stance_mode(ApprovalPolicy::Auto), "auto");
        assert_eq!(stance_mode(ApprovalPolicy::BypassPermissions), "auto");
    }

    /// agy 1.6.1's modes where its terminal sandbox doesn't run: no `auto`, so
    /// Auto runs on `accept-edits`. Where `auto` is listed it stays.
    #[test]
    fn auto_falls_back_where_agy_offers_none() {
        let mode = |values: &[&str]| {
            let options: Vec<Value> = values.iter().map(|v| json!({"value": v})).collect();
            json!({"configOptions": [{"id": "mode", "currentValue": "default", "options": options}]})
        };
        let without = mode(&["default", "accept-edits", "plan"]);
        assert_eq!(mode_offered(&without, "auto"), "accept-edits");
        assert_eq!(mode_offered(&without, "plan"), "plan");
        assert_eq!(mode_offered(&mode(&["default", "auto", "plan"]), "auto"), "auto");
        assert_eq!(mode_offered(&json!({}), "auto"), "auto", "no list to read is no reason to move");
    }

    /// `session/new` lists the model by its base id and the level apart, which
    /// is what `models.rs` folds `agy models` into.
    #[test]
    fn the_config_names_model_and_level_apart() {
        let lines = answers(include_str!("fixtures/live_turn.jsonl"));
        let created = lines.iter().find(|l| l["id"] == 2).and_then(|l| l.get("result")).unwrap();
        assert_eq!(current(created, "model"), Some("gemini-4-hydrogen"));
        assert_eq!(current(created, LEVEL), Some("high"));
        assert!(offers(created, LEVEL, "low"));
        assert!(offers(created, LEVEL, "xhigh"));
        assert!(!offers(created, LEVEL, "max"));
        assert_eq!(current(created, "mode"), Some("default"));
    }

    /// A permission request carries agy's string id, and its options are
    /// agy's own `allow` and `deny`.
    #[test]
    fn a_permission_ask_reads_with_its_options() {
        let line = include_str!("fixtures/permission_allow.jsonl")
            .lines()
            .filter_map(|l| l.strip_prefix("<< "))
            .find(|l| l.contains("session/request_permission"))
            .unwrap();
        let fixed: Value = serde_json::from_str(&parser::numeric_request_id(line).unwrap()).unwrap();
        assert_eq!(fixed["id"], 1);
        let request: parser::PermissionRequest = serde_json::from_value(fixed["params"].clone()).unwrap();
        assert_eq!(request.tool_call.name.as_deref(), Some("run_command"));
        let (_, options) = acp::pending_for("antigravity", &request.tool_call.tool_call_id, "run_command", &request.options, 1);
        assert_eq!(options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Allow", "Deny"]);
    }

    /// A second prompt mid-turn: agy answers the first `end_turn` at once and
    /// the work goes on under the second, whose answer ends the turn.
    #[test]
    fn a_steer_answers_the_first_prompt_at_once() {
        let fixture = include_str!("fixtures/steer.jsonl");
        let order: Vec<&str> = fixture
            .lines()
            .filter(|l| l.contains("\"id\": 6, \"method\": \"session/prompt\"") || l.contains("\"id\":5}") || l.contains("\"id\":6}"))
            .collect();
        assert_eq!(order.len(), 3);
        assert!(order[0].starts_with(">>"), "the second prompt goes out first");
        assert!(order[1].contains("\"id\":5}") && order[1].contains("end_turn"));
        assert!(order[2].contains("\"id\":6}"));
    }

    #[test]
    fn the_rules_name_agys_own_tools() {
        assert!(SYSTEM_PROMPT.contains("You run inside Dray"));
        assert!(SYSTEM_PROMPT.contains("`invoke_subagent` tool"));
    }

    /// Words landing after the prompt was answered, a Stop's stragglers, open a
    /// turn no answer will ever close: it ran until the app restarted, holding
    /// every later prompt in the queue.
    #[cfg(unix)]
    #[tokio::test]
    async fn words_after_the_answer_do_not_run_forever() {
        let id = format!("agy-late-{}", uuid::Uuid::now_v7());
        let (mut agent, stdout) = crate::harness::scripted::Agent::new(&id);
        let client = RpcClient::over(tokio::sync::mpsc::unbounded_channel().0);
        let session = AgySession {
            client: client.clone(),
            id: "s1".into(),
            prompt_id: Arc::new(std::sync::Mutex::new(Some(7))),
            superseded: Default::default(),
        };
        let status: Arc<Mutex<StatusTracker>> = Default::default();
        let (ready, ready_rx) = tokio::sync::oneshot::channel();
        let _ = ready.send(session);
        let handles = ReaderHandles {
            client,
            session_id: id,
            session_cwd: "/".into(),
            pending: Default::default(),
            app: agent.sink(),
            status: status.clone(),
            queued: Default::default(),
            seq: Default::default(),
        };
        let reader = tokio::spawn(read_stdout(AgentLines::new(stdout), handles, ready_rx));

        let words = |text: &str| json!({"method": "session/update", "params": {"sessionId": "s1", "update": {
            "sessionUpdate": "agent_message_chunk", "messageId": text, "content": {"type": "text", "text": text},
        }}}).to_string();
        agent.say(words("working")).await;
        agent.say(r#"{"id":7,"result":{"stopReason":"cancelled"}}"#).await;
        agent.sends("turn_completed", 1).await;
        agent.say(words("late")).await;
        agent.sends("turn_started", 2).await;
        agent.sends("turn_completed", 2).await;
        assert!(!status.lock().await.turn_in_flight());
        assert!(agent.sent("assistant_text").iter().any(|e| e["text"] == "late"));
        agent.exit();
        reader.await.unwrap().unwrap();
    }
}
