//! One added ACP agent's child: spawned from its saved command, handshaken,
//! put on the reader's picks, and read.
//!
//! Plain ACP and nothing agent-specific, so it leans on what the agent says
//! about itself: `initialize`'s capabilities decide how a known conversation
//! is reopened (`session/resume`, else `session/load`, else a new one), and
//! the session's own options decide which model, level and mode can be set.
//! Dray's rules ride the first prompt, since ACP has no system prompt field.
//!
//! Bypass is Dray's to keep: where the agent has no mode for it, every ask is
//! answered allow from the read loop rather than drawn.

use super::elicitation;
use super::mapper::{self, AcpEvent, UpdateNotification};
use super::options::{self, Offered, Setter, Setting};
use super::AcpAgent;
use crate::attachments::PreparedImage;
use crate::events::{AgentEventPayload, ApprovalPolicy};
use crate::harness::acp::{self, Heard, PermissionChoice};
use crate::harness::claude_code::permissions::{rpc_request_id, PendingPermissions, PendingRequest, Reply};
use crate::harness::codex::rpc::{Incoming, RpcClient};
use crate::harness::rpc::AgentLines;
use crate::harness::{read_stderr, record_failure, record_unsupported_request, Harness};
use crate::models::{Effort, Model};
use crate::session::{QueuedMessages, Session, StatusTracker, Transport};
use crate::sink::Sink;
use crate::store::{self, next_seq_by_session_id};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdout, Command},
    sync::Mutex,
};

/// Dray's rules, sent ahead of the first prompt.
const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

