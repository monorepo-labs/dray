//! pi, over `pi --mode rpc`.
//!
//! One child per session, speaking LF-delimited JSON in both directions. See
//! `apps/desktop/PI-PLAN.md` for the design, the rejected alternatives and the
//! captured protocol the parser was written against.
//!
//! **`DRAY_PI_TRACE=1` echoes every line read off pi**, tagged by session. A
//! line that reaches the mapper and draws nothing is otherwise invisible: it is
//! not a parse failure, so it is not in `parse_failures.jsonl`, and it is not a
//! mapped event, so it is not in the session log. That gap cost an afternoon
//! once already.
//!
//! **pi holds `~/.pi/agent/auth.json.lock` while it runs.** It is a mkdir lock;
//! a clean exit releases it and a `SIGKILL` leaves it, and the next pi to start
//! waits a stale one out for **~30s** before answering anything. So the cost of
//! killing a pi is paid by the *next* one, which is why nothing here kills one
//! it can ask to leave — see [`shutdown`] and [`PiClient::close`].

pub mod commands;
pub mod warm;
pub mod desk;
pub mod dialog;
pub mod mapper;
pub mod models;
pub mod parser;
pub mod rpc;

use crate::events::{AgentEventPayload, ApprovalPolicy, TurnStatus};
use crate::harness::claude_code::permissions::PendingPermissions;
use crate::harness::start_error::{died as died_at_start, StderrTail};
use crate::harness::{read_stderr_into, record_failure, record_unsupported_request, Harness::Pi};
use crate::harness::rpc::AgentLines;
use crate::models::{Effort, Model, ModelId};
use crate::session::{QueuedMessages, Session, StatusTracker, Transport};
use crate::store::{self, next_seq_by_session_id};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use crate::sink::Sink;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdout},
    sync::Mutex,
};

use rpc::{Dialect, Incoming, PiClient, HANDSHAKE_TIMEOUT};

/// Appended to pi's own system prompt, never replacing it.
///
/// pi's own file, not Claude's shared one: Claude's names `AskUserQuestion` and
/// the Agent tool and pi has neither, which is the same reason Codex needed one
/// of its own. Applied on every spawn, resume included, because a system prompt
/// is per-process and no CLI carries one across a resume.
const APPEND_SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

/// pi's own read-only tools, and the whole of what `Plan` means here.
///
/// An allowlist rather than a list of tools to withhold, and that is the half
/// that matters: **pi extensions register their own tools**, under names this
/// build has never seen, and any of them can write files or run commands. A
/// blocklist would let every one of those through under the one stance a reader
/// picks precisely because it cannot write. An allowlist gets an unknown
/// read-only tool wrong in the safe direction — it is simply not there.
const PLAN_TOOLS: [&str; 4] = ["read", "grep", "find", "ls"];

/// The `--tools` allowlist a stance wants, or `None` for every tool pi has.
///
/// `Plan` is the one stance pi can enforce, and it enforces it properly:
/// `--tools` is fixed for the process and applies to extension tools too, so a
/// plan-mode pi is read-only by construction rather than by instruction. Every
/// other stance is ungated, which is pi's own default — it ships no permission
/// system, and the gate belongs to an extension the reader installs.
///
/// `stanceFor` in [permission.ts](../../../../src/lib/permission.ts) is the
/// other half of this and coerces anything else to `BypassPermissions` before
/// it is recorded, so a session's index entry says what actually happened.
///
/// **The composer no longer offers `Plan`, and this stays anyway.** pi honours
/// no stance now — its gate is an extension the reader installs and configures
/// on disk, which nothing passed at spawn can reach, so a picker there could
/// only have set something no extension reads. Three routes still reach `Plan`:
/// an index entry written before it was withdrawn, a task moved from a `plan`
/// one (`taskStance`, `stance_on`), and a spawned session
/// inheriting a `plan` parent, which `orchestration` deliberately does not
/// clamp. Deleting this would run all three ungated while their entry still
/// read `plan` — a restriction claimed and not carried, which is the alarming
/// direction. Enforcement kept, control withdrawn.
fn tools_for(mode: ApprovalPolicy) -> Option<Vec<&'static str>> {
    match mode {
        ApprovalPolicy::Plan => Some(PLAN_TOOLS.to_vec()),
        _ => None,
    }
}

/// Spawns a session's `pi --mode rpc` and handshakes it.
///
/// Takes a resolved [`Model`] like the other two, except that for pi it may be
/// absent: pi is multi-provider, so Dray names no default it could be wrong
/// about. With none the flag is omitted and pi's own settings decide, which is
/// both the honest answer and the one its user already configured.
pub async fn init(
    session_id: &str,
    model: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    cwd: &str,
    session_cwd: &str,
    app: &Sink,
) -> Result<Session> {
    // The session *file*, not the session id, is pi's resume handle. pi mints
    // its own id and reports it back — `session_id_not_adopted.jsonl` pins that
    // it does not adopt one from the filename — so the path is the one thing
    // Dray gets to choose and the one thing a resume needs.
    let session_file = store::pi_session_file(session_id).await?;
    let launch = Launch { model, effort, permission_mode };
    let system_prompt = crate::bots::system_prompt(APPEND_SYSTEM_PROMPT, session_id, session_cwd, Pi).await;
    let child = launch.spawn(&session_file, cwd, &system_prompt, session_id).await?;
    attach(child, session_id, session_cwd, &launch, None, app).await
}

/// How a pi is spawned, short of the session it is for: everything a spare
/// must already have been started with to stand in for a cold spawn.
#[derive(Clone, Copy)]
struct Launch<'a> {
    model: Option<&'a Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
}

