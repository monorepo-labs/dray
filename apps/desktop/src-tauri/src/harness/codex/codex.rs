//! Codex, spoken over `codex app-server`.
//!
//! One child per session, same shape as [`claude_code`](crate::harness::claude_code),
//! but the child is a JSON-RPC peer rather than a pipe. So `init` does more than
//! spawn: it completes a handshake and opens a thread before there is a session
//! to hand back, and both of those have answers we keep.
//!
//! Rejected alternatives, because they look reasonable from the outside:
//! `codex exec --json` has no approval channel at all — safety is pre-decided by
//! a sandbox flag — so permission cards, questions and the "waiting on you" rail
//! would have nothing to fire on. `codex exec-server` is a subprocess and
//! filesystem backend, not an agent interface. The ACP adapter wraps this same
//! app-server behind a Node process.

use crate::events::{AgentEventPayload, ApprovalPolicy};
use crate::harness::{read_stderr, record_failure, record_unsupported_request, Harness::Codex};
use crate::harness::rpc::AgentLines;
use crate::models::{Effort, Model};
use crate::harness::acp;
use crate::harness::claude_code::permissions::{rpc_request_id, PendingPermissions};
use crate::session::{QueuedMessages, Session, StatusTracker, Transport};
use crate::store::{self, next_seq_by_session_id};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use crate::sink::Sink;
use tokio::{
    process::{Child, ChildStdout},
    sync::Mutex,
};

pub mod commands;
pub mod warm;
pub mod mapper;
pub mod models;
pub mod parser;
pub mod permissions;
pub mod probe;
pub mod rpc;

use permissions::ApprovalKind;
use rpc::{Incoming, RpcClient};

/// What Codex is told this client is.
///
/// Named rather than left blank because app-server records it for the
/// compliance log, and an unnamed client is an unattributable one.
const CLIENT_NAME: &str = "dray";

/// Dray's own rules, appended to Codex's prompt the way `--append-system-prompt`
/// appends them to Claude's. `developerInstructions`, not `baseInstructions`:
/// the second *replaces* the built-in prompt, tool docs and all. Sent on
/// resume as well as start — the rollout does not carry it. Verified live:
/// a codeword placed here comes back when asked for.
pub(super) const DEVELOPER_INSTRUCTIONS: &str = include_str!("developer_instructions.md");

/// The conversation every write is addressed to, and what each write restates.
///
/// Cloneable, and the read loop holds a clone: both halves have to agree about
/// which turn is running, and the reader is what sees a turn the server opened
/// for itself.
#[derive(Clone, Debug)]
pub struct Thread {
    pub client: RpcClient,
    /// Minted by the server, not chosen by us — the one id in this app that
    /// arrives rather than being handed out.
    pub id: String,
    /// Restated on every `turn/start` rather than settled once at
    /// `thread/start`, because neither of the two thread-level calls can carry
    /// all of it. `ThreadStartParams` has no `effort` field at all — it is
    /// accepted and silently dropped, verified against 0.148.0-alpha.21 — and a
    /// resumed thread otherwise runs on whatever its rollout recorded, so a
    /// session whose model or stance changed would go on running the old one
    /// while the index reported the new. `turn/start` overrides "this turn and
    /// subsequent turns", which is the one place that covers both.
    ///
    /// Shared with the read loop's clone, which flushes queued prompts through
    /// the same `start_turn`: a pick moved here reaches the next turn whichever
    /// side opens it. A plain lock, never held across an await.
    pub settings: Arc<std::sync::Mutex<TurnSettings>>,
    /// The turn now running, or `None` between turns.
    ///
    /// `turn/interrupt` takes a turn id *as well as* a thread id — a request
    /// carrying only the thread is refused outright with `missing field
    /// turnId`, verified live — so without this Stop reaches the server as an
    /// error and the turn keeps going.
    pub turn_id: Arc<Mutex<Option<String>>>,
}

impl Thread {
    /// Moves a setting for the next `turn/start`, from whichever clone.
    pub fn update(&self, change: impl FnOnce(&mut TurnSettings)) {
        change(&mut self.settings.lock().expect("turn settings mutex poisoned"));
    }
}

/// What a turn is started with. Every field is an override that also applies to
/// the turns after it, which is why a resume needs no separate copy of them.
#[derive(Clone, Debug)]
pub struct TurnSettings {
    pub model: String,
    pub effort: Option<&'static str>,
    pub approval_policy: &'static str,
    pub sandbox: &'static str,
    /// Which speed the turns run at: `priority` is Codex's own id for the tier
    /// it calls "Fast", `default` is ordinary.
    ///
    /// **Always sent, where `effort` is omitted when unset, and the asymmetry
    /// is the whole care.** A `serviceTier` on `turn/start` sticks to the
    /// thread, so a turn that once asked for `priority` leaves every later turn
    /// on it until something says otherwise — omitting the field is "keep what
    /// you have", not "ordinary speed". Verified live: a thread started on
    /// `priority` reported `default` again only once a turn passed that word
    /// explicitly.
    pub service_tier: &'static str,
    /// The `sandbox` the thread was opened under, and the policy Codex resolved
    /// it to there — the policy carries `writableRoots` and `networkAccess` out
    /// of the reader's `config.toml`, which the bare mode name leaves to Codex.
    opened_sandbox: &'static str,
    opened_policy: Option<Value>,
    /// What `turn/start` sends as `sandboxPolicy`, once the stance has moved.
    ///
    /// `None` until then, and that is the care: a policy restated on every turn
    /// would overwrite whatever the config made of the mode. Once sent it
    /// sticks to the thread (measured on 0.164: a turn after a `readOnly` one
    /// with no override still could not write), so it is kept and resent.
    sandbox_policy: Option<Value>,
    /// Dray's rules, with a bot's own block where the session is a bot's.
    pub(super) developer_instructions: String,
}

/// Codex's id for the faster tier, as `model/list` names it in `serviceTiers`.
///
/// Not `fast`, which is the name of the *speed* in `additionalSpeedTiers`;
/// `thread/start` accepts either and answers `priority` for both, so the tier's
/// own id is what goes on the wire. An id neither of them spells is accepted
/// with **no error at all** and simply runs the turn at ordinary speed, which
/// is why nothing here builds one from a string.
pub(super) const FAST_TIER: &str = "priority";
const STANDARD_TIER: &str = "default";

fn tier(fast: bool) -> &'static str {
    if fast {
        FAST_TIER
    } else {
        STANDARD_TIER
    }
}

/// The turn-level spelling of a `sandbox` mode. camelCase in a `type` field,
/// where the thread-level mode is kebab-case — the same setting, spelled twice.
fn sandbox_policy(sandbox: &str) -> Value {
    let kind = match sandbox {
        "read-only" => "readOnly",
        "danger-full-access" => "dangerFullAccess",
        _ => "workspaceWrite",
    };
    json!({"type": kind})
}

/// What `additionalSpeedTiers` calls the same thing — the *speed*'s name where
/// [`FAST_TIER`] is the *tier*'s id. Both are read when deciding whether a model
/// has one, since either alone would be a guess about which spelling a later
/// Codex keeps.
pub(super) const FAST_SPEED: &str = "fast";

impl TurnSettings {
    pub(super) fn new(
        model: &Model,
        effort: Option<Effort>,
        permission_mode: ApprovalPolicy,
        fast: bool,
    ) -> Self {
        let (approval_policy, sandbox) = approval_for(permission_mode);

        Self {
            model: model.arg.clone(),
            effort: effort.map(Effort::as_arg),
            approval_policy,
            sandbox,
            service_tier: tier(fast),
            opened_sandbox: sandbox,
            opened_policy: None,
            sandbox_policy: None,
            developer_instructions: DEVELOPER_INSTRUCTIONS.to_string(),
        }
    }

    /// Moves the stance, both halves of it. The approval policy rides every
    /// turn already; the sandbox is a policy object on the turn, and going back
    /// to the mode the thread opened under sends the policy Codex resolved for
    /// it rather than a bare one.
    pub fn set_stance(&mut self, mode: ApprovalPolicy) {
        let (approval_policy, sandbox) = approval_for(mode);
        self.approval_policy = approval_policy;
        if sandbox == self.sandbox {
            return;
        }
        self.sandbox = sandbox;
        self.sandbox_policy = Some(match &self.opened_policy {
            Some(policy) if sandbox == self.opened_sandbox => policy.clone(),
            // ponytail: a bare policy for any mode the thread did not open
            // under, so a `config.toml` network grant is not carried onto it.
            _ => sandbox_policy(sandbox),
        });
    }

    pub fn set_model(&mut self, model: &Model) {
        self.model = model.arg.clone();
    }

    /// `None` leaves the field off the turn, which keeps the thread's level.
    pub fn set_effort(&mut self, effort: Option<Effort>) {
        self.effort = effort.map(Effort::as_arg);
    }

    pub fn set_fast(&mut self, fast: bool) {
        self.service_tier = tier(fast);
    }

    /// What `thread/start` and `thread/resume` both restate. No `effort` —
    /// `ThreadStartParams` has no such field, and one sent anyway is accepted
    /// and dropped, so it rides every `turn/start` instead.
    fn thread_params(&self) -> Value {
        json!({
            "model": self.model,
            "approvalPolicy": self.approval_policy,
            "sandbox": self.sandbox,
            // Honoured here, unlike `effort` — `thread/start` answers back the
            // tier it took. Restated on every turn below all the same, since
            // `thread/resume` is the one that drops it: a resume carrying
            // `serviceTier` answered with whatever the thread's last turn had
            // set, not with what was asked for.
            "serviceTier": self.service_tier,
            "developerInstructions": self.developer_instructions,
        })
    }
}