/// The connection every write is addressed to. The read loop holds a clone.
#[derive(Clone, Debug)]
pub struct AcpSession {
    pub client: RpcClient,
    pub agent: &'static str,
    /// The agent's own session id, recorded on the index's `thread_id`.
    pub id: String,
    prompt_id: Arc<std::sync::Mutex<Option<i64>>>,
    /// Dray's rules, taken by the first prompt.
    rules: Arc<std::sync::Mutex<Option<String>>>,
    /// The rules a prompt in flight carries, put back if it fails: omp
    /// signed out fails the first one, and the retry must carry them.
    riding: Arc<std::sync::Mutex<Option<String>>>,
    /// Whether the read loop answers every ask itself.
    bypass: Arc<AtomicBool>,
    /// This session's own settings. The agent-wide cache in `options` holds
    /// what the agent offers; a current value there is another session's.
    offered: Arc<std::sync::Mutex<Offered>>,
    /// Whether a prompt sent mid-turn joins the running turn through
    /// `_session/steering`, which the agent advertises as
    /// `_meta.steering.supported` on `initialize` (omp, OpenCode 2).
    pub steers: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitAnswer {
    #[serde(default)]
    agent_capabilities: AgentCaps,
    #[serde(default, rename = "_meta")]
    meta: Value,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentCaps {
    #[serde(default)]
    load_session: bool,
    #[serde(default)]
    session_capabilities: Value,
    /// Read off `_meta` beside the capabilities, not inside them.
    #[serde(skip)]
    steers: bool,
}

impl AgentCaps {
    fn resumes(&self) -> bool {
        self.session_capabilities.get("resume").is_some_and(|v| !v.is_null())
    }
    fn closes(&self) -> bool {
        self.session_capabilities.get("close").is_some_and(|v| !v.is_null())
    }
    /// `session/fork`, still unstable in ACP, so only where advertised.
    fn forks(&self) -> bool {
        self.session_capabilities.get("fork").is_some_and(|v| !v.is_null())
    }
}

/// Whether each agent forks, as its last `initialize` said.
static FORKS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> =
    std::sync::LazyLock::new(Default::default);

/// Whether the agent can fork a conversation, asking it on a throwaway
/// connection where no handshake this run has said.
pub async fn forks(agent_id: &str) -> bool {
    if let Some(known) = FORKS.lock().unwrap().get(agent_id) {
        return *known;
    }
    if let Err(err) = probe(agent_id).await {
        eprintln!("[acp agent {agent_id} probe] {err:#}");
    }
    FORKS.lock().unwrap().get(agent_id).copied().unwrap_or(false)
}

/// Spawns a session's agent, opens or reopens its conversation and puts it on
/// the reader's picks.
#[allow(clippy::too_many_arguments)]
pub async fn init(
    session_id: &str,
    harness: Harness,
    model: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    cwd: &str,
    session_cwd: &str,
    is_new_session: bool,
    // On a fork's first send: its index entry already holds the parent's id.
    fork_from: Option<&str>,
    app: &Sink,
) -> Result<Session> {
    let agent_id = harness.acp_id().context("not an added agent")?;
    let agent = super::find(agent_id).await?;
    let seq_start = next_seq_by_session_id(session_id).await?;
    let recorded = if is_new_session {
        None
    } else {
        store::get_session_index_item(session_id).await?.and_then(|item| item.thread_id)
    };
    let rules = crate::bots::system_prompt(SYSTEM_PROMPT, session_id, session_cwd, harness).await;

    let dir = if std::path::Path::new(session_cwd).is_dir() { session_cwd } else { cwd };
    let (mut child, client, stdout) = spawn(&agent, dir, session_id).await?;
    let reader = Reader::start(AgentLines::new(stdout), &client, harness, session_id, session_cwd, seq_start, app);

    let reopen = match (recorded, fork_from) {
        (Some(id), Some(_)) => Reopen::Fork(id),
        (Some(id), None) => Reopen::Resume(id),
        (None, _) => Reopen::New,
    };
    let opened = open_session(&client, agent_id, Some(session_id), session_cwd, reopen, model, effort, permission_mode).await;
    let opened = match opened {
        Ok(opened) => opened,
        Err(error) => {
            kill_tree(&mut child).await;
            if error.is::<SignedOut>() {
                super::notify_changed(app);
                return Err(SignedOut(harness.label()).into());
            }
            return Err(error);
        }
    };
    let session = AcpSession {
        client,
        agent: agent_id,
        id: opened.id,
        prompt_id: Default::default(),
        rules: Arc::new(std::sync::Mutex::new((!opened.reopened).then_some(rules))),
        riding: Default::default(),
        bypass: Arc::new(AtomicBool::new(permission_mode == ApprovalPolicy::BypassPermissions)),
        offered: Arc::new(std::sync::Mutex::new(opened.offered)),
        steers: opened.steers,
    };
    let _ = reader.ready.send(session.clone());
    Ok(Session {
        id: session_id.to_string(),
        child,
        stdin: Transport::Acp(session),
        harness,
        model: model.map(|m| m.id.clone()).unwrap_or_default(),
        effort: opened.effort,
        permission_mode,
        launch_stance: permission_mode,
        fast: false,
        seq: reader.seq,
        status: reader.status,
        pending_permissions: reader.pending,
        queued: reader.queued,
    })
}

/// Starts the agent's own command in `dir`.
pub async fn spawn(agent: &AcpAgent, dir: &str, dray_id: &str) -> Result<(Child, RpcClient, ChildStdout)> {
    start(command(agent, dir, dray_id).await?, agent).await
}

async fn command(agent: &AcpAgent, dir: &str, dray_id: &str) -> Result<Command> {
    let bin = super::resolve(&agent.command)
        .await
        .with_context(|| format!("couldn't find {} on this machine", agent.command))?;
    let mut command = Command::new(&bin);
    if let Some(endpoint) = crate::orchestration::child_endpoint() {
        command.env("DRAY_ENDPOINT", endpoint);
    }
    command
        .args(&agent.args)
        .envs(&agent.env)
        .current_dir(dir)
        .env("DRAY_SESSION_ID", dray_id)
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    Ok(command)
}

async fn start(mut command: Command, agent: &AcpAgent) -> Result<(Child, RpcClient, ChildStdout)> {
    let mut child = command.spawn().with_context(|| format!("couldn't start {}", agent.label))?;

    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
        kill_tree(&mut child).await;
        anyhow::bail!("couldn't take {}'s pipes", agent.label);
    };
    let harness = agent.harness();
    tokio::spawn(async move {
        if let Err(error) = read_stderr(harness, stderr).await {
            eprintln!("Failed to read acp agent stderr: {error}");
        }
    });
    Ok((child, RpcClient::new(stdin), stdout))
}

struct Opened {
    id: String,
    effort: Option<Effort>,
    offered: Offered,
    /// Whether an existing conversation was reopened, which already holds
    /// Dray's rules.
    reopened: bool,
    steers: bool,
}

/// How a spawn reaches its conversation.
enum Reopen {
    New,
    /// The recorded conversation, carried on.
    Resume(String),
    /// A fork's first send: a copy of the parent's recorded conversation.
    Fork(String),
}

async fn handshake(client: &RpcClient, agent_id: &str) -> Result<AgentCaps> {
    let answer = client
        .request(
            "initialize",
            json!({
                "protocolVersion": 1,
                // No `fs` and no `terminal`: the agent uses its own tools.
                // `auth.terminal` is apart from them: Dray can run an agent's
                // terminal sign-in, and omp offers its own only when told so.
                // `elicitation.form` is what lets an agent ask the reader at
                // all: without it omp's ask tool, confirms and plan approval
                // answer themselves.
                "clientCapabilities": {"auth": {"terminal": true}, "elicitation": {"form": {}}},
                "clientInfo": {"name": "dray", "title": "Dray", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
        .await?;
    super::auth::remember(agent_id, super::auth::read(answer.get("authMethods")));
    let init = serde_json::from_value::<InitAnswer>(answer).unwrap_or_default();
    let mut caps = init.agent_capabilities;
    caps.steers = init.meta.pointer("/steering/supported").and_then(Value::as_bool) == Some(true);
    FORKS.lock().unwrap().insert(agent_id.to_string(), caps.forks());
    Ok(caps)
}

/// `session/new`, marking the agent signed out where it refuses for want of
/// a login, and signed in again where that is what refused before.
async fn new_session(client: &RpcClient, agent_id: &str, params: Value) -> Result<Value> {
    match client.request("session/new", params).await {
        Ok(answer) => {
            super::auth::opened(agent_id);
            Ok(answer)
        }
        Err(err) => {
            let text = format!("{err:#}");
            // An agent may name its sign-ins here rather than at `initialize`.
            if let Some(refused) = err.downcast_ref::<crate::harness::rpc::Refused<crate::harness::codex::rpc::RpcError>>() {
                remember_offered(agent_id, refused.error.data.as_ref());
            }
            if text.contains("(code -32000)") || super::auth::is_auth_error(None, &text) {
                super::auth::mark_signed_out(agent_id, true);
                return Err(SignedOut("The agent").into());
            }
            Err(err)
        }
    }
}

/// Takes in the sign-in methods an error's `data` lists, where it lists any.
fn remember_offered(agent_id: &str, data: Option<&Value>) {
    let methods = super::auth::read(data.and_then(|d| d.get("authMethods")));
    if !methods.is_empty() {
        super::auth::remember(agent_id, methods);
    }
}

/// An agent, by name, that refused to open a session for want of a login. Kept
/// a type up to the start's report, which reads no words.
#[derive(Debug)]
pub struct SignedOut(pub &'static str);

impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} isn't signed in. Sign in, then send again.", self.0)
    }
}

impl std::error::Error for SignedOut {}

/// `initialize`, then the conversation, then the reader's model, level and
/// stance on it. A new conversation's id is recorded before anything else.
#[allow(clippy::too_many_arguments)]
async fn open_session(
    client: &RpcClient,
    agent_id: &str,
    record: Option<&str>,
    session_cwd: &str,
    reopen: Reopen,
    model: Option<&Model>,
    effort: Option<Effort>,
    mode: ApprovalPolicy,
) -> Result<Opened> {
    let caps = handshake(client, agent_id).await?;
    let params = |id: Option<&str>| {
        let mut params = json!({"cwd": session_cwd, "mcpServers": []});
        if let Some(id) = id {
            params["sessionId"] = json!(id);
        }
        params
    };

    let recorded = match &reopen {
        Reopen::Resume(id) | Reopen::Fork(id) => Some(id.clone()),
        Reopen::New => None,
    };
    let method = match &reopen {
        // The copy opens already holding the parent's conversation, rules and
        // all. ACP's fork may replay that history ahead of its answer, which
        // the read loop drops: nothing is drawn before the session is handed
        // over, and Dray's own copied log is the transcript.
        Reopen::Fork(_) if caps.forks() => Some("session/fork"),
        Reopen::Fork(_) => anyhow::bail!("this agent can't fork a conversation"),
        Reopen::Resume(_) if caps.resumes() => Some("session/resume"),
        Reopen::Resume(_) if caps.load_session => Some("session/load"),
        _ => None,
    };
    let (id, answer, reopened) = match (method, recorded.as_deref()) {
        (Some("session/fork"), Some(parent)) => {
            let answer = client
                .request("session/fork", params(Some(parent)))
                .await
                .with_context(|| format!("couldn't fork conversation {parent}"))?;
            (minted_id(&answer)?, answer, true)
        }
        (Some(method), Some(id)) => match client.request(method, params(Some(id))).await {
            Ok(answer) => (id.to_string(), answer, true),
            // A conversation the agent lost is started over rather than left
            // unsendable; the transcript still shows what came before.
            Err(err) => {
                eprintln!("[acp agent {agent_id}] {method} {id}: {err:#}");
                let answer = new_session(client, agent_id, params(None)).await?;
                (minted_id(&answer)?, answer, false)
            }
        },
        _ => {
            let answer = new_session(client, agent_id, params(None)).await?;
            (minted_id(&answer)?, answer, false)
        }
    };
    if !reopened || recorded.as_deref() != Some(id.as_str()) {
        if let Some(session_id) = record {
            store::set_session_thread_id(session_id, &id).await?;
        }
    }
    let read = options::read(&answer);
    options::remember(agent_id, read.clone());
    // The agent's choices where this answer left a block out, never another
    // session's current value.
    let mut offered = options::known(agent_id).unwrap_or_default().choices_only();
    options::merge(&mut offered, read);

    if let Some(model) = model {
        let moved = apply_model(client, agent_id, &id, &offered, &model.arg).await?;
        options::merge(&mut offered, moved);
    }
    let effort = effort.filter(|level| options::levels(&offered).contains(level));
    if let Some(level) = effort {
        let moved = apply_level(client, agent_id, &id, &offered, level).await?;
        options::merge(&mut offered, moved);
    }
    let moved = apply_mode(client, agent_id, &id, &offered, mode).await?;
    options::merge(&mut offered, moved);
    Ok(Opened { id, effort, offered, reopened, steers: caps.steers })
}

fn minted_id(answer: &Value) -> Result<String> {
    answer
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .context("the agent answered session/new with no session id")
}

/// Moves one setting, by whichever route the agent offered it, and answers
/// what changed: the agent's reply, the setting moved to `value` where the
/// reply left it out (the older methods answer `{}`).
#[allow(clippy::too_many_arguments)]
async fn set(
    client: &RpcClient,
    agent_id: &str,
    session: &str,
    setting: &Setting,
    slot: fn(&mut Offered) -> &mut Option<Setting>,
    method: &str,
    key: &str,
    value: &str,
) -> Result<Offered> {
    let answer = match &setting.setter {
        Setter::Config(config) => {
            client
                .request("session/set_config_option", json!({"sessionId": session, "configId": config, "value": value}))
                .await?
        }
        Setter::Method => client.request(method, json!({"sessionId": session, key: value})).await?,
    };
    let mut moved = options::read(&answer);
    options::remember(agent_id, moved.clone());
    let own = slot(&mut moved);
    if own.is_none() {
        *own = Some(Setting { current: Some(value.to_string()), ..setting.clone() });
    }
    Ok(moved)
}

/// A model the agent didn't list is sent all the same: the agent judges what
/// it runs, and one refused says so rather than running on its default.
async fn apply_model(client: &RpcClient, agent_id: &str, session: &str, offered: &Offered, arg: &str) -> Result<Offered> {
    let Some(setting) = &offered.model else { return Ok(Offered::default()) };
    if setting.current.as_deref() == Some(arg) {
        return Ok(Offered::default());
    }
    set(client, agent_id, session, setting, |o| &mut o.model, "session/set_model", "modelId", arg).await
}

async fn apply_level(client: &RpcClient, agent_id: &str, session: &str, offered: &Offered, level: Effort) -> Result<Offered> {
    let Some(setting) = &offered.level else { return Ok(Offered::default()) };
    if setting.current.as_deref() == Some(level.as_arg()) {
        return Ok(Offered::default());
    }
    set(client, agent_id, session, setting, |o| &mut o.level, "", "", level.as_arg()).await
}

async fn apply_mode(client: &RpcClient, agent_id: &str, session: &str, offered: &Offered, stance: ApprovalPolicy) -> Result<Offered> {
    let Some(setting) = &offered.mode else { return Ok(Offered::default()) };
    let Some(wanted) = options::mode_for(agent_id, offered, stance) else { return Ok(Offered::default()) };
    if setting.current.as_deref() == Some(wanted.as_str()) {
        return Ok(Offered::default());
    }
    set(client, agent_id, session, setting, |o| &mut o.mode, "session/set_mode", "modeId", &wanted).await
}

impl AcpSession {
    /// Puts rules a failed prompt carried back for the next one.
    fn give_back_rules(&self, rules: Option<String>) {
        if let Some(rules) = rules {
            self.rules.lock().expect("acp rules poisoned").get_or_insert(rules);
        }
    }

    fn offered(&self) -> Offered {
        self.offered.lock().expect("acp offered poisoned").clone()
    }

    fn take(&self, moved: Offered) {
        options::merge(&mut self.offered.lock().expect("acp offered poisoned"), moved);
    }

    /// The agent moved its own mode — omp leaves plan once a plan is approved
    /// — so the next stance change is compared against where it really is.
    fn mode_moved(&self, current: &str) {
        if let Some(mode) = self.offered.lock().expect("acp offered poisoned").mode.as_mut() {
            mode.current = Some(current.to_string());
        }
    }

    /// Whether the agent sits on another mode than `stance` asks for, as after
    /// omp leaves plan on its own, so a send repeating the pick still sets it.
    pub fn mode_drifted(&self, stance: ApprovalPolicy) -> bool {
        options::drifted(self.agent, &self.offered(), stance)
    }
}

/// Moves a live session onto another model, sending the level again where
/// the agent dropped it.
pub async fn set_model(session: &AcpSession, model: &Model, effort: Option<Effort>) -> Result<Option<Effort>> {
    session.take(apply_model(&session.client, session.agent, &session.id, &session.offered(), &model.arg).await?);
    let offered = session.offered();
    let effort = effort.filter(|level| options::levels(&offered).contains(level));
    if let Some(level) = effort {
        session.take(apply_level(&session.client, session.agent, &session.id, &offered, level).await?);
    }
    Ok(effort)
}

pub async fn set_effort(session: &AcpSession, effort: Effort) -> Result<()> {
    session.take(apply_level(&session.client, session.agent, &session.id, &session.offered(), effort).await?);
    Ok(())
}

pub async fn set_permission_mode(session: &AcpSession, mode: ApprovalPolicy) -> Result<()> {
    session.bypass.store(mode == ApprovalPolicy::BypassPermissions, Ordering::SeqCst);
    session.take(apply_mode(&session.client, session.agent, &session.id, &session.offered(), mode).await?);
    Ok(())
}

/// Opens a turn. Sent with no waiter: the answer is the turn's end, which the
/// read loop settles on the id kept here.
pub async fn start_turn(session: &AcpSession, text: &str, images: &[PreparedImage]) -> Result<()> {
    let mut running = session.prompt_id.lock().expect("acp prompt id poisoned");
    // A slash command is one only at the prompt's start, so the rules wait for
    // the next prompt rather than going ahead of it.
    let rules = match is_command(text) {
        true => None,
        false => session.rules.lock().expect("acp rules poisoned").take(),
    };
    let text = match &rules {
        Some(rules) => format!("<dray-instructions>\n{rules}\n</dray-instructions>\n\n{text}"),
        None => text.to_string(),
    };
    let prompt = prompt_blocks(&text, images);
    let sent = session.client.request_detached("session/prompt", json!({"sessionId": session.id, "prompt": prompt}));
    match sent {
        Ok(id) => {
            *session.riding.lock().expect("acp rules poisoned") = rules;
            *running = Some(id);
            Ok(())
        }
        Err(err) => {
            session.give_back_rules(rules);
            Err(err)
        }
    }
}

fn is_command(text: &str) -> bool {
    text.trim_start().strip_prefix('/').is_some_and(|rest| rest.starts_with(|c: char| c.is_alphanumeric()))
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

/// Hands a prompt to the running turn, where the agent advertises it. See
/// [`acp::steer`].
pub async fn steer(session: &AcpSession, text: &str, images: &[PreparedImage]) -> Result<bool> {
    let running = || session.prompt_id.lock().expect("acp prompt id poisoned").is_some();
    acp::steer(&session.client, &session.id, prompt_blocks(text, images), running).await
}

/// Stops the running turn; the agent answers the prompt `cancelled`.
pub fn cancel(session: &AcpSession) -> Result<()> {
    session.client.notify("session/cancel", json!({"sessionId": session.id}))
}

/// Kills the child and everything it started.
pub async fn kill_tree(child: &mut Child) {
    if let Some(root) = child.id() {
        crate::local_servers::kill_descendants(root).await;
    }
    let _ = child.kill().await;
}

/// The shell line that runs `method`, a terminal sign-in, on this machine:
/// the agent's own command and args with the method's after them, and the
/// dirs its spawns put on `PATH` ahead of the shell's own, since a terminal's
/// shell may lack them.
pub async fn sign_in_line(agent: &AcpAgent, method: &super::auth::AuthMethod) -> Result<String> {
    let bin = super::resolve(&agent.command)
        .await
        .with_context(|| format!("Couldn't find {} on this machine", agent.command))?;
    let words = sign_in_words(&bin, agent, method);
    let path = path_word(&crate::harness::agent_dirs(&bin));
    if agent.env.is_empty() && method.env.is_empty() {
        let line = super::auth::shell_line(&words);
        return Ok(match path {
            Some(path) => format!("env PATH={path} {line}"),
            None => line,
        });
    }
    // An env value may be a key. Typed into the shell it would sit in its
    // history and the terminal's replay, so it goes in an owner-only script
    // that deletes itself as it starts, and only the script's path is typed.
    let env = agent.env.iter().chain(method.env.iter()).map(|(k, v)| (k.as_str(), v.as_str()));
    let script = launcher(path.as_deref(), env, &words)?;
    let file = super::install_root().await?.join(format!("sign-in-{}.sh", uuid::Uuid::new_v4().simple()));
    write_private(&file, &script).await?;
    Ok(super::auth::shell_line(&["sh".to_string(), file.to_string_lossy().into_owned()]))
}

/// What a terminal sign-in runs: `bin`, the agent's own args, then the
/// method's. An agent run as `node agent.js` signs in as
/// `node agent.js --login`, never `node --login`.
fn sign_in_words(bin: &std::path::Path, agent: &AcpAgent, method: &super::auth::AuthMethod) -> Vec<String> {
    std::iter::once(bin.to_string_lossy().into_owned())
        .chain(agent.args.iter().cloned())
        .chain(method.args.iter().cloned())
        .collect()
}

/// `dirs` ahead of the shell's own `$PATH`, as one shell word, or `None` with
/// none to add. The shell's `PATH` is expanded where the line runs rather
/// than copied in, which kept the server's whole `PATH` in every line.
fn path_word(dirs: &[std::path::PathBuf]) -> Option<String> {
    let joined = std::env::join_paths(dirs).ok().filter(|j| !j.is_empty())?;
    Some(format!("{}:\"$PATH\"", super::auth::shell_line(&[joined.to_string_lossy().into_owned()])))
}

/// A script that deletes itself, puts `path` (a [`path_word`]) ahead of
/// `PATH`, sets `env` and runs `words`.
fn launcher<'a>(path: Option<&str>, env: impl Iterator<Item = (&'a str, &'a str)>, words: &[String]) -> Result<String> {
    let mut script = String::from("rm -f -- \"$0\"\n");
    if let Some(path) = path {
        script.push_str(&format!("export PATH={path}\n"));
    }
    for (k, v) in env {
        anyhow::ensure!(k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "{k} isn't a variable name");
        script.push_str(&format!("export {k}={}\n", super::auth::shell_line(&[v.to_string()])));
    }
    script.push_str(&format!("exec {}\n", super::auth::shell_line(words)));
    Ok(script)
}

/// Writes `text` readable by this user alone, from its first byte.
async fn write_private(file: &std::path::Path, text: &str) -> Result<()> {
    let mut open = tokio::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    open.mode(0o600);
    let mut out = open.open(file).await?;
    tokio::io::AsyncWriteExt::write_all(&mut out, text.as_bytes()).await?;
    Ok(())
}

/// Asks the agent to sign itself in by `method`, an `agent` method, on a
/// throwaway connection.
pub async fn authenticate(agent: &AcpAgent, method_id: &str) -> Result<()> {
    let dir = std::env::temp_dir();
    let (mut child, client, stdout) = spawn(agent, &dir.to_string_lossy(), "sign-in").await?;
    let reader = tokio::spawn({
        let client = client.clone();
        async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = client.accept(&line).await;
            }
            client.fail_pending();
        }
    });
    let id = agent.id.clone();
    let done = async {
        handshake(&client, &id).await?;
        // A browser sign-in waits on the reader, so it gets a few minutes
        // where every other request gets the client's usual bound.
        client.request_within("authenticate", json!({"methodId": method_id}), SIGN_IN_WAIT).await
    };
    let answer = tokio::time::timeout(SIGN_IN_WAIT + Duration::from_secs(30), done).await;
    kill_tree(&mut child).await;
    reader.abort();
    answer.map_err(|_| anyhow::anyhow!("{} didn't finish signing in", agent.label))??;
    Ok(())
}

const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

/// Opens a throwaway session to learn what the agent offers, for a picker
/// drawn before any session exists. Runs in the agent's own install folder.
pub async fn probe(agent_id: &str) -> Result<Offered> {
    let dir = super::install_root().await?.join(agent_id).join("probe");
    tokio::fs::create_dir_all(&dir).await?;
    let (offered, commands) = throwaway(agent_id, &dir.to_string_lossy(), None).await?;
    super::commands::remember(agent_id, &dir.to_string_lossy(), &commands);
    Ok(offered)
}

/// The commands a session in `cwd` is offered. Opened there only where the
/// agent can close it again (omp drops a closed session never prompted), so a
/// probe leaves no conversation in the reader's own list; else in the
/// agent's install folder, whose list holds its built-ins all the same.
pub async fn probe_commands(agent_id: &str, cwd: &str) -> Result<Vec<Value>> {
    // One at a time: the picker asks on every keystroke's re-render.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let dir = super::install_root().await?.join(agent_id).join("probe");
    tokio::fs::create_dir_all(&dir).await?;
    let (offered, commands) = throwaway(agent_id, &dir.to_string_lossy(), Some(cwd)).await?;
    options::remember(agent_id, offered);
    Ok(commands)
}

/// Spawns the agent in `dir`, opens a session (in `cwd` where given and the
/// agent closes sessions, else in `dir`), and answers its options and the
/// commands it published, closing the session where it can.
async fn throwaway(agent_id: &str, dir: &str, cwd: Option<&str>) -> Result<(Offered, Vec<Value>)> {
    let agent = super::find(agent_id).await?;
    let mut command = command(&agent, dir, "probe").await?;
    crate::keyring::keep_quiet(&mut command).await;
    let (mut child, client, stdout) = start(command, &agent).await?;
    let published: Arc<std::sync::Mutex<Option<Vec<Value>>>> = Default::default();
    let landed = Arc::new(tokio::sync::Notify::new());
    let reader = tokio::spawn({
        let (client, published, landed) = (client.clone(), published.clone(), landed.clone());
        async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match client.accept(&line).await {
                    Incoming::Request { id, .. } => {
                        let _ = client.respond_err(id, -32601, "This client cannot answer that request yet.");
                    }
                    Incoming::Notification { params, .. } => {
                        let update = params.get("update");
                        if update.and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str) == Some("available_commands_update") {
                            let list = update.and_then(|u| u.get("availableCommands")).and_then(Value::as_array).cloned();
                            *published.lock().unwrap() = Some(list.unwrap_or_default());
                            landed.notify_one();
                        }
                    }
                    _ => {}
                }
            }
            client.fail_pending();
        }
    });
    let asked = tokio::time::timeout(Duration::from_secs(45), async {
        let caps = handshake(&client, agent_id).await?;
        let at = cwd.filter(|_| caps.closes()).unwrap_or(dir);
        let answer = new_session(&client, agent_id, json!({"cwd": at, "mcpServers": []})).await?;
        // The list follows the answer, if the agent sends one at all.
        if cwd.is_some() && published.lock().unwrap().is_none() {
            let _ = tokio::time::timeout(Duration::from_secs(3), landed.notified()).await;
        }
        if caps.closes() {
            if let Some(id) = answer.get("sessionId").and_then(Value::as_str) {
                let _ = tokio::time::timeout(Duration::from_secs(3), client.request("session/close", json!({"sessionId": id}))).await;
            }
        }
        anyhow::Ok(options::read(&answer))
    })
    .await;
    kill_tree(&mut child).await;
    reader.abort();
    let offered = asked.context("the agent took too long to answer")??;
    let commands = published.lock().unwrap().take().unwrap_or_default();
    Ok((offered, commands))
}