impl Launch<'_> {
    /// Starts `pi --mode rpc` on `session_file` in `cwd`, its `dray` calls
    /// naming `dray_session_id`.
    async fn spawn(
        &self,
        session_file: &std::path::Path,
        cwd: &str,
        system_prompt: &str,
        dray_session_id: &str,
    ) -> Result<Child> {
        let mut args = vec![
            "--mode".to_string(),
            "rpc".to_string(),
            "--session".to_string(),
            session_file.to_string_lossy().into_owned(),
        ];

        // Two flags, because a pi model is named by two fields: `set_model` takes
        // `provider` and `modelId` separately, and two providers can serve the same
        // model name. `Model.id` joins them for the index; `arg` is the bare half
        // the flag wants.
        if let Some(model) = self.model {
            args.push("--provider".into());
            args.push(model.provider.clone());
            args.push("--model".into());
            args.push(model.arg.clone());
        }

        // A flag rather than the `set_thinking_level` command next door: both are
        // real, but the flag is applied before the first turn can start, where the
        // command is a round trip after the handshake with a window in between.
        if let Some(effort) = self.effort {
            args.push("--thinking".into());
            args.push(effort.as_arg().to_string());
        }

        if let Some(tools) = tools_for(self.permission_mode) {
            args.push("--tools".into());
            args.push(tools.join(","));
            // An allowlist alone is not read-only since pi 1.0.4: `--tools` keeps
            // MCP tools unless an entry starts with `mcp__`, and an MCP tool can
            // write anything. Not declared to the model with this list, but one
            // flag makes that certain rather than an accident of what is listed.
            args.push("--no-mcp".into());
        }

        args.push("--append-system-prompt".into());
        args.push(system_prompt.to_string());

        let bin = crate::binpath::pi().await;
        let mut command = crate::binpath::command(&bin);

        // Which app the agent's own `dray` calls reach. Dev and release builds
        // listen on different sockets and the CLI's default names the release one.
        if let Some(endpoint) = crate::orchestration::child_endpoint() {
            command.env("DRAY_ENDPOINT", endpoint);
        }

        command
            .args(args)
            .current_dir(cwd)
            .env("DRAY_SESSION_ID", dray_session_id)
            .env("PATH", crate::harness::agent_path(&bin))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("couldn't start pi")
    }
}

/// Makes a spawned pi `session_id`'s: starts reading it as that session and
/// handshakes. `warm_file` is a spare's own name for the session file, removed
/// once the child exits.
async fn attach(
    child: Child,
    session_id: &str,
    session_cwd: &str,
    launch: &Launch<'_>,
    warm_file: Option<std::path::PathBuf>,
    app: &Sink,
) -> Result<Session> {
    let Launch { model, effort, permission_mode } = *launch;
    let picks = Picks { model, effort, permission_mode };
    attach_as(Dialect::Pi, child, session_id, session_cwd, picks, warm_file, app).await
}

/// What a pi-family child was started on, for the [`Session`] it becomes.
#[derive(Clone, Copy)]
pub(crate) struct Picks<'a> {
    pub model: Option<&'a Model>,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
}

/// [`attach`] for any member of the pi family: reads `child` as `session_id`'s,
/// handshakes in `dialect`, and answers the session.
pub(crate) async fn attach_as(
    dialect: Dialect,
    mut child: Child,
    session_id: &str,
    session_cwd: &str,
    picks: Picks<'_>,
    warm_file: Option<std::path::PathBuf>,
    app: &Sink,
) -> Result<Session> {
    let Picks { model, effort, permission_mode } = picks;
    let harness = dialect.harness();
    let label = dialect.label();
    let stdin = child.stdin.take().context("failed to take stdin")?;
    let stdout = child.stdout.take().context("failed to take stdout")?;
    let stderr = child.stderr.take().context("failed to take stderr")?;

    let client = PiClient::with_dialect(stdin, dialect);

    // Off the log even for a new conversation: one an agent switch starts
    // (#1414) carries on this session's log, and a new session's has none.
    let seq_start: u64 = next_seq_by_session_id(session_id).await?;
    let seq = Arc::new(AtomicU64::new(seq_start));

    let status: Arc<Mutex<StatusTracker>> = Arc::new(Mutex::new(StatusTracker::default()));
    let queued: QueuedMessages = Arc::new(Mutex::new(Vec::new()));
    // Built here rather than at `Session` construction because the reader is
    // what registers entries and it starts first: an extension can ask before
    // the handshake even returns.
    let pending: PendingPermissions = Default::default();

    // Open before the reader: the reader is what draws a card, so a desk
    // opened second leaves a question asked that nothing can answer. A new
    // session's first prompt can ask before this session reaches
    // `SessionManager`'s map. See [`desk`] for the two windows and why the
    // answer cannot go through the session.
    let desk_token = desk::open(session_id, client.clone(), pending.clone(), seq.clone());

    // The ring's denominator, filled by the handshake below and read by the
    // mapper at every turn's end. Minted here because the reader has to start
    // *before* that handshake — nothing settles a request except a line off
    // stdout — so the mapper exists a moment before its window does. `0` until
    // then, which draws no ring rather than a wrong one.
    let context_window = client.context_window();

    // The reader has to be running before the handshake: `get_state` is a
    // request, and nothing settles a pending request except a line off stdout.
    tokio::spawn({
        let client = client.clone();
        let session_id = session_id.to_string();
        let session_cwd = session_cwd.to_string();
        let app = app.clone();
        let status = status.clone();
        let queued = queued.clone();
        let seq = seq.clone();
        let pending = pending.clone();
        let context_window = context_window.clone();
        async move {
            if let Err(error) = read_stdout(
                stdout,
                client,
                session_id,
                session_cwd,
                status,
                queued,
                pending,
                seq,
                context_window,
                desk_token,
                app,
            )
            .await
            {
                eprintln!("Failed to read {label} stdout: {error}");
            }

            // pi writes through the name it was spawned on, so a spare's stays
            // until it exits. Left behind, it would keep the conversation on
            // disk after the session's own file was deleted.
            // omp's spare is a session directory rather than a file.
            if let Some(file) = warm_file {
                if file.is_dir() {
                    let _ = tokio::fs::remove_dir_all(file).await;
                } else {
                    let _ = tokio::fs::remove_file(file).await;
                }
            }
        }
    });

    let tail = StderrTail::default();
    tokio::spawn({
        let tail = tail.clone();
        async move {
            if let Err(error) = read_stderr_into(harness, stderr, tail).await {
                eprintln!("Failed to read {label} stderr: {error}");
            }
        }
    });

    // pi says **nothing at all** on spawn — no banner, no ready line — so this
    // is the only thing that proves the child is alive and speaking. On its own
    // bound, wider than an ordinary command's: a stale `auth.json.lock` holds a
    // start ~30s, and a bound under that fails a session that was only slow.
    let state = handshake(&client).await;

    let state = match state {
        Ok(state) => state,
        Err(error) => {
            // Everything above is post-spawn, so the child is running with
            // nobody left to talk to it. Killed rather than dropped: a `Child`
            // is not reaped on drop, so every failed start would leave a pi
            // alive for the life of the app.
            //
            // Asked whether it is still there first, because the two failures
            // want different cures and read identically without this: a child
            // that *exited* took its reason with it to stderr, where one still
            // running and silent is pi not answering a command this build
            // sends.
            let died = child.try_wait().ok().flatten();
            shutdown(&mut child, &client).await;

            return Err(died_at_start(error, &tail, died).await).with_context(|| match died {
                Some(status) => format!("{label} exited during the handshake ({status})"),
                None => format!("{label} did not answer the handshake"),
            });
        }
    };

    // The one number the ring cannot derive. Read off the handshake rather than
    // asked for per turn, which the reader could not do anyway: a request is
    // settled by a line off stdout, so awaiting one inside the read loop waits
    // on itself. A model switch re-reads it — see [`set_model`].
    if let Some(window) = state["model"]["contextWindow"].as_u64() {
        context_window.store(window, Relaxed);
    }

    // Spawned on no model, the child ran its own configured default, and the
    // handshake is the one place that names it. Recorded, or the composer and
    // the row read "Select Model" over a session answering on a real one.
    let running = running_model(&state);
    if let (None, Some(running)) = (model, &running) {
        follow_running_model(session_id, running.clone(), app).await;
    }

    Ok(Session {
        id: session_id.to_string(),
        child,
        stdin: Transport::Pi(client),
        harness,
        // What pi chose for itself where Dray named nothing, and the unset
        // sentinel only where the handshake named no model either.
        model: model.map(|m| m.id.clone()).or(running).unwrap_or_default(),
        effort,
        permission_mode,
        launch_stance: permission_mode,
        // pi has no fast mode to be on, and `Capabilities::fast_mode` says so,
        // so nothing above ever asks this session to change it.
        fast: false,
        seq,
        status,
        pending_permissions: pending,
        queued,
    })
}