/// Spawns a session's `codex app-server` and opens its thread: a new one, a
/// fork's or a resume.
pub async fn init(
    session_id: &str,
    model: &Model,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: &str,
    session_cwd: &str,
    is_new_session: bool,
    fork_from: Option<&str>,
    app: &Sink,
) -> Result<Session> {
    // Ahead of the spawn, and for one reason: everything between the spawn
    // and the kill-wrapped `open_thread` below has to be infallible, or a `?`
    // returns leaving a child nothing can reach. An unreadable log is a
    // refusal that owes the caller no process.
    let mut settings = TurnSettings::new(model, effort, permission_mode, fast);
    settings.developer_instructions =
        crate::bots::system_prompt(DEVELOPER_INSTRUCTIONS, session_id, session_cwd, crate::session::Harness::Codex).await;
    // Off the log even for a new conversation: one an agent switch starts
    // (#1414) carries on this session's log, and a new session's has none.
    let seq_start = next_seq_by_session_id(session_id).await?;

    let mut spawned = spawn(cwd, session_cwd, session_id, Some(app), seq_start).await?;

    let opened = open_thread(
        &spawned.client,
        session_id,
        &settings,
        session_cwd,
        is_new_session,
        fork_from,
    )
    .await;
    let (thread_id, opened) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            // Everything above is post-spawn, so the child is running and about
            // to be dropped with nobody left to talk to it. Killed rather than
            // dropped: a `Child` is not reaped on drop, so every failed start
            // would leave an app-server alive for the life of the app — and a
            // handshake that timed out is exactly the child least likely to
            // notice its stdin has gone.
            let _ = spawned.child.kill().await;
            return Err(error);
        }
    };

    let launched = Launched { model: model.id.clone(), effort, permission_mode, fast };
    Ok(spawned.into_session(session_id, app, thread_id, &opened, settings, launched))
}

/// A running app-server whose reader waits to be told which session it reads
/// for. That is known at the spawn on a cold start, and only at
/// [`warm::start`] on a spare.
pub(super) struct Spawned {
    pub child: Child,
    pub client: RpcClient,
    ready: tokio::sync::oneshot::Sender<Ready>,
    seq: Arc<AtomicU64>,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
    pending: PendingPermissions,
}

/// What the reader is handed once the thread exists.
struct Ready {
    thread: Thread,
    session_id: String,
    app: Sink,
}

/// What a session was started on, for the [`Session`] it becomes.
pub(super) struct Launched {
    pub model: crate::models::ModelId,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
}

/// Spawns `codex app-server` in `cwd` with `DRAY_SESSION_ID` set to
/// `session_id`, and starts its reader. `app` is `None` for a spare, which
/// has no session to draw into yet.
pub(super) async fn spawn(
    cwd: &str,
    session_cwd: &str,
    session_id: &str,
    app: Option<&Sink>,
    seq_start: u64,
) -> Result<Spawned> {
    let bin = crate::binpath::codex().await;
    let mut command = crate::binpath::command(&bin);

    if let Some(endpoint) = crate::orchestration::child_endpoint() {
        command.env("DRAY_ENDPOINT", endpoint);
    }

    let mut child = command
        .arg("app-server")
        .current_dir(cwd)
        .env("DRAY_SESSION_ID", session_id)
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("couldn't start codex")?;

    let stdin = child.stdin.take().context("failed to take stdin")?;
    let stdout = child.stdout.take().context("failed to take stdout")?;
    let stderr = child.stderr.take().context("failed to take stderr")?;

    let client = RpcClient::new(stdin);

    // The reader has to be running before the handshake: `initialize` is a
    // request, and nothing settles a pending request except a line off stdout.
    // Started with no ingest so the lines arriving during the handshake are
    // routed but drawn as nothing — there is no session to draw them into yet.
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let pending: PendingPermissions = Default::default();

    let reader = ReaderHandles {
        client: client.clone(),
        session_id: session_id.to_string(),
        session_cwd: session_cwd.to_string(),
        pending: pending.clone(),
        app: app.cloned(),
    };

    let seq = Arc::new(AtomicU64::new(seq_start));

    let status: Arc<Mutex<StatusTracker>> = Arc::new(Mutex::new(StatusTracker::default()));
    let queued: QueuedMessages = Arc::new(Mutex::new(Vec::new()));

    tokio::spawn({
        let status = status.clone();
        let queued = queued.clone();
        let seq = seq.clone();
        async move {
            if let Err(error) = read_stdout(stdout, reader, ready_rx, status, queued, seq).await
            {
                eprintln!("Failed to read Codex stdout: {error}");
            }
        }
    });

    tokio::spawn(async move {
        if let Err(error) = read_stderr(Codex, stderr).await {
            eprintln!("Failed to read Codex stderr: {error}");
        }
    });

    Ok(Spawned { child, client, ready: ready_tx, seq, status, queued, pending })
}

impl Spawned {
    /// Sets where the session's log goes on from, for a spare spawned before
    /// it had one.
    pub fn resume_seq_at(&self, seq: u64) {
        self.seq.store(seq, std::sync::atomic::Ordering::Relaxed);
    }

    /// Hands the open thread to the reader as `session_id`'s and answers the
    /// session. `opened` is the server's answer to opening the thread.
    pub fn into_session(
        self,
        session_id: &str,
        app: &Sink,
        thread_id: String,
        opened: &Value,
        mut settings: TurnSettings,
        launched: Launched,
    ) -> Session {
        settings.opened_policy = opened.get("sandbox").cloned();
        let thread = Thread {
            client: self.client,
            id: thread_id,
            settings: Arc::new(std::sync::Mutex::new(settings)),
            turn_id: Arc::new(Mutex::new(None)),
        };

        // The reader can start ingesting now: the thread exists, so every event
        // from here belongs to a session the frontend can draw. It gets a clone
        // rather than a copy of the id, so the turn it sees open is the turn Stop
        // interrupts.
        let _ = self.ready.send(Ready { thread: thread.clone(), session_id: session_id.to_string(), app: app.clone() });

        Session {
            id: session_id.to_string(),
            child: self.child,
            stdin: Transport::Rpc(thread),
            harness: Codex,
            model: launched.model,
            effort: launched.effort,
            permission_mode: launched.permission_mode,
            launch_stance: launched.permission_mode,
            fast: launched.fast,
            seq: self.seq,
            status: self.status,
            pending_permissions: self.pending,
            queued: self.queued,
        }
    }
}

/// Handshakes and opens the thread this session will run on, answering its id
/// and the server's whole answer.
///
/// Split out from `init` for one reason: everything in it happens after the
/// spawn, so its caller has a child to kill on the way out.
async fn open_thread(
    client: &RpcClient,
    session_id: &str,
    settings: &TurnSettings,
    session_cwd: &str,
    is_new_session: bool,
    fork_from: Option<&str>,
) -> Result<(String, Value)> {
    handshake(client).await?;

    // A fork's first send: the index entry exists, so this is not a new
    // session, and the thread it holds is the parent's, recorded at the fork
    // so the parent can be deleted meanwhile.
    if fork_from.is_some() {
        let parent_thread = store::get_session_index_item(session_id)
            .await?
            .and_then(|item| item.thread_id)
            .context("this fork has no Codex thread to fork from")?;
        let (thread, answer) = fork_thread(client, &parent_thread, settings, session_cwd).await?;
        store::set_session_thread_id(session_id, &thread).await?;
        return Ok((thread, answer));
    }

    if is_new_session {
        let (thread, answer) = start_thread(client, settings, session_cwd).await?;
        // Recorded before the first prompt, so a session whose child dies mid
        // turn can still be resumed rather than silently starting over.
        store::set_session_thread_id(session_id, &thread).await?;
        return Ok((thread, answer));
    }

    let recorded = store::get_session_index_item(session_id)
        .await?
        .and_then(|item| item.thread_id)
        // A session created before this harness existed, or one whose
        // `thread/start` never answered. Nothing to resume by.
        .context("this session has no Codex thread to resume")?;

    let answer = resume_thread(client, &recorded, settings).await?;
    Ok((recorded, answer))
}

/// `initialize`, then the `initialized` notification. Every other method on the
/// connection is rejected with "Not initialized" until both have been sent.
pub(super) async fn handshake(client: &RpcClient) -> Result<()> {
    let params = json!({
        "clientInfo": {
            "name": CLIENT_NAME,
            "title": "Dray",
            "version": env!("CARGO_PKG_VERSION"),
        }
    });

    client.request("initialize", params).await?;

    client.notify("initialized", json!({}))
}

/// Opens a fresh thread.
pub(super) async fn start_thread(
    client: &RpcClient,
    settings: &TurnSettings,
    cwd: &str,
) -> Result<(String, Value)> {
    let mut params = settings.thread_params();
    params["cwd"] = json!(cwd);

    let answer = client.request("thread/start", params).await?;

    let id = thread_id_from(&answer).context("thread/start answered with no thread id")?;
    Ok((id, answer))
}

/// Copies a thread into a new one, carried on from here in `cwd`.
///
/// The whole conversation, measured on 0.164: the fork answers the parent's
/// turns and remembers them, it works with the parent loaded in another
/// app-server, and it resumes in a fresh process once its own goes. It carries
/// the parent's own `developerInstructions` — the ones sent here are not read —
/// so a Dray parent's rules come across with it. Its model and effort are the
/// config's rather than the parent's, which is why this restates them.
async fn fork_thread(
    client: &RpcClient,
    parent_thread: &str,
    settings: &TurnSettings,
    cwd: &str,
) -> Result<(String, Value)> {
    let mut params = settings.thread_params();
    params["threadId"] = json!(parent_thread);
    params["cwd"] = json!(cwd);

    let answer = client.request("thread/fork", params).await?;

    let id = thread_id_from(&answer).context("thread/fork answered with no thread id")?;
    Ok((id, answer))
}