struct Reader {
    ready: tokio::sync::oneshot::Sender<AcpSession>,
    pending: PendingPermissions,
    seq: Arc<AtomicU64>,
    status: Arc<Mutex<StatusTracker>>,
    queued: QueuedMessages,
}

impl Reader {
    fn start(
        lines: AgentLines,
        client: &RpcClient,
        harness: Harness,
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
            harness,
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
                eprintln!("Failed to read acp agent stdout: {error}");
            }
        });
        reader
    }
}

struct ReaderHandles {
    client: RpcClient,
    harness: Harness,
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
            harness: self.harness,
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
    ready: tokio::sync::oneshot::Receiver<AcpSession>,
) -> Result<()> {
    let mut mapper = mapper::Mapper::new(handles.session_id.clone(), handles.harness, handles.seq.clone());
    let mut ready = Some(ready);
    let mut transport: Option<Transport> = None;
    let label = handles.harness.label();

    loop {
        let promptless = || match &transport {
            Some(Transport::Acp(session)) => {
                mapper.between_steps()
                    && session.prompt_id.lock().expect("acp prompt id poisoned").is_none()
                    && handles.pending.lock().expect("pending permissions mutex poisoned").is_empty()
            }
            _ => false,
        };
        let line = match acp::hear(&mut lines, "acp agent", promptless()).await {
            Heard::Line(line) => line,
            Heard::Ended => break,
            // A steer handed it a prompt while it was quiet.
            Heard::Quiet if !promptless() => continue,
            Heard::Quiet => {
                let done = AcpEvent::PromptDone(Box::new(mapper::PromptResponse {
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

        if transport.is_none() {
            if let Some(rx) = &mut ready {
                match rx.try_recv() {
                    Ok(session) => {
                        transport = Some(Transport::Acp(session));
                        ready = None;
                    }
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => ready = None,
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                }
            }
        }
        let session = match &transport {
            Some(Transport::Acp(session)) => Some(session.clone()),
            _ => None,
        };

        let event = match session.as_ref().and_then(|s| prompt_answer(s, &line, label)) {
            Some(done) => done,
            None => match handles.client.accept(&line).await {
                Incoming::Notification { method, params } => {
                    if method == acp::CANCEL_REQUEST {
                        // The agent took an open card back, a Stop mid-ask.
                        if let Some(decided) = acp::withdraw(&handles.client, &handles.pending, &params) {
                            let _ = handles.app.emit("agent_event", &mapper.synthesize(decided));
                        }
                        continue;
                    }
                    // URL-mode elicitation's close, which Dray never offers.
                    if method == "elicitation/complete" {
                        continue;
                    }
                    if method != "session/update" {
                        record_failure(handles.harness, &handles.session_id, "unknown_method", &method, &line).await;
                        continue;
                    }
                    let note: UpdateNotification = match serde_json::from_value(params) {
                        Ok(note) => note,
                        Err(err) => {
                            record_failure(handles.harness, &handles.session_id, "map", &err.to_string(), &line).await;
                            continue;
                        }
                    };
                    // Published just after `session/new` answers, ahead of the
                    // session reaching this loop, so read before that check. A
                    // child hosts one conversation, so any id's list is its.
                    if let mapper::Update::AvailableCommandsUpdate { available_commands } = &note.update {
                        if let Some(agent) = handles.harness.acp_id() {
                            super::commands::remember(agent, &handles.session_cwd, available_commands);
                        }
                        continue;
                    }
                    let Some(session) = &session else { continue };
                    if note.session_id != session.id {
                        continue;
                    }
                    match &note.update {
                        mapper::Update::ConfigOptionUpdate { config_options } => {
                            let moved = options::read(&json!({"configOptions": config_options}));
                            options::remember(session.agent, moved.clone());
                            session.take(moved);
                            continue;
                        }
                        mapper::Update::SessionInfoUpdate { title: Some(title) } => {
                            note_title(&handles, title).await;
                            continue;
                        }
                        mapper::Update::CurrentModeUpdate { current_mode_id } if !current_mode_id.is_empty() => {
                            session.mode_moved(current_mode_id);
                            continue;
                        }
                        mapper::Update::Unknown => {
                            let kind = serde_json::from_str::<Value>(&line)
                                .ok()
                                .and_then(|v| v.pointer("/params/update/sessionUpdate")?.as_str().map(str::to_string))
                                .unwrap_or_default();
                            record_failure(handles.harness, &handles.session_id, "unknown_subtype", &kind, &line).await;
                            continue;
                        }
                        _ => {}
                    }
                    AcpEvent::Update(note.update)
                }
                Incoming::Request { id, method, params } => {
                    answer_request(&handles, &mut mapper, transport.as_ref(), session.as_ref(), id, &method, params, &line)
                        .await;
                    continue;
                }
                Incoming::Response { id, matched: false } => {
                    let detail = format!("no caller waiting on id {id}");
                    record_failure(handles.harness, &handles.session_id, "stray_response", &detail, &line).await;
                    continue;
                }
                Incoming::Response { .. } | Incoming::Foreign => continue,
                Incoming::Malformed => {
                    record_failure(handles.harness, &handles.session_id, "parse", "not a JSON-RPC message", &line).await;
                    continue;
                }
            },
        };

        if let Some(agent) = handles.harness.acp_id() {
            let moved = match &event {
                AcpEvent::PromptFailed { auth: true, .. } => super::auth::mark_signed_out(agent, false),
                AcpEvent::PromptDone(_) => super::auth::mark_signed_in(agent),
                _ => false,
            };
            if moved {
                super::notify_changed(&handles.app);
            }
        }
        let Some(transport) = transport.as_ref() else { continue };
        let ingest = handles.ingest(transport);
        for agent_event in mapper.map(event) {
            crate::session::ingest(&ingest, agent_event, &handles.app).await;
        }
    }

    handles.client.fail_pending();

    if let Some(transport @ Transport::Acp(session)) = transport.as_ref() {
        let outstanding = session.prompt_id.lock().expect("acp prompt id poisoned").take().is_some();
        crate::session::strand_queue_on_exit(&handles.session_id, handles.harness, &handles.queued, &handles.seq, &handles.app)
            .await;
        if outstanding {
            let ingest = handles.ingest(transport);
            let failed = AcpEvent::PromptFailed {
                message: format!("{label} exited before finishing this turn."),
                auth: false,
            };
            for agent_event in mapper.map(failed) {
                crate::session::ingest(&ingest, agent_event, &handles.app).await;
            }
        }
    }

    crate::session::settle_dead_child(
        &handles.session_id,
        handles.harness,
        &handles.seq,
        &handles.status,
        &handles.queued,
        &format!("{label} stopped before the turn finished"),
        &handles.app,
    )
    .await;
    Ok(())
}

async fn note_title(handles: &ReaderHandles, title: &str) {
    let title = title.trim();
    // pi-acp titles a session off its first prompt, which opens with Dray's
    // rules; Dray's own title off the reader's words stands instead.
    if title.is_empty() || title.contains("<dray-instructions>") {
        return;
    }
    if let Ok(Some(_)) = store::set_session_title(&handles.session_id, title).await {
        let payload = json!({"sessionId": handles.session_id, "title": title, "titleLocked": false});
        let _ = handles.app.emit("session_title", payload);
    }
}

/// The running prompt's answer, where `line` is it. Clears the id, so a Stop
/// pressed after the answer names nothing.
fn prompt_answer(session: &AcpSession, line: &str, label: &str) -> Option<AcpEvent> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("method").is_some() {
        return None;
    }
    let id = value.get("id").and_then(Value::as_i64)?;
    let mut running = session.prompt_id.lock().expect("acp prompt id poisoned");
    if *running != Some(id) {
        return None;
    }
    *running = None;
    let riding = session.riding.lock().expect("acp rules poisoned").take();

    if let Some(error) = value.get("error") {
        session.give_back_rules(riding);
        remember_offered(session.agent, error.get("data"));
        let message = super::auth::error_text(error).unwrap_or_else(|| format!("{label} could not run this prompt"));
        let auth = super::auth::is_auth_error(error.get("code").and_then(Value::as_i64), &message);
        return Some(AcpEvent::PromptFailed { message, auth });
    }
    let response = value
        .get("result")
        .cloned()
        .and_then(|r| serde_json::from_value(r).ok())
        .unwrap_or_default();
    Some(AcpEvent::PromptDone(Box::new(response)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PermissionRequest {
    #[serde(default)]
    tool_call: mapper::ToolCall,
    #[serde(default)]
    options: Vec<PermissionChoice>,
}

/// Answers one request from the agent: a permission becomes a card, or under
/// Bypass is allowed at once; anything else is refused so the turn moves on.
#[allow(clippy::too_many_arguments)]
async fn answer_request(
    handles: &ReaderHandles,
    mapper: &mut mapper::Mapper,
    transport: Option<&Transport>,
    session: Option<&AcpSession>,
    rpc_id: i64,
    method: &str,
    params: Value,
    line: &str,
) {
    if method == "elicitation/create" {
        if let Err(why) = raise_question(handles, mapper, rpc_id, &params, line) {
            record_unsupported_request(handles.harness, &handles.session_id, method, &why.to_string(), line).await;
            // `cancel` is the reader dismissing the form: the turn moves on.
            let _ = handles.client.respond(rpc_id, json!({"action": "cancel"}));
        }
        return;
    }
    if method != "session/request_permission" {
        record_unsupported_request(handles.harness, &handles.session_id, method, "", line).await;
        let _ = handles.client.respond_err(rpc_id, -32601, "This client cannot answer that request yet.");
        return;
    }
    let request: PermissionRequest = match serde_json::from_value(params) {
        Ok(request) => request,
        Err(err) => {
            record_unsupported_request(handles.harness, &handles.session_id, method, &err.to_string(), line).await;
            let _ = handles.client.respond(rpc_id, json!({"outcome": {"outcome": "cancelled"}}));
            return;
        }
    };
    if session.is_some_and(|s| s.bypass.load(Ordering::SeqCst)) {
        let allow = request
            .options
            .iter()
            .find(|o| o.kind == "allow_once")
            .or_else(|| request.options.iter().find(|o| o.kind.starts_with("allow")));
        if let Some(allow) = allow {
            let _ = handles
                .client
                .respond(rpc_id, json!({"outcome": {"outcome": "selected", "optionId": allow.option_id}}));
            return;
        }
    }

    // The row first, so the card sits under it.
    if let Some(transport) = transport {
        let ingest = handles.ingest(transport);
        for event in mapper.draw_for_card(request.tool_call.clone()) {
            crate::session::ingest(&ingest, event, &handles.app).await;
        }
    }
    let call = &request.tool_call;
    let kind = call.kind.unwrap_or_default();
    let name = call
        .name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| kind.name().to_string());
    let prefix = handles.harness.wire_name().replace(':', "-");
    let (pending, offered) = acp::pending_for(&prefix, &call.tool_call_id, &name, &request.options, rpc_id);
    let input = mapper
        .running_input(&call.tool_call_id)
        .unwrap_or_else(|| mapper::tool_input(call));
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
        title: call.title.clone().filter(|t| !t.is_empty()),
        description: None,
        input,
        blocked_path: path,
        decision_reason: None,
        decision_reason_type: None,
        agent_id: None,
        options: offered,
    });
    // Emitted, never logged: only the child that asked can answer.
    let _ = handles.app.emit("agent_event", &event);
}

/// Holds an elicitation form and draws the question card. Asked under Bypass
/// too: a question is the reader's to answer, never a permission to grant.
/// The pending entry's `input` is what [`elicitation::answer`] maps the
/// answers back with.
fn raise_question(handles: &ReaderHandles, mapper: &mapper::Mapper, rpc_id: i64, params: &Value, line: &str) -> Result<()> {
    let (questions, lookup) = elicitation::read(params, line).context("a form the question card cannot draw")?;
    let tool_use_id = params.get("toolCallId").and_then(Value::as_str).unwrap_or_default().to_string();
    let request_id = rpc_request_id();
    handles.pending.lock().expect("pending permissions mutex poisoned").insert(
        request_id.clone(),
        PendingRequest {
            tool_use_id: tool_use_id.clone(),
            tool_name: "question".to_string(),
            input: lookup,
            options: Default::default(),
            reply: Reply::Rpc(rpc_id),
        },
    );
    let event = mapper.synthesize(AgentEventPayload::QuestionsAsked {
        request_id,
        tool_use_id,
        questions,
    });
    // Emitted, never logged: only the child that asked can answer.
    handles.app.emit("agent_event", &event)?;
    Ok(())
}

/// Checks a typed command speaks ACP and answers the agent to save, named as
/// it names itself in `initialize`.
pub async fn check_custom(line: &str) -> Result<AcpAgent> {
    let (program, args, env) = super::parse_command(line)?;
    if super::resolve(&program).await.is_none() {
        anyhow::bail!("Couldn't find {program} on this machine");
    }
    let taken = super::list().await;
    let mut agent = AcpAgent {
        id: super::custom_id(&program, &taken),
        label: program.clone(),
        command: program,
        args,
        env,
        version: None,
        from_registry: false,
        icon: None,
    };
    let dir = std::env::temp_dir();
    let (mut child, client, stdout) = spawn(&agent, &dir.to_string_lossy(), "check").await?;
    let reader = tokio::spawn({
        let client = client.clone();
        async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = client.accept(&line).await;
            }
            client.fail_pending();
        }
    });
    let answer = tokio::time::timeout(
        Duration::from_secs(20),
        client.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "dray", "title": "Dray", "version": env!("CARGO_PKG_VERSION")}}),
        ),
    )
    .await;
    kill_tree(&mut child).await;
    reader.abort();
    let answer = answer
        .map_err(|_| anyhow::anyhow!("{} didn't answer as an ACP agent", agent.command))?
        .map_err(|_| anyhow::anyhow!("{} didn't answer as an ACP agent", agent.command))?;
    let info = answer.get("agentInfo");
    let named = info
        .and_then(|i| i.get("title").or_else(|| i.get("name")))
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty());
    if let Some(name) = named {
        agent.label = name.trim().to_string();
    }
    Ok(agent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The launcher runs the sign-in with the agent's env and leaves nothing:
    /// a key reaches the command, never the line a shell would keep.
    #[test]
    fn a_launcher_carries_env_and_deletes_itself() {
        let dir = std::env::temp_dir().join(format!("dray-launch-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("go.sh");
        let words = vec!["sh".to_string(), "-c".to_string(), "printf %s \"$KEY\"".to_string()];
        let script = launcher(None, [("KEY", "it's s3cret")].into_iter(), &words).unwrap();
        std::fs::write(&file, script).unwrap();
        let out = std::process::Command::new("sh").arg(&file).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "it's s3cret");
        assert!(!file.exists());
        assert!(launcher(None, [("A;B", "x")].into_iter(), &words).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #2264: an agent run as `node agent.js` signed in as `node --login`.
    #[test]
    fn a_sign_in_keeps_the_agents_own_args() {
        let agent = AcpAgent {
            id: "stub".into(),
            label: "Stub".into(),
            command: "node".into(),
            args: vec!["/opt/stub/agent.js".into(), "--acp".into()],
            env: Default::default(),
            version: None,
            from_registry: false,
            icon: None,
        };
        let method = super::super::auth::read(Some(&serde_json::json!([
            {"type": "terminal", "id": "login", "name": "Log in", "args": ["--login"]}
        ])))
        .remove(0);
        let words = sign_in_words(std::path::Path::new("/usr/bin/node"), &agent, &method);
        assert_eq!(words, ["/usr/bin/node", "/opt/stub/agent.js", "--acp", "--login"]);
    }

    /// The line adds the agent's dirs ahead of the shell's own `PATH`, which
    /// it expands where it runs instead of carrying the server's.
    #[test]
    #[cfg(unix)]
    fn a_sign_in_path_leads_the_shells_own() {
        let dirs = [std::path::PathBuf::from("/a b/bin"), std::path::PathBuf::from("/c/bin")];
        let word = path_word(&dirs).unwrap();
        assert_eq!(word, r#"'/a b/bin:/c/bin':"$PATH""#);
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("env PATH={word} /bin/sh -c 'printf %s \"$PATH\"'"))
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "/a b/bin:/c/bin:/usr/bin:/bin");
        assert_eq!(path_word(&[]), None);
    }

    /// Words landing after the prompt was answered, a Stop's stragglers, open a
    /// turn no answer will ever close: it ran until the app restarted, holding
    /// every later prompt in the queue.
    #[cfg(unix)]
    #[tokio::test]
    async fn words_after_the_answer_do_not_run_forever() {
        let id = format!("acp-late-{}", uuid::Uuid::now_v7());
        let (mut agent, stdout) = crate::harness::scripted::Agent::new(&id);
        let client = RpcClient::over(tokio::sync::mpsc::unbounded_channel().0);
        let harness = Harness::Acp("goose");
        let session = AcpSession {
            client: client.clone(),
            agent: "goose",
            id: "s1".into(),
            prompt_id: Arc::new(std::sync::Mutex::new(Some(7))),
            rules: Default::default(),
            riding: Default::default(),
            bypass: Default::default(),
            offered: Default::default(),
            steers: false,
        };
        let status: Arc<Mutex<StatusTracker>> = Default::default();
        let (ready, ready_rx) = tokio::sync::oneshot::channel();
        let _ = ready.send(session);
        let handles = ReaderHandles {
            client,
            harness,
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
        agent.turn_closes(&status).await;
        assert!(agent.sent("assistant_text").iter().any(|e| e["text"] == "late"));
        agent.exit();
        reader.await.unwrap().unwrap();
    }
}