/// The model a pi-family `get_state` reports running, under the id the model
/// lists give it: `provider/id`, since two providers can serve one name.
/// `None` for the `unknown` placeholder a signed-out pi reports.
fn running_model(state: &Value) -> Option<ModelId> {
    let provider = state["model"]["provider"].as_str().filter(|p| !p.is_empty())?;
    let id = state["model"]["id"].as_str().filter(|id| !id.is_empty())?;
    Some(ModelId::new(format!("{provider}/{id}"))).filter(|model| !model.is_unset())
}

/// Records `model` as `session_id`'s where the index names another, and tells
/// the composer to take it over its own pick, as `dray session model` does.
async fn follow_running_model(session_id: &str, model: ModelId, app: &Sink) {
    use crate::orchestration::{SESSION_CHANGED, SESSION_MODEL_CHANGED};
    match store::get_session_index_item(session_id).await {
        Ok(Some(item)) if item.model != model => {}
        Ok(_) => return,
        Err(e) => return eprintln!("[pi] could not read {session_id}'s model: {e:#}"),
    }
    match store::set_session_model(session_id, model).await {
        Ok(Some(item)) => {
            app.emit(SESSION_CHANGED, &item).ok();
            app.emit(SESSION_MODEL_CHANGED, &item).ok();
        }
        Ok(None) => {}
        Err(e) => eprintln!("[pi] could not record {session_id}'s model: {e:#}"),
    }
}

/// Proves the child is alive and speaking, and answers its state.
///
/// omp opens with a `ready` line and offers protocol 2, whose chunked frames
/// carry an object of any size where 1 cuts one down; asked for first, since
/// it applies to every line after its answer. An omp too old to know the
/// command refuses it and stays on 1, which still works.
async fn handshake(client: &PiClient) -> Result<Value> {
    if client.dialect() == Dialect::Omp {
        if let Err(error) = client
            .request_within("negotiate_protocol", json!({"protocolVersion": 2}), HANDSHAKE_TIMEOUT)
            .await
        {
            eprintln!("[omp] staying on protocol 1: {error:#}");
        }
        // Off by default: without it a `task` subagent is a call that answers
        // "Spawned agent" and nothing more, and the panel never hears of it.
        if let Err(error) = client
            .request_within("set_subagent_subscription", json!({"level": "events"}), HANDSHAKE_TIMEOUT)
            .await
        {
            eprintln!("[omp] no subagent events: {error:#}");
        }
    }
    client.request_within("get_state", Value::Null, HANDSHAKE_TIMEOUT).await
}

/// Where a prompt sent into a running turn lands.
///
/// pi keeps two queues and `streamingBehavior` picks which one, verified live:
/// a steered prompt was read at the **next tool-call boundary inside the run**,
/// before the model call after it, and the answer came back mid-turn. The
/// default waits for the whole run to end.
///
/// Both are pi's, not Dray's, which is why steering needs no queue on this side
/// at all — see [`Session::steer`](crate::session::Session::steer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// pi's own default: this prompt starts a run, or waits for the one running
    /// to finish. What `dray send` and an idle composer both want.
    WhenIdle,
    /// Into the turn already running, at its next tool-call boundary.
    Steer,
}