/// Picks a thread back up, restating what it should run as.
///
/// The overrides are not decoration: a resume with the thread id alone runs on
/// whatever the rollout recorded, so a session whose model or stance changed
/// between runs — which is every effort or model change, since those respawn
/// the child — would go on running the old one while the index reported the
/// new. Silent, because nothing on the wire disagrees.
async fn resume_thread(
    client: &RpcClient,
    thread_id: &str,
    settings: &TurnSettings,
) -> Result<Value> {
    let mut params = settings.thread_params();
    params["threadId"] = json!(thread_id);

    client.request("thread/resume", params).await
}

fn thread_id_from(answer: &Value) -> Option<String> {
    answer
        .get("thread")?
        .get("id")?
        .as_str()
        .map(str::to_string)
}

/// Dray's stance onto Codex's two settings.
///
/// **Both values are kebab-case on the wire**, which the README gets wrong: it
/// shows `workspaceWrite`, and passing that is refused outright with `unknown
/// variant`. Verified against 0.148.0-alpha.21.
///
/// Codex splits into "when do I ask" and "what may I touch" where Claude has one
/// mode, so this is a widening rather than a rename. Codex's own UI presents
/// three combinations, and Dray's stances land on them:
///
/// - **Ask for approval** — `Manual`. Every command asks.
/// - **Approve for me** — `Auto`. Runs inside the sandbox, asks to leave it.
/// - **Full access** — `BypassPermissions`. No sandbox, no asking.
///
/// `DontAsk` has no Codex label of its own: it is "approve for me" with the
/// asking turned off, still bounded by the same sandbox. `Plan` is the loose
/// fit — Codex has no plan mode, so it becomes read-only-and-ask, which is what
/// plan mode is for — and the composer hides it for Codex rather than offering
/// a stance Codex does not name. It is kept here because a spawned session
/// inherits its parent's stance, so one can still arrive.
fn approval_for(mode: ApprovalPolicy) -> (&'static str, &'static str) {
    match mode {
        ApprovalPolicy::Plan => ("on-request", "read-only"),
        ApprovalPolicy::Manual => ("untrusted", "workspace-write"),
        ApprovalPolicy::Auto => ("on-request", "workspace-write"),
        ApprovalPolicy::DontAsk => ("never", "workspace-write"),
        ApprovalPolicy::BypassPermissions => ("never", "danger-full-access"),
    }
}

/// What the session's turn id becomes on `event`, or `None` to leave it.
///
/// Only the session's own thread moves it. A subagent runs on a thread of its
/// own over the same connection, and its `turn/started` and `turn/completed`
/// land while the main turn is still running: taken as the session's, the
/// first aimed Stop at the subagent's turn and the second cleared the id, so
/// Stop sent nothing and reported success.
fn turn_id_after(event: &parser::CodexEvent, thread_id: &str) -> Option<Option<String>> {
    match event {
        parser::CodexEvent::TurnStarted(turn) if turn.thread_id == thread_id => {
            Some(Some(turn.turn.id.clone()))
        }
        parser::CodexEvent::TurnCompleted(turn) if turn.thread_id == thread_id => Some(None),
        _ => None,
    }
}

/// The handles the read loop needs that are not per-event state.
struct ReaderHandles {
    client: RpcClient,
    /// A spare's placeholder until [`Ready`] names the session.
    session_id: String,
    session_cwd: String,
    /// Shared with the session, which is what answers the cards this raises.
    pending: PendingPermissions,
    /// `None` while a spare waits: nothing is drawn, and a child that dies
    /// then has no session to settle.
    app: Option<Sink>,
}

async fn read_stdout(
    stdout: ChildStdout,
    mut handles: ReaderHandles,
    ready: tokio::sync::oneshot::Receiver<Ready>,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
    seq: Arc<AtomicU64>,
) -> Result<()> {
    let mut lines = AgentLines::new(stdout);
    let mut mapper = mapper::Mapper::new(handles.session_id.clone(), seq.clone());

    // Held until the thread exists. Lines that arrive before it are routed —
    // a response still has to reach the handshake waiting on it — but mapped to
    // nothing, since there is no session for the frontend to draw them into.
    let mut ready = Some(ready);
    let mut transport: Option<Transport> = None;

    // A read error ends the loop like a closed pipe, never with `?`: either way
    // no more of this turn is coming, and the cleanup below has to run.
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(err) => {
                eprintln!("[codex stdout err] {err}");
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }

        if transport.is_none() {
            if let Some(rx) = &mut ready {
                match rx.try_recv() {
                    Ok(Ready { thread, session_id, app }) => {
                        mapper = mapper::Mapper::new(session_id.clone(), seq.clone());
                        handles.session_id = session_id;
                        handles.app = Some(app);
                        transport = Some(Transport::Rpc(thread));
                        ready = None;
                    }
                    // The sender was dropped, so the thread never opened. Stop
                    // checking rather than polling a dead channel every line.
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => ready = None,
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                }
            }
        }

        let incoming = handles.client.accept(&line).await;

        let (method, params) = match incoming {
            // Codex settled a card without the reader, on Stop: it says only
            // this and ends the turn. After an answer it names nothing held.
            Incoming::Notification { method, params } if method == "serverRequest/resolved" => {
                if let (Some(payload), Some(app)) = (acp::withdraw(&handles.client, &handles.pending, &params), &handles.app) {
                    let event = mapper.synthesize(payload);
                    let _ = app.emit("agent_event", &event);
                    crate::questions::note_event(&handles.session_id, &event, app);
                }
                continue;
            }
            Incoming::Notification { method, params } => (method, params),

            // Every server request blocks the turn until it is answered, so
            // silence is not neutral: it stalls the session until Codex's own
            // deadline, exactly as an unanswered `can_use_tool` does.
            Incoming::Request { id, method, params } => {
                answer_request(&handles, &mut mapper, id, &method, params, &line).await;
                continue;
            }

            Incoming::Response { id, matched: false } => {
                let detail = format!("no caller waiting on id {id}");
                record_failure(Codex, &handles.session_id, "stray_response", &detail, &line).await;
                continue;
            }
            Incoming::Response { .. } | Incoming::Foreign => continue,

            Incoming::Malformed => {
                record_failure(Codex, &handles.session_id, "parse", "not a JSON-RPC message", &line).await;
                continue;
            }
        };

        let event = match parser::parse_notification(&method, params) {
            Ok(event) => event,
            Err(err) => {
                record_failure(Codex, &handles.session_id, "map", &err.to_string(), &line).await;
                continue;
            }
        };

        // Parsed only by the catch-all: the method exists and this build has
        // never seen it. Recorded for the same reason Claude's unknown subtypes
        // are — it is a coverage gap, and the catch-all only stops it costing
        // the line.
        if matches!(event, parser::CodexEvent::Unknown) {
            record_failure(Codex, &handles.session_id, "unknown_method", &method, &line).await;
            continue;
        }

        // Built once the thread exists, then reused: it holds a clone of the
        // client and the thread id, and rebuilding it per line would clone both
        // for every delta.
        let (Some(transport), Some(app)) = (transport.as_ref(), handles.app.as_ref()) else {
            continue;
        };

        // Whatever the turn is, Stop has to be able to name it. The server
        // opens turns of its own — a review it starts, a compaction — so the
        // send path cannot be the only thing that records one, and a turn id
        // left standing after its turn ended would have Stop interrupting
        // something already over.
        if let Transport::Rpc(thread) = transport {
            if let Some(next) = turn_id_after(&event, &thread.id) {
                *thread.turn_id.lock().await = next;
            }
        }

        let ingest = crate::session::Ingest {
            session_id: &handles.session_id,
            harness: Codex,
            session_cwd: &handles.session_cwd,
            status: &status,
            queued: &queued,
            flush_seq: &seq,
            flush_transport: transport,
        };

        for agent_event in mapper.map(event) {
            crate::session::ingest(&ingest, agent_event, app).await;
        }
    }

    // The app-server is gone. Nothing below used to run: a request in flight
    // waited out its timeout under the session's lock, the turn it had open
    // never closed, and prompts queued behind it were dropped by the next send.
    handles.client.fail_pending();
    if let Some(Transport::Rpc(thread)) = transport.as_ref() {
        // A Stop pressed now names nothing.
        *thread.turn_id.lock().await = None;
    }
    if let Some(app) = &handles.app {
        crate::session::settle_dead_child(
            &handles.session_id,
            Codex,
            &seq,
            &status,
            &queued,
            "Codex stopped before the turn finished",
            app,
        )
        .await;
    }

    Ok(())
}

/// The input items one prompt travels as.
///
/// Ordinary prose is one `text` item and that is the whole of it. A prompt
/// *opening* with a slash may be a skill, and a skill is its own input item
/// here — Codex expands nothing on the way in, so `/caveman` sent as text is
/// four literal words to the model where Claude Code's CLI would have expanded
/// it. A name the lookup answers nothing for stays text, which is what keeps
/// prose that happens to start with a slash intact.
///
/// A lookup that *failed* refuses the send rather than falling back to text —
/// see [`commands::skill_item`], where the difference is the whole point.
///
/// Split from [`start_turn`] so the caller can run it **before** it records the
/// reader's own message. It is the one part of a send that can fail after
/// asking the child something, and `deliver_prompt` emits, holds and appends
/// the `user_message` before it sends — so a failure past that point leaves a
/// bubble in the transcript with no turn behind it, and a retry draws a second.
pub async fn turn_input(
    thread: &Thread,
    text: &str,
    images: &[crate::attachments::PreparedImage],
) -> Result<Value> {
    let skill = commands::skill_item(&thread.client, text).await?;
    Ok(input_items(skill, text, images))
}