/// Registers one dialog, unless the reader has stopped the run that raised it.
/// Answers whether it was taken.
///
/// Refused after a Stop because the drain Stop performs is a snapshot and pi is
/// lines ahead of it — a dialog raised as the abort goes out would otherwise
/// survive it.
///
/// **The check sits under the pending lock, with the registration, and that is
/// the whole of what makes it sound.** `begin_stop` stores the flag before Stop
/// takes this lock to drain, so both orders end correctly: register first and
/// the drain that follows finds this entry and cancels it; drain first and the
/// flag is visible here — the mutex is what publishes a `Relaxed` store — so
/// this refuses. Checked *before* taking the lock, the two become separate
/// steps on two threads and a dialog landing between them survives a Stop that
/// has already reported itself done.
///
/// Split out to be called rather than inlined, so the test can exercise the
/// same code the read loop runs instead of a second copy of its ordering.
fn register_dialog(
    client: &PiClient,
    pending: &PendingPermissions,
    request_id: &str,
    request: crate::harness::claude_code::permissions::PendingRequest,
) -> bool {
    let mut guard = pending.lock().expect("pending permissions mutex poisoned");

    if client.stopping() {
        return false;
    }

    guard.insert(request_id.to_string(), request);
    true
}

/// A failed turn closing on a run the reader stopped, rewritten as the abort
/// it was.
///
/// pi reports its own abort as `stopReason: "error"` carrying "This operation
/// was aborted", which drew the reader's Stop as a red failed turn. Told by the
/// stop window rather than by that sentence: Dray knows it asked, and a
/// sentence is pi's to reword. `aborted` is the stop reason every harness's
/// Stop closes on, and what the transcript draws no failure for.
fn as_stopped(payload: &mut AgentEventPayload) {
    if let AgentEventPayload::TurnCompleted {
        status: TurnStatus::Error,
        stop_reason,
        final_text,
        auth_failed,
        ..
    } = payload
    {
        *stop_reason = Some("aborted".to_string());
        *final_text = None;
        *auth_failed = false;
    }
}

/// Writes one prompt.
///
/// pi answers `success: true` the moment it *accepts* one, which an extension's
/// own question can hold up for as long as the reader takes. Its docs say
/// failures after acceptance arrive through the event stream rather than as a
/// second response. So awaiting this proves the prompt was taken and nothing
/// else — still worth awaiting, because a refusal then reaches the caller as an
/// error instead of as a prompt that vanished. Awaited here only until a
/// question is up: the caller holds the session's lock, and Stop, settle and
/// delete all want it while the reader makes up their mind.
///
/// `runs` says whether a run follows. `false` is pi's `disposition: "handled"`: an
/// extension command or `input` handler consumed the prompt (`/mcp`, measured
/// on 1.4.0), so no `agent_start` and no `agent_settled` will ever arrive and
/// the caller has to close the turn itself. An answer with no disposition is a
/// pi from before 0.99, where every accepted prompt started a run.
pub async fn send_prompt(
    session_id: &str,
    client: &PiClient,
    text: &str,
    delivery: Delivery,
    images: &[crate::attachments::PreparedImage],
) -> Result<Accepted> {
    // The refusal window closes here, on the way out, and not on the inbound
    // `agent_start` it used to. Two reasons, and the first is the damaging one:
    // a new run's own preflight can ask before `agent_start` is ever published —
    // an extension command, an `input` handler, `before_agent_start` — so a
    // window keyed on that line was still open for a question the reader very
    // much wanted, and Dray refused it. And pi awaits its `agent_start` handlers
    // before publishing the line at all, so it was never proof the stopped run
    // had finished asking either.
    //
    // Only a prompt that starts a run. A steer joins the run that is already
    // going, which is the one the reader stopped.
    if matches!(delivery, Delivery::WhenIdle) {
        client.end_stop();
    }

    let asking = |id: &str| desk::find(id).is_some_and(|desk| desk.asking());
    let request = prompt_request(text, delivery, images);
    let (client, id) = (client.clone(), session_id.to_string());
    let mut runs = tokio::spawn(async move {
        let answer = client.request_while("prompt", request, rpc::REQUEST_TIMEOUT, || asking(&id)).await?;
        // omp says the same as `agentInvoked: false`, for a built-in command
        // that finished on the spot.
        Ok(answer["disposition"] != "handled" && answer["agentInvoked"] != false)
    });
    loop {
        match tokio::time::timeout(ASKING_POLL, &mut runs).await {
            Ok(runs) => return Ok(Accepted::Now { runs: runs?? }),
            Err(_) if asking(session_id) => return Ok(Accepted::Held(runs)),
            Err(_) => {}
        }
    }
}

/// How often an unanswered prompt is checked for a question holding it up.
const ASKING_POLL: Duration = Duration::from_millis(100);

/// What became of a prompt handed to pi. See [`send_prompt`].
pub enum Accepted {
    Now { runs: bool },
    /// An extension is asking the reader first. Ends with whether a run follows.
    Held(tokio::task::JoinHandle<Result<bool>>),
}

/// Compacts the conversation. pi answers once the summary is written and
/// opens no run, so this waits as long as a summary can take.
pub async fn compact(client: &PiClient) -> Result<()> {
    client.request_within("compact", json!({}), std::time::Duration::from_secs(600)).await?;
    Ok(())
}

/// The `prompt` command's body.
///
/// Split out to be tested. A misspelled or misplaced `streamingBehavior` is not
/// refused by pi — an unknown field is dropped in silence — so the failure is a
/// steered prompt quietly waiting for the whole run instead, which reads as
/// steering not being wired at all.
fn prompt_request(
    text: &str,
    delivery: Delivery,
    images: &[crate::attachments::PreparedImage],
) -> Value {
    let mut request = json!({"message": text});

    // Omitted when there are none, because `prompt`'s own `images` is optional
    // and an empty array is this build stating something pi already assumes.
    //
    // Not gated on the model taking images: pi resolves the model itself when
    // Dray names none, so the app's copy of that answer can be absent or wrong,
    // and a provider refusing an image is a sentence the reader can act on
    // where silently dropping one is not. Before this the images were dropped —
    // the transcript drew the screenshot the reader attached and the model was
    // never given it.
    if !images.is_empty() {
        request["images"] = Value::Array(
            images
                .iter()
                .map(|image| {
                    json!({
                        "type": "image",
                        "data": image.data,
                        "mimeType": image.mime_type,
                    })
                })
                .collect(),
        );
    }

    // Omitted rather than sent as a default value: `models_and_steering.jsonl`
    // captures a prompt with no `streamingBehavior` at all landing in the
    // follow-up queue, so absent *is* the default and naming one would be this
    // build restating a decision pi already makes.
    if delivery == Delivery::Steer {
        request["streamingBehavior"] = json!("steer");
    }

    request
}