/// The input array, once the skill lookup has answered.
fn input_items(
    skill: Option<Value>,
    text: &str,
    images: &[crate::attachments::PreparedImage],
) -> Value {
    let mut input = match skill {
        None => vec![json!({"type": "text", "text": text})],
        Some(skill) => {
            let rest = commands::without_command(text);
            // A skill with nothing beside it is accepted on its own, verified live.
            if rest.is_empty() {
                vec![skill]
            } else {
                vec![skill, json!({"type": "text", "text": rest})]
            }
        }
    };

    // By path, the archived copy: Codex reads the file itself, so the bytes
    // already in hand are not sent twice. Measured on 0.164 — a solid green
    // PNG named this way came back "Green".
    input.extend(
        images
            .iter()
            .map(|image| json!({"type": "localImage", "path": image.stored_path})),
    );

    Value::Array(input)
}

/// Writes one prompt as a turn.
///
/// Where Claude's send is a line written and forgotten, this is a request whose
/// answer names the turn. The answer is awaited so a refusal — an unsteerable
/// turn, a thread that has gone — reaches the caller as an error instead of a
/// prompt that vanished.
///
/// Takes the input already built by [`turn_input`] rather than the raw text,
/// so everything that can fail *before* the reader's message is recorded has
/// already happened by the time this is called.
pub async fn start_turn(thread: &Thread, input: Value) -> Result<()> {
    let params = turn_params(
        &thread.id,
        &thread.settings.lock().expect("turn settings mutex poisoned"),
        input,
    );

    let answer = thread.client.request("turn/start", params).await?;

    // Recorded here rather than left to `turn/started`: the notification lands
    // a beat later, and a Stop pressed inside that window would find no turn to
    // name. The reader writes the same id over it moments later.
    if let Some(id) = answer
        .get("turn")
        .and_then(|turn| turn.get("id"))
        .and_then(Value::as_str)
    {
        *thread.turn_id.lock().await = Some(id.to_string());
    }

    Ok(())
}

/// Compacts the thread. Codex opens a turn for it (`turn/started`, a
/// `contextCompaction` item, `turn/completed`), so it closes like any other.
pub async fn compact(thread: &Thread) -> Result<()> {
    thread.client.request("thread/compact/start", json!({"threadId": thread.id})).await?;
    Ok(())
}

/// `turn/start`'s params: the prompt, and every setting restated, since each
/// is an override that also sticks to the turns after it. That stickiness is
/// what lets a control change ride the next turn instead of a respawn.
fn turn_params(thread_id: &str, settings: &TurnSettings, input: Value) -> Value {
    let mut params = json!({
        "threadId": thread_id,
        "input": input,
        "model": settings.model,
        "approvalPolicy": settings.approval_policy,
        "serviceTier": settings.service_tier,
    });

    // Absent means "whatever the model defaults to", which is not the same as
    // any level, so it is left out rather than sent as null.
    if let Some(effort) = settings.effort {
        params["effort"] = json!(effort);
    }
    if let Some(policy) = &settings.sandbox_policy {
        params["sandboxPolicy"] = policy.clone();
    }

    params
}

/// Stops the running turn.
///
/// The server acknowledges immediately and the turn ends with its own
/// `turn/completed` carrying `interrupted`, so the reader is what reports it —
/// nothing here waits for the turn to actually stop.
///
/// Names the turn, not just the thread: a request carrying the thread alone is
/// refused outright with `missing field turnId`, so Stop reached the server as
/// an error and the turn ran on. With nothing running there is nothing to name,
/// and that answers success — Stop is pressed on a row whose turn may have just
/// ended, and an error there would report a failure that isn't one.
pub async fn interrupt_turn(thread: &Thread) -> Result<()> {
    let Some(turn_id) = thread.turn_id.lock().await.clone() else {
        return Ok(());
    };

    thread
        .client
        .request(
            "turn/interrupt",
            json!({"threadId": thread.id, "turnId": turn_id}),
        )
        .await?;
    Ok(())
}

/// Turns one approval request into the card that answers it.
///
/// Registered before it is emitted, so a button pressed the instant the card
/// draws finds the entry waiting. The reply is not written here: it goes out
/// from [`Session::respond_permission`](crate::session::Session::respond_permission)
/// when the user picks, and until then Codex is blocked — the same bargain
/// `can_use_tool` makes.
/// Answers one server request: an approval becomes a card, anything else is
/// refused so the turn moves on.
///
/// The card is the answer, and the reply goes out when the user presses a
/// button — so nothing is written here for one. An entry left in the map with
/// no card raised is the one way this hangs, which is why a request that cannot
/// be read is declined rather than dropped.
///
/// Of the ten requests app-server can send (0.174), only these three reach a
/// client set up as Dray is. The rest wait on something Dray never does:
/// `item/tool/requestUserInput` on Plan mode, `item/permissions/requestApproval`
/// on an unreleased feature, `item/tool/call` on `dynamicTools`,
/// `account/chatgptAuthTokens/refresh` on externally managed sign-in,
/// `attestation/generate` on a capability, and `applyPatchApproval` and
/// `execCommandApproval` on the retired v1 API.
async fn answer_request(
    handles: &ReaderHandles,
    mapper: &mut mapper::Mapper,
    id: i64,
    method: &str,
    params: Value,
    line: &str,
) {
    let kind = match method {
        "item/commandExecution/requestApproval" => ApprovalKind::COMMAND,
        "item/fileChange/requestApproval" => ApprovalKind::FILE_CHANGE,
        "mcpServer/elicitation/request" => {
            // Any error answer is read as a decline, so before this every MCP
            // tool call needing approval failed as "user rejected".
            let raised = match permissions::McpToolApproval::read(&params) {
                Some(approval) => raise_mcp_approval(handles, mapper, id, &approval)
                    .await
                    .map_err(|err| err.to_string()),
                None => {
                    let mode = params.get("mode").and_then(Value::as_str).unwrap_or_default();
                    Err(format!("no card for elicitation mode {mode}"))
                }
            };
            if let Err(why) = raised {
                record_unsupported_request(Codex, &handles.session_id, method, &why, line).await;
                let _ = handles.client.respond(id, permissions::elicitation_decline());
            }
            return;
        }
        _ => {
            record_unsupported_request(Codex, &handles.session_id, method, "", line).await;

            // Nothing to put to the user and nothing honest to answer. A
            // protocol error leaves the server to decide what to do about a
            // request this build cannot serve, which beats a made-up success.
            let _ = handles
                .client
                .respond_err(id, -32601, "This client cannot answer that request yet.");
            return;
        }
    };

    if let Err(err) = raise_permission(handles, mapper, id, kind, params).await {
        record_unsupported_request(Codex, &handles.session_id, method, &err.to_string(), line).await;
        let _ = handles.client.respond(id, json!({"decision": "decline"}));
    }
}

/// Draws the card for an MCP tool call Codex wants approved.
async fn raise_mcp_approval(
    handles: &ReaderHandles,
    mapper: &mut mapper::Mapper,
    rpc_id: i64,
    approval: &permissions::McpToolApproval,
) -> Result<()> {
    let app = handles.app.as_ref().context("no session to ask for yet")?;
    let request_id = rpc_request_id();
    let (pending, options) = permissions::pending_for_mcp(approval, rpc_id, &request_id);

    handles
        .pending
        .lock()
        .expect("pending permissions mutex poisoned")
        .insert(request_id.clone(), pending);

    let event = mapper.synthesize(AgentEventPayload::PermissionRequested {
        request_id: request_id.clone(),
        // The request names no tool call, so the card stands for itself.
        tool_use_id: request_id,
        tool_name: approval.tool.clone(),
        display_name: Some(format!("{} · {}", approval.server, approval.tool)),
        title: Some(format!("{} · {}", approval.server, approval.tool)),
        description: Some(approval.message.clone()).filter(|m| !m.is_empty()),
        input: approval.arguments.clone(),
        blocked_path: None,
        decision_reason: None,
        decision_reason_type: None,
        agent_id: None,
        options,
    });

    // Emitted, never logged, as every card is.
    app.emit("agent_event", &event)?;

    Ok(())
}