/// How long a pi asked to exit is given before it is killed.
///
/// Generous, because the point of asking is to let pi release
/// `~/.pi/agent/auth.json.lock` — see [`PiClient::close`] — and a kill that
/// beats the release costs the *next* spawn 30 seconds. pi exits on EOF within
/// a few hundred milliseconds, so reaching this bound means it was already
/// wedged, and a wedged pi is holding the lock either way.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// Ends a pi, by EOF where it will take one and by force where it will not.
///
/// Every path that stops a pi goes through this. A `Child` is not reaped on
/// drop, so dropping one leaks the process; killing one outright leaks the
/// auth lock onto the next spawn. This is the only shape that leaks neither.
pub async fn shutdown(child: &mut Child, client: &PiClient) {
    client.close();

    if tokio::time::timeout(SHUTDOWN_GRACE, child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
}

/// Spawns a throwaway pi for a picker to ask one question of, in `cwd` where
/// the answer depends on the directory. `what` names the question for the
/// spawn error.
pub(super) async fn spawn_probe(cwd: Option<&str>, what: &str) -> Result<(Child, PiClient)> {
    let bin = crate::binpath::pi().await;
    let mut command = crate::binpath::command(&bin);
    command
        .args([
            "--mode",
            "rpc",
            // Mandatory, not tidiness: without it every probe writes a session
            // file into the reader's own `~/.pi/agent/sessions/`, and their
            // session list fills with empty runs Dray started.
            "--no-session",
        ])
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("couldn't start pi to ask for its {what}"))?;

    let stdin = child.stdin.take().context("failed to take stdin")?;
    let stdout = child.stdout.take().context("failed to take stdout")?;
    let client = PiClient::new(stdin);

    tokio::spawn({
        let client = client.clone();
        async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                // Only answers matter here. The probe sends no prompt, so
                // anything else pi says is not about us.
                client.accept(&line).await;
            }
            // A pi that quit, on a broken extension say, answers nothing more.
            client.fail_pending();
        }
    });

    Ok((child, client))
}

/// Stops the running agent and drops whatever was queued behind it.
///
/// Order is load-bearing: `abort` ends the agent that is running and leaves
/// anything steered or followed up behind it to start the moment it does, so
/// aborting alone reads as Stop having changed nothing. `clear_queue` answers
/// with what it dropped and that is discarded — the composer takes prompts back
/// through its own queue, and these are pi's copies of ones already sent.
///
/// Neither is fatal on its own. A clear that fails still leaves the abort worth
/// sending, and an abort that fails is what the caller is told about.
pub async fn interrupt(client: &PiClient) -> Result<()> {
    // omp has no `clear_queue`, and a plain `abort` there requeues stranded
    // steers into a fresh turn. Its Esc does both halves in one step.
    if client.dialect() == Dialect::Omp {
        client.request("abort_and_restore_queue", Value::Null).await?;
        return Ok(());
    }

    if let Err(error) = client.request("clear_queue", Value::Null).await {
        eprintln!("[pi] could not clear the queue: {error:#}");
    }

    client.request("abort", Value::Null).await?;

    Ok(())
}

/// Moves a running pi onto another model, mid-run included. Verified live: the
/// next model call inside the run came from the new model, and pi wrote nothing
/// to its own `settings.json`, which was the worry that had pi respawning.
///
/// `set_model` announces no `model_changed`, so the window is re-read here —
/// dropped first, for the mixed-pair reason the read loop gives.
pub async fn set_model(client: &PiClient, model: &Model) -> Result<()> {
    client
        .request(
            "set_model",
            json!({"provider": model.provider, "modelId": model.arg}),
        )
        .await?;

    let window = client.context_window();
    window.store(0, Relaxed);
    let state = client.request("get_state", Value::Null).await?;
    if let Some(size) = state["model"]["contextWindow"].as_u64() {
        window.store(size, Relaxed);
    }
    Ok(())
}