async fn raise_permission(
    handles: &ReaderHandles,
    mapper: &mut mapper::Mapper,
    rpc_id: i64,
    kind: ApprovalKind,
    params: Value,
) -> Result<()> {
    let app = handles.app.as_ref().context("no session to ask for yet")?;
    let request: parser::ApprovalRequest = serde_json::from_value(params)?;
    let (pending, options) = permissions::pending_for(&request, kind, rpc_id);

    let request_id = rpc_request_id();

    handles
        .pending
        .lock()
        .expect("pending permissions mutex poisoned")
        .insert(request_id.clone(), pending);

    let event = mapper.synthesize(AgentEventPayload::PermissionRequested {
        request_id,
        tool_use_id: request.item_id.clone(),
        tool_name: kind.tool_name.to_string(),
        display_name: Some(kind.display_name.to_string()),
        title: request.command.clone(),
        description: request.reason.clone(),
        // Carried on the card itself rather than left to the tool row: the row
        // may be collapsed inside a finished group, and a card asking about
        // something invisible is a card nobody can answer.
        //
        // Field names are the card's, not Codex's: it reads `command` and
        // `path` off raw input whatever tool carried them. A file-change
        // request names no file — only the root it wants — and that root is the
        // subject of the question, so it goes in the slot the card will draw.
        input: json!({
            "command": request.command,
            "cwd": request.cwd,
            "path": request.grant_root,
        }),
        blocked_path: request.grant_root.clone(),
        decision_reason: request.reason.clone(),
        decision_reason_type: None,
        // Codex names no subagent on an approval, and it has none to name yet.
        agent_id: None,
        options,
    });

    // Emitted, never logged — the request can only be answered by the child
    // that asked, and no child survives a restart, so a persisted card would
    // come back with buttons that cannot work.
    app.emit("agent_event", &event)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both values are kebab-case, and a camelCase one is refused outright —
    /// verified live, against a README that documents the opposite. Getting
    /// this wrong fails the spawn with `unknown variant`, so it is loud, but it
    /// is loud in a place nobody looks until a session will not start.
    #[test]
    fn approval_values_are_kebab_case() {
        for mode in [
            ApprovalPolicy::Plan,
            ApprovalPolicy::Manual,
            ApprovalPolicy::Auto,
            ApprovalPolicy::DontAsk,
            ApprovalPolicy::BypassPermissions,
        ] {
            let (policy, sandbox) = approval_for(mode);
            assert!(
                !policy.chars().any(char::is_uppercase),
                "{policy} must be kebab-case"
            );
            assert!(
                !sandbox.chars().any(char::is_uppercase),
                "{sandbox} must be kebab-case"
            );
        }
    }

    /// The stance the reader picked has to reach the child. `bypassPermissions`
    /// reaching the wire as anything narrower would make a session that was
    /// asked not to stop, stop.
    #[test]
    fn stance_widens_into_both_settings() {
        assert_eq!(approval_for(ApprovalPolicy::Plan), ("on-request", "read-only"));
        assert_eq!(
            approval_for(ApprovalPolicy::BypassPermissions),
            ("never", "danger-full-access")
        );
        assert_eq!(approval_for(ApprovalPolicy::DontAsk).0, "never");
    }

    /// A control change rides the next turn, and the sandbox is the half with
    /// care in it: nothing is sent until the stance moves, since a policy on
    /// every turn would overwrite what `config.toml` made of the mode, and
    /// going back sends the policy Codex resolved when the thread opened.
    #[test]
    fn a_control_change_rides_the_next_turn() {
        let model = crate::models::find_model(&crate::models::ModelId::new("gpt-6.1-sol")).unwrap();
        let mut settings = TurnSettings::new(&model, Some(Effort::High), ApprovalPolicy::Auto, false);
        let opened = json!({"type": "workspaceWrite", "networkAccess": true, "writableRoots": []});
        settings.opened_policy = Some(opened.clone());
        let params = |s: &TurnSettings| turn_params("t", s, json!([]));

        let first = params(&settings);
        assert_eq!(first["model"], "gpt-6.1-sol");
        assert_eq!(first["effort"], "high");
        assert_eq!(first["serviceTier"], STANDARD_TIER);
        assert!(first.get("sandboxPolicy").is_none());

        // Manual shares Auto's sandbox, so only the approval policy moves.
        settings.set_stance(ApprovalPolicy::Manual);
        assert_eq!(params(&settings)["approvalPolicy"], "untrusted");
        assert!(params(&settings).get("sandboxPolicy").is_none());

        settings.set_stance(ApprovalPolicy::BypassPermissions);
        settings.set_model(&crate::models::find_model(&crate::models::ModelId::new("gpt-6-luna")).unwrap());
        settings.set_effort(Some(Effort::Low));
        settings.set_fast(true);
        let moved = params(&settings);
        assert_eq!(moved["approvalPolicy"], "never");
        assert_eq!(moved["sandboxPolicy"], json!({"type": "dangerFullAccess"}));
        assert_eq!(moved["model"], "gpt-6-luna");
        assert_eq!(moved["effort"], "low");
        assert_eq!(moved["serviceTier"], FAST_TIER);

        settings.set_stance(ApprovalPolicy::Auto);
        assert_eq!(params(&settings)["sandboxPolicy"], opened);

        settings.set_stance(ApprovalPolicy::Plan);
        assert_eq!(params(&settings)["sandboxPolicy"], json!({"type": "readOnly"}));
    }

    /// An image rides beside the text or the skill, by its archived path.
    /// Without this, a picture drawn in the transcript never reached Codex.
    #[test]
    fn an_image_rides_beside_the_text_and_the_skill() {
        let image = |path: &str| crate::attachments::PreparedImage {
            stored_path: path.into(),
            mime_type: "image/png".into(),
            data: String::new(),
        };
        let shot = [image("/a/shot.png")];
        let local = json!({"type": "localImage", "path": "/a/shot.png"});
        let skill = json!({"type": "skill", "name": "s", "path": "/s"});

        assert_eq!(
            input_items(None, "look", &shot),
            json!([{"type": "text", "text": "look"}, local])
        );
        assert_eq!(
            input_items(Some(skill.clone()), "/s look", &shot),
            json!([skill, {"type": "text", "text": "look"}, local])
        );
        assert_eq!(input_items(Some(skill.clone()), "/s", &shot), json!([skill, local]));
        assert_eq!(
            input_items(None, "look", &[]),
            json!([{"type": "text", "text": "look"}])
        );
    }

    /// The one field of `thread/start`'s answer everything after is keyed on.
    #[test]
    fn reads_the_thread_id() {
        let answer = json!({"thread": {"id": "01a0497b-87e6-78a3-99a2-15b783b3db75",
                                       "cwd": "/tmp", "turns": []}});
        assert_eq!(
            thread_id_from(&answer).as_deref(),
            Some("01a0497b-87e6-78a3-99a2-15b783b3db75")
        );
        assert_eq!(thread_id_from(&json!({"thread": {}})), None);
    }

    /// The Claude prompt names tools Codex does not have. A copy that still
    /// names them tells the model to reach for something that is not there,
    /// and the skill path it names is Codex's own.
    #[test]
    fn the_developer_instructions_name_nothing_codex_lacks() {
        assert!(!DEVELOPER_INSTRUCTIONS.contains("AskUserQuestion"));
        assert!(!DEVELOPER_INSTRUCTIONS.contains("Agent tool"));
        assert!(DEVELOPER_INSTRUCTIONS.contains("~/.codex/skills/dray"));
        assert!(DEVELOPER_INSTRUCTIONS.contains("dray issue link"));
    }

    /// Dray spawns Codex into `workspace-write`, so a `dray` command hitting the
    /// sandbox is this app's own default path. The instructions have to name the
    /// cure, or the agent reports the user's running app as closed.
    #[test]
    fn the_developer_instructions_name_the_cure_for_a_sandboxed_dray() {
        // Prose, so match on the words rather than on where a line wraps, and on
        // whole clauses rather than a word out of one.
        let prose = DEVELOPER_INSTRUCTIONS
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(prose.contains("permission denied reaching Dray"));
        assert!(prose.contains("Retry that one command with escalated permissions"));
        // The two answers have to stay apart, since telling them apart is the
        // whole of what this paragraph teaches.
        assert!(prose.contains(r#"only "Dray isn't running" says that"#));
    }

    /// Told to report back to its parent, an agent with no definition of the
    /// word reads it as a git parent and goes looking at commits. The prompt
    /// has to say which parent it means; the skill carries the mechanism.
    #[test]
    fn the_developer_instructions_define_a_parent_session() {
        let prose = DEVELOPER_INSTRUCTIONS
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(prose.contains("parent session is the Dray session that spawned this one"));
        assert!(prose.contains("never a git parent"));
        assert!(prose.contains("`parentSessionId`"));
    }

    /// "Review this with codex" names a harness, and an agent reading it as the
    /// vendor's CLI shells out to a second agent nothing in the app can see.
    #[test]
    fn the_developer_instructions_read_an_agent_name_as_a_harness() {
        let prose = DEVELOPER_INSTRUCTIONS
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(prose.contains("`dray session new --harness <name>`"));
        assert!(prose.contains("never the vendor's own CLI or app"));
    }

    /// Replays a real capture through the parser and the mapper.
    ///
    /// The point is not the assertions below so much as the parse itself: these
    /// types are hand-written against a wire format nobody publishes a schema
    /// for, so a field that is `String` where the server sends `null` shows up
    /// here and nowhere else until a session breaks.
    fn replay(capture: &str) -> (Vec<crate::events::AgentEvent>, Vec<String>) {
        let mut mapper =
            mapper::Mapper::new("fixture-session".to_string(), Arc::new(AtomicU64::new(0)));
        let mut events = Vec::new();
        let mut unknown = Vec::new();

        for line in capture.lines().filter(|l| !l.trim().is_empty()) {
            let record: Value = serde_json::from_str(line).expect("fixture line is JSON");
            if record["dir"] != "in" {
                continue;
            }

            let message: Value = serde_json::from_str(record["line"].as_str().unwrap())
                .expect("captured line is JSON");
            // Notifications only: a request or a response carries an id, and
            // neither reaches the parser.
            let (Some(method), None) = (
                message.get("method").and_then(Value::as_str),
                message.get("id"),
            ) else {
                continue;
            };

            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let parsed = parser::parse_notification(method, params)
                .unwrap_or_else(|e| panic!("{method} failed to parse: {e}"));

            if matches!(parsed, parser::CodexEvent::Unknown) {
                unknown.push(method.to_string());
            }
            events.extend(mapper.map(parsed));
        }

        (events, unknown)
    }

    /// Every line in every capture is either acted on or deliberately ignored.
    ///
    /// A method landing in `Unknown` is a gap in this build, and the failure log
    /// only stays a signal while it holds real ones. Add the method to the
    /// ignore list in `parser` with a reason, or map it.
    #[test]
    fn every_captured_method_is_accounted_for() {
        for (name, capture) in FIXTURES {
            let (_, unknown) = replay(capture);
            assert!(
                unknown.is_empty(),
                "{name} carries unhandled methods: {unknown:?}"
            );
        }
    }

    /// The captured approval, built into a card and answered, end to end.
    ///
    /// The capture is the point: this request offered `accept`, an execpolicy
    /// amendment and `cancel` — and no `decline` — so a card built only from
    /// what the server named would have had nothing to refuse with. The reply
    /// shape is pinned here too, since a wrongly shaped one is ignored in
    /// silence and shows up as a turn that never resumes.
    #[test]
    fn the_captured_approval_becomes_a_card_and_an_answer() {
        let request = captured_approval();
        let (pending, options) = permissions::pending_for(&request, ApprovalKind::COMMAND, 0);

        assert!(
            options
                .iter()
                .any(|o| o.behavior == crate::events::PermissionBehavior::Allow),
            "nothing on the card would let the command run"
        );
        let deny = options
            .iter()
            .find(|o| o.behavior == crate::events::PermissionBehavior::Deny)
            .expect("a card with no refusal cannot be answered honestly");

        // What the button sends: the whole result, as `respond` writes it.
        let decision = pending.options[&deny.id].decision.clone().unwrap();
        assert_eq!(decision, json!({"decision": "cancel"}));

        // And the allow carries the server's own word back, not ours.
        let allow = options
            .iter()
            .find(|o| o.kind == crate::events::PermissionOptionKind::Once)
            .unwrap();
        assert_eq!(
            pending.options[&allow.id].decision.as_ref().unwrap(),
            &json!({"decision": "accept"})
        );
    }

    /// The real MCP tool approval off 0.174, built into a card and answered.
    ///
    /// An unannotated tool under the Auto stance, default config: what every
    /// reader with an MCP server meets. The capture answered "for this
    /// session", and Codex ran the tool on it, so that button's result has to
    /// be the one the capture sent.
    #[test]
    fn the_captured_mcp_approval_becomes_a_card_and_an_answer() {
        let (request, sent) = captured_elicitation();
        let approval = permissions::McpToolApproval::read(&request).expect("a tool approval");
        assert_eq!(approval.server, "echo");
        assert_eq!(approval.tool, "echo");
        assert_eq!(approval.message, "Allow the echo MCP server to run tool \"echo\"?");
        assert_eq!(approval.arguments, json!({"message": "hello"}));

        let (pending, options) = permissions::pending_for_mcp(&approval, 0, "req");
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, ["Allow once", "Allow for this session", "Always allow echo", "Deny"]);

        let session = &options[1];
        assert_eq!(pending.options[&session.id].decision.as_ref(), Some(&sent));

        let deny = &options[3];
        assert_eq!(
            pending.options[&deny.id].decision.as_ref().unwrap()["action"],
            "decline"
        );

        // The tool ran, which is what says the answer's shape was right.
        let ran = MCP_TOOL_APPROVAL.lines().any(|line| {
            let record: Value = serde_json::from_str(line).unwrap();
            let message: Value = serde_json::from_str(record["line"].as_str().unwrap()).unwrap();
            let item = &message["params"]["item"];
            message["method"] == "item/completed"
                && item["type"] == "mcpToolCall"
                && item["status"] == "completed"
        });
        assert!(ran, "the capture's tool call never completed");
    }

    /// An MCP server's own form, a sign-in link or a verification is not a tool
    /// approval, and gets no card.
    #[test]
    fn only_a_tool_approval_elicitation_draws_a_card() {
        let (mut request, _) = captured_elicitation();
        request["_meta"]["codex_approval_kind"] = json!("browser_auth");
        assert!(permissions::McpToolApproval::read(&request).is_none());

        let url = json!({"mode": "url", "message": "Sign in", "url": "https://example.com", "elicitationId": "e"});
        assert!(permissions::McpToolApproval::read(&url).is_none());

        let form = json!({"mode": "form", "_meta": null, "message": "Pick one", "requestedSchema": {}});
        assert!(permissions::McpToolApproval::read(&form).is_none());
    }

    /// The elicitation request in the MCP capture, and the result Dray's side
    /// of it sent back.
    fn captured_elicitation() -> (Value, Value) {
        let mut request = None;
        let mut sent = None;
        for line in MCP_TOOL_APPROVAL.lines().filter(|l| !l.trim().is_empty()) {
            let record: Value = serde_json::from_str(line).unwrap();
            let message: Value = serde_json::from_str(record["line"].as_str().unwrap()).unwrap();
            if message["method"] == "mcpServer/elicitation/request" {
                request = Some(message["params"].clone());
            } else if record["dir"] == "out" && message.get("result").is_some() && message["id"] == 0 {
                sent = Some(message["result"].clone());
            }
        }
        (request.expect("the capture holds the request"), sent.expect("and its answer"))
    }

    /// Pulls the one real `requestApproval` out of the capture. A request is not
    /// a notification, so `replay` skips it and this reads it directly.
    fn captured_approval() -> parser::ApprovalRequest {
        for line in COMMAND_APPROVAL.lines().filter(|l| !l.trim().is_empty()) {
            let record: Value = serde_json::from_str(line).unwrap();
            if record["dir"] != "in" {
                continue;
            }
            let message: Value = serde_json::from_str(record["line"].as_str().unwrap()).unwrap();
            if message.get("method").and_then(Value::as_str)
                == Some("item/commandExecution/requestApproval")
            {
                return serde_json::from_value(message["params"].clone())
                    .expect("the captured approval parses");
            }
        }
        panic!("the capture holds no approval request");
    }

    /// Every tool Codex ran in the capture reaches the transcript as a row.
    ///
    /// The regression this pins is a silent one. An item kind we have not typed
    /// lands in `ThreadItem::Other` and maps to nothing — no parse failure, no
    /// row, nothing to notice it by. A real session made 62 tool calls and Dray
    /// drew 34, and the only way that surfaced was reading Codex's own rollout
    /// beside our log. So the assert is on the *set* of tools drawn, and a kind
    /// dropping out of it fails here rather than going quiet in a transcript.
    #[test]
    fn every_captured_tool_kind_draws_a_row() {
        let (events, _) = replay(TOOL_KINDS);

        let drawn: std::collections::HashSet<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                crate::events::AgentEventPayload::ToolCallStarted { name, .. } => {
                    Some(name.as_str())
                }
                _ => None,
            })
            .collect();

        for want in ["shell", "web_search", "view_image", "spawn_agent"] {
            assert!(drawn.contains(want), "{want} drew no row; drew {drawn:?}");
        }

        // `wait` is the exception, and it is *deliberately* nothing: the model
        // blocking on a run whose row and panel entry are already on screen.
        // It carries no prompt and names no receiver, so the row read `wait
        // wait` — the same word twice, about work drawn directly above it.
        assert!(
            !drawn.contains("wait"),
            "the wait call drew a row of its own"
        );
        // The MCP row is named for the tool the server offered, not for a
        // fixed string, so it is checked by its type rather than its name.
        assert!(
            events.iter().any(|e| matches!(
                &e.payload,
                crate::events::AgentEventPayload::ToolCallStarted { tool_type, .. }
                    if *tool_type == crate::events::ToolType::Mcp
            )),
            "the MCP call drew no row"
        );

        // An image the model looked at is the whole answer, so the completed
        // row has to carry it — a "read a file" row with nothing in it is what
        // this looked like before.
        assert!(
            events.iter().any(|e| matches!(
                &e.payload,
                crate::events::AgentEventPayload::ToolCallCompleted { result, .. }
                    if !result.images.is_empty()
            )),
            "the viewed image never reached a row"
        );
    }

    /// A call that drew no row must not be answered either. The result is
    /// keyed by call id, so a stray one closes a row that was never opened —
    /// which in a group header counts as a tool call that is not there.
    #[test]
    fn a_silent_call_is_not_answered() {
        let (events, _) = replay(TOOL_KINDS);

        let opened: std::collections::HashSet<&str> = events
            .iter()
            .filter_map(|e| match &e.payload {
                crate::events::AgentEventPayload::ToolCallStarted { call_id, .. } => {
                    Some(call_id.as_str())
                }
                _ => None,
            })
            .collect();

        for e in &events {
            if let crate::events::AgentEventPayload::ToolCallCompleted { call_id, .. } = &e.payload
            {
                assert!(
                    opened.contains(call_id.as_str()),
                    "{call_id} was answered without ever being asked"
                );
            }
        }
    }

    /// `cwd` rides every `commandExecution` on the wire and is the session's own
    /// directory on nearly all of them, so carrying it gave the most common row
    /// in the transcript an expanded body holding one obvious line of JSON.
    #[test]
    fn a_shell_row_carries_only_its_command() {
        let (events, _) = replay(TOOL_KINDS);

        let inputs: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.payload {
                crate::events::AgentEventPayload::ToolCallStarted { name, input, .. }
                    if name == "shell" =>
                {
                    Some(input)
                }
                _ => None,
            })
            .collect();

        assert!(!inputs.is_empty(), "the capture drew no shell row");
        for input in inputs {
            assert!(input.get("cwd").is_none(), "cwd leaked into a shell row");
            assert!(input.get("command").is_some(), "a shell row lost its command");
        }
    }

    /// `update_plan` is the one tool with no item of its own — the plan
    /// reaches us only as `turn/plan/updated`, so before this the agent went
    /// quiet and then acted on a plan the reader was never shown.
    ///
    /// Each rewrite is its own row. A plan is redrawn several times a turn, and
    /// one row changing underneath a reader scrolling back through it would
    /// describe a decision they never saw taken.
    #[test]
    fn a_rewritten_plan_draws_a_row_each_time() {
        let (events, _) = replay(PLAN_UPDATED);

        let plans: Vec<_> = events
            .iter()
            .filter_map(|e| match &e.payload {
                crate::events::AgentEventPayload::ToolCallStarted { name, input, .. }
                    if name == "update_plan" =>
                {
                    Some(input)
                }
                _ => None,
            })
            .collect();

        assert!(plans.len() >= 2, "the capture rewrote the plan; drew {}", plans.len());
        let steps = plans[0].get("plan").and_then(|p| p.as_array());
        assert!(
            steps.is_some_and(|s| !s.is_empty()),
            "a plan row carried no steps"
        );

        // Every row is answered, or each one shimmers forever waiting on a
        // result that has no line coming to deliver it.
        let done = events
            .iter()
            .filter(|e| {
                matches!(
                    &e.payload,
                    crate::events::AgentEventPayload::ToolCallCompleted { call_id, .. }
                        if call_id.starts_with("plan:")
                )
            })
            .count();
        assert_eq!(done, plans.len(), "a plan row was left open");
    }

    /// The verb has to follow what happened to the file: a patch that creates
    /// one has no previous version to have edited. The path is the row's
    /// tooltip and the diff's key, so the label itself is the filename alone.
    #[test]
    fn an_edit_is_named_for_the_file_and_the_change() {
        use parser::FileChangeEntry;

        let add = vec![FileChangeEntry {
            path: "/a/b/notes.md".to_string(),
            kind: Some(serde_json::json!("add")),
            diff: None,
        }];
        assert_eq!(mapper::edit_tool_name(&add), "create_file");
        assert_eq!(mapper::edit_title(&add), "notes.md");

        let update = vec![FileChangeEntry {
            path: "/a/b/notes.md".to_string(),
            kind: Some(serde_json::json!("update")),
            diff: None,
        }];
        assert_eq!(mapper::edit_tool_name(&update), "apply_patch");

        // No one name describes a multi-file patch, so it counts instead.
        let many = vec![
            FileChangeEntry {
                path: "/a/one.rs".to_string(),
                kind: Some(serde_json::json!("add")),
                diff: None,
            },
            FileChangeEntry {
                path: "/a/two.rs".to_string(),
                kind: Some(serde_json::json!("add")),
                diff: None,
            },
        ];
        assert_eq!(mapper::edit_tool_name(&many), "apply_patch");
        assert_eq!(mapper::edit_title(&many), "2 files");
    }

    /// Codex has no skill item — a skill is an `exec` of the skill's own file —
    /// so the name has to come off the command, and the row must not be titled
    /// with the invocation. Before this it read `Read Skill /bin/zsh -lc "sed
    /// -n '1,240p' /Users/…`, which is the machinery rather than the thing.
    ///
    /// The `.system` case is the one that made it wrong rather than ugly:
    /// Codex's own skills sit a directory deeper than the path suggests, so
    /// taking the first segment named the whole set on every one of them.
    #[test]
    fn a_skill_is_named_for_itself_not_its_invocation() {
        assert_eq!(
            mapper::skill_name(
                "/bin/zsh -lc \"sed -n '1,240p' /Users/dev/.codex/skills/.system/imagegen/SKILL.md\""
            )
            .as_deref(),
            Some("imagegen")
        );
        assert_eq!(
            mapper::skill_name("cat /Users/dev/.claude/skills/caveman-commit/SKILL.md").as_deref(),
            Some("caveman-commit")
        );

        // Fails towards an ordinary shell row: a command that is not a skill
        // must not be relabelled as one.
        assert_eq!(mapper::skill_name("git status").as_deref(), None);
        assert_eq!(mapper::skill_name("ls /tmp/skills/").as_deref(), None);
    }

    /// A Codex subagent is a whole second thread on the same connection, and
    /// telling it from the main conversation is the only thing standing between
    /// its work and the reader's transcript.
    ///
    /// Three separate failures live here, all silent:
    ///
    /// - its `agentMessage` drawn as though the primary agent said it;
    /// - its `turn/completed` marking the **session** finished while the main
    ///   turn is still running;
    /// - its `thread/tokenUsage/updated` reported as the main context ring.
    #[test]
    fn a_subagents_thread_is_filed_under_its_spawn() {
        let (events, _) = replay(TOOL_KINDS);

        // The card sits beside a title and a running orb, so the agent's own
        // identifier is written as prose rather than pasted in.
        assert_eq!(mapper::agent_name(Some("/root/count_to_three")), "Count to three");
        assert_eq!(mapper::agent_name(None), "Agent");

        let spawn = events
            .iter()
            .find_map(|e| match &e.payload {
                crate::events::AgentEventPayload::ToolCallStarted { call_id, name, .. }
                    if name == "spawn_agent" =>
                {
                    Some(call_id.clone())
                }
                _ => None,
            })
            .expect("the spawn drew no row");

        // The subagent's own answer, filed under that call rather than sitting
        // in the transcript.
        let filed: Vec<_> = events
            .iter()
            .filter(|e| e.subagent.as_ref().is_some_and(|s| s.id == spawn))
            .collect();
        assert!(!filed.is_empty(), "nothing was filed under the run");
        assert!(
            filed.iter().any(|e| matches!(
                &e.payload,
                crate::events::AgentEventPayload::AssistantText { text, .. }
                    if text.contains("One, two, three")
            )),
            "the subagent's answer never reached its run"
        );

        // And it is *not* in the main conversation.
        assert!(
            !events.iter().any(|e| e.subagent.is_none()
                && matches!(
                    &e.payload,
                    crate::events::AgentEventPayload::AssistantText { text, .. }
                        if text.contains("One, two, three")
                )),
            "the subagent's answer was drawn as the main agent's"
        );

        // The capture stops while the main turn is still running, so the one
        // `turn/completed` in it belongs to the **subagent** — which is what
        // makes this the sharp version of the test rather than the weak one.
        // Attributed to the main conversation it closes a turn that never
        // ended, settling the session while the agent is still working.
        let closes = events
            .iter()
            .filter(|e| {
                e.subagent.is_none()
                    && matches!(
                        &e.payload,
                        crate::events::AgentEventPayload::TurnCompleted { .. }
                    )
            })
            .count();
        assert_eq!(closes, 0, "a subagent's turn ended the session");

        // Same for its occupancy. The count is exact on purpose: the capture
        // carries six `thread/tokenUsage/updated` on the main thread and one on
        // the subagent's, so a seventh here is the subagent's reading folded
        // into the ring, describing a conversation the reader is not having.
        let usage = events
            .iter()
            .filter(|e| {
                matches!(&e.payload, crate::events::AgentEventPayload::UsageUpdate(_))
            })
            .count();
        assert_eq!(usage, 6, "a subagent's usage reached the main context ring");

        // The run closes, and on the thread rather than on the activity's own
        // id — `completed` carries a synthetic one that never matches.
        assert!(
            events.iter().any(|e| matches!(
                &e.payload,
                crate::events::AgentEventPayload::ToolCallCompleted { call_id, .. }
                    if *call_id == spawn
            )),
            "the run never closed"
        );

        // And the panel is told, under the run's own envelope. The transcript
        // row and the panel entry both read `done` off this one event, and it
        // rides the *main* thread — so an unstamped one matches no run and
        // leaves a finished subagent shimmering for the rest of the session.
        assert!(
            events.iter().any(|e| e.subagent.as_ref().is_some_and(|r| r.id == spawn)
                && matches!(
                    &e.payload,
                    crate::events::AgentEventPayload::SubagentCompleted { status, .. }
                        if status == "completed"
                )),
            "the run never settled"
        );
    }

    /// The capture runs a subagent to completion inside the main turn. Stop
    /// must still name the main turn afterwards, and nothing else in between.
    #[test]
    fn a_subagents_turn_never_moves_the_sessions_turn_id() {
        let mut main: Option<(String, String)> = None;
        let mut tracked: Option<String> = None;
        let mut foreign_turns = 0;

        for line in TOOL_KINDS.lines().filter(|l| !l.trim().is_empty()) {
            let record: Value = serde_json::from_str(line).unwrap();
            if record["dir"] != "in" {
                continue;
            }
            let message: Value = serde_json::from_str(record["line"].as_str().unwrap()).unwrap();
            let (Some(method), None) = (
                message.get("method").and_then(Value::as_str),
                message.get("id"),
            ) else {
                continue;
            };
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let event = parser::parse_notification(method, params).unwrap();

            if let parser::CodexEvent::TurnStarted(turn) | parser::CodexEvent::TurnCompleted(turn) =
                &event
            {
                // The first turn in the capture is the session's own.
                let (thread, id) =
                    main.get_or_insert_with(|| (turn.thread_id.clone(), turn.turn.id.clone()));
                if turn.thread_id != *thread {
                    foreign_turns += 1;
                    let before = tracked.clone();
                    if let Some(next) = turn_id_after(&event, thread) {
                        tracked = next;
                    }
                    assert_eq!(tracked, before, "a subagent's turn moved the id");
                    assert_eq!(tracked.as_deref(), Some(id.as_str()));
                    continue;
                }
            }

            let thread = main.as_ref().map(|(thread, _)| thread.clone());
            if let Some(next) = thread.and_then(|thread| turn_id_after(&event, &thread)) {
                tracked = next;
            }
        }

        assert!(foreign_turns >= 2, "the capture no longer holds a subagent's turn");
        // The capture stops with the main turn still open, which is the state
        // Stop has to be able to name.
        let (_, id) = main.expect("the capture opens a turn");
        assert_eq!(tracked, Some(id));
    }

    /// The smallest complete turn has to produce a turn that opens, text that
    /// commits, and a turn that closes. If the shapes drifted, this is where a
    /// transcript that draws nothing shows up as a test failure.
    #[test]
    fn simple_turn_draws_a_whole_exchange() {
        let (events, _) = replay(SIMPLE_TURN);
        let payloads: Vec<_> = events.iter().map(|e| &e.payload).collect();

        assert!(
            payloads
                .iter()
                .any(|p| matches!(p, crate::events::AgentEventPayload::TurnStarted(_))),
            "no turn opened"
        );
        assert!(
            payloads.iter().any(|p| matches!(
                p,
                crate::events::AgentEventPayload::AssistantText { text, .. } if text == "ok"
            )),
            "the reply never committed"
        );
        assert!(
            payloads
                .iter()
                .any(|p| matches!(p, crate::events::AgentEventPayload::TurnCompleted { .. })),
            "no turn closed"
        );
    }

    /// The capture that settles which token figure is the occupancy. A
    /// three-call turn is the only place `last` and `total` disagree, and
    /// reading `total` would report 47083 of a 258400 window against a real
    /// 15785.
    #[test]
    fn multi_call_turn_reports_the_last_reading() {
        let (events, _) = replay(MULTI_CALL_TURN);

        let closing = events
            .iter()
            .rev()
            .find_map(|e| match &e.payload {
                crate::events::AgentEventPayload::TurnCompleted { usage, .. } => usage.as_ref(),
                _ => None,
            })
            .expect("the turn closed with usage");

        let window = closing
            .context_window
            .as_ref()
            .expect("an occupancy reading");
        assert_eq!(window.used_tokens, 15785);
        assert_eq!(window.max_tokens, 258400);
    }

    /// Codex echoes our prompt back as an item. Drawing it as well as Dray's
    /// own would show every prompt twice, and the echo only exists in a real
    /// capture — no hand-written test would have caught it.
    #[test]
    fn no_capture_mints_a_user_message() {
        for (name, capture) in FIXTURES {
            let (events, _) = replay(capture);
            assert!(
                !events.iter().any(|e| matches!(
                    e.payload,
                    crate::events::AgentEventPayload::UserMessage { .. }
                )),
                "{name} echoed a prompt back into the transcript"
            );
        }
    }

    const SIMPLE_TURN: &str = include_str!("fixtures/simple_turn.jsonl");
    const MULTI_CALL_TURN: &str = include_str!("fixtures/multi_call_turn.jsonl");
    const COMMAND_APPROVAL: &str = include_str!("fixtures/command_approval.jsonl");
    const TOOL_KINDS: &str = include_str!("fixtures/tool_kinds.jsonl");
    const PLAN_UPDATED: &str = include_str!("fixtures/plan_updated.jsonl");
    const SUBAGENT_SLEEP: &str = include_str!("fixtures/subagent_sleep.jsonl");
    const MCP_TOOL_APPROVAL: &str = include_str!("fixtures/mcp_tool_approval.jsonl");

    const FIXTURES: &[(&str, &str)] = &[
        ("mcp_tool_approval", MCP_TOOL_APPROVAL),
        ("simple_turn", SIMPLE_TURN),
        ("multi_call_turn", MULTI_CALL_TURN),
        ("command_approval", COMMAND_APPROVAL),
        ("tool_kinds", TOOL_KINDS),
        ("plan_updated", PLAN_UPDATED),
        ("subagent_sleep", SUBAGENT_SLEEP),
    ];

    /// 0.172: the spawn names the child's model and effort, and `clock.sleep`
    /// has an item of its own. Both drew nothing before.
    #[test]
    fn a_spawn_names_its_model_and_a_sleep_draws() {
        let (events, _) = replay(SUBAGENT_SLEEP);
        let started = |want: &str| {
            events
                .iter()
                .find_map(|e| match &e.payload {
                    crate::events::AgentEventPayload::ToolCallStarted {
                        name, input, title, ..
                    } if name == want => Some((input.clone(), title.clone())),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{want} drew no row"))
        };

        let (spawn, _) = started("spawn_agent");
        assert_eq!(spawn["model"], "gpt-6-luna");
        assert_eq!(spawn["effort"], "low");

        let (_, title) = started("sleep");
        assert_eq!(title.as_deref(), Some("2s"));

        // One close for the main thread; the child's own is dropped.
        let closes = events
            .iter()
            .filter(|e| {
                e.subagent.is_none()
                    && matches!(e.payload, crate::events::AgentEventPayload::TurnCompleted { .. })
            })
            .count();
        assert_eq!(closes, 1);
    }

    /// Drives a real `codex app-server` through this module's own client.
    ///
    /// Ignored because it needs Codex installed and logged in, and it is the
    /// only test here that talks to anything. It costs no model call — the
    /// handshake and `thread/start` are both local — so run it after touching
    /// `rpc` or the handshake, with `--ignored`.
    ///
    /// The fixtures cover the shapes; this covers the conversation, which a
    /// recording cannot: whether our request ids come back, whether the
    /// `initialized` notification is accepted, and whether the values we send
    /// for `sandbox` and `approvalPolicy` are ones this build of Codex takes.
    /// That last one is why this exists — a rejected value fails the spawn and
    /// nothing else, so the first sign of it is a session that will not start.
    /// `serviceTier` is the sharpest case of it: an id Codex does not recognise
    /// is accepted with **no error**, so the only way to know a fast-mode
    /// session is actually fast is to read the tier back off the answer.
    #[tokio::test]
    #[ignore = "needs codex installed and logged in"]
    async fn handshake_against_a_live_server() {
        let mut child = crate::binpath::command(&crate::binpath::codex().await)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("codex should start");

        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let client = RpcClient::new(stdin);

        tokio::spawn({
            let client = client.clone();
            async move {
                let mut lines = AgentLines::new(stdout);
                while let Ok(Some(line)) = lines.next_line().await {
                    client.accept(&line).await;
                }
            }
        });

        handshake(&client).await.expect("handshake should succeed");

        let default = crate::models::default_model_for(Codex).expect("Codex names a default model");
        let model =
            crate::models::find_model(&default).expect("the default Codex model should be listed");
        let settings = TurnSettings::new(&model, None, ApprovalPolicy::Auto, false);

        let (thread_id, _) = start_thread(
            &client,
            &settings,
            std::env::temp_dir().to_str().unwrap(),
        )
        .await
        .expect("thread/start should succeed");

        assert!(!thread_id.is_empty(), "a thread id came back");
        println!("live thread: {thread_id}");

        // Both halves of the fast-mode switch, read back off the server rather
        // than assumed. A wrong or unknown tier is taken silently and runs the
        // turn at ordinary speed, so "no error" proves nothing here.
        for (fast, want) in [(true, FAST_TIER), (false, STANDARD_TIER)] {
            let settings = TurnSettings::new(&model, None, ApprovalPolicy::Auto, fast);
            let mut params = settings.thread_params();
            params["cwd"] = json!(std::env::temp_dir().to_str().unwrap());

            let answer = client
                .request("thread/start", params)
                .await
                .expect("thread/start should succeed");

            assert_eq!(
                answer.get("serviceTier").and_then(Value::as_str),
                Some(want),
                "codex did not take the service tier we sent for fast={fast}"
            );
        }

        // The shape of Stop, checked without paying for a turn. A request
        // carrying the thread alone is refused with `missing field turnId`, so
        // the interrupt that mattered never reached the server at all; naming a
        // turn that does not exist has to fail for *that* reason instead.
        let thread = Thread {
            client: client.clone(),
            id: thread_id,
            settings: Arc::new(std::sync::Mutex::new(settings)),
            turn_id: Arc::new(Mutex::new(Some(
                "00000000-0000-0000-0000-000000000000".to_string(),
            ))),
        };
        let refusal = interrupt_turn(&thread)
            .await
            .expect_err("no such turn exists")
            .to_string();
        assert!(
            !refusal.contains("missing field"),
            "turn/interrupt rejected our params: {refusal}"
        );

        // And with nothing running there is nothing to name, which is not a
        // failure — Stop is pressed on turns that have just ended.
        *thread.turn_id.lock().await = None;
        interrupt_turn(&thread)
            .await
            .expect("an idle thread has nothing to interrupt");

        let _ = child.kill().await;
    }

    /// Stop with a card up: Codex ends the turn and says only that the request
    /// is settled, so the card stood there with buttons that did nothing.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_card_codex_settled_itself_is_taken_down() {
        let id = format!("codex-settled-{}", uuid::Uuid::now_v7());
        let (mut agent, stdout) = crate::harness::scripted::Agent::new(&id);
        let model = crate::models::find_model(&crate::models::ModelId::new("gpt-6.1-sol")).unwrap();
        let client = RpcClient::over(tokio::sync::mpsc::unbounded_channel().0);
        let thread = Thread {
            client: client.clone(),
            id: "t1".into(),
            settings: Arc::new(std::sync::Mutex::new(TurnSettings::new(&model, None, ApprovalPolicy::Auto, false))),
            turn_id: Arc::new(Mutex::new(Some("turn".into()))),
        };
        let pending: PendingPermissions = Default::default();
        let handles = ReaderHandles { client, session_id: id.clone(), session_cwd: "/".into(), pending: pending.clone(), app: None };
        let (ready, rx) = tokio::sync::oneshot::channel();
        let _ = ready.send(Ready { thread, session_id: id, app: agent.sink() });
        let reader = tokio::spawn(read_stdout(stdout, handles, rx, Default::default(), Default::default(), Default::default()));

        agent
            .say(r#"{"id":0,"method":"item/commandExecution/requestApproval","params":{"threadId":"t1","turnId":"turn","itemId":"c1","command":"ls","availableDecisions":["accept","cancel"]}}"#)
            .await;
        let asked = agent.sends("permission_requested", 1).await[0]["requestId"].clone();
        agent.say(r#"{"method":"serverRequest/resolved","params":{"threadId":"t1","requestId":0}}"#).await;

        let decided = &agent.sends("permission_decided", 1).await[0];
        assert_eq!(decided["requestId"], asked);
        assert_eq!(decided["automatic"], true);
        assert!(pending.lock().unwrap().is_empty());
        agent.exit();
        reader.await.unwrap().unwrap();
    }
}