/// The spawn's `--thinking` flag, sent to a running pi.
pub async fn set_effort(client: &PiClient, effort: Effort) -> Result<()> {
    client
        .request("set_thinking_level", json!({"level": effort.as_arg()}))
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn read_stdout(
    stdout: ChildStdout,
    client: PiClient,
    session_id: String,
    session_cwd: String,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
    pending: PendingPermissions,
    seq: Arc<AtomicU64>,
    context_window: Arc<AtomicU64>,
    desk_token: u64,
    app: Sink,
) -> Result<()> {
    // Splits on `\n` alone, which is what pi's framing requires: `U+2028` and
    // `U+2029` are legal inside JSON strings, so a reader treating them as line
    // breaks would corrupt any record containing one.
    let mut lines = AgentLines::new(stdout);
    let dialect = client.dialect();
    let harness = dialect.harness();
    let label = dialect.label();
    let mut mapper = mapper::Mapper::with_dialect(session_id.clone(), seq.clone(), context_window, dialect);
    let mut chunks = crate::harness::omp::frame::Chunks::default();
    let transport = Transport::Pi(client.clone());

    // A read error ends the loop like a closed pipe, never with `?`: either way
    // no more of this turn is coming, and the cleanup below has to run.
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(err) => {
                eprintln!("[pi stdout err] {err}");
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }

        // pi never chunks; omp does on protocol 2, for an object too large for
        // one line.
        let line = if dialect == Dialect::Omp {
            match chunks.feed(&line) {
                crate::harness::omp::frame::Framed::Line(line) => line,
                crate::harness::omp::frame::Framed::Partial => continue,
                crate::harness::omp::frame::Framed::Broken(reason) => {
                    record_failure(harness, &session_id, "parse", &reason, "").await;
                    continue;
                }
            }
        } else {
            line
        };

        if std::env::var_os("DRAY_PI_TRACE").is_some() {
            // By chars, not bytes: slicing a `String` at a byte offset that
            // lands inside a multi-byte character panics, and this reads lines
            // an agent wrote.
            let head: String = line.chars().take(400).collect();
            eprintln!("[{label} {session_id} <<] {head}");
        }

        let raw = match client.accept(&line).await {
            Incoming::Event(raw) => raw,
            Incoming::Response { matched: true } => continue,
            Incoming::Response { matched: false } => {
                record_failure(harness, &session_id, "stray_response", "no caller waiting", &line).await;
                continue;
            }
            Incoming::Malformed => {
                record_failure(harness, &session_id, "parse", "not JSON", &line).await;
                continue;
            }
        };

        let event = match parser::parse_line(&raw) {
            Ok(event) => event,
            Err(err) => {
                record_failure(harness, &session_id, "parse", &err.to_string(), &line).await;
                continue;
            }
        };

        // Reached only through the catch-all: the line exists and this build
        // has never seen it. Filed for the reason Claude's unknown subtypes
        // are — it is a coverage gap, and the catch-all only stops it costing
        // the line.
        if matches!(event, parser::PiEvent::Unknown) {
            record_failure(harness, &session_id, "unknown_line", &parser::describe_line(&line), &line).await;
            continue;
        }

        // The model moved under a running child: an extension calling
        // `setModel`, a typed `/model`, a fallback, or on omp Dray's own
        // `set_model`. The ring's denominator belongs to the model, so it is
        // re-read rather than left describing the old one.
        //
        // Spawned, never awaited: a request is settled by a line off stdout and
        // this loop is what reads them, so awaiting one here waits on itself.
        //
        // So the old window is dropped *here*, synchronously, rather than left
        // standing until the answer lands. That is about the *mixed* pair: a
        // fresh occupancy measured against the window of the model that left
        // reads as room where there is none, once the switch is onto a smaller
        // one.
        //
        // It does not make the gauge wait. A turn carrying no window falls
        // through to the previous turn's pair, which is a reading one turn old
        // with both halves from one model. Going dark instead would need the
        // fold to know that readings before this point are void — see
        // PI-PLAN.md.
        if matches!(event, parser::PiEvent::ModelChanged) {
            let client = client.clone();
            let context_window = mapper.context_window();
            context_window.store(0, Relaxed);
            let session_id = session_id.clone();
            let app = app.clone();
            tokio::spawn(async move {
                match client.request("get_state", Value::Null).await {
                    Ok(state) => {
                        if let Some(window) = state["model"]["contextWindow"].as_u64() {
                            context_window.store(window, Relaxed);
                        }
                        // A typed `/model` or a fallback moved the child, and
                        // the index follows it. omp also announces Dray's own
                        // `set_model`, which finds the index already agreeing.
                        if let Some(model) = running_model(&state) {
                            follow_running_model(&session_id, model, &app).await;
                        }
                    }
                    Err(error) => eprintln!("[pi] could not re-read the context window: {error:#}"),
                }
            });
        }

        // An extension asking the reader something. Answered from here and
        // never merely ignored: pi blocks the tool call until an
        // `extension_ui_response` carrying this id comes back, and
        // `ctx.ui.confirm` has no timeout, so silence stalls the session with a
        // complete transcript on screen and nothing saying why.
        // omp taking a dialog back itself, timed out or aborted: the card goes.
        if let Some(target) = dialog::taken_back(&event) {
            if let Some(desk) = desk::find(&session_id) {
                desk.take_back(target, &app);
            }
            continue;
        }

        if let parser::PiEvent::ExtensionUiRequest { id, method, title, .. } = &event {
            // Four of the nine block. The five in `ANNOUNCEMENTS` are output:
            // pi mints an id for them and registers no waiter, so a reply is
            // dropped. Drawing them is wanted and not built, and dropping them
            // quietly is the honest interim. Anything else is a method this
            // build has never seen, which is worth filing.
            let Some((request_id, request, questions)) = dialog::for_request(&event) else {
                if !dialog::needs_no_answer(method) {
                    // The title is the extension's own words, so it stays in
                    // the local file and only the method is reported.
                    let asked = title.as_deref().unwrap_or_default();
                    record_unsupported_request(harness, &session_id, method, asked, &line).await;

                    // `cancelled` is the one answer every dialog understands,
                    // resolving each to the default it was built with. A refusal
                    // reaches the extension as its own dialog being dismissed,
                    // which is a state its author already had to handle.
                    let _ = client.send(&dialog::cancel(id));
                }
                continue;
            };

            let tool_use_id = request.tool_use_id.clone();
            if !register_dialog(&client, &pending, &request_id, request) {
                let _ = client.send(&dialog::cancel(id));
                continue;
            }

            // Registered before it is emitted, so a reader answering the frame
            // it appears cannot beat the entry that resolves the answer.
            let asked = mapper.synthesize(AgentEventPayload::QuestionsAsked {
                request_id,
                tool_use_id,
                questions,
            });

            if let Err(error) = app.emit("agent_event", &asked) {
                eprintln!("[{label} emit err] {error}");
            }
            continue;
        }

        let ingest = crate::session::Ingest {
            session_id: &session_id,
            harness,
            session_cwd: &session_cwd,
            status: &status,
            queued: &queued,
            flush_seq: &seq,
            flush_transport: &transport,
        };

        for mut agent_event in mapper.map(event) {
            // The stop window stays open until the next prompt goes out, so
            // the turn end the abort produces always lands inside it.
            if client.stopping() {
                as_stopped(&mut agent_event.payload);
            }
            crate::session::ingest(&ingest, agent_event, &app).await;
        }
    }

    // Whatever still waits on an answer learns pi exited, rather than waiting
    // out its timeout.
    client.fail_pending();

    // The reader ending is the one signal that covers every way a pi can
    // leave — asked to, killed, crashed, or never past the handshake —
    // so the desk ends here and nowhere else. A stale one answers: the
    // click takes the entry, the line joins a queue whose writer has
    // already broken, and the card retires saying "Answered" for a reply
    // that reached nothing.
    //
    // By token, because a respawn reuses the session id and nothing
    // joins this task: without it a slow teardown retires the *next*
    // pi's dialog and takes its desk with it.
    desk::end(&session_id, desk_token, &app);

    // `agent_settled` is the only line that closes a turn, and a pi that died
    // mid-turn cannot send one.
    crate::session::settle_dead_child(
        &session_id,
        harness,
        &seq,
        &status,
        &queued,
        &format!("{label} stopped before the turn finished"),
        &app,
    )
    .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// omp's handshake as captured on a spawn naming no model: the id is the
    /// model list's `provider/id`, slashes in the model's own half kept.
    #[test]
    fn the_running_model_is_named_as_the_lists_name_it() {
        let state = json!({"model": {
            "id": "anthropic/claude-haiku-4.5",
            "provider": "vercel-ai-gateway",
            "name": "Claude Haiku 4.5",
            "contextWindow": 200000,
        }});
        assert_eq!(
            running_model(&state).unwrap().as_str(),
            "vercel-ai-gateway/anthropic/claude-haiku-4.5"
        );
        assert_eq!(running_model(&json!({"model": null})), None);
        assert_eq!(running_model(&json!({"model": {"id": "auto", "provider": ""}})), None);
    }

    /// A signed-out pi 1.8.0's handshake, as captured.
    #[test]
    fn a_signed_out_pi_names_no_running_model() {
        let state = json!({"model": {
            "id": "unknown", "name": "unknown", "api": "unknown", "provider": "unknown", "contextWindow": 0,
        }});
        assert_eq!(running_model(&state), None);
    }

    /// pi closes the reader's own Stop as `error` with a sentence. Inside the
    /// stop window that is an abort, which the transcript draws nothing for;
    /// a turn that ended well in that window is left exactly as it was.
    #[test]
    fn a_stopped_turn_closes_as_an_abort_not_a_failure() {
        let closed = |status, stop_reason: &str, final_text: Option<&str>| AgentEventPayload::TurnCompleted {
            status,
            stop_reason: Some(stop_reason.to_string()),
            final_text: final_text.map(str::to_string),
            auth_failed: false,
            usage: None,
            duration_ms: None,
            head: None,
        };

        let mut stopped = closed(TurnStatus::Error, "error", Some("This operation was aborted"));
        as_stopped(&mut stopped);
        let AgentEventPayload::TurnCompleted { status, stop_reason, final_text, .. } = &stopped else {
            unreachable!()
        };
        assert_eq!(*status, TurnStatus::Error);
        assert_eq!(stop_reason.as_deref(), Some("aborted"));
        assert_eq!(*final_text, None);

        let mut finished = closed(TurnStatus::Success, "stop", None);
        as_stopped(&mut finished);
        assert!(matches!(
            &finished,
            AgentEventPayload::TurnCompleted { status: TurnStatus::Success, stop_reason: Some(reason), .. }
                if reason == "stop"
        ));
    }

    /// `Plan` is the one stance pi can enforce, and it enforces it with a flag.
    #[test]
    fn plan_spawns_a_read_only_pi_and_nothing_else_gates() {
        assert_eq!(
            tools_for(ApprovalPolicy::Plan),
            Some(vec!["read", "grep", "find", "ls"])
        );

        for ungated in [
            ApprovalPolicy::BypassPermissions,
            ApprovalPolicy::Manual,
            ApprovalPolicy::Auto,
            ApprovalPolicy::DontAsk,
        ] {
            assert_eq!(
                tools_for(ungated),
                None,
                "{ungated:?} has nothing behind it on pi, so it must not \
                 half-apply a restriction"
            );
        }
    }

    /// The allowlist holds no tool that writes.
    ///
    /// Read as a list it is obvious; the failure it guards is a later edit
    /// widening it to "the tools people usually want in plan mode", which is
    /// how `bash` gets in. `--tools` is what makes plan mode true rather than
    /// instructed, so every name here has to be one that cannot change the
    /// tree.
    #[test]
    fn the_plan_allowlist_admits_nothing_that_writes() {
        for mutating in ["bash", "powershell", "write", "edit"] {
            assert!(
                !PLAN_TOOLS.contains(&mutating),
                "{mutating} can change the tree, so plan mode cannot offer it"
            );
        }
    }

    /// Steering is one field, and pi drops an unknown one in silence.
    ///
    /// So a misspelling here does not fail — the prompt lands on the follow-up
    /// queue and waits out the whole run, which is exactly what steering not
    /// being wired at all looks like. Both spellings come from
    /// `models_and_steering.jsonl`, which captured a prompt of each kind.
    #[test]
    fn only_a_steered_prompt_names_a_streaming_behavior() {
        assert_eq!(
            prompt_request("go", Delivery::WhenIdle, &[]),
            json!({"message": "go"}),
            "absent is pi's own default, so naming one restates its decision"
        );

        assert_eq!(
            prompt_request("go", Delivery::Steer, &[]),
            json!({"message": "go", "streamingBehavior": "steer"})
        );
    }

    /// An attached screenshot reaches the model.
    ///
    /// It did not before: `prompt`'s `images` was never sent, so the transcript
    /// drew the picture the reader attached and pi was handed the text alone.
    /// Silent in both directions, which is what makes it worth a test rather
    /// than a glance — the field is optional, so its absence is not an error at
    /// either end.
    #[test]
    fn an_attached_image_rides_the_prompt() {
        let image = crate::attachments::PreparedImage {
            stored_path: "/tmp/shot.png".to_string(),
            mime_type: "image/png".to_string(),
            data: "aGk=".to_string(),
        };

        assert_eq!(
            prompt_request("look", Delivery::WhenIdle, std::slice::from_ref(&image)),
            json!({
                "message": "look",
                "images": [{"type": "image", "data": "aGk=", "mimeType": "image/png"}],
            })
        );

        assert_eq!(
            prompt_request("go", Delivery::WhenIdle, &[]),
            json!({"message": "go"}),
            "an empty array states what pi already assumes"
        );
    }

    /// The prompt names nothing pi lacks.
    ///
    /// It is kept in step with Claude's by hand, and Claude's names two things
    /// pi has no answer for: an agent told to reach for `AskUserQuestion` waits
    /// on a tool that never arrives.
    #[test]
    fn the_prompt_names_nothing_pi_lacks() {
        assert!(!APPEND_SYSTEM_PROMPT.contains("AskUserQuestion"));
        assert!(!APPEND_SYSTEM_PROMPT.contains("Agent tool"));
        assert!(APPEND_SYSTEM_PROMPT.contains("~/.agents/skills/dray"));
    }

    /// The read loop names no dialog method of its own.
    ///
    /// Which methods block and which are announcements is stated once, in
    /// [`dialog`], and this is the half that drifted: the loop carried its own
    /// `"notify" | "setStatus"` while the list beside it grew, so `setTitle` and
    /// `setWidget` were filed as coverage gaps and answered with a refusal
    /// nobody was waiting for. Neither direction of that mistake produces an
    /// error — pi drops an unwanted reply in silence — so the guard has to be
    /// that the loop holds no opinion at all.
    #[test]
    fn the_read_loop_classifies_dialogs_only_through_the_lists() {
        let source = include_str!("pi.rs");
        let code = source
            .split("\n#[cfg(test)]")
            .next()
            .expect("there is always a first half");

        for method in dialog::BLOCKING.into_iter().chain(dialog::ANNOUNCEMENTS) {
            assert!(
                !code.contains(&format!("\"{method}\"")),
                "the read loop names {method} itself instead of asking `dialog`"
            );
        }
    }

    /// A Stop cannot leave a dialog registered behind it, however the two
    /// threads interleave.
    ///
    /// The reader registers dialogs and `Session::interrupt` drains them, on
    /// different threads and with no await between the check and the insert —
    /// so there is no scheduling point to reason from, only real parallelism.
    /// Checking the flag before taking the lock made those two separate steps,
    /// and a dialog landing between them outlived the Stop that had already
    /// reported itself done: a card raised by a run the reader had just ended,
    /// holding its extension open.
    ///
    /// Run rather than reasoned about, and against `register_dialog` itself
    /// rather than a copy of its ordering. The invariant is one sentence: once
    /// both halves have finished, nothing is left registered — either the insert
    /// landed before the drain and was drained, or the flag was visible and the
    /// insert was refused.
    #[test]
    fn a_stop_never_leaves_a_dialog_registered() {
        use crate::harness::claude_code::permissions::{PendingPermissions, PendingRequest, Reply};

        for round in 0..2_000 {
            let client = PiClient::detached();
            let pending: PendingPermissions = Default::default();

            let reader = {
                let client = client.clone();
                let pending = pending.clone();
                std::thread::spawn(move || {
                    register_dialog(
                        &client,
                        &pending,
                        "d-1",
                        PendingRequest {
                            tool_use_id: "d-1".to_string(),
                            tool_name: "confirm".to_string(),
                            input: serde_json::Value::Null,
                            options: Default::default(),
                            reply: Reply::PiDialog("confirm".to_string()),
                        },
                    )
                })
            };

            let stopper = {
                let client = client.clone();
                let pending = pending.clone();
                std::thread::spawn(move || {
                    // The order `Desk::cancel_outstanding` uses, and the
                    // order the argument rests on: the flag is stored before the
                    // lock is taken.
                    client.begin_stop();
                    let drained: Vec<_> = pending
                        .lock()
                        .expect("pending permissions mutex poisoned")
                        .drain()
                        .collect();
                    drained.len()
                })
            };

            let registered = reader.join().expect("reader thread");
            let drained = stopper.join().expect("stopper thread");

            assert!(
                pending.lock().unwrap().is_empty(),
                "round {round}: a dialog survived the Stop (registered {registered}, drained {drained})"
            );
            assert_eq!(
                registered, drained == 1,
                "round {round}: a registered dialog has to be the one drained"
            );
        }
    }

    /// Nothing here kills a pi except the one function allowed to.
    ///
    /// pi holds `~/.pi/agent/auth.json.lock` while it runs and a `SIGKILL`
    /// leaves it, so the cost of killing one is paid by the *next* pi, which
    /// waits the stale lock out for ~30s before answering anything. That is a
    /// rule with nothing enforcing it — a fourth teardown path reaching for
    /// `child.kill()` regresses in silence, and the symptom lands in a
    /// different session from the cause.
    ///
    /// So the rule is read off the source. The one permitted call is
    /// [`shutdown`]'s, after it has asked pi to leave and waited.
    #[test]
    fn only_shutdown_may_kill_a_pi() {
        let source = include_str!("pi.rs");
        // This module's own prose names the call it is banning, so read only
        // the half above it.
        let code = source
            .split_once("\n#[cfg(test)]")
            .map(|(code, _)| code)
            .expect("this file carries a test module");

        let kills = code.matches("child.kill()").count();

        assert_eq!(
            kills, 1,
            "every teardown goes through `shutdown`, which asks pi to exit \
             first — a kill anywhere else leaks the auth lock onto the next \
             spawn. Found {kills} `child.kill()` calls in this file."
        );
    }

    /// omp's background tasks die with it. They stayed listed as running, and a
    /// bot waiting on the task was never told its turn was over.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_dead_omp_takes_its_background_tasks_with_it() {
        let id = format!("omp-dead-{}", uuid::Uuid::now_v7());
        let (mut agent, stdout) = crate::harness::scripted::Agent::new(&id);
        let mut other = tokio::process::Command::new("cat").stdin(std::process::Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let client = PiClient::with_dialect(other.stdin.take().unwrap(), Dialect::Omp);
        let window = client.context_window();
        let mut tracker = StatusTracker::default();
        tracker.on_send();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![crate::events::BackgroundTask {
                task_id: "b1".into(),
                task_type: "subagent".into(),
                description: "explore".into(),
            }],
        });
        let status = Arc::new(Mutex::new(tracker));
        let desk = desk::open(&id, client.clone(), Default::default(), Default::default());

        agent.exit();
        read_stdout(stdout, client, id, "/".into(), status.clone(), Default::default(), Default::default(), Default::default(), window, desk, agent.sink())
            .await
            .unwrap();
        assert_eq!(agent.sends("background_tasks_changed", 1).await[0]["tasks"], serde_json::json!([]));
        assert_eq!(agent.sends("turn_completed", 1).await[0]["finalText"], "omp stopped before the turn finished");
        assert!(!status.lock().await.turn_in_flight());
    }
}
