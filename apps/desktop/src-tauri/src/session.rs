use crate::{
    attachments,
    events::{
        AgentEvent, AgentEventPayload, ApprovalPolicy, ErrorSource, ImageRef,
        MessageSender, PermissionBehavior, TurnStatus,
    },
    git,
    harness::{
        claude_code::{
            self,
            control::{ControlLine, ControlRequest, FlagSettings},
            permissions::{answer_response, decision_response, withdraw_all, PendingPermissions, Reply},
        },
        fx::DeferredControls,
        FastMode,
    },
    issues::{self, IssueRef},
    models::{find_model, resolve_effort, runs_on, Effort, Model, ModelId},
    store::{
        append_or_hold, append_session_event, append_session_index_item, clear_fork_from, copy_session_log, set_session_claude_id,
        delete_session, get_session_index_item, link_session_issue, list_session_events, next_seq_by_session_id,
        relocate_session_to_project, resolve_unclaimed_worktree_name, set_session_status,
        touch_session_index_item, worktree_path, SessionIndexItem, SessionSnapshot, SessionStatus,
    },
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;
use uuid::Uuid;

// `Harness` is defined in `crate::harness`; re-exported so existing
// `crate::session::Harness` imports keep working.
pub use crate::harness::Harness;
use crate::harness::warm;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::{Duration, Instant},
};
use crate::sink::Sink;
use tokio::{
    io::AsyncWriteExt,
    process::{Child, ChildStdin},
    sync::Mutex,
};

/// Emitted as `session_status` when a session's status changes, so the sidebar
/// and composer update without a refetch. Like `SessionTitleEvent`, this is not
/// an `AgentEvent`: it's derived state, and must never reach the `.jsonl` log.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SessionStatusEvent {
    pub session_id: String,
    pub status: SessionStatus,
    /// The entry's `modified` as the status write left it — completion bumps it,
    /// and the sidebar orders by it, so a session finishing has to move to the
    /// top without a refetch. `None` only when the id is no longer indexed.
    pub modified: Option<String>,
}

/// Emitted as `prompt_suggestion`: the harness's guess at the reader's next
/// prompt, which the composer draws as ghost text. Never logged; `serve.rs`'s
/// `Live` holds each session's latest, and the session going `in_progress`
/// retires it there and on every client alike.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PromptSuggestionEvent {
    pub session_id: String,
    pub text: String,
}

/// Tells every client `session_id`'s suggested next prompt.
pub fn publish_suggestion(session_id: &str, text: &str, app: &Sink) {
    let event = PromptSuggestionEvent { session_id: session_id.to_string(), text: text.to_string() };
    if let Err(e) = app.emit("prompt_suggestion", &event) {
        eprintln!("[suggestion emit err] {e}");
    }
}

/// Settings' Prompt suggestions switch, as this server holds it.
pub async fn prompt_suggestions() -> bool {
    crate::settings::read().await.prompt_suggestions
}

/// Turns prompt suggestions on or off here, live children included, and tells
/// every client, whose composers stop drawing the ones they hold.
pub async fn set_prompt_suggestions(on: bool) -> Result<bool, String> {
    crate::settings::update(|s| s.prompt_suggestions = on).await.map_err(|e| format!("{e:#}"))?;
    crate::serve::HUB.publish("prompt_suggestions_changed", &serde_json::Value::Bool(on));
    // Off the reply: a slot mid-send holds its lock for seconds.
    tokio::spawn(manager().pause_suggestions(!on));
    Ok(on)
}

/// Emitted as `session_serving` when the serving sweep's verdict on a session
/// changes. Derived state like [`SessionStatusEvent`], never logged.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SessionServingEvent {
    pub session_id: String,
    /// The ports the session's background shells listen on, where those
    /// servers are all it has left running: the turn is over and nothing will
    /// wake the agent, so it waits on the reader. Empty otherwise. Holds for
    /// the current task set alone; a new one drops it.
    pub ports: Vec<u16>,
}

/// A prompt typed while a turn was running, held here until the turn reaches a
/// point where handing it to the CLI costs nothing.
///
/// It is *not* logged while it waits, and that is what makes cancelling it
/// clean: the log is append-only, so a queued message written on arrival could
/// only be retracted with a tombstone event. Held here instead, a cancel leaves
/// no trace at all. What the reader typed waits in a file of its own beside it
/// (`store::save_queue`), so a stop loses nothing either.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    pub id: String,
    pub session_id: String,
    /// The raw prompt. Attachments are resolved at flush rather than now, so
    /// what the composer gets back on a cancel is what the user typed.
    pub text: String,
    pub attachment_paths: Vec<String>,
    /// Held with the prompt rather than looked up at flush: a relayed message
    /// can wait out a long turn, and the sending session may be renamed or
    /// deleted before the boundary that delivers it.
    #[serde(default)]
    pub from: Option<MessageSender>,
    /// Resolved when the prompt was typed, not at flush, for `from`'s reason:
    /// a held prompt can wait out a long turn, and re-reading the tracker at
    /// the boundary would put a network call — and its failure — inside the
    /// flush.
    #[serde(default)]
    pub issues: Vec<IssueRef>,
    /// Dray's own prompt, which nobody typed: a bot's kickoff or review, or a
    /// reaction told to the agent. No client draws it and a cancel never takes
    /// it back, as its logged event draws nothing either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Where it was typed, for the tag the flush hands the agent. Held here
    /// only: no client draws it.
    #[serde(skip)]
    #[ts(skip)]
    pub origin: Option<Origin>,
}

/// The device a reader typed a prompt on, named to the agent so it can fit its
/// reply to the screen. Each client sends its own with `send_msg`; Dray's own
/// prompts, relays and the CLI send none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Mac,
    Windows,
    Linux,
    Iphone,
    Ipad,
    Android,
    Island,
    /// A name from a newer client. Read as no device rather than failing the send.
    #[serde(other)]
    Other,
}

impl Device {
    fn name(self) -> Option<&'static str> {
        Some(match self {
            Device::Mac => "Mac app",
            Device::Windows => "Windows app",
            Device::Linux => "Linux app",
            Device::Iphone => "iPhone",
            Device::Ipad => "iPad",
            Device::Android => "Android",
            Device::Island => "Island",
            Device::Other => return None,
        })
    }
}

/// Where a reader typed a prompt and, in a bot's chat, their local time then,
/// told to the agent in one tag after the prompt. Also what it replies to,
/// riding here so a message queued behind a turn keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub device: Device,
    /// `14:32`, or `Nov 25 09:10` where the reader's date is not `today`.
    pub time: Option<String>,
    pub reply: Option<crate::events::ReplyRef>,
    /// The kind of client it was sent from, for the turn it opens
    /// ([`crate::analytics::note_turn_client`]). Never named to the agent.
    pub client: Option<crate::analytics::Client>,
}

impl Origin {
    /// `sent_at` is the client's own clock with its offset (RFC 3339), so the
    /// time is the reader's wall clock, not the server's. `today` is the date
    /// the harness has, the server's: the reader's is named only where it differs.
    pub fn new(device: Device, sent_at: Option<&str>, today: chrono::NaiveDate) -> Origin {
        let time = sent_at.and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()).map(|at| {
            match at.date_naive() == today {
                true => at.format("%H:%M").to_string(),
                false => at.format("%b %-d %H:%M").to_string(),
            }
        });
        Origin { device, time, reply: None, client: None }
    }

    /// An origin carrying only the client kind, for a start the reader asked
    /// for with no device to name (a PR task, a new bot), or none without one.
    pub fn of_client(client: Option<crate::analytics::Client>) -> Option<Origin> {
        client.map(|client| Origin { device: Device::Other, time: None, reply: None, client: Some(client) })
    }

    /// The line the agent is given after the prompt, or `None` for an unknown device.
    pub fn tag(&self) -> Option<String> {
        let name = self.device.name()?;
        Some(match &self.time {
            Some(time) => format!("[sent from {name}, {time}]"),
            None => format!("[sent from {name}]"),
        })
    }
}

impl QueuedMessage {
    /// Whether the reader typed this, the only kind a client draws or cancels.
    fn typed(&self) -> bool {
        self.from.is_none() && !self.hidden
    }
}

/// Held prompts, oldest first. Shared with the stdout task, which is where the
/// boundary that flushes them is seen.
pub type QueuedMessages = Arc<Mutex<Vec<QueuedMessage>>>;

/// Emitted as `queue_changed` with a session's whole queue each time it moves.
/// Never logged, like the queue itself; `serve.rs`'s `Live` holds the latest so
/// a reconnect sees it too.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct QueueChangedEvent {
    pub session_id: String,
    pub queued: Vec<QueuedMessage>,
}

/// Tells every client what a session still holds. `send_msg` answers only the
/// sender, so without this a prompt queued from the island or `dray session
/// send` showed nowhere until its flush. Emitted under the lock, so two
/// changes racing each other can never arrive in the wrong order.
///
/// A relayed message — a task's report, another bot's or session's send — is
/// left out: it is for the agent, and every client drew it as the reader's own
/// bubble until its flush. So is Dray's own prompt ([`QueuedMessage::hidden`]).
///
/// Answers whether the queue is on disk too, so a stop here cannot lose it.
pub async fn publish_queue(session_id: &str, queued: &QueuedMessages, app: &Sink) -> bool {
    let held = queued.lock().await;
    let event = QueueChangedEvent {
        session_id: session_id.to_string(),
        queued: held.iter().filter(|m| m.typed()).cloned().collect(),
    };
    if let Err(e) = app.emit("queue_changed", &event) {
        eprintln!("[queue emit err] {e}");
    }
    // Under the lock too, so the file never falls behind the queue.
    let saved = crate::store::save_queue(session_id, &event.queued).await;
    if let Err(e) = &saved {
        eprintln!("[queue save err] {e:#}");
    }
    saved.is_ok()
}

/// Files what each session still held when the last server went, as a crashed
/// agent's queue is ([`strand_queue_on_exit`]): no child is left to take it.
/// Runs before this server listens, so no send numbers events alongside.
pub async fn strand_saved_queues(app: &Sink) {
    for (session_id, held) in crate::store::saved_queues().await {
        if let Err(e) = strand_saved(&session_id, held, app).await {
            eprintln!("[queue strand err] {session_id}: {e:#}");
        }
    }
}

/// The file goes last, so a write that fails leaves it for the next start.
async fn strand_saved(session_id: &str, held: Vec<QueuedMessage>, app: &Sink) -> Result<()> {
    if let Some(item) = get_session_index_item(session_id).await? {
        let seq = Arc::new(AtomicU64::new(next_seq_by_session_id(session_id).await?));
        // A server killed between a prompt's log line and this file's rewrite
        // had already delivered it.
        for message in crate::store::unlogged(session_id, held).await? {
            strand(session_id, item.harness, &message, &seq, app).await?;
        }
    }
    crate::store::save_queue(session_id, &[]).await
}

/// What a send did. The two fields are mutually exclusive in practice — a
/// session being created cannot already be running a turn — but they answer
/// different questions and the frontend acts on each separately.
#[derive(Debug, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SendOutcome {
    /// `Some` only when this send created the session.
    pub snapshot: Option<SessionSnapshot>,
    /// `Some` when a turn was already running, so the prompt is held rather
    /// than sent. The frontend draws it as pending and can still take it back.
    pub queued: Option<QueuedMessage>,
    /// Every issue the session is linked to now, as written.
    ///
    /// Answered on **every** path — created, live, queued and resumed — because
    /// a `#DRA-53` is expanded and recorded on every one of them, and the
    /// frontend has no other way to learn what a prompt just linked. Without it
    /// a tag typed into an existing session persisted in Rust and reached the
    /// panel only on a reselect or a restart: the Issue tab went on drawing the
    /// session's old links while the index on disk held the new ones.
    ///
    /// The whole list rather than what this send added, for [`store::
    /// link_session_issue`]'s reason — re-tagging *replaces* an entry, so what
    /// changed is not a set the caller can apply on its own.
    pub issues: Vec<IssueRef>,
}

/// The model `harness` knows as `model`, from whichever table can name it. The
/// two single-vendor harnesses have one written here; pi, fx, grok and Codex
/// answer from what the machine last reported, so a model shipped after this
/// build still spawns.
///
/// `None` is legal for pi alone and means "let pi decide" — its own settings
/// already name a model, and Dray naming one it might have no key for is the
/// worst possible first run.
pub async fn model_spec(harness: Harness, model: &ModelId) -> Result<Option<Model>> {
    Ok(match harness {
        Harness::Pi => crate::harness::pi::models::spec(model).await,
        Harness::Omp => crate::harness::omp::models::spec(model).await,
        Harness::Fx => crate::harness::fx::models::find(model).await,
        Harness::Grok => crate::harness::grok::models::find(model).await,
        Harness::OpenCode => crate::harness::opencode::models::find(model).await,
        Harness::Antigravity => crate::harness::antigravity::models::find(model).await,
        Harness::Codex => crate::harness::codex::models::find(model).await,
        Harness::Acp(id) => crate::harness::acp_agent::options::find(id, model).await,
        _ => Some(find_model(model).with_context(|| format!("unknown model {model}"))?),
    })
}

/// Whether `harness` itself lists `model`: the question routing a pick to an
/// agent asks. pi and omp answer from their list alone, since [`model_spec`]
/// reads a row off any `provider/id` they lack, and that row would claim
/// another agent's model.
pub async fn lists_model(harness: Harness, model: &ModelId) -> bool {
    match harness {
        Harness::Pi => crate::harness::pi::models::find(model).await.is_some(),
        Harness::Omp => crate::harness::omp::models::find(model).await.is_some(),
        _ => matches!(model_spec(harness, model).await, Ok(Some(_))),
    }
}

/// [`model_spec`], refusing a model `harness` cannot run.
///
/// A model belongs to exactly one harness, and the pair reaches a send or a
/// switch from places that each know only half of it — the composer's stored
/// defaults and the `dray` CLI's own flags — so nothing upstream makes them
/// agree. Refused rather than quietly repaired: a session running on a model
/// nobody picked is the failure that looks like success.
///
/// The unset sentinel is exempt: it names no model, so there is nothing to be
/// wrong about, and refusing it would refuse pi's own default. Codex answers
/// the wider question itself: its lookup searches what Codex reported *and*
/// the table, where `runs_on` knows only the table and would refuse a model
/// newer than this build. pi's own list is the authority on pi too, plugin
/// providers included; `runs_on` is the fallback for a probe that has not
/// answered.
pub async fn runnable_model_spec(harness: Harness, model: &ModelId) -> Result<Option<Model>> {
    let spec = model_spec(harness, model).await?;
    let runnable = match harness {
        Harness::Codex | Harness::Acp(_) => spec.is_some(),
        Harness::Pi | Harness::Omp => spec.is_some() || runs_on(model, harness),
        _ => runs_on(model, harness),
    };
    if !model.is_unset() && !runnable {
        let named = spec.as_ref().map_or_else(|| model.to_string(), |m| m.label.clone());
        bail!("{named} is not a {} model", harness.label());
    }
    Ok(spec)
}

/// Every issue `session_id` is linked to, for a send to answer with.
async fn links_now(session_id: &str) -> Vec<IssueRef> {
    get_session_index_item(session_id).await.ok().flatten().map(|item| item.issues).unwrap_or_default()
}

/// Refuses a send to an existing session off its row, read under the
/// session's lock. A move that landed after the caller read the row leaves
/// picks belonging to the agent the task just left. A settle holds the same
/// lock across its flag write (`lock_idle`), so a settled row read here is
/// final: sent anyway, the prompt would resume an agent behind a row the
/// reader closed, working where nobody looks (#2124).
fn refuse_send(row: Option<&SessionIndexItem>, harness: Harness) -> Result<()> {
    // A start that failed or a task since deleted. Resumed anyway, it would run
    // an agent in the project's own checkout behind no row at all.
    let Some(row) = row else { bail!("This task didn't start or was deleted, so the message wasn't sent.") };
    if row.harness != harness {
        bail!("This task just moved to {}. Send again.", row.harness.label());
    }
    if row.archived {
        bail!("This task is settled. Unsettle it to send.");
    }
    Ok(())
}

/// Fast mode narrowed to what `harness` and `model` can run. See `send_msg`.
fn clamp_fast(harness: Harness, model: Option<&Model>, fast: bool) -> bool {
    fast && harness.caps().fast_mode.offered() && model.map_or(harness == Harness::Fx, |spec| spec.supports_fast)
}

/// Held by a task branching a sandbox's checkout in place from judging it free
/// until its row is written.
static IN_PLACE: Mutex<()> = Mutex::const_new(());

/// Whether a task may move the checkout at `cwd` onto a branch of its own:
/// nothing uncommitted there, and no unsettled session working in it or in a
/// folder of it other than a worktree. Called under [`IN_PLACE`].
///
/// A checkout no session has ever run in holds only what the base left, and
/// a base's build rewrites tracked files (`next build` its `next-env.d.ts`,
/// cargo a lockfile), which read as uncommitted and sent every task to a
/// worktree. Those are put back first: nobody's work, and git has them.
/// "Ever" is the task machine's own record, never the index, whose rows go
/// with a deleted session while its edits stay.
async fn checkout_free(cwd: &str) -> bool {
    let Ok(items) = crate::store::read_index().await else {
        return false;
    };
    let root = canonical(cwd);
    let trees = git::worktrees_dir(&root);
    let in_checkout = |path: &str| {
        let at = canonical(path);
        at.starts_with(&root) && !at.starts_with(&trees)
    };
    if items.iter().filter(|i| !i.archived).any(|i| in_checkout(&i.cwd)) {
        return false;
    }
    if git::is_clean(cwd).await {
        return true;
    }
    if !crate::cloud_machine::is_task_machine().await {
        return false;
    }
    let worked = match crate::store::worked_in().await {
        Ok(worked) => worked,
        Err(e) => {
            eprintln!("[in place] couldn't read which folders sessions ran in: {e:#}");
            return false;
        }
    };
    if items.iter().map(|i| i.cwd.as_str()).chain(worked.iter().map(String::as_str)).any(in_checkout) {
        return false;
    }
    if let Err(e) = git::restore_tracked(cwd).await {
        eprintln!("[in place] couldn't put back what the base changed in {cwd}: {e:#}");
        return false;
    }
    git::is_clean(cwd).await
}

/// `path` with links resolved, or as written where it is gone.
fn canonical(path: &str) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.into())
}

/// The picks a warm spare would need to stand in for a new thread in `cwd`,
/// where one can: a harness with a warm start, and not a bot's folder, whose
/// agent is spawned with tools of its own.
async fn spare_picks(
    harness: Harness,
    model: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: &str,
    in_place: bool,
) -> Option<warm::Picks> {
    if !warm::warms(harness) || crate::bots::bot_at(cwd).await.is_some() {
        return None;
    }
    Some(warm::Picks { harness, model: model.cloned(), effort, permission_mode, fast, cwd: cwd.to_string(), in_place })
}

/// Moves a one-task machine's checkout onto the branch the next task there
/// would make, for a spare to start on, where a task could take it in place
/// now. `None` where it couldn't, or git failed.
pub(crate) async fn branch_for_spare(cwd: &str) -> Option<warm::Branched> {
    let from = git::fetched_default_base(cwd).await.unwrap_or_else(|| "HEAD".into());
    let _judged = IN_PLACE.lock().await;
    if !checkout_free(cwd).await {
        return None;
    }
    let name = crate::store::resolve_unclaimed_worktree_name(cwd, None).await.ok()?;
    let branch = git::worktree_branch(&name);
    let back = git::current_place(cwd).await?;
    if let Err(e) = git::branch_in_place(cwd, &branch, &from).await {
        eprintln!("[warm] couldn't branch {cwd} for a spare: {e:#}");
        return None;
    }
    Some(warm::Branched { branch, back })
}

/// Puts the checkout back where an unused in-place spare found it or, where
/// a task has moved it on since, deletes the spare's branch alone.
pub(crate) async fn unbranch_spare(cwd: &str, branched: &warm::Branched) {
    let _judged = IN_PLACE.lock().await;
    let done = match git::head_branch(cwd).await.as_deref() == Some(branched.branch.as_str()) {
        true => git::undo_branch_in_place(cwd, &branched.branch, &branched.back).await,
        false => git::delete_branch(cwd, &branched.branch).await,
    };
    if let Err(e) = done {
        eprintln!("[warm] couldn't put {cwd} back after a spare: {e:#}");
    }
}

/// Has a warm agent ready for a new thread on these picks, so its first word
/// skips the CLI's start-up. The New task composer asks while the reader types
/// or dictates; a harness with no warm start does nothing.
pub async fn prewarm(
    harness: Harness,
    model: &ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: &str,
    worktree: bool,
) -> Result<()> {
    // A task wanting a tree is warmed only where it will take the checkout in
    // place instead: a tree is made at spawn, after any spare. What it can have
    // ready is the commit it starts from.
    if worktree && !crate::cloud_machine::is_task_machine().await {
        git::fetch_ahead(cwd);
        return Ok(());
    }
    if !warm::warms(harness) || !crate::binpath::agent_available(harness).await {
        return Ok(());
    }
    let model_spec = runnable_model_spec(harness, model).await?;
    let effort = model_spec.as_ref().and_then(|spec| resolve_effort(spec, effort));
    let fast = clamp_fast(harness, model_spec.as_ref(), fast);
    if let Some(picks) = spare_picks(harness, model_spec.as_ref(), effort, permission_mode, fast, cwd, worktree).await {
        warm::want(picks);
    }
    Ok(())
}

/// How lately a checkout must have been fetched for Claude Code to start on it
/// before its own fetch has answered.
const JUST_FETCHED: Duration = Duration::from_secs(120);

/// The commit a new task's tree starts from: the default branch as its remote
/// has it now. With it comes the fetch itself where the tree can be made while
/// it runs, to be moved should the fetch find a newer commit.
async fn default_start(cwd: &str, harness: Harness) -> (Option<String>, Option<git::Start>) {
    // A newer commit makes the tree over, and a hook of the reader's must not
    // run for a tree that is then thrown away.
    let beside = !crate::cloud_machine::is_task_machine().await
        && match harness.caps().creates_own_worktree {
            // `-w` takes the ref as it stands and no commit, so a newer one
            // costs that child: only where a fetch moments ago, made while the
            // reader typed, leaves that unlikely. Claude Code runs its own git
            // with `core.hooksPath=/dev/null`, so git's hooks never see its tree.
            true => {
                cfg!(unix)
                    && git::fetched_within(cwd, JUST_FETCHED)
                    && !crate::harness::claude_code::hooks_worktree(cwd).await
            }
            false => !git::hooks_checkout(cwd).await,
        };
    if beside {
        if let Some(start) = git::Start::at(cwd).await {
            return (Some(start.commit.clone()), Some(start));
        }
    }
    (git::fetched_default_base(cwd).await, None)
}

/// Whether a send has to replace the child rather than write to it.
///
/// A **setting change** waits for everything to be idle, background tasks
/// included: the kill takes a dev server or a Monitor with it, and the index
/// records the pick either way, so the next idle send is what applies it.
///
/// A **login that ran out** does not wait, and that asymmetry is the whole
/// reason this is a function. A deferred setting costs a pick that lands late;
/// a deferred login costs the session, because a logged-out child refuses every
/// prompt from its own memory and a `local_bash` task never ends on its own —
/// so "wait for idle" there means wait forever. The reader's only other cure
/// was restarting the app, which kills those tasks too, so the trade is a dev
/// server against a session and it was already being made.
///
/// A **turn in flight** refuses both. There is nothing to recover into while
/// the child is mid-call, and a prompt arriving then is queued below instead.
fn respawn_needed(
    auth_failed: bool,
    turn_in_flight: bool,
    busy: bool,
    settings_changed: bool,
) -> bool {
    if turn_in_flight {
        return false;
    }
    auth_failed || (!busy && settings_changed)
}

/// Whether a child of `harness` spawned on `launched` can be moved onto `mode`
/// without a respawn. Claude Code refuses Bypass to a child not launched on it
/// (`bypass_not_launched`, v2.1.332) in a `control_response` nothing reads, so
/// sending it anyway left a bot asking for approval with Bypass saved. Not
/// fixed by `--allow-dangerously-skip-permissions` on every spawn, which may
/// stop the CLI starting at all as root, where Bypass itself does.
fn stance_in_place(harness: Harness, launched: ApprovalPolicy, mode: ApprovalPolicy) -> bool {
    use ApprovalPolicy::BypassPermissions as Bypass;
    harness.caps().applies_permission_in_place
        && !(harness == Harness::ClaudeCode && mode == Bypass && launched != Bypass)
        // agy's Bypass is a spawn flag, so moving onto it or off it respawns.
        && !(harness == Harness::Antigravity && (mode == Bypass) != (launched == Bypass))
}

/// Moves a task to another agent (#1414): stops the old child, records the
/// move on the index and logs an `agent_switched` event. The conversation goes
/// across at the next spawn, which reads that line back
/// ([`crate::bots::mark_switch_if_unanswered`]). Each CLI resumes only its own
/// sessions, so the old child cannot carry on, background tasks included.
async fn move_agent(
    slot: &mut Option<Session>,
    item: SessionIndexItem,
    to: Harness,
    pick: crate::store::AgentPick,
    app: &Sink,
) -> Result<SessionIndexItem> {
    if let Some(s) = slot.as_ref() {
        if s.status.lock().await.turn_in_flight() {
            bail!("Wait for this turn to finish before switching to {}.", to.label());
        }
    }
    // A bot chat moves by starting a new session in its folder (`mark_new_chat`).
    if crate::bots::bot_at(&item.cwd).await.is_some() {
        bail!("a bot chat moves to another agent from its own picker");
    }
    if !crate::binpath::agent_available(to).await {
        crate::analytics::agent_start_failed(to, crate::analytics::StartFailure::NotInstalled);
        bail!("{} isn't installed. {}, then send again.", to.label(), to.install_advice());
    }
    let id = &item.session_id;
    // Numbered off the old child's counter while one runs, since its reader
    // can still log a late line after the kill.
    let seq = match slot.take() {
        Some(s) => {
            // Its background tasks go too (a dev server, a `Monitor`): the next
            // agent cannot see or stop them. Cleared off the panel here, since
            // the old reader's settle skips a slot the next child already holds.
            if !s.status.lock().await.background_task_ids().is_empty() {
                let payload = AgentEventPayload::BackgroundTasksChanged { tasks: vec![] };
                let cleared = AgentEvent::mint(id.clone(), item.harness, s.seq.fetch_add(1, Relaxed), None, None, payload);
                app.emit("agent_event", &cleared).ok();
            }
            let seq = s.seq.fetch_add(1, Relaxed);
            s.kill_tree().await?;
            seq
        }
        None => next_seq_by_session_id(id).await?,
    };
    // A replay queued for a switch that never reached its agent (one logged
    // out, say) speaks of that agent and its history; the next spawn builds
    // this one's.
    crate::bots::drop_task_handover(id);
    // Only an agent that took part has a conversation here to go back to.
    let remember = crate::bots::agent_joined(&item).await;
    // Codex, fx, OpenCode and Antigravity keep one thread id on the index, so
    // they always start fresh.
    let resumed = item.other_agents.contains(&to)
        && !matches!(to, Harness::Codex | Harness::Fx | Harness::OpenCode | Harness::Antigravity);
    let payload = AgentEventPayload::AgentSwitched { from: item.harness, to, resumed };
    let event = AgentEvent::mint(id.clone(), to, seq, None, None, payload);
    // The marker before the index: a marker whose agent the index never took
    // is ignored at the next spawn, while an index moved with no marker would
    // hand the new agent nothing.
    append_session_event(id, event.clone()).await?;
    app.emit("agent_event", &event)?;
    let item = crate::store::set_session_agent(id, to, pick, remember)
        .await?
        .with_context(|| format!("unknown session {id}"))?;
    app.emit(crate::orchestration::SESSION_CHANGED, &item).ok();
    Ok(item)
}

/// Drives [`SessionStatus`] from the mapped event stream plus the user's own
/// sends.
///
/// Two axes, deliberately kept apart. The status follows the *turn*: a `result`
/// completes it, whatever background tasks are outstanding. The task set is
/// recorded beside it and answers one question only — whether the child can be
/// replaced — because a subagent that reports back later opens its own turn
/// (a promptless `init`) to do so, while a `local_bash` task may never end.
#[derive(Debug, Default)]
pub struct StatusTracker {
    status: SessionStatus,
    /// An `init` opened a model call that no `result` has closed yet.
    model_call_open: bool,
    /// A prompt went to the child and its turn has not closed yet. A promptless
    /// `init` never sets it, which is how [`Self::prompt_waiting`] tells the
    /// two kinds of turn apart.
    prompt_waiting: bool,
    /// The child has opened a turn of its own, so whatever it does first, its
    /// worktree included, is done. See [`making_tree`].
    announced: bool,
    /// The outstanding background tasks. Only whether the set is empty is read
    /// in anger — by `has_outstanding_work` and by the stranded-task sweep a
    /// dying child runs — and the ids are kept rather than a count because the
    /// set arrives whole on every `background_tasks_changed` and the tests pin
    /// that it is recorded as sent. The panel's per-task stop names an id off
    /// those same events, not off here.
    background_tasks: Vec<String>,
    /// Each outstanding task's kind, beside its id: `local_bash`, `local_agent`.
    background_types: Vec<String>,
    /// Every outstanding task is a shell, not a subagent: the precondition for
    /// [`Self::serving_question`].
    shells_only: bool,
    /// The serving sweep's last published verdict for this task set.
    serving: Vec<u16>,
    /// Moves on every task set, so a sweep can tell the set it scanned for
    /// from one that replaced it mid-scan.
    tasks_gen: u64,
    /// Main-thread tool calls started and not yet finished. Not a status input —
    /// it decides whether an arriving prompt is written now or held.
    open_tool_calls: usize,
    /// The newest turn died for want of a login.
    auth_failed: bool,
    /// When the usage limit that refused this turn resets. Read off the turn's
    /// end by [`Self::take_limit_reset`], which schedules the auto-continue.
    limit_reset: Option<String>,
    /// Moves on every turn opening or closing. What Stop's watchdog compares,
    /// so it closes only a turn nothing has moved since the interrupt.
    epoch: u64,
    /// When a turn last opened or closed or the task set last moved: what the
    /// idle sweep counts from. `None` until the first send.
    quiet_since: Option<Instant>,
}

impl StatusTracker {
    /// The user sent a prompt; work is starting regardless of what stdout says.
    pub fn on_send(&mut self) -> Option<SessionStatus> {
        self.model_call_open = true;
        self.prompt_waiting = true;
        self.epoch += 1;
        self.quiet_since = Some(Instant::now());
        self.set(SessionStatus::InProgress)
    }

    /// [`Self::on_send`] for a prompt written while the epoch stood at `since`.
    /// A turn that opened and closed for it before the caller got here — omp
    /// ending a prompt its extension took (`prompt_result`, `agentInvoked:
    /// false`), a child dying on the write — has settled it already, and
    /// reopening would leave the session running with nothing left to close it.
    pub fn on_send_since(&mut self, since: u64) -> Option<SessionStatus> {
        if self.epoch != since && self.status != SessionStatus::InProgress {
            return None;
        }
        self.on_send()
    }

    /// Moves on every turn opening or closing.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Advances on one mapped event. `Some` when the status changed — the
    /// caller persists and emits only then.
    pub fn on_event(&mut self, payload: &AgentEventPayload) -> Option<SessionStatus> {
        match payload {
            // Fires per model call, not per prompt — including the call the
            // agent opens for itself to report a finished background task. That
            // one arrives with no send in front of it, so a completed session
            // must be able to go straight back to in-progress here.
            AgentEventPayload::TurnStarted(_) => {
                self.model_call_open = true;
                self.announced = true;
                self.epoch += 1;
                self.quiet_since = Some(Instant::now());
                self.limit_reset = None;
                self.set(SessionStatus::InProgress)
            }
            // Overage in use means the turn carried on, billed; only a limit
            // with nothing to fall back on stops it.
            AgentEventPayload::RateLimited { using_overage: false, resets_at: Some(at), .. } => {
                self.limit_reset = Some(at.clone());
                None
            }
            // A `result` ends the turn whatever tasks are outstanding. Holding
            // the session open on them was built for a subagent that reports
            // back later — but that report opens its own turn (`TurnStarted`
            // above), so the hold bought nothing there and cost everything for
            // a `local_bash` task that never ends: a dev server, a Monitor, a
            // poll loop kept the Stop button, the indicator and the completion
            // notice hanging until the reader clicked Stop.
            AgentEventPayload::TurnCompleted { auth_failed, status, .. } => {
                // The turn got through, so the limit reported in it stopped
                // nothing and there is nothing to pick up again.
                if *status == TurnStatus::Success {
                    self.limit_reset = None;
                }
                self.model_call_open = false;
                self.prompt_waiting = false;
                self.epoch += 1;
                self.quiet_since = Some(Instant::now());
                self.auth_failed = *auth_failed;
                self.set(SessionStatus::Completed)
            }
            // Recorded, never a status input. The set has its own indicator
            // and its own per-task Stop.
            AgentEventPayload::BackgroundTasksChanged { tasks } => {
                self.background_tasks = tasks.iter().map(|t| t.task_id.clone()).collect();
                self.background_types = tasks.iter().map(|t| t.task_type.clone()).collect();
                self.shells_only = tasks.iter().all(|t| SHELL_TASKS.contains(&t.task_type.as_str()));
                // Clients drop theirs on the same event, so the two never differ.
                self.serving.clear();
                self.tasks_gen += 1;
                self.quiet_since = Some(Instant::now());
                None
            }
            _ => None,
        }
    }

    /// Whether anything at all is still working, background tasks included.
    ///
    /// The safe-to-replace-the-child question, and nothing else. Wider than the
    /// status: a session whose turn ended reads `Completed` while a background
    /// task still runs, and killing that child would take the task with it.
    pub fn has_outstanding_work(&self) -> bool {
        self.model_call_open || !self.background_tasks.is_empty()
    }

    /// Whether a model call is open right now. Two readers: it decides that an
    /// arriving prompt is queued rather than sent — read *before* `on_send`,
    /// which opens one unconditionally and would answer for itself — and it is
    /// what [`SessionManager::fork`] refuses on.
    ///
    /// Also exactly what [`SessionStatus::InProgress`] reports, which is the
    /// reading the sidebar's own fork guard takes. Neither side can call the
    /// other, so that equivalence is pinned by test rather than assumed.
    ///
    /// Deliberately narrower than [`has_outstanding_work`](Self::has_outstanding_work). A background task
    /// keeps that one true long after its turn ended, but the CLI's main thread
    /// is idle and answers a prompt straight away — verified
    /// against v2.1.232, where a prompt written with a background `sleep 300`
    /// outstanding was answered in 1.8s. Queueing on status instead held that
    /// prompt until the task drained, and since a `local_bash` task emits none
    /// of the boundaries `read_stdout` flushes at, "until it drained" was the
    /// whole wait.
    pub fn turn_in_flight(&self) -> bool {
        self.model_call_open
    }

    /// Whether a prompt sent to the child is still waiting for the turn that
    /// answers it. Read by Claude Code's read loop on a model-less task
    /// notification turn: ahead of such a prompt its `result` is not the
    /// prompt's and must not close it (#330); with none waiting it is the only
    /// close the turn its `init` opened will ever get (#1227).
    pub fn prompt_waiting(&self) -> bool {
        self.prompt_waiting
    }

    /// How long nothing has run, or `None` while anything does — background
    /// tasks included, since stopping the child would take them with it.
    pub fn idle_for(&self, now: Instant) -> Option<Duration> {
        if self.has_outstanding_work() {
            return None;
        }
        Some(now.saturating_duration_since(self.quiet_since?))
    }

    /// When the usage limit that stopped the turn just completed resets, once.
    pub fn take_limit_reset(&mut self) -> Option<String> {
        self.limit_reset.take()
    }

    /// Whether the newest turn failed on authentication.
    ///
    /// The child caches the answer to "am I logged in": once a CLI has decided
    /// it is not, every later prompt is refused from its own memory — measured
    /// at ~200ms with no network call — so a reader who logs in next door is
    /// still refused by the process that was already running. Restarting the
    /// app was the only cure, because that is the only thing that dropped the
    /// child. Read by [`SessionManager::send_msg`] as one more reason to
    /// replace it.
    ///
    /// Cleared by the next turn to complete, since that one says so by
    /// completing — the same rule the composer's notice reads.
    pub fn auth_failed(&self) -> bool {
        self.auth_failed
    }

    /// The status the sidebar draws from, so a guard here can be checked
    /// against the word the frontend reads.
    pub fn status(&self) -> SessionStatus {
        self.status
    }

    /// What the serving sweep asks of this session, or `None` where the
    /// question does not apply: a turn running, nothing in the background, or
    /// a subagent among it — that one is the agent working.
    pub fn serving_question(&self) -> Option<ServingAsk> {
        let shells = self.background_tasks.len();
        (!self.model_call_open && shells > 0 && self.shells_only)
            .then_some(ServingAsk { shells, at: (self.epoch, self.tasks_gen) })
    }

    /// Records the sweep's verdict on `ask`, answering whether it moved. An
    /// answer to an older ask is dropped: a turn or a task set came and went
    /// during the scan, and what it found was said of something else.
    pub fn set_serving(&mut self, ask: ServingAsk, ports: Vec<u16>) -> bool {
        if self.serving_question() != Some(ask) || self.serving == ports {
            return false;
        }
        self.serving = ports;
        true
    }

    /// The outstanding background tasks — the latest reading, since the set is
    /// republished whole on every change rather than accumulated here.
    pub fn background_task_ids(&self) -> Vec<String> {
        self.background_tasks.clone()
    }

    /// The outstanding background tasks as `(id, kind)`.
    pub fn background_tasks(&self) -> Vec<(String, String)> {
        self.background_tasks.iter().cloned().zip(self.background_types.iter().cloned()).collect()
    }

    /// Counts main-thread tool calls in and out. Fed separately from
    /// [`Self::on_event`] because only the caller holds the event envelope, and
    /// a *subagent's* tool call must not count: it runs on its own thread and
    /// its result is not a point where the CLI injects a queued prompt.
    pub fn note_tool_call(&mut self, payload: &AgentEventPayload) {
        match payload {
            AgentEventPayload::ToolCallStarted { .. } => self.open_tool_calls += 1,
            AgentEventPayload::ToolCallCompleted { .. } => {
                self.open_tool_calls = self.open_tool_calls.saturating_sub(1)
            }
            // A turn cannot end with a call still running, and an interrupt ends
            // one without completing its calls — so the count is reset here
            // rather than left to drift up over a session.
            AgentEventPayload::TurnCompleted { .. } => self.open_tool_calls = 0,
            _ => {}
        }
    }

    /// Whether a main-thread tool call is running right now.
    ///
    /// This is what decides that a prompt goes out immediately instead of being
    /// held: the CLI injects a buffered prompt at the next tool *result*, and
    /// while a tool runs that result is still ahead — so writing now catches it,
    /// where waiting for the boundary this app can see would miss it by the few
    /// milliseconds between the result line and the model call that follows it.
    pub fn tool_in_flight(&self) -> bool {
        self.open_tool_calls > 0
    }

    /// Gives back a turn reserved by [`Self::on_send`] that never reached the
    /// child — an fx flush whose whole queue failed to send, or was emptied by
    /// a cancel between the reservation and the flush. Back to `Completed`, the
    /// state the ending turn would have left had nothing been queued behind it.
    pub fn release_reserved_turn(&mut self) -> Option<SessionStatus> {
        self.model_call_open = false;
        self.prompt_waiting = false;
        self.set(SessionStatus::Completed)
    }

    /// The user read the finished session, or marked a read one unread again.
    /// Only the two resting states move: selecting a running session must not
    /// stop it reading as busy, and marking one unread mid-turn must not claim
    /// its turn ended.
    pub fn mark_read(&mut self, read: bool) -> Option<SessionStatus> {
        let (from, to) = if read {
            (SessionStatus::Completed, SessionStatus::Idle)
        } else {
            (SessionStatus::Idle, SessionStatus::Completed)
        };
        (self.status == from).then(|| self.set(to)).flatten()
    }

    fn set(&mut self, next: SessionStatus) -> Option<SessionStatus> {
        (self.status != next).then(|| {
            self.status = next;
            next
        })
    }
}

/// What a tree left detached at `branch` tells its agent, as
/// `start_pr_session`'s line does for a pull request's head: another tree
/// has the branch, so commits go up by `HEAD:<branch>`.
async fn detached_push_line(project_path: &str, branch: &str) -> String {
    match git::branch_remote(project_path, branch).await {
        Some(remote) => format!(
            "Another tree has {branch} checked out, so this one is detached at its tip. Commit here and push with \
             `git push {remote} HEAD:refs/heads/{branch}`. If the push is refused, fetch and rebase onto {remote}/{branch} first."
        ),
        None => format!(
            "Another tree has {branch} checked out, so this one is detached at its tip. Commit here; this repository \
             has no remote to push to."
        ),
    }
}

/// Deletes the worktree an index entry names, if it names one.
///
/// A session that never had a worktree is a no-op rather than an error: this
/// sits on the delete path too, where most sessions have no tree to remove.
///
/// The path is rebuilt from `project_path` and the name rather than read off
/// `cwd`. The two agree today, but `cwd` is a field the agent can move —
/// `EnterWorktree` relocates a live session — and the one argument this must
/// never get wrong is which directory to delete.
/// Answers whether a tree was actually **there** to remove.
///
/// Not the same question as whether this succeeded, which is why it is reported
/// separately: [`git::remove_worktree`] skips the removal outright for a path
/// that does not exist and treats a stale registration as the outcome it wanted,
/// so its `Ok` means "the tree is gone" and not "a tree was deleted". The
/// difference is the whole of it for anything counting the action — tidying up
/// after a tree somebody already removed by hand is not somebody deleting one.
async fn remove_session_worktree(item: &SessionIndexItem) -> Result<bool> {
    let Some(name) = item.worktree_name.as_deref() else {
        return Ok(false);
    };

    let path = worktree_path(&item.project_path, name);
    // Claude Code's own naming, minted at creation and never written to the
    // index — the same rebuild `sessionBranch` does on the frontend.
    let branch = git::worktree_branch(name);

    let existed = std::path::Path::new(&path).exists();

    // Held until the tree is gone, or a send could start a turn in it halfway.
    let _idle = manager().idle_in_tree(&path, &item.session_id).await?;
    git::remove_worktree(&item.project_path, &path, Some(&branch)).await?;

    Ok(existed)
}

/// What [`SessionManager::remove_worktree`] would cost, for the dialog that
/// asks. Hidden children's trees go with the session's, so theirs count too.
pub async fn worktree_cost(item: &SessionIndexItem) -> Result<git::WorktreeDisposition> {
    let mut cost = git::WorktreeDisposition::default();
    if item.worktree_name.is_none() {
        return Ok(cost);
    }
    let mut going = vec![item.clone()];
    if !crate::bots::keeps_children(item).await {
        for id in crate::store::hidden_descendants(&item.session_id).await? {
            going.extend(get_session_index_item(&id).await?);
        }
    }
    for (item, name) in going.iter().filter_map(|i| Some((i, i.worktree_name.as_deref()?))) {
        let path = worktree_path(&item.project_path, name);
        cost.add(git::worktree_disposition(&path, &item.project_path).await);
    }
    Ok(cost)
}

/// Persists a status change and tells the frontend. Failures are logged, not
/// propagated: status is derived state, and losing one update must not take
/// down the stdout loop that noticed it.
pub async fn publish_status(session_id: &str, status: SessionStatus, app: &Sink) {
    // Read back off the write rather than recomputed here: which statuses bump
    // `modified` is `set_session_status`'s rule, and stating it twice is how the
    // sidebar and the disk drift apart.
    let modified = match set_session_status(session_id, status).await {
        Ok(item) => item.map(|i| i.modified),
        Err(e) => {
            eprintln!("[status write err] {e}");
            None
        }
    };

    let event = SessionStatusEvent {
        session_id: session_id.to_string(),
        status,
        modified,
    };
    if let Err(e) = app.emit("session_status", &event) {
        eprintln!("[status emit err] {e}");
    }
}

/// How long Stop waits for Claude Code's own `result` before closing the turn
/// itself. A real interrupt answers well inside it.
const STOP_GRACE: std::time::Duration = std::time::Duration::from_secs(5);

/// The `stop_reason` of a turn its agent died in.
const PROCESS_EXITED: &str = "process_exited";

/// How [`report_send_failure`]'s row opens, which is also how the log tells a
/// prompt no agent ever took.
const UNSENT: &str = "This message could not be sent: ";

/// Whether `payload` says the prompt above it never reached the agent.
pub(crate) fn never_taken(payload: &AgentEventPayload) -> bool {
    match payload {
        AgentEventPayload::Error { source: ErrorSource::Process, message, .. } => message.starts_with(UNSENT),
        AgentEventPayload::TurnCompleted { stop_reason: Some(reason), .. } => reason == PROCESS_EXITED,
        _ => false,
    }
}

/// Whether no agent has ever taken a prompt of `item`'s, so there is no
/// conversation to resume and the next send starts one.
async fn never_started(item: &SessionIndexItem) -> bool {
    if item.switched || item.fork_from.is_some() {
        return false;
    }
    let id = &item.session_id;
    let log = Unstarted::default();
    let joined = crate::store::log_holds(id, br#""type""#, |e| log.joins(&e.payload)).await.unwrap_or(true);
    if joined || !log.failed() {
        return false;
    }
    // One that died after making its session refuses the id a second time.
    match item.harness {
        Harness::ClaudeCode => !claude_code::has_transcript(item.claude_id.as_deref().unwrap_or(id)).await,
        Harness::Grok => !matches!(crate::harness::grok::stored_cwd(id).await, Ok(Some(_))),
        _ => true,
    }
}

/// Reads a log forward for [`never_started`].
#[derive(Default)]
struct Unstarted {
    prompts: AtomicU64,
    open: std::sync::atomic::AtomicBool,
}

impl Unstarted {
    /// Whether `payload` shows an agent took part, or may have: a prompt
    /// followed by anything but its own failure counts.
    fn joins(&self, payload: &AgentEventPayload) -> bool {
        use AgentEventPayload as P;
        if never_taken(payload) {
            self.open.store(false, Relaxed);
            return false;
        }
        match payload {
            P::UserMessage { .. } => {
                self.prompts.fetch_add(1, Relaxed);
                self.open.swap(true, Relaxed)
            }
            // A bot's welcome, which Dray writes ahead of the first prompt.
            P::AssistantText { .. } => self.prompts.load(Relaxed) > 0,
            P::Notice { .. } | P::Error { .. } | P::BackgroundTasksChanged { .. } => false,
            _ => true,
        }
    }

    fn failed(&self) -> bool {
        self.prompts.load(Relaxed) > 0 && !self.open.load(Relaxed)
    }
}

/// The turn end a `result` would have been, for a turn Dray closes itself.
/// `stop_reason` starting `aborted` is what keeps a reader's own Stop from
/// drawing as a failure.
fn closing_turn(stop_reason: &str, final_text: Option<&str>) -> AgentEventPayload {
    AgentEventPayload::TurnCompleted {
        status: crate::events::TurnStatus::Error,
        stop_reason: Some(stop_reason.to_string()),
        final_text: final_text.map(str::to_string),
        usage: None,
        duration_ms: None,
        head: None,
        auth_failed: false,
    }
}

/// `stop_reason` of a turn that ended because its sandbox did.
pub const MACHINE_STOPPED: &str = "machine_stopped";

/// `stop_reason` of a turn that ended because the server under it did.
const SERVER_STOPPED: &str = "server_stopped";

/// How a cut-off turn's report opens, for [`is_cut_off`].
const CUT_OFF: &str = "(this task was cut off:";

/// Whether a report says its task was cut off, not something the task wrote.
pub fn is_cut_off(text: &str) -> bool {
    text.starts_with(CUT_OFF)
}

/// The report for a task whose sandbox stopped under it and won't wake, which
/// the bot's server sends in its place.
pub fn unwoken_report(provider: &str, why: &str) -> String {
    format!(
        "{CUT_OFF} its {provider} sandbox stopped while it was last seen working, and it could not be woken: \
         {why} It is not waiting on the user. Messaging it tries the wake again.)"
    )
}

/// Closes the turns that were running when this sandbox stopped, and tells
/// each one's parent. Left open, a task read as idle on the reader and its bot
/// waited on a report that was never coming (#2396).
///
/// The log is written before this server listens, so no send can number its
/// own events alongside; the reports go after, since one may start a turn.
pub async fn close_cut_off(cut: Vec<SessionIndexItem>, app: &Sink) {
    for item in cut {
        let id = item.session_id;
        let said = "Cut off: the sandbox stopped while this turn was running.";
        let logged = match next_seq_by_session_id(&id).await {
            Ok(seq) => {
                let payload = closing_turn(MACHINE_STOPPED, Some(said));
                append_session_event(&id, AgentEvent::mint(id.clone(), item.harness, seq, None, None, payload)).await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = logged {
            eprintln!("[cut off write err] {id}: {e:#}");
        }
        report(
            &id,
            format!(
                "{CUT_OFF} its sandbox stopped while it was working. The turn never finished and whatever it was running \
                 is gone; its files are as it left them. It is not waiting on the user: message it to carry on.)"
            ),
            app,
        )
        .await;
    }
}

/// Logs every reply still being written, each marked as cut off, for a server on
/// its way out: its text was streamed and is nowhere else (#2654).
///
/// Called once the agents are gone, so a reply that finished meanwhile has left
/// [`OPEN_REPLIES`] and no event of a child's own can take the same number.
pub async fn keep_open_replies() {
    // Left in place for [`will_cut_off`], which a child settled late still asks.
    let open = OPEN_REPLIES.lock().unwrap().clone();
    for (id, reply) in open {
        let kept = async {
            for event in cut_off_reply(&id, next_seq_by_session_id(&id).await?, reply) {
                append_session_event(&id, event).await?;
            }
            anyhow::Ok(())
        };
        if let Err(e) = kept.await {
            eprintln!("[open reply write err] {id}: {e:#}");
        }
    }
}

/// Whether [`keep_open_replies`] is about to end this session's turn.
fn will_cut_off(session_id: &str) -> bool {
    exiting()
        && OPEN_REPLIES.lock().unwrap().get(session_id).is_some_and(|reply| crate::events::has_text(&reply.text))
}

/// What a reply cut off by the server stopping leaves in the log: its text so
/// far, then the turn's end. Nothing for one that had said nothing yet.
fn cut_off_reply(session_id: &str, seq: u64, reply: OpenReply) -> Vec<AgentEvent> {
    if !crate::events::has_text(&reply.text) {
        return Vec::new();
    }
    let said = "Cut off: Dray stopped while this reply was being written.";
    [
        AgentEventPayload::AssistantText { block: Some(reply.block), text: reply.text },
        closing_turn(SERVER_STOPPED, Some(said)),
    ]
    .into_iter()
    .zip(seq..)
    .map(|(payload, seq)| AgentEvent::mint(session_id.to_string(), reply.harness, seq, None, None, payload))
    .collect()
}

/// Closes the turn `epoch` names with `closing`, where nothing has moved it
/// since, and answers whether it did.
///
/// Through [`ingest`] like a real `result`, so the closing snapshot is taken
/// and a prompt queued behind the stuck turn goes out rather than waiting on a
/// boundary that is never coming.
async fn close_open_turn(
    slot: &Slot,
    session_id: &str,
    status: &Arc<Mutex<StatusTracker>>,
    epoch: u64,
    closing: AgentEventPayload,
    app: &Sink,
) -> bool {
    let guard = slot.lock().await;
    // A respawn put a new tracker in the slot; that child has a turn of its own.
    let Some(s) = guard.as_ref().filter(|s| Arc::ptr_eq(&s.status, status)) else {
        return false;
    };
    let session_cwd = match get_session_index_item(session_id).await {
        Ok(Some(item)) => item.cwd,
        _ => return false,
    };

    // Checked and closed under one lock. Released between the two, the read
    // loop could end this turn and open the next, which this would then close.
    let (closed, next) = {
        let mut tracker = status.lock().await;
        if !tracker.turn_in_flight() || tracker.epoch() != epoch {
            return false;
        }
        let closed = AgentEvent::mint(
            session_id.to_string(),
            s.harness,
            s.seq.fetch_add(1, Relaxed),
            None,
            None,
            closing,
        );
        tracker.note_tool_call(&closed.payload);
        let next = tracker.on_event(&closed.payload);
        (closed, next)
    };
    if let Some(next) = next {
        publish_status(session_id, next, app).await;
    }

    let ctx = Ingest {
        session_id,
        harness: s.harness,
        session_cwd: &session_cwd,
        status,
        queued: &s.queued,
        flush_seq: &s.seq,
        flush_transport: &s.stdin,
    };
    ingest_event(&ctx, closed, app, false).await;
    true
}

/// What a child that exited leaves behind: its background tasks, which died
/// with it, and an open turn no `result` can close. Without the second the
/// session sat `in_progress` for good: sends queued behind it and Stop,
/// settle and fork all refused until a restart.
///
/// Only while the slot still holds this child, under the slot's lock. A send
/// that finds it exited starts a replacement, and this child's reader can
/// reach here after that — where it would write `completed` over the
/// replacement's running turn.
///
/// The turn's end is logged only while the slot still holds this child, so the
/// prompt reopens with why it has no answer (#2480). Everything else is emitted
/// alone: a delete may have removed the file, where an append would recreate it.
///
/// Prompts queued behind the dead turn are the exception, and only while the
/// slot still holds this child: they are stranded first, each as a bubble with
/// a failure beside it, the way fx and grok report theirs. Left alone they
/// stayed drawn as pending and the next send dropped them with the `Session`,
/// saying nothing. An emptied slot is a session being deleted or settled,
/// whose log must not be written back.
pub async fn settle_dead_child(
    session_id: &str,
    harness: Harness,
    seq: &Arc<AtomicU64>,
    status: &Arc<Mutex<StatusTracker>>,
    queued: &QueuedMessages,
    why: &str,
    app: &Sink,
) {
    // Ahead of the slot's lock, which a restart reads while it waits: what
    // this child owes others must go out before the server may close.
    let _counted = Sending::enter_unless_exiting().await;
    let slot = manager().existing(session_id).await;
    let guard = match &slot {
        Some(slot) => Some(slot.lock().await),
        None => None,
    };
    let held = guard.as_ref().and_then(|g| g.as_ref());
    if held.is_some_and(|s| !Arc::ptr_eq(&s.status, status)) {
        return;
    }
    if let Some(dead) = held {
        strand_queue_on_exit(session_id, harness, queued, seq, app).await;
        // Nobody is left to take an answer, and a card left up has buttons that
        // only fail.
        dead.retire(withdraw_all(&dead.pending_permissions), app);
    }

    let mint = |payload| {
        AgentEvent::mint(session_id.to_string(), harness, seq.fetch_add(1, Relaxed), None, None, payload)
    };
    let next = {
        let mut tracker = status.lock().await;
        let mut closing = Vec::new();
        if !tracker.background_task_ids().is_empty() {
            closing.push(mint(AgentEventPayload::BackgroundTasksChanged { tasks: vec![] }));
        }
        let died_mid_turn = tracker.turn_in_flight();
        if died_mid_turn {
            closing.push(mint(closing_turn(PROCESS_EXITED, Some(why))));
        }
        let mut next = None;
        for event in closing {
            let ends_turn = matches!(event.payload, AgentEventPayload::TurnCompleted { .. });
            if ends_turn && held.is_some() && !EXITING.load(SeqCst) {
                if let Err(err) = append_or_hold(session_id, event.clone()).await {
                    eprintln!("[dead turn write err] {err:#}");
                }
            }
            // Never two endings: the one with the reply's text is logged next,
            // and an open chat reads it as the server comes back.
            if !(ends_turn && will_cut_off(session_id)) {
                if let Err(err) = app.emit("agent_event", &event) {
                    eprintln!("[emit err] {err}");
                }
            }
            tracker.note_tool_call(&event.payload);
            next = tracker.on_event(&event.payload).or(next);
        }
        (next, died_mid_turn)
    };
    let (next, died_mid_turn) = next;
    if let Some(next) = next {
        publish_status(session_id, next, app).await;
    }
    // An emptied slot is Dray's own kill (delete, settle, a switch), not a crash.
    if died_mid_turn && held.is_some() {
        crate::analytics::turn_failed(harness, crate::analytics::TurnFailure::ProcessExited);
    }
    // This close never passes through `ingest_event`, where a bot's child
    // reports; without this the bot would wait on a turn that is over.
    let died = format!("(the session's process exited mid-turn: {why})");
    if died_mid_turn {
        forget_turn(session_id);
        report(session_id, died.clone(), app).await;
        crate::routines::turn_ended(session_id, None, false, app).await;
    }
    pass_back(session_id, crate::bots::talk::drain_asks(session_id), died, app).await;
}

/// Reports a failed turn. An exit counts only while the slot still holds the
/// child that exited, known by its tracker as in [`settle_dead_child`]: Dray
/// takes a child out before it kills one, so an emptied slot or a replacement
/// is a delete, settle or agent switch rather than a crash. Checked off the
/// read loop, since a caller may hold that slot's lock.
fn report_turn_failure(
    session_id: &str,
    harness: Harness,
    status: &Arc<Mutex<StatusTracker>>,
    reason: crate::analytics::TurnFailure,
) {
    if reason != crate::analytics::TurnFailure::ProcessExited {
        crate::analytics::turn_failed(harness, reason);
        return;
    }
    let (session_id, status) = (session_id.to_string(), status.clone());
    crate::spawn(async move {
        let Some(slot) = manager().existing(&session_id).await else { return };
        if slot.lock().await.as_ref().is_some_and(|s| Arc::ptr_eq(&s.status, &status)) {
            crate::analytics::turn_failed(harness, reason);
        }
    });
}

/// Task kinds that are a shell: Claude Code's `local_bash`, grok's `bash`.
/// Named rather than "anything but a subagent", so a kind first seen tomorrow
/// keeps its task working, which is today's reading.
const SHELL_TASKS: &[&str] = &["local_bash", "bash", "shell"];

pub fn is_shell_task(kind: &str) -> bool {
    SHELL_TASKS.contains(&kind)
}

/// One question the serving sweep asks: how many background shells must be
/// found listening, and which turn and task set that was asked of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServingAsk {
    pub shells: usize,
    at: (u64, u64),
}

/// How often [`SessionManager::sweep_serving`] looks. A stall is two minutes,
/// so a quarter minute late costs nothing.
const SERVING_EVERY: Duration = Duration::from_secs(15);

/// How long a child may sit with nothing running before [`SessionManager::reap_idle`]
/// stops it.
const IDLE_LIMIT: Duration = Duration::from_secs(15 * 60);

/// How long a send waits out an fx compaction before queueing behind it
/// anyway. One measured 39s at 187K tokens.
const FX_COMPACTION_WAIT_SECS: u32 = 10 * 60;

/// Starts the idle sweep once, with the first child, so only a process that
/// hosts sessions runs one.
fn start_idle_sweep() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tick.tick().await;
                manager().reap_idle(Instant::now()).await;
            }
        });
    });
}

/// Starts the serving sweep once, with the first child, on the sink that child
/// reports through: a process has the one.
fn start_serving_sweep(app: &Sink) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let app = app.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(SERVING_EVERY);
            loop {
                tick.tick().await;
                manager().sweep_serving(&app).await;
            }
        });
    });
}

/// One session's child, or `None` while it has none. The lock is what orders
/// that session's own sends, stops and replies against each other.
type Slot = Arc<Mutex<Option<Session>>>;

/// **The map's lock is held only to find a slot, never across work.** A send
/// can kill a child, spawn and handshake a new one and run git, which takes
/// seconds — and under one lock for every session, a respawn in one froze Stop,
/// sends and permission replies in all the others for that long.
#[derive(Debug, Default)]
pub struct SessionManager {
    sessions: Mutex<HashMap<String, Slot>>,
}

/// The process's one manager. A static rather than Tauri managed state, so the
/// desktop's commands, the orchestration socket and `dray-serve` all reach the
/// same map without a Tauri app in between.
pub fn manager() -> &'static SessionManager {
    static MANAGER: std::sync::LazyLock<SessionManager> =
        std::sync::LazyLock::new(SessionManager::default);
    &MANAGER
}

/// Refuses a folder that is gone. Spawned there, every harness fails with the
/// OS's bare `No such file or directory`, pinned on the agent's name — read as
/// "claude isn't installed" when the project was what went missing.
async fn require_dir(dir: &str, what: &str) -> Result<()> {
    if tokio::fs::metadata(dir).await.is_ok_and(|m| m.is_dir()) {
        return Ok(());
    }
    bail!("{what} {dir} no longer exists. Restore it, or remove the project from Dray.")
}

/// Whether a live child is still making the worktree `item` records, as Claude
/// Code's `-w` does after its first prompt is already out. The folder is missing
/// then because it is on its way, not because it is gone (#2399).
async fn making_tree(session: Option<&Session>, item: Option<&SessionIndexItem>) -> bool {
    let (Some(s), Some(item)) = (session, item) else { return false };
    s.harness.caps().creates_own_worktree
        && item.worktree_name.is_some()
        && !s.status.lock().await.announced
        && !tokio::fs::try_exists(&item.cwd).await.unwrap_or(false)
}

/// The live session in a locked slot, or the error every caller answers a dead
/// child with.
fn live<'a>(slot: &'a mut Option<Session>, id: &str) -> Result<&'a mut Session> {
    slot.as_mut().with_context(|| format!("no running session {id}"))
}

/// Sends under way, and whether the server has committed to exiting. See
/// [`SessionManager::close_if_idle`].
static SENDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
use std::sync::atomic::Ordering::SeqCst;

/// Whether a send is under way, which a new session's first is before it
/// joins the map.
pub fn sends_under_way() -> bool {
    SENDS.load(SeqCst) > 0
}

/// One session with something running, as [`SessionManager::activity`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionActivity {
    pub session_id: String,
    pub turn: bool,
    /// `(id, kind)` per outstanding background task.
    pub tasks: Vec<(String, String)>,
    /// Its slot was locked, so what runs could not be read: counted as busy.
    pub unknown: bool,
}

/// Set once the server is exiting for good, never reset.
static EXITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Holds every send from now on, for a server that is exiting regardless.
pub fn hold_sends() {
    EXITING.store(true, SeqCst);
    CLOSING.store(true, SeqCst);
}

/// Whether the server is on its way out, so a child dying now was stopped by
/// the exit rather than failing.
pub fn exiting() -> bool {
    EXITING.load(SeqCst)
}

/// One send counted for its whole length, waiting first while a restart is
/// closing the server — which ends the wait by exiting, or by finding work
/// and reopening.
pub(crate) struct Sending;

impl Sending {
    pub(crate) async fn enter() -> Self {
        loop {
            SENDS.fetch_add(1, SeqCst);
            if !CLOSING.load(SeqCst) {
                return Sending;
            }
            SENDS.fetch_sub(1, SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    /// [`Self::enter`] for a child's reader, whose last events are still to be
    /// logged when the server is exiting for good: that wait would never end.
    pub(crate) async fn enter_unless_exiting() -> Option<Self> {
        loop {
            if exiting() {
                return None;
            }
            if let Ok(counted) = tokio::time::timeout(std::time::Duration::from_millis(200), Self::enter()).await {
                return Some(counted);
            }
        }
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        SENDS.fetch_sub(1, SeqCst);
    }
}

impl SessionManager {
    /// This session's slot, made on first use. Slots are never removed: one is
    /// a few words, and removing it under a send still holding it would strand
    /// the child that send puts back.
    async fn slot(&self, id: &str) -> Slot {
        self.sessions.lock().await.entry(id.to_string()).or_default().clone()
    }

    /// The slot only where one exists, so a read of a session never touched
    /// allocates nothing.
    async fn existing(&self, id: &str) -> Option<Slot> {
        self.sessions.lock().await.get(id).cloned()
    }

    /// Whether a child runs for `session_id`, so a fact it read at spawn may be
    /// stale. A slot locked by a send counts: that send may be spawning one.
    pub async fn has_child(&self, session_id: &str) -> bool {
        let Some(slot) = self.existing(session_id).await else { return false };
        slot.try_lock().map_or(true, |guard| guard.is_some())
    }

    /// Commits the server to exiting if nothing is running, and holds every
    /// send from then on — the process is about to end under it. Counted from
    /// a send's start, since a new session joins the map only once its prompt
    /// is out. `SENDS` goes up before `CLOSING` is read and the reverse here,
    /// so one of the two always sees the other.
    pub async fn close_if_idle(&self) -> bool {
        CLOSING.store(true, SeqCst);
        if SENDS.load(SeqCst) == 0 && !self.any_turn_in_flight().await && !crate::idle::updating() && !crate::idle::signing_in() && !crate::byo_boat::busy() {
            return true;
        }
        CLOSING.store(false, SeqCst);
        false
    }

    /// Ends every live child the way a settle does, all at once, for a server
    /// on its way out. Unbounded on its own — a stuck send holds its slot —
    /// so the caller bounds it.
    pub async fn stop_all(&self) {
        let slots: Vec<Slot> = self.sessions.lock().await.values().cloned().collect();
        futures_util::future::join_all(slots.into_iter().map(|slot| async move {
            if let Some(session) = slot.lock().await.take() {
                let _ = session.kill().await;
            }
        }))
        .await;
    }

    /// Pauses or resumes prompt suggestions on every live child. Children
    /// spawned later read the setting at spawn instead.
    pub async fn pause_suggestions(&self, paused: bool) {
        let slots: Vec<Slot> = self.sessions.lock().await.values().cloned().collect();
        futures_util::future::join_all(slots.into_iter().map(|slot| async move {
            if let Some(session) = slot.lock().await.as_ref() {
                if let Err(e) = session.set_suggestions_paused(paused).await {
                    eprintln!("[suggestions pause err] {e:#}");
                }
            }
        }))
        .await;
    }

    /// Whether any session has a turn running, which is what a server restart
    /// waits out. A slot locked by a send or a respawn counts as running.
    async fn any_turn_in_flight(&self) -> bool {
        let slots: Vec<Slot> = self.sessions.lock().await.values().cloned().collect();
        for slot in slots {
            let Ok(guard) = slot.try_lock() else { return true };
            if let Some(session) = guard.as_ref() {
                let Ok(tracker) = session.status.try_lock() else { return true };
                if tracker.turn_in_flight() {
                    return true;
                }
            }
        }
        false
    }

    /// What every session here has running, for the idle report: a turn, its
    /// background tasks, or `unknown` for a slot a send or respawn holds now,
    /// which may be a turn starting. `SENDS` is [`sends_under_way`]'s, apart.
    pub async fn activity(&self) -> Vec<SessionActivity> {
        let slots: Vec<(String, Slot)> =
            self.sessions.lock().await.iter().map(|(id, slot)| (id.clone(), slot.clone())).collect();
        slots
            .into_iter()
            .filter_map(|(session_id, slot)| {
                let Ok(guard) = slot.try_lock() else {
                    return Some(SessionActivity { session_id, turn: false, tasks: Vec::new(), unknown: true });
                };
                let session = guard.as_ref()?;
                let Ok(tracker) = session.status.try_lock() else {
                    return Some(SessionActivity { session_id, turn: false, tasks: Vec::new(), unknown: true });
                };
                let (turn, tasks) = (tracker.turn_in_flight(), tracker.background_tasks());
                (turn || !tasks.is_empty()).then_some(SessionActivity { session_id, turn, tasks, unknown: false })
            })
            .collect()
    }

    /// Whether a `harness` child here is mid-turn, or waits on a card or a
    /// queued prompt. A slot locked now, or a first send not in the map yet,
    /// could be that harness, so either counts.
    pub async fn harness_busy(&self, harness: Harness) -> bool {
        if SENDS.load(SeqCst) > 0 {
            return true;
        }
        let slots: Vec<Slot> = self.sessions.lock().await.values().cloned().collect();
        slots.iter().any(|slot| {
            let Ok(guard) = slot.try_lock() else { return true };
            let Some(session) = guard.as_ref().filter(|s| s.harness == harness) else { return false };
            session.status.try_lock().map_or(true, |t| t.turn_in_flight())
                || !session.pending_permissions.try_lock().is_ok_and(|p| p.is_empty())
                || !session.queued.try_lock().is_ok_and(|q| q.is_empty())
        })
    }

    /// Stops every child idle past [`IDLE_LIMIT`]. Each holds ~250MB doing
    /// nothing, and the next send resumes it as it does after a restart. A slot
    /// or tracker locked right now is busy by definition, so it is skipped.
    async fn reap_idle(&self, now: Instant) {
        self.stop_idle(now, IDLE_LIMIT, None).await;
    }

    /// Stops `harness`'s idle children after an update, or each session's next
    /// message would run on the version that was replaced. One mid-turn, or
    /// with a card or a background task, keeps its child, as in [`Self::reap_idle`].
    pub async fn retire_idle(&self, harness: Harness) {
        self.stop_idle(Instant::now(), Duration::ZERO, Some(harness)).await;
    }

    async fn stop_idle(&self, now: Instant, limit: Duration, only: Option<Harness>) {
        let slots: Vec<Slot> = self.sessions.lock().await.values().cloned().collect();
        for slot in slots {
            let Ok(mut guard) = slot.try_lock() else { continue };
            if !guard.as_ref().is_some_and(|s| only.is_none_or(|h| s.harness == h) && s.idle_past(now, limit)) {
                continue;
            }
            // Plain `kill`, as a respawn does: the next send stands in for one.
            if let Some(session) = guard.take() {
                let _ = session.kill().await;
            }
        }
    }

    /// Asks of every session whose turn is over with only shells behind it
    /// whether those shells are all servers, and tells clients where the
    /// answer moved. One process scan covers every session, and none runs while
    /// no session asks. A slot or tracker locked now is skipped, as
    /// [`Self::reap_idle`] does: the next tick catches it.
    async fn sweep_serving(&self, app: &Sink) {
        let slots: Vec<(String, Slot)> =
            self.sessions.lock().await.iter().map(|(id, s)| (id.clone(), s.clone())).collect();
        let mut asks = Vec::new();
        for (id, slot) in slots {
            let Ok(guard) = slot.try_lock() else { continue };
            let Some(session) = guard.as_ref() else { continue };
            let Some(root) = session.child.id() else { continue };
            let Ok(tracker) = session.status.try_lock() else { continue };
            if let Some(ask) = tracker.serving_question() {
                asks.push((id, session.status.clone(), root, ask));
            }
        }
        if asks.is_empty() {
            return;
        }
        let roots: Vec<(u32, usize)> = asks.iter().map(|(_, _, root, ask)| (*root, ask.shells)).collect();
        let verdicts = tokio::task::spawn_blocking(move || crate::local_servers::serving(&roots))
            .await
            .unwrap_or_default();
        for ((id, status, _, ask), ports) in asks.into_iter().zip(verdicts) {
            let mut tracker = status.lock().await;
            if !tracker.set_serving(ask, ports.clone()) {
                continue;
            }
            drop(tracker);
            if let Err(e) = app.emit("session_serving", &SessionServingEvent { session_id: id, ports }) {
                eprintln!("[serving emit err] {e}");
            }
        }
    }

    /// Takes the live child out, leaving the slot empty for the next send.
    async fn take(&self, id: &str) -> Option<Session> {
        self.existing(id).await?.lock().await.take()
    }

    /// Stops a session's child the way the idle reaper does, leaving the
    /// session as one that resumes on its next send.
    pub async fn stop(&self, id: &str) {
        if let Some(session) = self.take(id).await {
            let _ = session.kill().await;
        }
    }

    /// Routes a prompt to a session: spawns a new child, reuses a live one, or
    /// respawns via `--resume` when the id is known but its process is gone.
    pub async fn send_msg(
        &self,
        session_id: &str,
        prompt: &str,
        // Absolute paths of what the composer had attached. Re-read here rather
        // than uploaded: the frontend holds a thumbnail, not bytes.
        attachment_paths: &[String],
        // Issues named outright rather than tagged in the text. `dray new
        // --issue` is the only caller: the app sends none, since nothing in it
        // starts a session against a row. Merged with the prompt's own `#` tags,
        // which is why one list arrives here and not two — and naming an issue
        // here is what *links* it, where a tag in the text only mentions.
        issue_ids: &[String],
        harness: Harness,
        model: ModelId,
        effort: Option<Effort>,
        permission_mode: ApprovalPolicy,
        // The composer's fast-mode pick. Where a harness cannot honour it this
        // is clamped rather than obeyed — see `fast` below — so what reaches
        // the index is always what the child was actually told.
        fast: bool,
        cwd: &str,
        // Recorded, not acted on: the picker checks the branch out when the
        // user picks it, so by here the tree is already on it.
        branch: Option<&str>,
        use_worktree: bool,
        worktree_name: Option<&str>,
        // Where the worktree starts from, already resolved by the caller — the
        // orchestration socket turns a session id into a branch, and nothing
        // below here knows sessions. `None`, or the default branch picked, is
        // the ordinary case and hands the tree to `claude -w`, which forks it
        // from `origin/<default>`.
        base: Option<&git::Base>,
        is_new_session: bool,
        // Set only for a session created over the orchestration socket. The
        // composer never has one, and it is recorded rather than acted on —
        // the depth cap reads it back off the index on the *next* create.
        parent_session_id: Option<&str>,
        // Kept out of the sidebar, surfacing only as cards beside the parent. Only the
        // orchestration socket sets it, and only with a parent.
        hidden: bool,
        // A title the caller already knows, set and locked now so none is
        // generated. Only `dray session new --title` names one.
        title: Option<&str>,
        // The session that relayed this prompt, for a message arriving over the
        // orchestration socket. `None` everywhere else: the composer's prompts
        // are the user's own, and a `user_message` with a sender is drawn
        // differently.
        from: Option<MessageSender>,
        // The client's device, and in a bot's chat its time, named to the agent
        // beside the prompt. Only the `send_msg` command sets it: a relay, a
        // routine or Dray's own prompt was typed on nothing.
        origin: Option<Origin>,
        // Set by the auto-continue timer alone: the schedule it fires for. It
        // is claimed under this session's lock below, the lock a user's send
        // holds while it drops the schedule, so whichever goes first wins and
        // a prompt of theirs is never followed by a stale `continue`.
        claim_continue: Option<&str>,
        app: &Sink,
    ) -> Result<SendOutcome> {
        let _counted = Sending::enter().await;
        // A task moves agent only through `switch_agent`, ahead of the send
        // that picked it. A caller that read the index before a move (a relay,
        // the auto-continue timer) sends on what the task runs now instead of
        // moving it back.
        let row = match is_new_session {
            true => None,
            false => get_session_index_item(session_id).await?,
        };
        // A bot being moved takes nothing: it would land on the copy left behind.
        let _entered = crate::bots::moving::enter(row.as_ref().map_or(cwd, |r| &r.cwd))?;
        let moved = row.filter(|i| i.harness != harness);
        let (harness, model, effort, permission_mode, fast) = match moved {
            Some(i) => (i.harness, i.model, i.effort, i.permission_mode, i.fast),
            None => (harness, model, effort, permission_mode, fast),
        };
        crate::agent_upkeep::wait_out_update(harness).await;
        // A bot's composer draws no stance picker, so a chat it opens again (an
        // agent switch, or the first after a settle) takes the bot's saved one
        // rather than whatever the composer last held. A new bot has none yet
        // and keeps the pick New bot sent.
        let permission_mode = match is_new_session && crate::bots::opens_chat(session_id) {
            true => crate::bots::saved_stance(cwd, harness).await.unwrap_or(permission_mode),
            false => permission_mode,
        };
        let model_spec = runnable_model_spec(harness, &model).await?;

        let effort = model_spec
            .as_ref()
            .and_then(|spec| resolve_effort(spec, effort));

        // Clamped to what this harness *and this model* have a route to, and
        // clamped **here** so the index records what the child was told rather
        // than what was asked for. A `true` sitting on an entry that cannot
        // honour it is not a cosmetic lie: it draws a lit switch over a session
        // running at ordinary speed, and `dray new` hands it down to every
        // same-harness child the session spawns.
        //
        // Both halves are needed and the composer is not one of them. It runs
        // the same narrowing in `fastFor`, but `dray new --fast --model haiku`
        // never goes near it — the orchestration socket reaches this function
        // directly, which is the whole reason the rule is restated on this side.
        //
        // `None` means no model was named at all, since a model that *is* named
        // and cannot run here already bailed above. fx is the one harness where
        // that is ordinary and still fast: it applies fast mode per model itself
        // and publishes no list of which, so "let fx decide" is as able to run
        // fast as any named model. `standsWithNoModel` in `fastMode.ts` is the
        // same reading, stated there because neither side can call the other.
        let fast = clamp_fast(harness, model_spec.as_ref(), fast);

        // Resolved once for every path below — created, live, queued and
        // resumed alike — so a `#DRA-53` means the same thing whichever one the
        // prompt takes. The prompt comes back with any *named* issue appended as
        // a tag, so from here `prompt` is what the model will actually be given
        // and the transcript will actually draw. Best effort by design: an
        // unreachable tracker leaves the text as it was and costs nothing else.
        //
        // Two lists, and the split is the point: `mentioned` rides the prompt
        // event so the tag draws as a button, `linked` is written onto the
        // session and holds only what a caller named outright. See
        // [`issues::expand_tags`].
        let expanded = issues::expand_tags(prompt, issue_ids).await;
        let prompt = expanded.prompt.as_str();
        let issues = &expanded.mentioned;
        let linked_issues = &expanded.linked;

        if is_new_session {
            // Refused before anything is written, and that ordering is the
            // whole of it. The index entry lands before spawn on purpose, so a
            // session failing for a reason we could not predict is still
            // visible in the sidebar — but a missing CLI is predictable, and
            // taken through that path it leaves an empty row pointing at an
            // agent that can never start, which every retry fails against
            // identically.
            //
            // Refusing here instead means there is nothing to delete and
            // nothing to select: the composer never unmounts, `useDraft` still
            // holds the text under the new-task key, and retry is pressing send
            // again once the CLI is installed.
            if !crate::binpath::agent_available(harness).await {
                crate::analytics::agent_start_failed(harness, crate::analytics::StartFailure::NotInstalled);
                bail!(
                    "{} isn't installed. {}, then send again.",
                    harness.label(),
                    harness.install_advice(),
                );
            }
            require_dir(cwd, "The project folder").await?;
            // Held until the child is in the slot: a send arriving off the row
            // written below would find the slot empty and start a second child
            // on the same id. From here, so a start sent again under its own id,
            // its reply lost, waits for the first and answers with its session.
            let slot = self.slot(session_id).await;
            let mut slot_guard = slot.lock().await;
            if get_session_index_item(session_id).await?.is_some() {
                return started_already(session_id).await;
            }
            // A bot whose chat opens on a welcome has it logged ahead of this
            // first prompt; marked here, where "first" is known for certain.
            // An agent switch is marked here too, for the hand-over.
            crate::bots::mark_new_chat(session_id, cwd, harness).await;

            // Only Claude Code's `-w` makes its own tree. For everything else
            // the tree has to be one Dray makes — the same route `--from`
            // already takes, started where the CLI would have started it.
            // Without this the tree is never created, and the session bails
            // inside `Session::init` with its row already in the index: a
            // sidebar row pointing at a directory that never existed and can
            // never start. `HEAD` where there is no remote, matching what the
            // CLI itself falls back to when the fetch fails.
            //
            // The default branch picked by name is no base at all: it starts
            // from `origin/<default>` as an unpicked one does.
            //
            // Fetched for `-w` too, though the CLI fetches again: the baseline
            // below is read before the child starts, and read off a stale
            // `origin/<default>` it counts every newer upstream commit as the
            // first turn's work.
            let base = match base {
                Some(git::Base::Branch(b)) if git::is_default_branch(cwd, b).await => None,
                other => other,
            };
            let (default_base, mut start) = match (use_worktree, base) {
                (true, None) => default_start(cwd, harness).await,
                _ => (None, None),
            };
            let resolved_base = match (harness.caps().creates_own_worktree, use_worktree, base) {
                (false, true, None) => Some(git::Base::Fork(default_base.clone().unwrap_or_else(|| "HEAD".into()))),
                _ => None,
            };
            let base = base.or(resolved_base.as_ref());

            // On a machine made for one task (a Boat task's, so far) the task
            // takes the checkout itself, on the branch its tree would have had:
            // the checkout holds the base's install and build, which a fresh
            // tree redoes (#1927). Every other machine, a Cloud bot's included,
            // keeps worktrees. Only where no other
            // session runs in it and nothing is uncommitted, judged and taken
            // under one lock held until the row is written, so a task starting
            // alongside finds this one and gets a worktree. A branch or PR base
            // keeps its tree, which may share that branch with another checkout.
            // A spare warmed for the task already made its branch, and the task
            // takes both.
            let mut in_place_lock = None;
            let mut in_place_spare = None;
            let in_place_from = match base {
                None => Some(default_base.unwrap_or_else(|| "HEAD".into())),
                Some(git::Base::Fork(from)) => Some(from.clone()),
                Some(_) => None,
            };
            let in_place_from = match in_place_from {
                Some(from) if use_worktree && crate::cloud_machine::is_task_machine().await => {
                    let lock = IN_PLACE.lock().await;
                    let picks = match parent_session_id {
                        None => spare_picks(harness, model_spec.as_ref(), effort, permission_mode, fast, cwd, true).await,
                        Some(_) => None,
                    };
                    in_place_spare = warm::take_in_place(picks.as_ref(), cwd).await;
                    match in_place_spare.is_some() || checkout_free(cwd).await {
                        true => {
                            in_place_lock = Some(lock);
                            Some(from)
                        }
                        false => None,
                    }
                }
                _ => None,
            };

            let worktree_name = if use_worktree {
                Some(resolve_unclaimed_worktree_name(cwd, worktree_name).await?)
            } else {
                None
            };
            // The name lends the branch its name, and the session is from here
            // on one in the project itself.
            let pre_branched = in_place_spare.as_ref().and_then(|s| s.branched.clone());
            let (worktree_name, in_place) = match (in_place_from, worktree_name, &pre_branched) {
                (Some(from), Some(_), Some(spare)) => (None, Some((spare.branch.clone(), from))),
                (Some(from), Some(name), None) => (None, Some((git::worktree_branch(&name), from))),
                (_, name, _) => (name, None),
            };

            let session_cwd = match &worktree_name {
                Some(name) => worktree_path(cwd, name),
                None => cwd.to_string(),
            };

            // Read back rather than taken from the caller: the picker sends
            // `None` when the user didn't touch it, and the repo is still on
            // some branch worth recording. Non-repos report `None` and stay that
            // way. `head_branch` alone, not `list_branches`, whose dirty count
            // and remote listing cost ~360ms of the first word on a real repo.
            //
            // Ahead of the worktree below, though it reads the project root and
            // `worktree add` never moves that HEAD: it is one more fallible step
            // that would otherwise sit inside the window the rollback has to
            // cover, and the shortest window is the one least able to go wrong.
            let branch = match (&in_place, branch) {
                (Some((made, _)), _) => Some(made.clone()),
                (None, Some(b)) => Some(b.to_string()),
                (None, None) => git::head_branch(cwd).await,
            };
            // Where to put the checkout back should the row fail to land.
            let in_place_back = match &in_place {
                Some(_) if pre_branched.is_some() => pre_branched.as_ref().map(|b| b.back.clone()),
                Some((made, from)) => {
                    let back = git::current_place(cwd).await;
                    git::branch_in_place(cwd, made, from).await?;
                    back
                }
                None => None,
            };

            // A base ref is the one case Dray makes the tree itself. The harness
            // cannot be told where to fork from — `-w` resolves the default
            // branch and fetches `origin/<it>`, and its flag surface exposes no
            // base at all — so the tree is created here and the child is spawned
            // *into* it with no `-w`. Refused for a session with no worktree,
            // which would mean checking a ref out over whatever the reader has
            // in the project root.
            //
            // Ahead of the index write, unlike the spawn below: a base git
            // cannot resolve has left nothing behind at all and the caller is
            // getting the error.
            // The branch a tree on an existing branch is on, and for one left
            // detached, the line telling its agent how to push.
            let tree = match (base, &worktree_name) {
                _ if in_place.is_some() => None,
                (Some(git::Base::Pr(head)), Some(name)) => {
                    // `start_pr_session` already put the push line in the prompt.
                    git::create_worktree_on_branch(cwd, name, head).await?;
                    Some((Some(head.branch.clone()), None))
                }
                (Some(git::Base::Branch(branch)), Some(name)) => {
                    let made = git::create_worktree_from_branch(cwd, name, branch).await?;
                    let push = match made {
                        git::PrTree::Detached => Some(detached_push_line(cwd, branch).await),
                        git::PrTree::OnBranch => None,
                    };
                    Some((Some(branch.clone()), push))
                }
                (Some(git::Base::Fork(base)), Some(name)) => {
                    git::create_worktree(cwd, name, base).await?;
                    let moved = match start.take() {
                        Some(start) => start.moved().await,
                        None => None,
                    };
                    if let Some(now) = moved {
                        if let Err(e) = git::restart_worktree(&session_cwd, name, &now).await {
                            eprintln!("[worktree] making {session_cwd} again at {now}: {e:#}");
                            git::remove_worktree(cwd, &session_cwd, Some(&git::worktree_branch(name))).await?;
                            git::create_worktree(cwd, name, &now).await?;
                        }
                    }
                    Some((None, None))
                }
                (Some(_), None) => bail!("a base needs a worktree to check it out into"),
                (None, _) => None,
            };
            let owned_worktree = tree.is_some();

            // Indexed before the process spawns, so a session that fails to
            // start is still visible rather than vanishing without a trace.
            let mut item = SessionIndexItem::new(
                session_id,
                harness,
                &session_cwd,
                cwd,
                worktree_name.as_deref(),
                branch.as_deref(),
                prompt,
                model,
                effort,
                permission_mode,
                fast,
                parent_session_id,
            );
            // A tree on an existing branch is on that branch, not
            // `worktree-<name>`, even detached, and the record is what every
            // reader of a session's branch goes by.
            let push_line = match tree {
                Some((on_branch, push)) => {
                    if on_branch.is_some() {
                        item.branch = on_branch;
                    }
                    push
                }
                None => None,
            };
            // Written with the entry rather than linked after it: the row
            // appears before the child spawns, and a tab that arrived a beat
            // later would be one more thing moving while the first turn starts.
            item.issues = linked_issues.clone();
            item.hidden = hidden;
            item.in_place = in_place.is_some();
            // In the entry's first write, or a client reading the index between
            // two writes would take the run for the bot's chat.
            item.routine_run = crate::routines::pending_run(session_id);
            let title = title.map(str::trim).filter(|t| !t.is_empty());
            if let Some(title) = title {
                item.title = title.to_string();
                item.title_locked = true;
            }

            // A thread in the project itself takes the warm spare where one is
            // up on these picks, and records the id it runs under in the same
            // write. Not a worktree, which `-w` makes at spawn, nor a task, whose
            // prompt is not the one the spare was started with.
            // A task branched in place takes only a spare warmed for one, taken
            // above, which made the branch before it spawned.
            let spare_picks = match (&worktree_name, parent_session_id) {
                (None, None) if in_place.is_none() => {
                    spare_picks(harness, model_spec.as_ref(), effort, permission_mode, fast, cwd, false).await
                }
                _ => None,
            };
            let spare = match (in_place_spare, &spare_picks) {
                (Some(spare), _) => Some(spare),
                (None, Some(picks)) => warm::take(picks).await,
                (None, None) => None,
            };
            item.claude_id = spare.as_ref().and_then(|s| s.claude_id());

            // The one failure that has to undo the tree, and the row that just
            // failed to be written is exactly why: removal is offered from a
            // session's own row, so an orphan here is one nothing in the app can
            // ever reach and `git worktree remove` by hand is the only recovery.
            // The spawn below is deliberately *not* covered — by then the row
            // exists, and deleting the session already takes the tree with it.
            //
            // Only a tree Dray made. A `-w` one does not exist yet, and the
            // failed create above left nothing to undo.
            if let Err(e) = append_session_index_item(item.clone()).await {
                if let Some(mut spare) = spare {
                    // Its branch is the task's now, put back with it below.
                    spare.branched = None;
                    spare.discard();
                }
                if owned_worktree {
                    // Logged, not propagated: the caller has to see what
                    // actually failed, not how the tidy-up went.
                    // `worktree-<name>`, as settling names it, never the
                    // record: a tree on a PR's head leaves that branch to
                    // the reader either way, since it may be theirs.
                    let made = worktree_name.as_deref().map(git::worktree_branch);
                    if let Err(undo) = git::remove_worktree(cwd, &session_cwd, made.as_deref()).await {
                        eprintln!("could not roll back {session_cwd}: {undo}");
                    }
                }
                if let (Some((made, _)), Some(back)) = (&in_place, &in_place_back) {
                    if let Err(undo) = git::undo_branch_in_place(cwd, made, back).await {
                        eprintln!("could not put {cwd} back on {back}: {undo}");
                    }
                }
                return Err(e);
            }
            drop(in_place_lock);
            if let Err(e) = crate::bots::spend_first_pick(session_id, cwd, app).await {
                eprintln!("[bot first pick] {e:#}");
            }

            // Reported here rather than at the top of this block, where the
            // harness is already known: everything between the two can still
            // fail, and a session counted before its row exists is a start that
            // never happened. Which harness and model people actually reach for
            // is the question this answers — nothing about the prompt, which is
            // the reader's own text and never leaves the machine.
            // Read off the index entry rather than the arguments, which the
            // build above has already consumed — and which is the better source
            // anyway: this reports what was actually written down. Skipped for
            // a remote reader's app, which reports the session itself.
            if !crate::analytics::client_counts() {
                crate::analytics::session_started(&item);
            }

            // Detached: generation takes ~16s and the snapshot below is what the
            // composer waits on. The title written above stands until this lands.
            if title.is_none() {
                crate::title::spawn_title_generation(session_id, harness, prompt, app);
            }

            // Taken before the child exists, so nothing it does can end up
            // inside its own baseline. A worktree the CLI has yet to create has
            // no directory to snapshot, so that case resolves the fork point the
            // tree will start from instead — slightly approximate, since the CLI
            // fetches `origin/<default>` again and an upstream commit landing
            // since the fetch above would read as this turn's work. A tree created above has
            // none of that: it is on disk and clean, so its snapshot is exact.
            // With the fetch still running, the fork point is read after it.
            let fetching = start.is_some();
            let baseline = async {
                match (owned_worktree, worktree_name.is_some()) {
                    (false, true) if fetching => None,
                    (false, true) => git::base_ref_tree(cwd).await,
                    (true, _) => git::fresh_tree(&session_cwd).await,
                    _ => git::snapshot_tree(&session_cwd).await,
                }
            };
            // The spare beside the snapshot: nothing runs in it until the
            // prompt, so it cannot end up inside the baseline.
            let started = async {
                let spare = spare?;
                start_idle_sweep();
                start_serving_sweep(app);
                match spare.start(session_id, app).await {
                    Ok(session) => Some(session),
                    Err(e) => {
                        eprintln!("[warm] {e:#}");
                        None
                    }
                }
            };
            let (baseline, started) = tokio::join!(baseline, started);
            if started.is_none() && item.claude_id.take().is_some() {
                set_session_claude_id(session_id, None).await?;
            }

            // A tree we made is a directory that already exists and a checkout
            // already on the right commit, so the child starts in it and is told
            // nothing about worktrees at all. Every other creation spawns at the
            // project root, because the directory `-w` is about to make cannot
            // be `chdir`ed into before it exists.
            let (spawn_cwd, spawn_worktree) = if owned_worktree {
                (session_cwd.as_str(), None)
            } else {
                (cwd, worktree_name.as_deref())
            };

            // After the title and the index's first-prompt reading, which
            // describe the reader's words, not how the tree pushes.
            let sent = match &push_line {
                Some(line) => format!("{prompt}\n\n{line}"),
                None => prompt.to_string(),
            };
            let mut session = match started {
                Some(session) => session,
                None => {
                    let started = Session::init(
                        session_id,
                        harness,
                        model_spec.as_ref(),
                        effort,
                        permission_mode,
                        fast,
                        spawn_cwd,
                        &session_cwd,
                        spawn_worktree,
                        start,
                        is_new_session,
                        None,
                        app,
                    )
                    .await;
                    match started {
                        Ok(session) => session,
                        Err(why) => {
                            return Err(keep_unsent(
                                session_id, harness, &sent, attachment_paths, issues, baseline, from, origin, why, app,
                            )
                            .await)
                        }
                    }
                }
            };
            let baseline = match fetching {
                true => git::base_ref_tree(cwd).await,
                false => baseline,
            };
            if let Err(error) = session
                .send_msg(&sent, attachment_paths, issues, baseline, from, origin, app)
                .await
            {
                // Nothing has this session yet — the slot is filled below — so
                // returning here is the last anything can reach that child, and
                // a `Child` is not reaped on drop. Reachable with the child
                // alive and well on Codex, where the send is a request the
                // server can refuse or leave unanswered.
                //
                // The whole tree, unlike the respawn below, which wants the dev
                // server it started to outlive it: nothing can reach *this*
                // child again, so an MCP server it got as far as spawning has
                // no owner left. The same reading `grok::open_session` takes of
                // an agent left half-started.
                let _ = session.kill_tree().await;
                return Err(error);
            }
            // The prompt event is synthesized by `send_msg`, so read the log
            // back rather than returning empty — otherwise the frontend's first
            // render drops the user's own message.
            let events = match list_session_events(session_id).await {
                Ok(events) => events,
                Err(error) => {
                    // As above: nothing has this session yet.
                    let _ = session.kill_tree().await;
                    return Err(error);
                }
            };
            // pi and omp started on no model have recorded the one they run,
            // and the snapshot must not put the unset pick back over it.
            if item.model.is_unset() && matches!(harness, Harness::Pi | Harness::Omp) {
                item.model = session.model.clone();
            }
            *slot_guard = Some(session);

            // Returned so the frontend learns the resolved worktree name and
            // the backend-truncated title rather than guessing either.
            return Ok(SendOutcome {
                issues: item.issues.clone(),
                snapshot: Some(SessionSnapshot {
                    index_item: item,
                    events,
                    older_before: None,
                    lite: false,
                }),
                queued: None,
            });
        }

        // This session's lock alone, held across the kill, spawn and git below
        // so two sends to one session cannot both respawn it — while every other
        // session's Stop and send carry on.
        let slot = self.slot(session_id).await;
        let mut slot_guard = slot.lock().await;

        // A child that exited on its own still sits in the slot, and writing to
        // it fails. Dropped here, so this send resumes it like any idle session.
        drop_exited(&mut slot_guard, app).await;

        // A send landing while an fx compaction runs waits it out, so it never
        // queues onto the compacting child: that child compacts again before
        // every request past a tenth of the window, which would cost a real
        // turn its own context. Unlocked while it waits, as the compaction's
        // close may need the slot.
        let fx_compact = harness == Harness::Fx
            && !is_new_session
            && prompt.trim() == crate::bots::compact::COMPACT
            && attachment_paths.is_empty();
        for _ in 0..FX_COMPACTION_WAIT_SECS {
            let compacting = match slot_guard.as_ref() {
                Some(s) if !fx_compact && matches!(&s.stdin, Transport::Fx(fx) if fx.compacts()) => s.status.clone(),
                _ => break,
            };
            if !compacting.lock().await.turn_in_flight() {
                break;
            }
            drop(slot_guard);
            tokio::time::sleep(Duration::from_secs(1)).await;
            slot_guard = slot.lock().await;
            drop_exited(&mut slot_guard, app).await;
        }

        if let Some(at) = claim_continue {
            let Some((item, send)) = crate::store::take_continue_at(session_id, at).await? else {
                return Ok(SendOutcome::default());
            };
            app.emit(crate::orchestration::SESSION_CHANGED, &item).ok();
            if !send {
                return Ok(SendOutcome::default());
            }
        }

        refuse_send(get_session_index_item(session_id).await?.as_ref(), harness)?;
        // An idle child whose first turn since a switch ended before it said
        // anything may have dropped that prompt, and the replay with it. A
        // spawn below asks the same itself.
        if let Some(s) = slot_guard.as_ref() {
            if !s.status.lock().await.turn_in_flight() {
                if let Some(item) = get_session_index_item(session_id).await? {
                    crate::bots::mark_switch_if_unanswered(&item).await;
                }
            }
        }

        // Decided here rather than by the caller: the frontend's own `busy` is
        // optimistic, and this is the only reading taken on the same lock the
        // write goes out under.
        // Three readings, not one, because the questions below differ: whether
        // anything is working at all decides that the child must not be
        // replaced, while only an open model call means this prompt has a turn
        // to be folded into.
        let (busy, turn_in_flight, tool_in_flight, auth_failed) =
            match slot_guard.as_ref() {
                Some(s) => {
                    let tracker = s.status.lock().await;
                    (
                        tracker.has_outstanding_work(),
                        tracker.turn_in_flight(),
                        tracker.tool_in_flight(),
                        tracker.auth_failed(),
                    )
                }
                None => (false, false, false, false),
            };

        // Stop can close the turn with the tree still half made, and replacing
        // the child then would leave it that way.
        let making_tree = making_tree(slot_guard.as_ref(), get_session_index_item(session_id).await?.as_ref()).await;
        let busy = busy || making_tree;

        // Effort is fixed at spawn — the CLI has no `set_effort` control request
        // — so changing it means replacing the child. Resuming by id keeps the
        // conversation, and the log continues from the persisted seq.
        //
        // Never while anything runs, which is the *wider* reading on purpose:
        // the kill would destroy not just a turn in flight but every background
        // task the child is still carrying. The index still records the pick
        // below, so the next idle send is what respawns.
        //
        // A login that ran out is the other reason, and it is not a setting at
        // all — see [`respawn_needed`], which is where the two part company.
        // Settings' Prompt suggestions switch moved since the child was spawned.
        let suggestions_stale = match slot_guard.as_ref() {
            Some(s) if s.harness == Harness::ClaudeCode => {
                crate::harness::claude_code::suggestions_stale(&s.id).await
            }
            _ => false,
        };
        let settings_changed = slot_guard.as_ref().is_some_and(|s| {
            let caps = s.harness.caps();

            suggestions_stale
                || (s.effort != effort && !caps.applies_effort_in_place)
                || (s.model != model && !caps.applies_model_in_place)
                || (s.permission_mode != permission_mode
                    && !stance_in_place(s.harness, s.launch_stance, permission_mode))
            // No fast-mode arm: every harness that has one moves a running
            // child, so a pick never replaces anything.
        });

        // fx compacts only in a child started to (`fx::compact`), so a
        // `/compact` and the send after it each swap the child for the other
        // kind, under the same idle rule as a setting.
        if fx_compact && (turn_in_flight || busy) {
            bail!("fx can compact only once this task is idle, with no turn or background task running.");
        }
        let swap_fx = slot_guard
            .as_ref()
            .is_some_and(|s| matches!(&s.stdin, Transport::Fx(fx) if fx.compacts() != fx_compact));

        if respawn_needed(auth_failed, turn_in_flight, busy, settings_changed || swap_fx) {
            if let Some(s) = slot_guard.take() {
                s.retire(withdraw_all(&s.pending_permissions), app);
                s.kill().await?;
            }
        }
        // Cleared on every other fx send, so a compaction that failed before its
        // spawn leaves no ordinary send a compacting child.
        if harness == Harness::Fx {
            crate::harness::fx::compact_on_next_spawn(session_id, fx_compact && slot_guard.is_none());
        }

        // The caller's `cwd` is a hint for a new session only. From here on the
        // recorded one wins: with a project picker the two can disagree, and
        // resuming in the wrong directory is both silent and destructive. It is
        // also where the baseline gets snapshotted, so a stale value would
        // diff the wrong tree.
        let indexed = get_session_index_item(session_id).await?;
        let unstarted = match indexed.as_ref().filter(|_| slot_guard.is_none()) {
            Some(item) => never_started(item).await,
            None => false,
        };
        // Claude Code makes its own tree, and an agent that died starting may
        // have made none. Nothing ever ran on its branch, so making it is safe.
        let unmade = unstarted
            && harness.caps().creates_own_worktree
            && !tokio::fs::try_exists(&indexed.as_ref().expect("read just above").cwd).await.unwrap_or(false);
        let session_cwd = match &indexed {
            Some(item) => item.cwd.clone(),
            None => cwd.to_string(),
        };
        // A fork into a new worktree has no folder until this send makes one,
        // further down, nor has a task whose child is still making it; only
        // the project has to be there already.
        match indexed.as_ref().filter(|i| i.worktree_name.is_some() && (i.fork_from.is_some() || making_tree || unmade)) {
            Some(unmade) => require_dir(&unmade.project_path, "The project folder").await?,
            None => require_dir(&session_cwd, "This session's folder").await?,
        }

        // Recorded before the prompt goes out, and before the queue branch
        // below returns: a tag on a prompt held behind a running turn still
        // says what the session is about, and the panel's tab should not wait
        // on a boundary to appear. Failures are logged and dropped — the link
        // is a record, and losing one must not cost the send.
        //
        // What goes back to the frontend is read as the send ends
        // ([`links_now`]), never kept from here: a resume can take seconds, and
        // a link removed or added in them would be undone on screen.
        for issue in linked_issues {
            if let Err(e) = link_session_issue(session_id, issue.clone()).await {
                eprintln!("[issue link err] {e:#}");
            }
        }

        if let Some(s) = slot_guard.as_mut() {
            // A turn-end flush may have moved an fx child off the settings this
            // record holds; catch up before anything is compared against it.
            if let Transport::Fx(fx) = &s.stdin {
                if let Some(landed) = fx.take_applied() {
                    if let Some(model) = landed.model {
                        s.model = model;
                    }
                    if let Some(effort) = landed.effort {
                        s.effort = Some(effort);
                    }
                    if let Some(mode) = landed.mode {
                        s.permission_mode = mode;
                    }
                    if let Some(fast) = landed.fast {
                        s.fast = fast;
                    }
                }
            }

            // An index model this record doesn't hold was written by the child
            // moving itself: Claude Code's refusal fallback, or a pi or omp
            // `model_changed` (a typed `/model`, a fallback), which the read
            // loop records where it cannot reach this struct. What the child
            // runs is no longer known here, so the record is cleared and the
            // pick below goes out whatever it is — under this lock, so no
            // ordering can lose it.
            let moves_itself = matches!(s.harness, Harness::ClaudeCode | Harness::Pi | Harness::Omp);
            if moves_itself && indexed.as_ref().is_some_and(|i| i.model != s.model) {
                s.model = ModelId::default();
            }

            // Before the send, so the index reflects intent even if writing to
            // the child fails — the prompt event is persisted ahead of stdin too.
            record_picks(session_id, model.clone(), effort, permission_mode, fast, app).await?;

            // Mid-turn only where the harness takes a live control while a
            // model call is open, verified against each CLI: Claude Code's and
            // pi's next call inside the turn runs on the new model, and grok
            // and OpenCode take the option. fx refuses ("Prompt already in progress"), so
            // its pick is deferred to the flush that opens the queued turn.
            // Codex steers a queued prompt into the running turn and ignores
            // its model, so nothing can move it — the composer locks those
            // controls mid-turn instead.
            let applied = !turn_in_flight
                || matches!(
                    s.harness,
                    Harness::ClaudeCode | Harness::Grok | Harness::Pi | Harness::Omp | Harness::OpenCode | Harness::Antigravity
                );
            if applied {
                apply_live_controls(s, session_id, &model, model_spec.as_ref(), effort, permission_mode, fast, app)
                    .await?;
            }

            // A model call is open, so this prompt is held rather than sent. The
            // live controls above have already gone out where the harness takes
            // them mid-turn; elsewhere the index has the pick for the next idle
            // send.
            //
            // Gated on the turn, not on `busy`: a session holding a background
            // task reads busy with its main thread idle, and queueing there left
            // the prompt waiting on a boundary that task would never produce.
            if turn_in_flight {
                // A tool is running, so the CLI's next injection point — that
                // tool's result — is still ahead, and writing now is what lands
                // the prompt on it. Holding for the `tool_call_completed` this
                // app can see would miss it: the CLI dispatches the next model
                // call within a few milliseconds of emitting the result line, so
                // the prompt would sit in its buffer through another whole tool
                // call before being read. Measured, and the reason this branch
                // exists rather than one uniform hold.
                //
                // The cost is that there is no window to cancel in — which the
                // UI states by itself, since a prompt written straight through
                // draws no pending row and so offers no Esc.
                // pi and grok each hold a steering queue of their own and
                // drain it at the next boundary inside the run, so there is
                // nothing for Dray's queue to do here and no boundary for it to
                // race for — whether or not a tool happens to be running now.
                if s.stdin.steers() {
                    s.steer(prompt, attachment_paths, issues, from, origin, app).await?;
                    return Ok(SendOutcome {
                        issues: links_now(session_id).await,
                        ..Default::default()
                    });
                }

                // fx has no injection point at all: `session/prompt` blocks for
                // the turn and a second one written meanwhile takes over the one
                // id the read loop settles the turn on, so the first is never
                // closed. It queues to the turn's end, whatever is running — and
                // the decision is atomic with the turn-end reservation, so a
                // completion cannot slip between the check and the enqueue.
                // `None` means the turn ended under this read: fall through and
                // start a new one.
                if s.stdin.one_prompt_per_turn() {
                    // Deferred before the enqueue, so the flush that drains this
                    // prompt finds it under the same locks. The whole pick rather
                    // than what differs from the `Session`: a flush still out
                    // can move the child after this comparison, and a repeat is a
                    // request fx answers without complaint.
                    if let (false, Transport::Fx(fx)) = (applied, &s.stdin) {
                        fx.defer_controls(DeferredControls {
                            model: model_spec.clone(),
                            effort,
                            mode: permission_mode,
                            fast,
                        });
                    }
                    if let Some(queued) = s
                        .queue_if_in_flight(prompt, attachment_paths, issues, from.clone(), origin.clone(), app)
                        .await?
                    {
                        return Ok(SendOutcome {
                            snapshot: None,
                            queued: Some(queued),
                            issues: links_now(session_id).await,
                        });
                    }
                    // The turn ended under the read, so this send opens the next
                    // one itself and can apply its settings the ordinary way.
                    if !applied {
                        if let Transport::Fx(fx) = &s.stdin {
                            fx.take_deferred();
                        }
                        apply_live_controls(s, session_id, &model, model_spec.as_ref(), effort, permission_mode, fast, app)
                            .await?;
                    }
                } else {
                    if tool_in_flight {
                        s.queue_and_flush(prompt, attachment_paths, issues, from, origin, app)
                            .await?;
                        return Ok(SendOutcome {
                            issues: links_now(session_id).await,
                            ..Default::default()
                        });
                    }

                    // Re-read under the status lock: `turn_in_flight` above is
                    // stale by every await since, and a turn that ended in
                    // between has already run its flush. Queued then, the
                    // prompt waited on a boundary that never came.
                    if let Some(queued) = s
                        .queue_if_in_flight(prompt, attachment_paths, issues, from.clone(), origin.clone(), app)
                        .await?
                    {
                        return Ok(SendOutcome {
                            snapshot: None,
                            queued: Some(queued),
                            issues: links_now(session_id).await,
                        });
                    }
                }
            }

            // Last thing before the prompt goes down the pipe: the child is idle
            // but alive, so the narrower the gap the less of the user's own
            // editing lands on the turn's side of the diff.
            let baseline = match (making_tree, &indexed) {
                (true, Some(item)) => git::base_ref_tree(&item.project_path).await,
                _ => git::snapshot_tree(&session_cwd).await,
            };
            s.send_msg(prompt, attachment_paths, issues, baseline, from, origin, app)
                .await?;
            return Ok(SendOutcome {
                issues: links_now(session_id).await,
                ..Default::default()
            });
        }

        record_picks(session_id, model, effort, permission_mode, fast, app).await?;

        // A fork that hasn't spawned yet. The app's half happened when the user
        // asked for it — log copied, entry written — and this is the spawn that
        // carries out the CLI's, after which the session resumes like any other.
        let fork_from = indexed.as_ref().and_then(|i| i.fork_from.clone());

        // A fork into a *new* worktree is the one resume whose directory does
        // not exist yet, and a missing directory cannot be `chdir`ed into.
        //
        // Read off `fork_from`, which is why every fork sets it now — pi's has
        // no CLI half to perform and ignores it, but "this fork has not spawned
        // yet" is a fact both need and only the entry can carry. Probing the
        // directory instead looks equivalent and is worse: a tree deleted by
        // hand would also read as unmade, and remaking it runs
        // `worktree add -B`, which *resets the branch* and takes any commits on
        // it with it.
        let unmade_worktree = indexed
            .as_ref()
            .filter(|item| (fork_from.is_some() || unmade) && item.worktree_name.is_some())
            .cloned();

        // Two ways to make it, and which one is the harness's own answer.
        // Claude Code takes `-w` and creates the tree itself after launch, so
        // the child spawns at the project root and the baseline can only be the
        // fork point it is about to resolve. Every other harness needs the tree
        // to exist first — so Dray makes it, and then the ordinary snapshot
        // works, which is the more exact of the two baselines.
        let mut pending_worktree = None;
        let (spawn_cwd, baseline) = match unmade_worktree {
            Some(item) if harness.caps().creates_own_worktree => {
                pending_worktree = item.worktree_name.clone();
                let baseline = git::base_ref_tree(&item.project_path).await;
                (item.project_path.clone(), baseline)
            }
            Some(item) => {
                // Made only once, however many times this runs. The tree is
                // created before the child is spawned and `fork_from` is only
                // cleared after it, so a spawn that fails leaves the
                // instruction standing and the next send arrives here again —
                // where `worktree add` on a path that exists refuses outright,
                // and a fork that failed to start once could never start at
                // all. Nothing is lost by adopting the tree: it belongs to this
                // fork, whose first send is what this is, so there is no work
                // in it yet to be surprised by.
                if !tokio::fs::try_exists(&session_cwd).await.unwrap_or(false) {
                    let name = item.worktree_name.clone().expect("checked just above");
                    let base = git::fetched_default_base(&item.project_path)
                        .await
                        .unwrap_or_else(|| "HEAD".into());

                    git::create_worktree(&item.project_path, &name, &base).await?;
                }

                (session_cwd.clone(), git::snapshot_tree(&session_cwd).await)
            }
            None => (session_cwd.clone(), git::snapshot_tree(&session_cwd).await),
        };

        // The CLI's half of a fork, for a harness that has one. pi's fork was
        // whole the moment its session file was copied, so it gets `None` here
        // and its spawn is an ordinary resume — while `fork_from` above stays
        // unfiltered, because both harnesses need the *other* fact in it: that
        // this is a fork's first send, so a worktree may still have to be made
        // and the instruction has to be cleared afterwards.
        let cli_fork = fork_from
            .as_deref()
            .filter(|_| harness.caps().fork_needs_cli);

        // A bot chat whose first send failed before its welcome was written
        // comes back here, not through creation, after a restart.
        crate::bots::mark_welcome_if_unlogged(session_id, &session_cwd).await;
        crate::bots::mark_handover_if_unanswered(session_id, &session_cwd, harness).await;
        // A task just moved to an agent with no conversation of its own here
        // starts one, and an unspawned fork has nothing on that agent to fork.
        let fresh = match indexed.as_ref() {
            Some(item) => crate::bots::mark_switch_if_unanswered(item).await == Some(false),
            None => false,
        } || unstarted;
        let cli_fork = cli_fork.filter(|_| !fresh);
        // The spare it was started on held no conversation either.
        if unstarted && indexed.as_ref().is_some_and(|i| i.claude_id.is_some()) {
            set_session_claude_id(session_id, None).await?;
        }

        let started = Session::init(
            session_id,
            harness,
            model_spec.as_ref(),
            effort,
            permission_mode,
            fast,
            &spawn_cwd,
            &session_cwd,
            pending_worktree.as_deref(),
            None,
            is_new_session || fresh,
            cli_fork,
            app,
        )
        .await;
        let mut session = match started {
            Ok(session) => session,
            // A relay's sender is told instead, and may send it again.
            Err(why) if from.is_some() => return Err(why),
            Err(why) => {
                return Err(keep_unsent(
                    session_id, harness, prompt, attachment_paths, issues, baseline, from, origin, why, app,
                )
                .await)
            }
        };

        // After the spawn, so a child that fails to start leaves the instruction
        // standing and the next send forks again. Cleared before the prompt goes
        // out for the opposite reason: from here the CLI owns a session under
        // this id, and forking the parent a second time would abandon it.
        if fork_from.is_some() {
            clear_fork_from(session_id).await?;
        }

        if let Err(error) = session
            .send_msg(prompt, attachment_paths, issues, baseline, from, origin, app)
            .await
        {
            // Same reason as the creation path above: the insert is below, so
            // this is the last reference to a child that is still running.
            let _ = session.kill().await;
            return Err(error);
        }
        *slot_guard = Some(session);
        Ok(SendOutcome {
            issues: links_now(session_id).await,
            ..Default::default()
        })
    }

    /// Copies a session onto a new id, to be continued separately from the one
    /// it came from. `worktree` puts the fork in a tree of its own rather than
    /// leaving it in the parent's directory.
    ///
    /// Nothing spawns here. The CLI's fork only happens on a spawn, and spawning
    /// one to sit idle would cost a child process per fork and a turn's wait
    /// before the row appeared — so this writes the app's half now and leaves
    /// [`fork_from`](crate::store::SessionIndexItem::fork_from) as the
    /// instruction for the first send. The copied log is what the fork replays
    /// meanwhile, so it opens reading exactly like its parent.
    ///
    /// Refused while the parent's turn is in flight, and on nothing wider. The
    /// CLI forks by reading the parent's transcript, which a live child is
    /// appending to mid-turn, so a fork taken there inherits half of one. A
    /// background task outstanding is not that case: it appends *after* the
    /// turn ended — that is how a subagent reports back — and what this takes
    /// is a copy at a point in time, which is what a fork is.
    ///
    /// Reading [`has_outstanding_work`](StatusTracker::has_outstanding_work)
    /// here was the bug. That is the safe-to-replace-the-child question, and
    /// this replaces no child — it borrowed a guard written for the paths that
    /// kill one. A `local_bash` task never ends on its own, so a session
    /// running a dev server could not be forked again for the rest of its life,
    /// while the menu item stayed enabled: the sidebar guards on
    /// `status === "in_progress"`, which the same `result` had already moved to
    /// `completed`. The two must answer one question, which they now do —
    /// `InProgress` *is* `turn_in_flight`, pinned by test. An item offering
    /// what this refuses reads as Fork being broken rather than busy.
    pub async fn fork(
        &self,
        session_id: &str,
        fork_id: &str,
        worktree: bool,
    ) -> Result<SessionSnapshot> {
        let parent = get_session_index_item(session_id)
            .await?
            .with_context(|| format!("unknown session {session_id}"))?;

        // Ahead of every write below, not left to the first send. A fork copies
        // the log and appends an index entry before any child exists, so a
        // refusal that late leaves a row in the sidebar holding a whole
        // conversation it can never carry on.
        if !parent.harness.caps().forkable {
            bail!("{} sessions cannot be forked yet", parent.harness.label());
        }
        if !parent.harness.names_a_cli() {
            bail!(
                "this session runs on {}, which this version of Dray can't drive — update Dray",
                parent.harness.label()
            );
        }

        if self.turn_in_flight(session_id).await {
            bail!("wait for the turn to finish before forking it");
        }

        // **grok addresses a conversation by session id *and directory*, so
        // "can this be forked" is a question only grok's own store answers.**
        // Dray's index stops naming the right directory the moment a worktree
        // is removed — `cwd` is rewritten to the project root, where grok never
        // put anything — and `worktree_removed` cannot stand in for the
        // question either, being set from a *shape* whose own false positive is
        // a project-root session that never moved. So the store is asked, which
        // both refuses the sessions grok has genuinely lost and keeps the ones
        // a flag would have refused wrongly.
        //
        // Asked *here*, with everything else that has to be known before a row
        // exists. Left to the first send it is the exact failure the `forkable`
        // check above is placed early to avoid: log copied, entry appended, and
        // a sidebar row holding a whole conversation that can never be carried
        // on, failing identically on every retry.
        //
        // **A store this build cannot read is not a refusal.** `Err` means no
        // store or a layout that moved, and refusing on it would take fork away
        // from every grok session at once the day grok rearranges its files —
        // where letting it through costs, at worst, the late failure this is
        // here to avoid. `fork_conversation` reads the same answer again for
        // the address itself.
        //
        // grok's alone. Claude Code finds its transcript by scanning
        // `~/.claude/projects` for `<id>.jsonl` and pi's resume handle is a
        // file copied by id, so neither is addressed by directory.
        if parent.harness == Harness::Grok
            && matches!(crate::harness::grok::stored_cwd(session_id).await, Ok(None))
        {
            bail!(
                "grok has no record of this conversation — it files one under the directory it \
                 ran in, and that directory is gone"
            );
        }

        // `thread/fork` and `session recover` both name the parent's own id, so
        // a Codex or fx parent that never got one has nothing to fork — refused
        // before a row exists.
        if matches!(parent.harness, Harness::Codex | Harness::Fx | Harness::OpenCode | Harness::Antigravity | Harness::Acp(_))
            && parent.thread_id.is_none()
        {
            bail!("this {} session has no conversation to fork yet", parent.harness.label());
        }

        // ACP's `session/fork` is unstable, so an added agent forks only where
        // its own `initialize` says it can, and only in place: omp cancels a
        // fork naming another folder (19.8, measured), and nothing on the wire
        // says which agents would take one.
        if let Harness::Acp(id) = parent.harness {
            if !crate::harness::acp_agent::driver::forks(id).await {
                bail!("{} can't fork a conversation", parent.harness.label());
            }
            if worktree {
                bail!(
                    "{} keeps a conversation in the folder it started in, so a fork can't move to a new \
                     worktree. Fork it in place instead.",
                    parent.harness.label()
                );
            }
        }

        // OpenCode files a session under the folder it was made in, and a fork
        // or resume naming another `cwd` still runs in that one — measured, so a
        // fork into a worktree would edit the parent's checkout.
        if worktree && parent.harness == Harness::OpenCode {
            bail!(
                "OpenCode keeps a session in the folder it started in, so a fork can't move to a new \
                 worktree. Fork it in place instead."
            );
        }

        // Resolved against the project rather than the parent's own name, so a
        // fork of a fork can't collide with the tree it came from — and against
        // the index as well as disk, since a fork's tree does not exist until
        // its first send.
        let worktree_name = if worktree {
            Some(resolve_unclaimed_worktree_name(&parent.project_path, None).await?)
        } else {
            None
        };

        let events = copy_session_log(session_id, fork_id, &parent.cwd).await?;

        // The parent never got a conversation off the ground — indexed, then its
        // spawn failed — so the CLI has no transcript under that id to fork
        // from. Refused here, where it can be said plainly; left to the first
        // send it would come back as the CLI's own "no conversation found".
        // Checked after the copy because that read is what answers it, and it
        // writes nothing when there is nothing to write.
        if events.is_empty() {
            bail!("this session has no conversation to fork yet");
        }

        // For pi this *is* the fork: its resume handle is the file, so the copy
        // carries the conversation and the first send is an ordinary spawn.
        // Propagated rather than logged, unlike the delete path's — a fork whose
        // file failed to copy would open as an empty session claiming to hold
        // its parent's conversation, and the entry has not been written yet, so
        // failing here leaves nothing behind.
        //
        // Asked for by harness rather than by probing the path, so that a
        // missing file is an error where it means something and never reached
        // where it is the ordinary state. Every other harness forks through the
        // CLI and has no transcript of its own here.
        if parent.harness == Harness::Pi {
            crate::store::copy_pi_session_file(session_id, fork_id).await?;
        }
        // omp's the same way, its session being a directory keyed by the id.
        if parent.harness == Harness::Omp {
            crate::store::copy_omp_session(session_id, fork_id).await?;
        }

        // fx's copy is made here, like pi's, since `session recover` needs no
        // child: the first send then resumes the copy in the fork's directory.
        let fx_copy = match (&parent.harness, &parent.thread_id) {
            (Harness::Fx, Some(thread)) => Some(crate::harness::fx::fork_conversation(thread).await?),
            _ => None,
        };

        let mut item = parent.fork(fork_id, worktree_name.as_deref());
        if fx_copy.is_some() {
            item.thread_id = fx_copy;
        }
        // The parent's Codex thread, taken now rather than looked up at the
        // first send: a parent deleted in between would otherwise leave a fork
        // that fails every send. Safe while `fork_from` stands, since that is
        // what makes the first spawn fork this thread instead of resuming it.
        if matches!(parent.harness, Harness::Codex | Harness::OpenCode | Harness::Antigravity | Harness::Acp(_)) {
            item.thread_id = parent.thread_id.clone();
        }
        append_session_index_item(item.clone()).await?;

        Ok(SessionSnapshot {
            index_item: item,
            events,
            older_before: None,
            lite: false,
        })
    }

    /// Stops the turn in flight and nothing else. Errors when no live child
    /// holds the id — nothing is running, so there is nothing to stop.
    ///
    /// Background tasks are deliberately left alone: backgrounding one asks for
    /// it to outlive the turn, and the CLI's own interrupt honours that. Stop
    /// used to fan `stop_task` out over the whole set, from when an outstanding
    /// task held the session `in_progress` — the status follows the turn alone
    /// now, so that fan-out only killed dev servers the reader still wanted.
    /// Per-task stops stay available in the subagent panel for the narrower ask.
    /// `dray session model` for a prompt already held behind a running turn.
    /// That prompt opens the next turn but is flushed straight to the child,
    /// never through `send_msg`, so the pick goes out now by the rule a prompt
    /// queued now would take: live on Claude Code, deferred to the flush on fx.
    /// An effort Claude Code cannot move in place waits for the next send.
    ///
    /// Stance and fast come off `item`, not the child: the queued send wrote
    /// its own to the index, and on fx they are still pending beside the
    /// model, so the child's would undo them.
    pub async fn carry_pick_to_queue(&self, item: &SessionIndexItem, app: &Sink) -> Result<()> {
        let session_id = item.session_id.as_str();
        let (model, effort, mode, fast) = (&item.model, item.effort, item.permission_mode, item.fast);
        let Some(slot) = self.sessions.lock().await.get(session_id).cloned() else {
            return Ok(());
        };
        let mut guard = slot.lock().await;
        let Some(s) = guard.as_mut() else { return Ok(()) };
        if !s.status.lock().await.turn_in_flight() || s.queued.lock().await.is_empty() {
            return Ok(());
        }
        let spec = model_spec(s.harness, model).await?;
        match &s.stdin {
            Transport::Fx(fx) => fx.defer_controls(DeferredControls { model: spec, effort, mode, fast }),
            // OpenCode queues like fx but takes a config option mid-prompt, so
            // the pick goes out now rather than at the flush.
            _ if matches!(s.harness, Harness::ClaudeCode | Harness::OpenCode) => {
                apply_live_controls(s, session_id, model, spec.as_ref(), effort, mode, fast, app).await?
            }
            // pi and grok steer a prompt into the running turn rather than
            // holding it here, and so does Codex: nothing of theirs is queued.
            _ => {}
        }
        Ok(())
    }

    pub async fn interrupt(&self, session_id: &str, app: &Sink) -> Result<()> {
        // pi stops off its own desk, for `answer_questions`' reason and one
        // more: the optimistic row the composer draws for a new session puts
        // Stop on screen while the backend `Session` is still a local inside
        // `send_msg`, so reaching for the map here answered "no running session"
        // over a blocked agent. Claude Code and Codex go on through
        // `Session::interrupt` below.
        if let Some(desk) = crate::harness::pi::desk::find(session_id) {
            return desk.stop(app).await;
        }

        let slot = self.slot(session_id).await;
        let mut guard = slot.lock().await;
        let session = live(&mut guard, session_id)?;
        session.interrupt().await?;
        session.cancel_cards(app);

        // Claude Code acks an interrupt with no turn to stop and sends nothing
        // else (v2.1.310) — and a turn it opened for a task notification can
        // be exactly that, `init` with no model call and no `result`. So Stop
        // closes the turn itself where the CLI has not within the grace.
        if matches!(session.stdin, Transport::Lines(_)) {
            let status = session.status.clone();
            let epoch = status.lock().await.epoch();
            drop(guard);
            let (slot, session_id, app) = (slot.clone(), session_id.to_string(), app.clone());
            tokio::spawn(async move {
                tokio::time::sleep(STOP_GRACE).await;
                close_open_turn(&slot, &session_id, &status, epoch, closing_turn("aborted", None), &app).await;
            });
        }
        Ok(())
    }

    /// Stops one of a session's background tasks. Errors for a dead child like
    /// the rest of these: the task ran inside that process and died with it.
    pub async fn stop_task(&self, session_id: &str, task_id: &str) -> Result<()> {
        let slot = self.slot(session_id).await;
        let mut guard = slot.lock().await;
        live(&mut guard, session_id)?.stop_task(task_id).await
    }

    /// Takes back the newest prompt still waiting on a boundary, returning it
    /// so the composer can put the text back where the user left it.
    ///
    /// A session with no live child answers `None` rather than erroring: the
    /// queue died with the process, which is the same "nothing to take back"
    /// the frontend already handles.
    pub async fn cancel_queued(&self, session_id: &str, app: &Sink) -> Option<QueuedMessage> {
        let slot = self.existing(session_id).await?;
        let guard = slot.lock().await;
        guard.as_ref()?.cancel_queued(app).await
    }

    /// Answers a permission request. Errors when the session has no live child:
    /// the request died with the process, and the CLI will re-ask on resume.
    pub async fn respond_permission(
        &self,
        session_id: &str,
        request_id: &str,
        option_id: &str,
        app: &Sink,
    ) -> Result<()> {
        let slot = self.slot(session_id).await;
        let mut guard = slot.lock().await;
        live(&mut guard, session_id)?
            .respond_permission(request_id, option_id, app)
            .await
    }

    /// Answers an `AskUserQuestion`. Fails for a dead child like
    /// [`respond_permission`](Self::respond_permission) does, and for the same
    /// reason: only the process that asked can be told.
    pub async fn answer_questions(
        &self,
        session_id: &str,
        request_id: &str,
        answers: HashMap<String, String>,
        app: &Sink,
    ) -> Result<()> {
        // pi answers off its own desk and never touches the map below, because
        // it can ask while the map does not hold the session or while this very
        // lock is held by the send it is blocking. Both left the card drawn with
        // buttons that did nothing until the prompt timed out 30 seconds later.
        // See `harness::pi::desk`.
        if let Some(desk) = crate::harness::pi::desk::find(session_id) {
            return desk.answer(request_id, &answers, app);
        }

        let slot = self.slot(session_id).await;
        let mut guard = slot.lock().await;
        live(&mut guard, session_id)?
            .answer_questions(request_id, answers, app)
            .await
    }

    /// Deletes the worktree a session was running in and moves the session to
    /// its project root, keeping the transcript and everything in it.
    ///
    /// The child is killed first, idle as it is: its working directory is about
    /// to stop existing, and the lock git refuses the removal over names that
    /// process. One mid-turn is refused. A session with no live
    /// child is the ordinary case here — this is offered on settle, which is
    /// something a reader does to finished work.
    ///
    /// Ordering is the whole of the method. Disk first, index second: an entry
    /// relocated before a removal that then failed would describe a session as
    /// living at the project root while its files sat in a directory nothing
    /// pointed at any more.
    pub async fn remove_worktree(&self, session_id: &str) -> Result<SessionIndexItem> {
        // A bot's task's sub-tasks outlive it, worktrees and all.
        let with_children = match get_session_index_item(session_id).await? {
            Some(item) => !crate::bots::keeps_children(&item).await,
            None => true,
        };
        let (relocated, existed) = self.remove_tree(session_id, with_children).await?;

        // Reported here and not at the command, since only this side can tell a
        // deletion from a tidy-up — and only on the explicit route: `delete`
        // calls the same helper, but removing a session is a different action
        // and counting it here would report two features for one press. Once
        // per press, however many hidden children's trees went with it.
        if existed {
            crate::analytics::feature_used("worktree_deleted");
        }

        Ok(relocated)
    }

    /// [`Self::remove_worktree`]'s work, answering whether the tree was still
    /// there.
    async fn remove_tree(&self, session_id: &str, with_children: bool) -> Result<(SessionIndexItem, bool)> {
        let item = get_session_index_item(session_id)
            .await?
            .with_context(|| format!("no session {session_id}"))?;

        if item.worktree_name.is_none() {
            bail!("that session is not running in a worktree");
        }

        // A hidden child is listed nowhere on screen, so nothing there
        // screen offers to remove its tree: it goes with this one. First, and a
        // refusal stops here — this session's own button is then still there to
        // retry with, where a child failing after it had nowhere to be retried.
        let children = match with_children {
            true => crate::store::hidden_children(session_id).await?,
            false => Vec::new(),
        };
        for child in children {
            if child.worktree_name.is_some() {
                Box::pin(self.remove_tree(&child.session_id, true)).await.with_context(|| {
                    format!("could not remove the worktree of hidden session \"{}\"", child.title)
                })?;
            }
        }

        // Held through the removal: a settled task taken back and sent to since
        // the offer was drawn is working in this tree.
        let mut idle = self.lock_idle(session_id).await?;
        if let Some(session) = idle._slot.take() {
            session.kill().await?;
        }

        let existed = remove_session_worktree(&item).await?;

        let relocated = relocate_session_to_project(session_id)
            .await?
            .with_context(|| format!("no session {session_id}"))?;

        Ok((relocated, existed))
    }

    /// Logs and emits an event Dray writes into a session's chat itself. Numbered
    /// through the live child's counter where one runs — the agent posting a card
    /// is mid-turn — and off the log otherwise, under the slot's lock either way
    /// so a spawn cannot take the same `seq`.
    pub async fn post_event(&self, session_id: &str, harness: Harness, payload: AgentEventPayload, app: &Sink) -> Result<()> {
        self.log_event(session_id, harness, payload.clone(), app).await?;
        // A merge card, by hand or automatic, is the phone's "ready to merge".
        crate::push::notify(session_id, &payload, None);
        POSTED.lock().unwrap().insert(session_id.to_string());
        Ok(())
    }

    /// [`post_event`](Self::post_event) for a note made outside any turn, such
    /// as an Undo: marked as posted it would leave the next silent turn
    /// counted as an answered one.
    /// Answers the event as logged, for a caller that keeps it.
    pub async fn log_event(&self, session_id: &str, harness: Harness, payload: AgentEventPayload, app: &Sink) -> Result<AgentEvent> {
        let slot = self.slot(session_id).await;
        let guard = slot.lock().await;
        let (harness, seq) = match guard.as_ref() {
            Some(s) => (s.harness, s.seq.fetch_add(1, Relaxed)),
            None => (harness, next_seq_by_session_id(session_id).await?),
        };
        note_reaction(session_id, &payload);
        let event = AgentEvent::mint(session_id.to_string(), harness, seq, None, None, payload);
        log_and_emit(session_id, &event, app).await?;
        Ok(event)
    }

    /// The agent process's pid, for finding what it started (a dev server is a
    /// descendant). `None` while no child is running.
    pub async fn child_pid(&self, session_id: &str) -> Option<u32> {
        let slot = self.existing(session_id).await?;
        let guard = slot.lock().await;
        guard.as_ref()?.child.id()
    }

    /// [`move_agent`] ahead of a send: the composer's `switch_agent`, and
    /// `dray session model` naming another agent's model.
    pub async fn switch_agent(
        &self,
        session_id: &str,
        to: Harness,
        pick: crate::store::AgentPick,
        app: &Sink,
    ) -> Result<SessionIndexItem> {
        let slot = self.slot(session_id).await;
        let mut guard = slot.lock().await;
        // Read under the lock: two switches racing for it would each have
        // read the agent before either moved it, and logged the move twice.
        let item = get_session_index_item(session_id)
            .await?
            .with_context(|| format!("unknown session {session_id}"))?;
        if item.harness == to {
            return Ok(item);
        }
        move_agent(&mut guard, item, to, pick, app).await
    }

    /// Whether a turn is running in this session now. Fork and the CLI's
    /// settle refuse on it, the same question the sidebar asks of `in_progress`.
    pub async fn turn_in_flight(&self, session_id: &str) -> bool {
        let Some(slot) = self.existing(session_id).await else { return false };
        let guard = slot.lock().await;
        match guard.as_ref() {
            Some(s) => s.status.lock().await.turn_in_flight(),
            None => false,
        }
    }

    /// Holds this session's lock while no turn runs, for a settle to write its
    /// flag under, or refuses where one does. The lock is what a send holds
    /// from its settled check to its prompt reaching the child, so the two
    /// cannot cross: a send that got in first is a turn this refuses, and one
    /// after reads the flag and stops (#2123). The flush lock too: a turn
    /// reads closed before its flush has opened the next one from the queue,
    /// so a flush under way is waited out and a prompt still queued refused.
    /// Drop the guard before [`settle`](Self::settle), which takes the same lock.
    pub async fn lock_idle(&self, session_id: &str) -> Result<Idle> {
        let slot = self.slot(session_id).await.lock_owned().await;
        let flushing = FlushLock::of(session_id);
        let flush = flushing.lock.clone().lock_owned().await;
        if let Some(s) = slot.as_ref() {
            if s.status.lock().await.turn_in_flight() || !s.queued.lock().await.is_empty() {
                bail!("This task is mid-turn. Settle it once the turn finishes, or stop it first.");
            }
        }
        Ok(Idle { _flush: flush, _flushing: flushing, _slot: slot })
    }

    /// Holds every other session working inside `tree` — a fork, or a task
    /// started in that folder — or refuses where one is mid-turn: git's lock
    /// names the session that made the tree and no other. Never waits on a
    /// slot, since a held one is a send or a removal of its own.
    async fn idle_in_tree(&self, tree: &str, except: &str) -> Result<Vec<tokio::sync::OwnedMutexGuard<Option<Session>>>> {
        let root = git::resolved(std::path::Path::new(tree));
        let mut held = Vec::new();
        for item in crate::store::sessions_in_tree(&root).await? {
            if item.session_id == except {
                continue;
            }
            let slot = self.slot(&item.session_id).await;
            let idle = match slot.try_lock_owned() {
                Ok(guard) => match guard.as_ref() {
                    Some(s) if s.status.lock().await.turn_in_flight() || !s.queued.lock().await.is_empty() => None,
                    _ => Some(guard),
                },
                Err(_) => None,
            };
            let Some(guard) = idle else {
                bail!("that worktree is in use by another session ({})", item.title);
            };
            held.push(guard);
        }
        Ok(held)
    }

    /// Stops what a session has running and nothing else: the child with
    /// everything it started, and its browser tabs. Log and index entry stay,
    /// so an unsettle resumes as any idle session does. Settle and delete both
    /// come through here — settling is the reader saying the work is done,
    /// and a child left running behind a settled row was a dev server and a
    /// page nobody could see.
    pub async fn settle(&self, session_id: &str) -> Result<()> {
        crate::secrets::forget(session_id).await;
        let running = self.take(session_id).await;
        // The tabs close whatever the kill answered: the session is already
        // out of the map, so nothing would come back to close them.
        let killed = match running {
            Some(session) => session.kill_tree().await,
            None => Ok(()),
        };
        #[cfg(feature = "cef")]
        if !crate::is_server() {
            crate::cef::close_session(session_id);
        }
        // The app's own server: the tabs are the app's, if it is open.
        #[cfg(any(feature = "serve", feature = "desktop"))]
        if crate::is_server() && crate::serve::beside_app() {
            let args = serde_json::json!({ "sessionId": session_id });
            tokio::spawn(async move { crate::serve::host_call("close_session", args).await });
        }
        #[cfg(any(feature = "serve", feature = "desktop"))]
        crate::headless::close_session(session_id);
        crate::share::close_session(session_id).await;
        // Settled is done with, so the profile goes too: an unsettled session's
        // browser starts signed out. Both, whichever browser made one.
        #[cfg(feature = "cef")]
        crate::cef::automation::delete_profile(session_id);
        #[cfg(any(feature = "serve", feature = "desktop"))]
        crate::headless::automation::delete_profile(session_id);
        killed
    }

    /// Deletes a session: kills its child if one is running, then drops the
    /// index entry and the log. Returns whether the index held it.
    ///
    /// The child goes first and its lock is released before the disk work, so a
    /// dying process can't append one last event to a file we just removed.
    ///
    /// Every client hears [`SESSION_DELETED`](crate::orchestration::SESSION_DELETED)
    /// once the entry is gone, and the worktree and files go after the answer:
    /// `git worktree remove` on a tree holding `node_modules` and `target/`
    /// took long enough that a phone's delete looked stuck (#1521).
    ///
    /// `with_children` false leaves its hidden children be: a bot's task's
    /// sub-tasks outlive it ([`crate::bots::keeps_children`]).
    pub async fn delete(&self, session_id: &str, with_children: bool, sink: &Sink) -> Result<bool> {
        // A hidden child is listed nowhere on screen, so it goes with
        // it. Here rather than in the frontend, which holds one side of the
        // settled split and can miss a child sitting on the other.
        let children = match with_children {
            true => crate::store::hidden_children(session_id).await?,
            false => Vec::new(),
        };
        for child in children {
            Box::pin(self.delete(&child.session_id, true, sink)).await?;
        }

        self.settle(session_id).await?;

        let item = get_session_index_item(session_id).await?;
        let existed = delete_session(session_id).await?;
        crate::questions::forget_session(session_id, sink);
        let event = crate::orchestration::SessionDeletedEvent { session_id: session_id.to_string() };
        if let Err(e) = sink.emit(crate::orchestration::SESSION_DELETED, &event) {
            eprintln!("[delete emit err] {e}");
        }
        let id = session_id.to_string();
        tokio::spawn(async move { sweep_deleted(&id, item).await });
        Ok(existed)
    }
}

impl SessionManager {
    /// Takes back what a failed start left behind: the row written ahead of the
    /// spawn, its log and its worktree. Only for a start from a draft, which
    /// holds the task itself; any other keeps its row, the one trace of it.
    ///
    /// Not [`delete`](Self::delete): the app's browser and a retry both go on
    /// under this id, and the worktree is waited for, or a retry on the same
    /// base branch finds it still checked out. Answers whether a row went.
    ///
    /// Nothing goes where a send that waited out the failed start has since
    /// started a child: the row and worktree are that one's. The slot is held
    /// throughout, so none starts in the middle either.
    pub async fn undo_start(&self, session_id: &str) -> bool {
        let slot = self.slot(session_id).await;
        let running = slot.lock().await;
        if running.is_some() {
            return false;
        }
        let item = match get_session_index_item(session_id).await {
            Ok(Some(item)) => item,
            Ok(None) => return false,
            Err(e) => {
                eprintln!("could not read {session_id} to undo its start: {e:#}");
                return false;
            }
        };
        if let Err(e) = delete_session(session_id).await {
            eprintln!("could not undo the start of {session_id}: {e:#}");
            return false;
        }
        let _one_at_a_time = SWEEPS.lock().await;
        if let Err(e) = remove_session_worktree(&item).await {
            eprintln!("could not remove worktree for {session_id}: {e:#}");
        }
        if let Err(e) = attachments::delete_session_attachments(session_id).await {
            eprintln!("could not delete attachments for {session_id}: {e:#}");
        }
        true
    }
}

/// One deleted session's leftovers at a time: two `git worktree remove`s in one
/// repo race on its worktree list, and a parent's delete sweeps its children's.
static SWEEPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What a delete leaves on disk once its entry is gone: worktree, attachments,
/// recordings, pi's own transcript. Each best-effort, since the session they
/// served no longer exists to fail.
async fn sweep_deleted(session_id: &str, item: Option<SessionIndexItem>) {
    let _one_at_a_time = SWEEPS.lock().await;
    // Best-effort for the same reason the attachments below are, and with
    // one cost worth naming: a removal that fails here orphans the tree
    // with no UI left to retry from, since the row it hung off has gone.
    // `git worktree remove` by hand is the recovery. Failing the
    // delete instead would be worse — the session the user asked to be rid
    // of would still be there.
    //
    // Deliberately *not* covered by the card the frontend raises when
    // [`remove_worktree`] above is refused. That card corrects a "Deleted"
    // the reader was shown and sends them back to the session to try again;
    // here they were shown nothing to correct, and the session it would be
    // keyed to is the one being deleted — so it would be a card about a row
    // that is gone, whose button leads nowhere. Saying this properly means
    // naming the orphaned path with no session behind it, which is a
    // channel of its own and not this one.
    if let Some(item) = item {
        if let Err(e) = remove_session_worktree(&item).await {
            eprintln!("could not remove worktree for {session_id}: {e}");
        }
    }

    // Best-effort: the images are a convenience for the transcript that is
    // about to stop existing, so failing to remove them must not fail the
    // delete the user asked for.
    if let Err(e) = attachments::delete_session_attachments(session_id).await {
        eprintln!("could not delete attachments for {session_id}: {e}");
    }
    // Files on this disk whichever browser made them, so both are swept
    // whether or not the app that filmed one is open.
    #[cfg(feature = "cef")]
    crate::cef::automation::delete_recordings(session_id);
    #[cfg(any(feature = "serve", feature = "desktop"))]
    crate::headless::automation::delete_recordings(session_id);

    // pi keeps its own transcript beside Dray's, because the *file* is its
    // resume handle. Left behind it is a whole conversation on disk that
    // nothing can ever reach again, the index entry naming it having just
    // gone. Best-effort and unconditional: a non-pi session has no such
    // file, and a missing one reads as done.
    if let Err(e) = crate::store::delete_pi_session_file(session_id).await {
        eprintln!("could not delete pi's session file for {session_id}: {e}");
    }
    if let Err(e) = crate::store::delete_omp_session(session_id).await {
        eprintln!("could not delete omp's session for {session_id}: {e}");
    }
}

impl SessionManager {
    /// Moves a session's unread mark: `Completed` → `Idle` on a read, `Idle` →
    /// `Completed` on an unread, anything else untouched. Returns the status as
    /// written, `None` for no change.
    ///
    /// The live tracker is updated first so the in-memory machine agrees with
    /// the index; a session with no live process falls back to the index alone.
    pub async fn mark_read(&self, session_id: &str, read: bool) -> Result<Option<SessionStatus>> {
        let (from, to) = if read {
            (SessionStatus::Completed, SessionStatus::Idle)
        } else {
            (SessionStatus::Idle, SessionStatus::Completed)
        };
        if let Some(slot) = self.existing(session_id).await {
            let guard = slot.lock().await;
            if let Some(session) = guard.as_ref() {
                let Some(next) = session.status.lock().await.mark_read(read) else {
                    return Ok(None);
                };
                set_session_status(session_id, next).await?;
                return Ok(Some(next));
            }
        }

        match get_session_index_item(session_id).await? {
            Some(item) if item.status == from => {
                set_session_status(session_id, to).await?;
                Ok(Some(to))
            }
            _ => Ok(None),
        }
    }
}

/// How a session writes to its child.
///
/// The two harnesses do not merely encode differently — they have different
/// shapes. Claude Code takes newline-delimited JSON and its reader shares the
/// pipe, because an unanswerable `control_request` has to be refused from where
/// it is read. `codex app-server` is a JSON-RPC peer, so every write goes
/// through one queue and a send has an answer worth waiting for.
///
/// An enum rather than two fields with one always `None`: a session has exactly
/// one way to write, and the compiler should say so.
#[derive(Clone, Debug)]
pub enum Transport {
    Lines(Arc<Mutex<ChildStdin>>),
    /// The conversation every Codex write is addressed to, and the settings
    /// each one restates. See [`Thread`](crate::harness::codex::Thread).
    Rpc(crate::harness::codex::Thread),
    /// pi's connection. A peer like Codex's, but not JSON-RPC and with nothing
    /// to address a write to: pi has one conversation per process, so the
    /// client is the whole of it.
    Pi(crate::harness::pi::rpc::PiClient),
    /// fx's connection: JSON-RPC like Codex's, addressed to the session fx
    /// minted. See [`FxSession`](crate::harness::fx::FxSession).
    Fx(crate::harness::fx::FxSession),
    /// grok's connection: ACP like fx's, addressed to the session id **Dray**
    /// chose — grok honours `_meta.sessionId`, so there is no minted id to
    /// carry. See [`GrokSession`](crate::harness::grok::GrokSession).
    Grok(crate::harness::grok::GrokSession),
    /// OpenCode's connection: ACP, addressed to the session OpenCode minted.
    /// See [`OpenCodeSession`](crate::harness::opencode::OpenCodeSession).
    OpenCode(crate::harness::opencode::OpenCodeSession),
    /// Antigravity's connection: ACP, addressed to the conversation agy minted.
    /// See [`AgySession`](crate::harness::antigravity::AgySession).
    Antigravity(crate::harness::antigravity::AgySession),
    /// An added ACP agent's connection. See
    /// [`AcpSession`](crate::harness::acp_agent::driver::AcpSession).
    Acp(crate::harness::acp_agent::driver::AcpSession),
}

impl Transport {
    /// Whether this child takes **one prompt per turn**, with no way to inject
    /// a second into the one already running.
    ///
    /// fx does, and it is ACP's own doing rather than a choice fx made:
    /// `session/prompt` is a request that blocks for the whole turn, and a
    /// second written meanwhile takes over the single id the read loop settles
    /// the turn on — so the first would never be closed. fx refuses it outright
    /// with `-32600 Prompt already in progress`. grok speaks the same protocol
    /// and is not here, because it has a way in beside it: `_x.ai/interject` —
    /// see [`Session::steer`].
    ///
    /// So a prompt typed mid-turn is *held* rather than written through, and
    /// released at the turn's end as one joined prompt — see
    /// [`flush_one_per_turn`]. Every other transport has a tool boundary to hand
    /// a batch over at, seconds away, which is why this is a question about the
    /// transport rather than a flag on the session.
    ///
    /// OpenCode is here for fx's reason: a second `session/prompt` is refused,
    /// and 1 has no interject. 2's `_session/steering` is [`Self::steers`].
    pub fn one_prompt_per_turn(&self) -> bool {
        // An added agent too: ACP's prompt blocks for the turn. One that
        // advertises `_session/steering` is [`Self::steers`] instead.
        matches!(self, Transport::Fx(_) | Transport::OpenCode(_) | Transport::Acp(_))
    }

    /// Whether a prompt sent mid-turn goes into the running turn rather than
    /// Dray's queue: pi and grok always, OpenCode from 2, an added agent where
    /// it advertises `_session/steering`.
    /// Whether the child left the stance Dray last set on its own, which only
    /// an added ACP agent reports (`current_mode_update`).
    fn stance_drifted(&self, stance: ApprovalPolicy) -> bool {
        match self {
            Transport::Acp(session) => session.mode_drifted(stance),
            _ => false,
        }
    }

    pub fn steers(&self) -> bool {
        match self {
            Transport::Pi(_) | Transport::Grok(_) | Transport::Antigravity(_) => true,
            Transport::OpenCode(session) => session.steers,
            Transport::Acp(session) => session.steers,
            _ => false,
        }
    }

    /// Opens a turn with one prompt, for the transports that take it as a
    /// request. `None` where this transport writes prompts some other way.
    ///
    /// Stated once because the queue path and the ordinary send path both need
    /// it, and a harness added to one and not the other reads as correct in
    /// both — the same trap `title_command`'s one match exists to close.
    ///
    /// fx drops `images`: its Codex provider answered `refused` to one on capture.
    pub async fn open_turn(&self, text: &str, images: &[attachments::PreparedImage]) -> Option<Result<()>> {
        match self {
            Transport::Fx(session) => Some(crate::harness::fx::start_turn(session, text).await),
            Transport::Grok(session) => {
                Some(crate::harness::grok::start_turn(session, text, images).await)
            }
            Transport::OpenCode(session) => {
                Some(crate::harness::opencode::start_turn(session, text, images).await)
            }
            Transport::Antigravity(session) => {
                Some(crate::harness::antigravity::start_turn(session, text, images).await)
            }
            Transport::Acp(session) => Some(crate::harness::acp_agent::driver::start_turn(session, text, images).await),
            _ => None,
        }
    }

    /// The line-writing pipe, for the paths that only Claude Code has.
    ///
    /// An error rather than a silent no-op: reaching one of those with a
    /// session that writes some other way is a wiring mistake, and a control
    /// that quietly does nothing is the failure mode `control.rs` exists to
    /// warn about.
    pub fn lines(&self) -> Result<&Arc<Mutex<ChildStdin>>> {
        match self {
            Transport::Lines(stdin) => Ok(stdin),
            Transport::Rpc(_)
            | Transport::Pi(_)
            | Transport::Fx(_)
            | Transport::Grok(_)
            | Transport::OpenCode(_)
            | Transport::Antigravity(_)
            | Transport::Acp(_) => {
                bail!("this control is not wired for this harness")
            }
        }
    }
}

#[derive(Debug)]
pub struct Session {
    pub id: String,
    pub child: Child,
    /// Shared with the stdout task, which has to write back on its own: an
    /// unanswerable `control_request` must be refused from where it is read,
    /// since the CLI blocks its turn until something replies.
    pub stdin: Transport,
    pub harness: Harness,
    pub model: ModelId,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    /// The stance the child was spawned on, which decides whether Claude Code
    /// can move it onto Bypass in place ([`stance_in_place`]).
    pub launch_stance: ApprovalPolicy,
    /// What the child was last told about fast mode: the pick it was spawned
    /// on, then whatever [`Session::set_fast`] last landed. Compared against
    /// the composer's pick to decide whether anything has to happen at all.
    pub fast: bool,
    pub seq: Arc<AtomicU64>,
    /// Shared with the stdout task: sends flip it here, `result` and
    /// `background_tasks_changed` flip it there.
    pub status: Arc<Mutex<StatusTracker>>,
    /// Permission requests the mapper has registered and nobody has answered.
    pub pending_permissions: PendingPermissions,
    /// Prompts typed during a running turn, waiting for the next boundary.
    /// Shared with the stdout task, which is what flushes them.
    pub queued: QueuedMessages,
}

impl Session {
    /// Spawns the child process for the given harness, reporting a failure
    /// to start by its kind alone ([`crate::analytics::start_failure`]).
    pub async fn init(
        session_id: &str,
        harness: Harness,
        model: Option<&Model>,
        effort: Option<Effort>,
        permission_mode: ApprovalPolicy,
        fast: bool,
        cwd: &str,
        // The session's own tree, for the turn-end snapshot. Differs from `cwd`
        // on a worktree creation, where the child spawns at the project root.
        session_cwd: &str,
        worktree_name: Option<&str>,
        start: Option<git::Start>,
        is_new_session: bool,
        fork_from: Option<&str>,
        app: &Sink,
    ) -> Result<Session> {
        let started = Self::spawn_child(
            session_id,
            harness,
            model,
            effort,
            permission_mode,
            fast,
            cwd,
            session_cwd,
            worktree_name,
            start,
            is_new_session,
            fork_from,
            app,
        )
        .await;
        if let Err(err) = &started {
            crate::analytics::agent_start_failed(harness, crate::analytics::start_failure(err));
        }
        started
    }

    /// Spawns the child process for the given harness.
    ///
    /// `model` is optional because pi's is: it is multi-provider, so Dray names
    /// no default it could be wrong about and lets pi's own settings decide.
    /// The other two name one in `default_model_for`, so `None` reaching them
    /// is a caller that skipped resolution rather than a state to spawn in.
    async fn spawn_child(
        session_id: &str,
        harness: Harness,
        model: Option<&Model>,
        effort: Option<Effort>,
        permission_mode: ApprovalPolicy,
        fast: bool,
        cwd: &str,
        // The session's own tree, for the turn-end snapshot. Differs from `cwd`
        // on a worktree creation, where the child spawns at the project root.
        session_cwd: &str,
        worktree_name: Option<&str>,
        start: Option<git::Start>,
        is_new_session: bool,
        fork_from: Option<&str>,
        app: &Sink,
    ) -> Result<Session> {
        start_idle_sweep();
        start_serving_sweep(app);
        match harness {
            Harness::ClaudeCode => {
                claude_code::init(
                    session_id,
                    model.context("a Claude Code session needs a model")?,
                    effort,
                    permission_mode,
                    fast,
                    cwd,
                    session_cwd,
                    worktree_name,
                    start,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            Harness::Codex => {
                // A worktree reaches Codex as a directory that already exists,
                // never as a name to create: `send_msg` resolves a base and
                // makes the tree itself, because Codex has no `-w`. A name
                // arriving here is a caller that skipped that, and a session
                // that silently ran in the wrong tree is the failure worth
                // refusing outright.
                if worktree_name.is_some() {
                    bail!("Codex cannot create a worktree — it has to be made first");
                }

                crate::harness::codex::init(
                    session_id,
                    model.context("a Codex session needs a model")?,
                    effort,
                    permission_mode,
                    fast,
                    cwd,
                    session_cwd,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            Harness::Pi => {
                // A worktree reaches pi as a directory that already exists,
                // never as a name to create — pi has no `-w`, so `send_msg`
                // resolves a base and makes the tree itself. A name arriving
                // here is a caller that skipped that, and a session that
                // silently ran in the wrong tree is worth refusing outright.
                if worktree_name.is_some() {
                    bail!("pi cannot create a worktree — it has to be made first");
                }
                // A fork reaches here as an ordinary resume, because pi's fork
                // is whole the moment its session file is copied — `send_msg`
                // filters the instruction out on `fork_needs_cli`. One arriving
                // anyway is a caller expecting a CLI-side fork pi cannot
                // perform: its own `fork` names the file rather than taking the
                // one Dray chose, since `--fork` and `--session` are refused
                // together.
                if fork_from.is_some() {
                    bail!("a pi fork is the copied session file — there is nothing to resume from");
                }

                // `None` where pi picked for itself. The spawn omits `--model`
                // there, which is the honest answer for a multi-provider CLI
                // whose user has already configured one.
                crate::harness::pi::init(
                    session_id,
                    model,
                    effort,
                    permission_mode,
                    cwd,
                    session_cwd,
                    app,
                )
                .await
            }
            Harness::Omp => {
                // pi's two refusals, for pi's reasons: no `-w`, and a fork is
                // the copied session directory.
                if worktree_name.is_some() {
                    bail!("omp cannot create a worktree — it has to be made first");
                }
                if fork_from.is_some() {
                    bail!("an omp fork is the copied session — there is nothing to resume from");
                }
                crate::harness::omp::init(session_id, model, effort, permission_mode, cwd, session_cwd, app).await
            }
            Harness::Fx => {
                // Same two refusals as pi's, for the same reasons: fx has no
                // `-w`, so the tree is made before this; and its fork was made
                // at the press, so the first send is an ordinary resume.
                if worktree_name.is_some() {
                    bail!("fx cannot create a worktree — it has to be made first");
                }
                if fork_from.is_some() {
                    bail!("an fx fork is the copy made when it was forked — there is nothing to fork on spawn");
                }

                crate::harness::fx::init(
                    session_id,
                    model,
                    effort,
                    permission_mode,
                    fast,
                    cwd,
                    session_cwd,
                    is_new_session,
                    app,
                )
                .await
            }
            Harness::Grok => {
                // The same refusal fx and pi take, for the same reason: grok's
                // `-w` makes a Grove copy under `~/.grok/worktrees` on a layout
                // of its own, so Dray makes the tree here as it does for them.
                // A name arriving anyway is a caller that skipped that, and a
                // session silently running in the wrong tree is worth refusing
                // outright.
                if worktree_name.is_some() {
                    bail!("grok cannot create a worktree — it has to be made first");
                }

                crate::harness::grok::init(
                    session_id,
                    model,
                    effort,
                    permission_mode,
                    // Rides every spawn, resume included: the fast tier is a
                    // model id here, so a respawn that dropped it would put the
                    // session back on standard speed with the switch still lit.
                    fast,
                    cwd,
                    session_cwd,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            Harness::OpenCode => {
                // No `-w`, so the tree is made before this. A fork's first send
                // carries `fork_from`, and the spawn makes the copy.
                if worktree_name.is_some() {
                    bail!("OpenCode cannot create a worktree — it has to be made first");
                }

                crate::harness::opencode::init(
                    session_id,
                    model,
                    effort,
                    permission_mode,
                    cwd,
                    session_cwd,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            // A session some newer build wrote into the shared index. Its
            // transcript still reads and its row still draws — that is what the
            // tolerant read bought — but there is no CLI here to carry it on,
            // and picking one would run a different agent inside somebody
            // else's conversation.
            Harness::Antigravity => {
                // No `-w`, so the tree is made before this. A fork's first send
                // carries `fork_from`, and the spawn makes the copy.
                if worktree_name.is_some() {
                    bail!("Antigravity cannot create a worktree — it has to be made first");
                }

                crate::harness::antigravity::init(
                    session_id,
                    model,
                    effort,
                    permission_mode,
                    cwd,
                    session_cwd,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            Harness::Acp(_) => {
                if worktree_name.is_some() {
                    bail!("this agent cannot create a worktree — it has to be made first");
                }
                crate::harness::acp_agent::driver::init(
                    session_id,
                    harness,
                    model,
                    effort,
                    permission_mode,
                    cwd,
                    session_cwd,
                    is_new_session,
                    fork_from,
                    app,
                )
                .await
            }
            Harness::Other(name) => {
                bail!("this session runs on {name}, which this version of Dray can't drive — update Dray")
            }
        }
    }

    /// Builds and saves the user's own prompt event, then writes it to the
    /// child's stdin — the CLI never echoes it back.
    ///
    /// `baseline` is the caller's working-tree snapshot, taken before this
    /// prompt reaches the child. It is passed in rather than taken here because
    /// only the manager knows which directory to snapshot: a worktree session's
    /// tree does not exist until the CLI creates it.
    pub async fn send_msg(
        &mut self,
        prompt: &str,
        attachment_paths: &[String],
        issues: &[IssueRef],
        baseline: Option<String>,
        from: Option<MessageSender>,
        origin: Option<Origin>,
        app: &Sink,
    ) -> Result<()> {
        // At a turn's end the turn reads closed before its flush has written
        // what was queued behind it, so this prompt goes under the flush lock
        // and after anything still queued, never between two of them (#2122).
        // fx is out: it reserves the next turn for its queue in `ingest`.
        let flushing = FlushLock::of(&self.id);
        let _in_order = flushing.lock.lock().await;
        if !self.stdin.one_prompt_per_turn() {
            let earlier = std::mem::take(&mut *self.queued.lock().await);
            if !earlier.is_empty() {
                let mut delivered = 0;
                deliver_batch(earlier, &self.id, self.harness, &self.seq, &self.stdin, app, &mut delivered).await;
                publish_queue(&self.id, &self.queued, app).await;
            }
        }
        let since = self.status.lock().await.epoch();
        let sent = deliver_prompt(
            &self.id,
            self.harness,
            prompt,
            attachment_paths,
            issues,
            baseline.clone(),
            false,
            crate::harness::pi::Delivery::WhenIdle,
            true,
            from,
            origin,
            &self.seq,
            &self.stdin,
            app,
        )
        .await;
        let sent = match sent {
            Ok((_, sent)) => sent,
            Err(err) if err.is::<Undelivered>() => {
                let err = settle_unsent(&self.id, self.harness, err, &self.seq, app).await;
                if !self.status.lock().await.turn_in_flight() {
                    publish_status(&self.id, SessionStatus::Idle, app).await;
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        };

        // After the write: a prompt that never reached the child starts nothing.
        let mut next = self.status.lock().await.on_send_since(since);

        // A prompt pi handled itself starts no run, so nothing will ever close
        // the turn the send just opened — and the composer, already busy
        // optimistically, would sit on Stop for good. Closed here, after
        // `on_send`, since doing it before would be reopened by it. The head is
        // the baseline: nothing ran, so the changes panel reads the turn as
        // having changed nothing rather than diffing it against "now".
        if matches!(sent, Delivered::Handled) {
            let closed = AgentEvent::mint(
                self.id.clone(),
                self.harness,
                self.seq.fetch_add(1, Relaxed),
                None,
                None,
                AgentEventPayload::TurnCompleted {
                    status: TurnStatus::Success,
                    stop_reason: None,
                    final_text: None,
                    auth_failed: false,
                    usage: None,
                    duration_ms: None,
                    head: baseline,
                },
            );
            let logged = log_and_emit(&self.id, &closed, app).await;
            next = self.status.lock().await.on_event(&closed.payload).or(next);
            logged?;
        }

        if let Some(next) = next {
            publish_status(&self.id, next, app).await;
        }
        if let Delivered::Held(held) = sent {
            self.settle_later(held, true, app).await;
        }

        Ok(())
    }

    /// Leaves a held prompt to [`settle_held`], so its send can let go of the
    /// session's lock.
    async fn settle_later(&self, held: HeldPrompt, opened: bool, app: &Sink) {
        let epoch = self.status.lock().await.epoch();
        tokio::spawn(settle_held(self.id.clone(), self.status.clone(), epoch, opened, held, app.clone()));
    }

    /// Holds a prompt typed during a running turn. Nothing is sent or logged
    /// here — [`flush_queued`] does both once the turn reaches a boundary,
    /// which is what leaves a cancel possible until then.
    ///
    /// Refused where it cannot be saved, as a direct send is on a full disk:
    /// the composer keeps the text, where a queue in memory alone may not.
    pub async fn queue_msg(
        &self,
        prompt: &str,
        attachment_paths: &[String],
        issues: &[IssueRef],
        from: Option<MessageSender>,
        origin: Option<Origin>,
        app: &Sink,
    ) -> Result<QueuedMessage> {
        let message = QueuedMessage {
            id: Uuid::now_v7().to_string(),
            session_id: self.id.clone(),
            text: prompt.to_string(),
            attachment_paths: attachment_paths.to_vec(),
            from,
            issues: issues.to_vec(),
            // Peeked, not taken: the flush that logs it takes the mark, and
            // logs it as a kickoff that draws nothing.
            hidden: crate::bots::is_dray_prompt(&self.id, prompt),
            origin,
        };
        self.queued.lock().await.push(message.clone());
        if !publish_queue(&self.id, &self.queued, app).await && message.typed() {
            let refused = {
                let mut held = self.queued.lock().await;
                held.iter().position(|m| m.id == message.id).map(|at| held.remove(at))
            };
            // Gone already means a flush sent it meanwhile.
            if refused.is_some() {
                publish_queue(&self.id, &self.queued, app).await;
                bail!("could not save this message to send later — is the disk full?");
            }
        }
        Ok(message)
    }

    /// What keeps a prompt from being queued behind a turn that already ended.
    /// Decides, **under the status lock**, whether this prompt joins the running turn —
    /// queued for the turn-end flush — or finds the turn already over and must
    /// start a fresh one. `Some` was queued; `None` means the turn ended and
    /// the caller delivers now.
    ///
    /// Holding the status lock across the `turn_in_flight` read *and* the
    /// enqueue is the point: it makes this exclusive with [`ingest`]'s
    /// completion-and-reservation, which takes the same lock across its own
    /// `on_event` and queue inspection. Read `turn_in_flight` and enqueue in
    /// two separate lock holds — as reading it up in `send_msg` and queueing
    /// later would — and a completion can slip between, marking the turn done
    /// with a prompt queued behind it and no reservation, which is the race.
    ///
    /// For fx it is the whole of what keeps its two-prompt race shut: fx has no
    /// injection point, so a prompt for a live turn only ever waits here for
    /// its end. Claude Code's turn-end flush runs after the tracker closes the
    /// turn, so a prompt queued here while it is still open is drained by it.
    async fn queue_if_in_flight(
        &self,
        prompt: &str,
        attachment_paths: &[String],
        issues: &[IssueRef],
        from: Option<MessageSender>,
        origin: Option<Origin>,
        app: &Sink,
    ) -> Result<Option<QueuedMessage>> {
        let _turn = self.status.lock().await;
        if !_turn.turn_in_flight() {
            return Ok(None);
        }
        self.queue_msg(prompt, attachment_paths, issues, from, origin, app).await.map(Some)
    }

    /// Takes back the newest held prompt, newest-first because that is the one
    /// the user just typed and the only one the composer is offering to undo.
    ///
    /// `None` means the flush won the race, which needs no handling beyond
    /// leaving the composer alone: the prompt is on its way and the frontend
    /// learns so from the `user_message` that follows. A relayed message is
    /// skipped: the reader never saw it, so Esc must not drop a task's report.
    pub async fn cancel_queued(&self, app: &Sink) -> Option<QueuedMessage> {
        let cancelled = {
            let mut held = self.queued.lock().await;
            let newest = held.iter().rposition(QueuedMessage::typed);
            newest.map(|i| held.remove(i))
        };
        if cancelled.is_some() {
            publish_queue(&self.id, &self.queued, app).await;
        }
        cancelled
    }

    /// Sends a prompt *into* the turn already running, for a harness that takes
    /// one.
    ///
    /// pi and grok do, and they are the reason this is not a queue. grok's
    /// is `_x.ai/interject`, read at the next tool or model gap; see
    /// [`interject`](crate::harness::grok::interject).
    ///
    /// pi's `streamingBehavior: "steer"` puts the prompt on pi's own steering
    /// queue, which it drains at the next tool-call boundary inside the run —
    /// before the model call after it, verified live. So the boundary is pi's
    /// to find and the prompt is pi's to hold, where Dray's queue exists
    /// precisely because Claude Code offers neither.
    ///
    /// Written through rather than held, which trades the same thing
    /// [`queue_and_flush`](Self::queue_and_flush) trades and buys more for it:
    /// there is no window to cancel in, and in exchange the prompt lands at a
    /// boundary pi guarantees rather than one this side raced for. The UI
    /// states the trade by itself — a prompt written straight through draws no
    /// pending row, so it offers no Esc.
    pub async fn steer(
        &mut self,
        prompt: &str,
        attachment_paths: &[String],
        issues: &[IssueRef],
        from: Option<MessageSender>,
        origin: Option<Origin>,
        app: &Sink,
    ) -> Result<()> {
        let sent = deliver_prompt(
            &self.id,
            self.harness,
            prompt,
            attachment_paths,
            issues,
            // No baseline, for the reason a flushed prompt has none: the
            // changes panel pairs the newest baseline with the newest head
            // after it, so a snapshot taken mid-turn would cut the running
            // turn's range in two and credit it with only the work that
            // followed this prompt.
            None,
            // Folded into the running turn, which is what `queued` tells the
            // transcript: no new turn, and the tools still running stay live.
            true,
            crate::harness::pi::Delivery::Steer,
            true,
            from,
            origin,
            &self.seq,
            &self.stdin,
            app,
        )
        .await;
        match sent {
            // Drawn beside the bubble, for `deliver_batch`'s reason: returned to
            // the composer, it leaves a message nothing answers, and a retry
            // draws it twice.
            Err(err) if err.is::<Undelivered>() => {
                eprintln!("[steer err] {err:#}");
                report_send_failure(&self.id, self.harness, &format!("{err:#}"), &self.seq, app).await;
                Ok(())
            }
            // Nothing logged yet — an attachment that could not be read — so the
            // composer keeps the draft and says why.
            Err(err) => Err(err),
            Ok((_, Delivered::Held(held))) => {
                self.settle_later(held, false, app).await;
                Ok(())
            }
            Ok(_) => Ok(()),
        }
    }

    /// Holds a prompt and immediately hands it over, for the case where a tool
    /// call is already running.
    ///
    /// Through the queue rather than written directly, so a prompt already
    /// waiting goes out ahead of this one instead of being overtaken.
    pub async fn queue_and_flush(
        &self,
        prompt: &str,
        attachment_paths: &[String],
        issues: &[IssueRef],
        from: Option<MessageSender>,
        origin: Option<Origin>,
        app: &Sink,
    ) -> Result<()> {
        self.queue_msg(prompt, attachment_paths, issues, from, origin, app).await?;
        flush_queued(
            &self.id,
            self.harness,
            &self.queued,
            &self.seq,
            &self.stdin,
            &self.status,
            app,
        )
        .await;
        Ok(())
    }

    /// Switches the model of a running child. Verified against the CLI: the
    /// reply after this arrives from the new model, so no respawn is needed.
    /// There is no `set_effort` counterpart — the CLI rejects that subtype, and
    /// an `effort` field on this request is accepted but ignored.
    pub async fn set_model(&mut self, model: &Model, app: &Sink) -> Result<()> {
        if let Transport::Fx(session) = &self.stdin {
            // `app` reaches fx alone, and for one reason: its reply restates
            // the new model's effort ladder, which the composer's picker has to
            // be told about or it keeps offering the old model's levels.
            let outcome = crate::harness::fx::set_model(session, model, app).await;
            // **What the child is on, not what was asked for, and the refusal
            // path is the whole reason.** A cross-provider switch moves the
            // provider first, and fx answers that by putting the session on the
            // *new provider's* own remembered model — so a model call refused
            // after it leaves the child somewhere neither side chose. Adopting
            // fx's own answer is what stops this struct, the index and the
            // child naming three different models, which is a session whose
            // every later send retries the same refusal.
            if let Some(landed) = crate::harness::fx::landed_model(session) {
                self.model = landed;
            }
            // fx turns fast mode off on a model without it, so the fast check
            // after this must compare against what the child is on.
            self.fast = session.current_fast();
            outcome?;
            self.model = model.id.clone();
            return Ok(());
        }

        // grok's is the same request without fx's provider half — one vendor,
        // so there is nothing for a model to belong to but grok.
        if let Transport::Grok(session) = &self.stdin {
            crate::harness::grok::set_model(session, model, self.fast).await?;
            self.model = model.id.clone();
            return Ok(());
        }

        if let Transport::Pi(client) = &self.stdin {
            crate::harness::pi::set_model(client, model).await?;
            self.model = model.id.clone();
            return Ok(());
        }

        // OpenCode drops effort on a model change and this sends it again, so
        // the effort arm after this compares against what the child is on.
        if let Transport::OpenCode(session) = &self.stdin {
            self.effort = crate::harness::opencode::set_model(session, model, self.effort).await?;
            self.model = model.id.clone();
            return Ok(());
        }

        // A model's ladder is its own, so the level goes again where the new
        // model offers it.
        if let Transport::Antigravity(session) = &self.stdin {
            self.effort = crate::harness::antigravity::set_model(session, model, self.effort).await?;
            self.model = model.id.clone();
            return Ok(());
        }
        if let Transport::Acp(session) = &self.stdin {
            self.effort = crate::harness::acp_agent::driver::set_model(session, model, self.effort).await?;
            self.model = model.id.clone();
            return Ok(());
        }

        // Codex takes it on the next `turn/start`, which sticks to the thread.
        if let Transport::Rpc(thread) = &self.stdin {
            thread.update(|settings| settings.set_model(model));
            self.model = model.id.clone();
            return Ok(());
        }

        write_line(
            self.stdin.lines()?,
            &ControlLine::new(ControlRequest::SetModel { model: &model.arg }),
        )
        .await?;
        self.model = model.id.clone();

        Ok(())
    }

    /// Moves a running child on or off its harness's faster tier — Claude
    /// Code's `apply_flag_settings`, grok's model twin, fx's `fast` config
    /// option, Codex's `serviceTier` on the next `turn/start`.
    ///
    /// `Capabilities::fast_mode` is what keeps pi, which has none, off this
    /// path. The recorded value moves only once the write has, so a failed
    /// control leaves the session describing what the child is still on.
    pub async fn set_fast(&mut self, fast: bool) -> Result<()> {
        // grok's fast tier is a model id, so its switch is a model switch and
        // there is no flag to send. `fast_arg` is what pairs the two, and the
        // recorded model stays the *base* id either way: what the reader picked
        // and what the switch does to it are two settings, and collapsing them
        // onto the index would make the picker read as having moved itself.
        if let Transport::Grok(session) = &self.stdin {
            let model = crate::harness::grok::models::find(&self.model)
                .await
                .context("this session's model is not one grok lists")?;
            crate::harness::grok::set_model(session, &model, fast).await?;
            self.fast = fast;
            return Ok(());
        }

        // Codex's `serviceTier`, on the next `turn/start`.
        if let Transport::Rpc(thread) = &self.stdin {
            thread.update(|settings| settings.set_fast(fast));
            self.fast = fast;
            return Ok(());
        }

        // fx's is a session config option; the session records what fx said.
        if let Transport::Fx(session) = &self.stdin {
            let result = crate::harness::fx::set_fast(session, fast).await;
            self.fast = session.current_fast();
            return result;
        }

        write_line(
            self.stdin.lines()?,
            &ControlLine::new(ControlRequest::ApplyFlagSettings {
                settings: FlagSettings::fast(fast),
            }),
        )
        .await?;
        self.fast = fast;

        Ok(())
    }

    /// Switches the effort of a running child wherever the wire carries one:
    /// a config option on fx and grok, `set_thinking_level` on pi, the next
    /// `turn/start` on Codex. Claude Code respawns for one, and
    /// `caps().applies_effort_in_place` is what keeps it off this path.
    ///
    /// `None` is the harness's own default, which nothing here can spell back
    /// onto the wire, so it is recorded and left to the next respawn.
    pub async fn set_effort(&mut self, effort: Option<Effort>, app: &Sink) -> Result<()> {
        // grok takes the same config option and needs no `Sink`: its
        // ladder rides the handshake, per model, so the picker learns nothing
        // from a reply the list has not already told it.
        if let Transport::Grok(session) = &self.stdin {
            if let Some(effort) = effort {
                let model = crate::harness::grok::models::find(&self.model).await;
                crate::harness::grok::set_effort(session, model.as_ref(), effort).await?;
            }
            self.effort = effort;
            return Ok(());
        }

        // OpenCode's `effort` option. `None` is OpenCode's own default.
        if let Transport::OpenCode(session) = &self.stdin {
            if let Some(effort) = effort {
                crate::harness::opencode::set_effort(session, effort).await?;
            }
            self.effort = effort;
            return Ok(());
        }

        // agy's `thought_level` option.
        if let Transport::Antigravity(session) = &self.stdin {
            if let Some(effort) = effort {
                crate::harness::antigravity::set_effort(session, effort).await?;
            }
            self.effort = effort;
            return Ok(());
        }
        // An added agent's own level option, where it has one.
        if let Transport::Acp(session) = &self.stdin {
            if let Some(effort) = effort {
                crate::harness::acp_agent::driver::set_effort(session, effort).await?;
            }
            self.effort = effort;
            return Ok(());
        }

        // pi's `set_thinking_level`. `None` is pi's own default, which nothing
        // here can spell, so it is recorded and left to the next respawn.
        if let Transport::Pi(client) = &self.stdin {
            if let Some(effort) = effort {
                crate::harness::pi::set_effort(client, effort).await?;
            }
            self.effort = effort;
            return Ok(());
        }

        // Codex's rides the next `turn/start`. `None` leaves the field off,
        // which keeps the thread's level until the next respawn.
        if let Transport::Rpc(thread) = &self.stdin {
            thread.update(|settings| settings.set_effort(effort));
            self.effort = effort;
            return Ok(());
        }

        let Transport::Fx(session) = &self.stdin else {
            bail!("this harness has no in-place effort switch");
        };
        if let Some(effort) = effort {
            // `app` is here for the same reason `set_model` has it: fx accepting
            // the level is what proves the active model takes it, and the
            // picker is drawn from a list that cannot otherwise learn so.
            let config = crate::harness::fx::set_effort(session, effort).await?;
            crate::harness::fx::note_effort(session, &config, effort, app);
        }
        self.effort = effort;

        Ok(())
    }

    /// Interrupts the in-flight turn without killing the child. Verified
    /// against the CLI: it acks with a `control_response`, aborts running tools
    /// (`terminal_reason: "aborted_tools"`) or streaming
    /// (`"aborted_streaming"`), ends the turn as `error_during_execution`, and
    /// usually opens a follow-up turn to narrate the abort — so the status
    /// machine needs nothing special here, the resulting events drive it.
    pub async fn interrupt(&mut self) -> Result<()> {
        // Codex answers the ack immediately and ends the turn with its own
        // `turn/completed` carrying `interrupted`, so the reader is what
        // reports the stop — nothing waits here for the turn to actually end.
        if let Transport::Rpc(thread) = &self.stdin {
            return crate::harness::codex::interrupt_turn(thread).await;
        }

        // A notification: fx answers the prompt itself with `cancelled`, and
        // the reader reports the stop off that.
        if let Transport::Fx(session) = &self.stdin {
            return crate::harness::fx::cancel(session);
        }

        // grok's is the same notification. It kills the running *foreground*
        // tool and answers the prompt `cancelled`; a backgrounded task survives
        // it, which is settle's problem rather than Stop's.
        if let Transport::Grok(session) = &self.stdin {
            return crate::harness::grok::cancel(session);
        }

        // The same notification; OpenCode aborts the running tool itself.
        if let Transport::OpenCode(session) = &self.stdin {
            return crate::harness::opencode::cancel(session);
        }

        // agy fails the running tool and answers the prompt `cancelled`.
        if let Transport::Antigravity(session) = &self.stdin {
            return crate::harness::antigravity::cancel(session);
        }
        if let Transport::Acp(session) = &self.stdin {
            return crate::harness::acp_agent::driver::cancel(session);
        }

        // pi never reaches here: its Stop goes through
        // [`pi::desk`](crate::harness::pi::desk), which is registered for the
        // life of the reader. Arriving means the desk has gone and the child
        // with it, so there is nothing left to abort.
        if matches!(self.stdin, Transport::Pi(_)) {
            bail!("that pi session is no longer running");
        }

        write_line(self.stdin.lines()?, &ControlLine::new(ControlRequest::Interrupt)).await?;

        Ok(())
    }

    /// Takes down the cards Stop leaves behind on an ACP agent. The others take
    /// theirs back themselves: Claude Code with `control_cancel_request`, Codex
    /// with `serverRequest/resolved`.
    fn cancel_cards(&self, app: &Sink) {
        let client = match &self.stdin {
            Transport::Fx(s) => &s.client,
            Transport::Grok(s) => &s.client,
            Transport::OpenCode(s) => &s.client,
            Transport::Antigravity(s) => &s.client,
            Transport::Acp(s) => &s.client,
            Transport::Lines(_) | Transport::Rpc(_) | Transport::Pi(_) => return,
        };
        self.retire(crate::harness::acp::cancel_cards(client, &self.pending_permissions), app);
    }

    /// Sends the events that take cards down. Emitted, never logged, as the
    /// cards themselves are.
    fn retire(&self, cards: Vec<AgentEventPayload>, app: &Sink) {
        for payload in cards {
            let event = AgentEvent::mint(self.id.clone(), self.harness, self.seq.fetch_add(1, Relaxed), None, None, payload);
            if let Err(err) = app.emit("agent_event", &event) {
                eprintln!("[emit err] {err}");
            }
            crate::questions::note_event(&self.id, &event, app);
        }
    }

    /// Stops one background task by id.
    ///
    /// Separate from [`interrupt`](Self::interrupt) because the CLI keeps them
    /// separate, and because they are asked for separately: Stop ends the turn
    /// and leaves every running task alone, so this is the only way to name one.
    ///
    /// Nothing is emitted here. The CLI republishes the task set and files a
    /// `task_notification` with `status: "stopped"` on its own, which is what
    /// settles the panel row — so minting anything would be a second source for
    /// what already arrives. The session's status is not among the things it
    /// settles: that followed the turn, which ended without waiting for this.
    ///
    /// The model is not told, and that is Claude Code's own behaviour rather
    /// than a gap left here. It notifies on a task *completing* — a
    /// `<task-notification>` user line naming the task and its exit — and says
    /// of stops in its own orphan-scan text that those made "via the UI, Monitor
    /// timeout, or agent teardown … leave no transcript marker". Synthesizing
    /// one would mean waking the model for a turn to announce something the
    /// harness deliberately keeps quiet.
    pub async fn stop_task(&mut self, task_id: &str) -> Result<()> {
        if let Transport::Grok(session) = &self.stdin {
            return crate::harness::grok::stop_task(session, task_id).await;
        }
        // An omp subagent, by the id its lifecycle named.
        if let Transport::Pi(client) = &self.stdin {
            if client.dialect() == crate::harness::pi::rpc::Dialect::Omp {
                client
                    .request("cancel_subagent", serde_json::json!({"subagentId": task_id}))
                    .await?;
                return Ok(());
            }
        }

        write_line(
            self.stdin.lines()?,
            &ControlLine::new(ControlRequest::StopTask { task_id }),
        )
        .await?;

        Ok(())
    }

    /// Pauses or resumes a Claude Code child's prompt suggestions. Other
    /// harnesses make none, so they are left alone.
    pub async fn set_suggestions_paused(&self, paused: bool) -> Result<()> {
        if self.harness != Harness::ClaudeCode {
            return Ok(());
        }
        write_line(
            self.stdin.lines()?,
            &ControlLine::new(ControlRequest::SetPromptSuggestionsPaused { paused }),
        )
        .await
    }

    /// Switches the permission stance of a running child. Unlike effort, the CLI
    /// does have a `set_permission_mode` subtype, so this needs no respawn.
    pub async fn set_permission_mode(&mut self, mode: ApprovalPolicy) -> Result<()> {
        // agy's `mode` option. Bypass never comes here: `stance_in_place`
        // respawns onto and off its flag.
        if let Transport::Antigravity(session) = &self.stdin {
            crate::harness::antigravity::set_permission_mode(session, mode).await?;
            self.permission_mode = mode;
            return Ok(());
        }
        // The agent's own mode where it names one, and Bypass answered by
        // the read loop either way.
        if let Transport::Acp(session) = &self.stdin {
            crate::harness::acp_agent::driver::set_permission_mode(session, mode).await?;
            self.permission_mode = mode;
            return Ok(());
        }

        if let Transport::Fx(session) = &self.stdin {
            crate::harness::fx::set_mode(session, mode).await?;
            self.permission_mode = mode;
            return Ok(());
        }

        // Both of Codex's halves ride the next `turn/start`: the approval
        // policy and the sandbox as a policy object.
        if let Transport::Rpc(thread) = &self.stdin {
            thread.update(|settings| settings.set_stance(mode));
            self.permission_mode = mode;
            return Ok(());
        }

        write_line(
            self.stdin.lines()?,
            &ControlLine::new(ControlRequest::SetPermissionMode {
                mode: mode.as_arg(),
            }),
        )
        .await?;
        self.permission_mode = mode;

        Ok(())
    }

    /// Answers a pending permission request and records the decision.
    ///
    /// The reply goes out before the event is minted: the CLI's turn is blocked
    /// on it, and a failure to persist the transcript row is not worth holding
    /// an agent still for. Taking the entry out of the map is what makes this
    /// single-shot — a second click on a card the frontend hasn't repainted yet
    /// finds nothing and errors rather than double-answering.
    pub async fn respond_permission(
        &mut self,
        request_id: &str,
        option_id: &str,
        app: &Sink,
    ) -> Result<()> {
        let (pending, chosen) = {
            let mut guard = self
                .pending_permissions
                .lock()
                .expect("pending permissions mutex poisoned");

            let pending = guard
                .get(request_id)
                .with_context(|| format!("no pending permission request {request_id}"))?;

            let chosen = pending
                .options
                .get(option_id)
                .with_context(|| format!("unknown permission option {option_id}"))?
                .clone();

            // Only removed once the option resolved: an unknown id leaves the
            // request answerable rather than stranding the turn.
            let pending = guard.remove(request_id).expect("just read under this lock");
            (pending, chosen)
        };

        // Answered on the channel that asked. Codex's button carries the whole
        // result — the server's own decision for an approval, an elicitation
        // result for an MCP tool call; Claude's verdict is composed here out of
        // the rule the button carried.
        match (&self.stdin, &pending.reply) {
            (Transport::Rpc(thread), Reply::Rpc(rpc_id)) => {
                let result = chosen
                    .decision
                    .clone()
                    .context("this option carries no decision to send")?;
                thread.client.respond(*rpc_id, result)?;
            }
            // fx's decision is the whole ACP outcome envelope, built by the
            // button, so it goes back as the result itself.
            (Transport::Fx(session), Reply::Rpc(rpc_id)) => {
                let outcome = chosen
                    .decision
                    .clone()
                    .context("this option carries no outcome to send")?;
                session.client.respond(*rpc_id, outcome)?;
            }
            // grok's is the same envelope for a consent, and the **whole**
            // result for a plan approval — `{"outcome":"approved"}` rather than
            // a `selected` wrapper — so the button's payload goes back as it was
            // built and nothing here composes one.
            (Transport::Grok(session), Reply::Rpc(rpc_id)) => {
                let outcome = chosen
                    .decision
                    .clone()
                    .context("this option carries no outcome to send")?;
                session.client.respond(*rpc_id, outcome)?;
            }
            (Transport::Acp(session), Reply::Rpc(rpc_id)) => {
                let outcome = chosen
                    .decision
                    .clone()
                    .context("this option carries no outcome to send")?;
                session.client.respond(*rpc_id, outcome)?;
            }
            (Transport::Antigravity(session), Reply::Rpc(rpc_id)) => {
                let outcome = chosen
                    .decision
                    .clone()
                    .context("this option carries no outcome to send")?;
                session.client.respond(*rpc_id, outcome)?;
            }
            // ACP's outcome envelope again, built by the button.
            (Transport::OpenCode(session), Reply::Rpc(rpc_id)) => {
                let outcome = chosen
                    .decision
                    .clone()
                    .context("this option carries no outcome to send")?;
                session.client.respond(*rpc_id, outcome)?;
            }
            _ => {
                write_line(
                    self.stdin.lines()?,
                    &decision_response(request_id, &pending, &chosen),
                )
                .await?;
            }
        }

        let payload = AgentEventPayload::PermissionDecided {
            request_id: request_id.to_string(),
            tool_use_id: pending.tool_use_id,
            behavior: chosen.option.behavior,
            label: chosen.option.label,
            automatic: false,
        };

        // Emitted, never persisted — it exists to retire the request's card, and
        // the request itself is not persisted either. Still numbered through the
        // shared counter so the live transcript orders it correctly.
        let decision = AgentEvent::mint(
            self.id.clone(),
            self.harness,
            self.seq.fetch_add(1, Relaxed),
            None,
            None,
            payload,
        );

        app.emit("agent_event", &decision)?;
        crate::questions::note_event(&self.id, &decision, app);

        Ok(())
    }

    /// Sends the user's answers back and retires the card.
    ///
    /// Single-shot and reply-first for the same reasons as
    /// [`respond_permission`](Self::respond_permission), and it mints the same
    /// `PermissionDecided` — the frontend has one way to clear a pending card,
    /// and giving questions a second one would mean two things to keep in step.
    /// The verdict is always an allow; the label is what actually happened,
    /// since no option was picked.
    ///
    /// An empty map is a skip, not an error: the harness turns it into "the user
    /// did not answer", which is the truthful thing to tell the agent.
    pub async fn answer_questions(
        &mut self,
        request_id: &str,
        answers: HashMap<String, String>,
        app: &Sink,
    ) -> Result<()> {
        // Refused *before* the entry is taken, which is the whole of the
        // ordering. pi never reaches here — its answers go through
        // [`pi::desk`](crate::harness::pi::desk) — so arriving means the desk
        // has gone and the child with it. Taking the entry first and refusing
        // second consumed the one thing the reader's own retirement needed to
        // find, so the card it could no longer answer was never retired either.
        if matches!(self.stdin, Transport::Pi(_)) {
            bail!("that pi session is no longer running");
        }

        let pending = {
            let mut guard = self
                .pending_permissions
                .lock()
                .expect("pending permissions mutex poisoned");

            guard
                .remove(request_id)
                .with_context(|| format!("no pending permission request {request_id}"))?
        };

        // grok asks as a JSON-RPC peer, so the answer names the id it asked
        // with — and its result is an **internally tagged enum** rather than
        // Claude Code's "allow with the answers folded into the tool's own
        // input". Every shape without that `outcome` tag is refused outright,
        // which fails the tool; see `grok::permissions::question_answer`.
        match (&self.stdin, &pending.reply) {
            (Transport::Grok(session), Reply::Rpc(rpc_id)) => {
                let result = crate::harness::grok::permissions::question_answer(&answers);
                session.client.respond(*rpc_id, result)?;
            }
            // OpenCode 2's `elicitation/create`: answers go back on the form's
            // own field keys, held on the entry when the card was raised.
            (Transport::OpenCode(session), Reply::Rpc(rpc_id)) => {
                let result = crate::harness::opencode::questions::answer(&pending.input, &answers);
                session.client.respond(*rpc_id, result)?;
            }
            // An added agent's `elicitation/create`, answered on the form's
            // own keys the same way.
            (Transport::Acp(session), Reply::Rpc(rpc_id)) => {
                let result = crate::harness::acp_agent::elicitation::answer(&pending.input, &answers);
                session.client.respond(*rpc_id, result)?;
            }
            _ => {
                write_line(
                    self.stdin.lines()?,
                    &answer_response(request_id, &pending, &answers),
                )
                .await?;
            }
        }

        let decision = dialog_decided(
            &self.id,
            self.harness,
            &self.seq,
            request_id,
            pending.tool_use_id,
            answers.is_empty(),
        );

        app.emit("agent_event", &decision)?;
        crate::questions::note_event(&self.id, &decision, app);

        Ok(())
    }

    /// Ends the child process. Takes `self` by value — a stopped session can't
    /// be reused.
    ///
    /// grok is killed, and that is measured rather than assumed. It was asked
    /// to leave for its own session store's sake, which cost ~4s on every
    /// settle and delete: `session/close` is honoured — the session's process
    /// scope is reclaimed within milliseconds — and **never answered**, so the
    /// whole grace went on a reply that was not coming, and the child then
    /// takes ~3s to exit whatever is sent, so the second grace timed out and
    /// killed it anyway. Nothing is lost: `~/.grok/sessions/<cwd>/<id>/` is
    /// written per turn rather than at exit, a killed session keeps a complete
    /// history and summary, and the `.lock` files beside them are flocks the
    /// kernel drops with the process.
    ///
    /// pi is asked to exit rather than killed, and that is not politeness: it
    /// holds `~/.pi/agent/auth.json.lock` while it runs and a `SIGKILL`ed one
    /// leaves it behind, so the cost of killing lands on the **next** pi, which
    /// waits that stale lock out for ~30s before answering anything. Every
    /// caller here is one where another pi follows — a respawn for an effort
    /// change, an update install, a delete and retry.
    pub async fn kill(mut self) -> Result<()> {
        if let Transport::Pi(client) = &self.stdin {
            // The desk is deliberately *not* closed here. Its reader owns that,
            // and closing ahead of the shutdown meant every explicit kill — a
            // respawn, a delete, a first send that failed — left the reader
            // nothing to retire and its cards up for good. Until EOF reaches the
            // reader an answer still fails honestly: `close` breaks the writer,
            // so the reply errors rather than being claimed as delivered.
            crate::harness::pi::shutdown(&mut self.child, client).await;
            return Ok(());
        }

        // fx holds a `session.lock` per session, released on a clean exit.
        if let Transport::Fx(session) = &self.stdin {
            crate::harness::fx::shutdown(&mut self.child, session).await;
            return Ok(());
        }

        // OpenCode's language and MCP servers are its children, and would
        // outlive a kill of the parent alone.
        if let Transport::OpenCode(_) = &self.stdin {
            crate::harness::opencode::kill_tree(&mut self.child).await;
            return Ok(());
        }

        // The commands agy runs are its children.
        if let Transport::Antigravity(_) = &self.stdin {
            crate::harness::antigravity::kill_tree(&mut self.child).await;
            return Ok(());
        }
        if let Transport::Acp(_) = &self.stdin {
            crate::harness::acp_agent::driver::kill_tree(&mut self.child).await;
            return Ok(());
        }

        let _ = self.child.kill().await?;
        Ok(())
    }

    /// Whether nothing has run for `limit` and nothing waits on this child: no
    /// card up, which only it can answer, and no prompt queued for it.
    fn idle_past(&self, now: Instant, limit: Duration) -> bool {
        let Ok(tracker) = self.status.try_lock() else { return false };
        tracker.idle_for(now).is_some_and(|idle| idle >= limit)
            && self.pending_permissions.try_lock().is_ok_and(|p| p.is_empty())
            && self.queued.try_lock().is_ok_and(|q| q.is_empty())
    }

    /// [`kill`](Self::kill), then everything the child had started — a
    /// background Bash, a dev server. `kill` alone signals the agent's own pid,
    /// so those were orphaned and kept running under launchd. Only delete and
    /// settle take this route: a respawn wants the dev server to survive it.
    ///
    /// The descendants go *before* the parent, and straight off the walk. A
    /// dead parent's children are reparented and the walk can no longer find
    /// them; and a pid held across the parent's shutdown could belong to
    /// some other process by the time it is signalled. Signalled while the
    /// parent lives, a pid the walk just found is still its child. Cost:
    /// anything spawned during a pi or fx graceful exit is missed.
    pub async fn kill_tree(self) -> Result<()> {
        if let Some(root) = self.child.id() {
            crate::local_servers::kill_descendants(root).await;
        }
        self.kill().await
    }
}

/// The event that retires an answered question's card.
///
/// Shared with [`pi::desk`](crate::harness::pi::desk), which answers pi's
/// dialogs without going through the session map at all — so this is the one
/// place the shape is stated. Two copies would differ on exactly the field
/// nobody is watching, and the card is retired by this event alone.
///
/// Always `Allow`: a question is not a consent, the call runs either way, and
/// the answer *is* the reply. `Skipped` is a real answer too — pi resolves the
/// dialog to the default it was built with — so the label reports which of the
/// two happened rather than whether anything did.
pub fn dialog_decided(
    session_id: &str,
    harness: Harness,
    seq: &Arc<AtomicU64>,
    request_id: &str,
    tool_use_id: String,
    skipped: bool,
) -> AgentEvent {
    AgentEvent::mint(
        session_id.to_string(),
        harness,
        seq.fetch_add(1, Relaxed),
        None,
        None,
        AgentEventPayload::PermissionDecided {
            request_id: request_id.to_string(),
            tool_use_id,
            behavior: PermissionBehavior::Allow,
            label: if skipped { "Skipped" } else { "Answered" }.to_string(),
            automatic: false,
        },
    )
}

/// Writes one JSON line to a child's stdin. The CLI's input format is
/// line-delimited, so the newline and the flush are part of the message rather
/// than tidiness.
///
/// Takes anything serializable rather than a built [`Value`](serde_json::Value),
/// so a typed line goes out without being rendered into one first.
pub async fn write_line(stdin: &Arc<Mutex<ChildStdin>>, value: &impl Serialize) -> Result<()> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');

    let mut guard = stdin.lock().await;
    guard.write_all(line.as_bytes()).await?;
    guard.flush().await?;
    Ok(())
}

/// A prompt already drawn and logged whose send then failed, so a caller can
/// tell it from a failure that left nothing on screen.
#[derive(Debug)]
struct Undelivered;

impl std::fmt::Display for Undelivered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("couldn't hand the prompt to the agent")
    }
}

/// A prompt that failed before it was logged — an image that could not be
/// read, a skill the agent would not resolve — reading as the error it wraps.
/// A direct send leaves the text in the composer; a queued one has no other copy.
#[derive(Debug)]
struct Unlogged(anyhow::Error);

impl std::fmt::Display for Unlogged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Unlogged {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

/// `err` as the agent's own reason, where it refused a send marked
/// [`Undelivered`]. A command's error shows its outermost message alone, so
/// the marker hid a signed-out pi's "No API key found" (#2398). An agent that
/// died gave no reason, and keeps the marker over a bare "Broken pipe".
fn undelivered_reason(err: anyhow::Error) -> anyhow::Error {
    match crate::harness::rpc::refusal(&err) {
        Some(reason) if err.is::<Undelivered>() => anyhow::anyhow!(reason),
        _ => err,
    }
}

/// A failed send whose prompt is in the chat with the error saved under it, so
/// a composer must not put the words back too. Reads as the error it stands for.
#[derive(Debug)]
pub struct KeptInChat(String);

impl std::fmt::Display for KeptInChat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for KeptInChat {}

/// Saves a prompt whose agent never started, with why under it. An attachment
/// that can't be read leaves nothing logged, and `why` comes back as it was.
#[allow(clippy::too_many_arguments)]
async fn keep_unsent(
    session_id: &str,
    harness: Harness,
    prompt: &str,
    attachment_paths: &[String],
    issues: &[IssueRef],
    baseline: Option<String>,
    from: Option<MessageSender>,
    origin: Option<Origin>,
    why: anyhow::Error,
    app: &Sink,
) -> anyhow::Error {
    let logged = async {
        let prepared = attachments::prepare(session_id, prompt, attachment_paths, harness).await?;
        let seq = Arc::new(AtomicU64::new(next_seq_by_session_id(session_id).await?));
        let reply = origin.and_then(|o| o.reply).filter(|_| from.is_none() && !prepared.text.starts_with('/'));
        log_prompt(session_id, harness, prompt, &prepared, issues, baseline, false, from, reply, &seq, app).await?;
        anyhow::Ok(seq)
    };
    match logged.await {
        Ok(seq) => {
            let err = settle_unsent(session_id, harness, why, &seq, app).await;
            publish_status(session_id, SessionStatus::Idle, app).await;
            err
        }
        Err(e) => {
            eprintln!("[keep unsent err] {e:#}");
            why
        }
    }
}

/// Writes `why` under a prompt already logged.
async fn settle_unsent(
    session_id: &str,
    harness: Harness,
    why: anyhow::Error,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) -> anyhow::Error {
    let why = unsent_reason(why);
    report_send_failure(session_id, harness, &why, seq, app).await;
    KeptInChat(why).into()
}

/// Why a prompt was not sent, for the reader: an agent that went away says only
/// that, never the request or pipe it left behind.
fn unsent_reason(why: anyhow::Error) -> String {
    let piped = |e: &std::io::Error| e.kind() == std::io::ErrorKind::BrokenPipe;
    if why.chain().any(|e| e.downcast_ref().is_some_and(piped)) {
        return "the agent exited".to_string();
    }
    let why = format!("{:#}", undelivered_reason(why));
    match why.split_once(" was never answered — ") {
        Some((_, exited)) => exited.to_string(),
        None => why,
    }
}

/// What a client is answered for a send that failed as [`KeptInChat`]: a new
/// session's snapshot, so it opens on its prompt and the error.
pub async fn kept_outcome(session_id: &str, is_new_session: bool) -> Result<SendOutcome> {
    let snapshot = match is_new_session {
        true => crate::store::get_session_by_id(session_id, None, None, None, None).await.map_err(|e| e.0)?,
        false => None,
    };
    Ok(SendOutcome { issues: links_now(session_id).await, snapshot, queued: None })
}

/// The answer to a start whose session is already here: that session, where it
/// holds the prompt.
async fn started_already(session_id: &str) -> Result<SendOutcome> {
    let outcome = kept_outcome(session_id, true).await?;
    let prompted = |e: &AgentEvent| matches!(e.payload, AgentEventPayload::UserMessage { .. });
    if !outcome.snapshot.as_ref().is_some_and(|s| s.events.iter().any(prompted)) {
        bail!("The task could not start. Send it again.");
    }
    Ok(outcome)
}

/// A bot chat's hand-over, taken for one send and put back unless that send
/// reached the agent, so a retry still carries the conversation. An ask the
/// prompt armed is taken back the same way, or the next turn would answer it.
struct HandoverGuard {
    session_id: String,
    text: Option<String>,
    ask: bool,
}

impl HandoverGuard {
    fn sent(&mut self) {
        self.text = None;
        self.ask = false;
    }
}

impl Drop for HandoverGuard {
    fn drop(&mut self) {
        if let Some(text) = self.text.take() {
            crate::bots::restore_handover(&self.session_id, text);
        }
        if self.ask {
            crate::bots::talk::undo_ask(&self.session_id);
        }
    }
}

/// What the child made of a prompt.
enum Delivered {
    Runs,
    /// Taken with no run to follow, so nothing will close its turn.
    Handled,
    Held(HeldPrompt),
}

/// A prompt pi has not accepted yet, one of its extensions asking the reader
/// first. [`settle_held`] sees it through, off the session's lock.
struct HeldPrompt {
    runs: tokio::task::JoinHandle<Result<bool>>,
    client: crate::harness::pi::rpc::PiClient,
    handover: HandoverGuard,
}

/// Waits out a [`HeldPrompt`] and does what its send would have: closes the
/// turn it `opened` where no run follows, and says why where pi refused it.
/// `epoch` is that turn's, so one stopped or taken over since is left alone.
async fn settle_held(
    session_id: String,
    status: Arc<Mutex<StatusTracker>>,
    epoch: u64,
    opened: bool,
    held: HeldPrompt,
    app: Sink,
) {
    let HeldPrompt { runs, client, mut handover } = held;
    let refused = match runs.await.unwrap_or_else(|err| Err(err.into())) {
        Ok(true) => return handover.sent(),
        Ok(false) => {
            handover.sent();
            None
        }
        Err(err) => {
            // Asks are taken by the turn that ends, so past it the last one
            // armed is another prompt's.
            handover.ask &= status.lock().await.epoch() == epoch;
            Some(format!("{err:#}"))
        }
    };
    drop(handover);

    let Some(slot) = manager().existing(&session_id).await else { return };
    // The reader's own Stop draws nothing, and is no success whatever pi
    // answers: a routine's run would count its input as looked at.
    let stopped = client.stopping();
    let refused = refused.filter(|_| !stopped);
    if opened {
        let closing = match &refused {
            _ if stopped => closing_turn("aborted", None),
            Some(why) => closing_turn("error", Some(&format!("This message could not be sent: {why}"))),
            None => AgentEventPayload::TurnCompleted {
                status: TurnStatus::Success,
                stop_reason: None,
                final_text: None,
                usage: None,
                duration_ms: None,
                head: None,
                auth_failed: false,
            },
        };
        if close_open_turn(&slot, &session_id, &status, epoch, closing, &app).await {
            return;
        }
    }
    let Some(why) = refused else { return };
    // Under the lock, and only on the child it was sent to: past a delete the
    // write would bring the log back.
    let guard = slot.lock().await;
    if let Some(s) = guard.as_ref().filter(|s| Arc::ptr_eq(&s.status, &status)) {
        report_send_failure(&session_id, s.harness, &why, &s.seq, &app).await;
    }
}

/// A bot chat's hidden lead-in for its next prompt: the hand-over, then what
/// the reader did to its tasks. Taken once; put back with
/// [`crate::bots::restore_handover`] where the send fails.
async fn take_hidden(session_id: &str) -> Option<String> {
    let hidden: String = [crate::bots::take_handover(session_id), crate::bots::take_since(session_id).await]
        .into_iter()
        .flatten()
        .collect();
    (!hidden.is_empty()).then_some(hidden)
}

/// `text` with the hidden lead-in ahead of it, or after it where `after`: a
/// slash command only reads as one at the start, and fx's skills take the
/// words that follow as theirs.
fn lead_in_around(hidden: Option<&str>, text: &str, after: bool) -> String {
    match hidden {
        // A hand-over's closing cue points at words that now sit above it.
        Some(hidden) if after => {
            let hidden = hidden.replace(&format!("{}\n\n", crate::bots::NEW_MESSAGE_CUE), "");
            format!("{text}\n\n{}", hidden.trim_end())
        }
        Some(hidden) => format!("{hidden}{text}"),
        None => text.to_string(),
    }
}

/// Writes a prompt into the transcript: a bot's welcome where one is owed, then
/// the reader's own bubble.
#[allow(clippy::too_many_arguments)]
async fn log_prompt(
    session_id: &str,
    harness: Harness,
    prompt: &str,
    prepared: &attachments::Prepared,
    issues: &[IssueRef],
    baseline: Option<String>,
    queued: bool,
    from: Option<MessageSender>,
    reply: Option<crate::events::ReplyRef>,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) -> Result<()> {
    let text = &prepared.text;
    // A bot whose chat opens on a welcome (Dray Bot) has it written down as
    // the chat's first message, ahead of the prompt that started the session,
    // so the chat reads after a restart as it did before the first send. One
    // event per message, each its own bubble. The agent is handed the same
    // words in the hidden lead-in, never as a turn of its own.
    for text in crate::bots::take_welcome(session_id).unwrap_or_default() {
        let event = AgentEvent::mint(
            session_id.to_string(),
            harness,
            seq.fetch_add(1, Relaxed),
            None,
            None,
            AgentEventPayload::AssistantText { block: None, text },
        );
        log_and_emit(session_id, &event, app).await?;
    }
    let seq = seq.fetch_add(1, Relaxed);
    let dray = crate::bots::take_dray_prompt(session_id, prompt);
    crate::bots::learn::note_prompt(session_id, prompt, from.as_ref(), dray);
    // Only the reader's own words answer a question or leave one unanswered.
    let typed = from.is_none() && !dray && !text.starts_with('/');

    let payload = AgentEventPayload::UserMessage {
        text: text.clone(),
        issues: issues.to_vec(),
        images: prepared
            .images
            .iter()
            .map(|i| ImageRef {
                path: Some(i.stored_path.clone()),
                url: None,
                mime_type: Some(i.mime_type.clone()),
            })
            .collect(),
        baseline,
        queued,
        from,
        // Absent means "this session's own cwd", which is the truth for every
        // message a session logs itself. Only a fork records one.
        cwd: None,
        kickoff: dray,
        reply_to: reply.clone(),
    };
    // Nothing tracks turns yet; Claude Code opens one per `init`.
    let agent_event = AgentEvent::mint(session_id.to_string(), harness, seq, None, None, payload);

    // The frontend clears aside and any scheduled continue on the event below,
    // so the index has to agree —
    // and first, so a Set aside the reader makes after seeing the event lands
    // after this and wins. Best effort: a sidebar flag is not worth failing a
    // delivery over.
    if queued {
        if let Err(e) = crate::store::clear_on_delivery(session_id).await {
            eprintln!("[clear aside err] {e:#}");
        }
    }

    let event_id = agent_event.id.clone();
    // A queued prompt has no composer to go back to.
    match queued {
        true => hold_and_emit(session_id, &agent_event, app).await?,
        false => log_and_emit(session_id, &agent_event, app).await?,
    }
    if typed {
        crate::questions::after_user_message(session_id, harness, &event_id, text, reply.as_ref(), app);
    }
    Ok(())
}

/// Persists the user's own prompt event, emits it, then writes it to the
/// child's stdin — the CLI never echoes a prompt back, so this is the only
/// place it enters the transcript.
///
/// Free rather than a method because a queued prompt is delivered from the
/// stdout task, which holds the same handles but no `Session`.
#[allow(clippy::too_many_arguments)]
async fn deliver_prompt(
    session_id: &str,
    // Whose conversation this prompt joins. Recorded on the event rather than
    // assumed, since this is the one event Dray mints itself for every harness.
    harness: Harness,
    prompt: &str,
    attachment_paths: &[String],
    // Already resolved against the tracker by the caller. Appended to the text
    // the child is given, so the transcript keeps showing exactly what the
    // model was told — the same rule a non-image attachment's `@path` follows.
    issues: &[IssueRef],
    baseline: Option<String>,
    queued: bool,
    // Where this lands on a harness that can take a prompt into a turn already
    // running. Ignored by every other transport, which has one way in.
    delivery: crate::harness::pi::Delivery,
    // `false` logs the prompt and hands its prepared text back without sending
    // it — [`flush_one_per_turn`] alone, which logs every held message as its
    // own bubble and then opens **one** turn with the lot, fx taking one prompt
    // per turn. No other transport is written to answer it, and none passes it.
    send: bool,
    from: Option<MessageSender>,
    origin: Option<Origin>,
    seq: &Arc<AtomicU64>,
    transport: &Transport,
    app: &Sink,
) -> Result<(String, Delivered)> {
    // Ahead of the event, because it is what decides the event's own text:
    // a non-image attachment becomes an `@path` mention on the prompt, and
    // the transcript has to show what the model was actually given.
    let prepared = attachments::prepare(session_id, prompt, attachment_paths, harness).await.map_err(Unlogged)?;
    let text = prepared.text.clone();
    // A bot chat taking over from another agent: the conversation so far goes
    // ahead of the first prompt, sent and never logged, so the chat draws only
    // what the reader typed. What the reader did to the bot's tasks meanwhile
    // rides the same way, and a failed send keeps it for the retry with the rest.
    // A logged-only prompt leaves it for [`flush_one_per_turn`], which owns the
    // send. So does a slash command, which only reads as one at the start,
    // except on Codex, whose input carries the lead-in as an item of its own,
    // and fx, whose commands are all skills that read the words after them.
    let slash = text.starts_with('/');
    let fx = matches!(transport, Transport::Fx(_));
    // Codex, pi and fx expand no `/compact` typed as a prompt — Codex and fx
    // hand it to the model as text, pi runs only extension commands — so each
    // is routed to its own compaction below, with nothing riding along.
    let compact = text.trim() == crate::bots::compact::COMPACT
        && prepared.images.is_empty()
        && (matches!(transport, Transport::Rpc(_) | Transport::Pi(_))
            || (send && matches!(transport, Transport::Fx(session) if session.compacts())));
    let lead_in = send && !compact && (!slash || fx || matches!(transport, Transport::Rpc(_)));
    let mut handover =
        HandoverGuard { session_id: session_id.to_string(), text: if lead_in { take_hidden(session_id).await } else { None }, ask: false };
    // Here, where the prompt reaches the child, not at send: a queued message
    // joins whichever turn takes it, and that turn is the one that answers.
    // Claude Code alone says when it reads a message, on a bot's folder.
    let says_read = matches!(transport, Transport::Lines(_));
    handover.ask = crate::bots::talk::delivered(session_id, from.as_ref(), says_read.then_some(text.as_str()));
    if !says_read {
        crate::routines::heard(session_id, &text);
    }
    // Here too, for the same reason: the turn this prompt opens is counted
    // as its sender's, a queued one included.
    crate::analytics::note_turn_client(session_id, origin.as_ref().and_then(|o| o.client));
    let given = lead_in_around(handover.text.as_deref(), &text, slash && fx);
    // What the reader replies to goes ahead of their words and, like the tag
    // below, is never logged: the bubble draws it from `reply_to` instead.
    let reply = origin.as_ref().and_then(|o| o.reply.clone()).filter(|_| from.is_none() && !slash);
    let quote = reply.as_ref().and_then(crate::questions::quote_for_agent);
    let given = match &quote {
        Some(quote) => format!("{quote}\n\n{given}"),
        None => given,
    };
    // After the prompt and never logged, so no transcript draws it and a resend
    // of the logged text cannot carry it twice. Not on a slash command, whose
    // arguments it would join, nor on a prompt nobody typed.
    let tag = origin
        .filter(|_| from.is_none() && !slash && !crate::bots::is_dray_prompt(session_id, prompt))
        .and_then(|origin| origin.tag());
    let given = match &tag {
        Some(tag) if given.is_empty() => tag.clone(),
        Some(tag) => format!("{given}\n\n{tag}"),
        None => given,
    };

    // Ahead of the event for a second reason, and this one is about failure
    // rather than content. Codex resolves a leading `/skill` by asking its own
    // child, which can go unanswered — and everything below this line is
    // irreversible: the event is emitted and appended to a log
    // that only grows. Failing after it leaves a bubble with no turn behind it,
    // and the retry the error invites draws the reader's sentence twice.
    let codex = match transport {
        Transport::Rpc(thread) if send && !compact => {
            // The skill is resolved off the reader's own text, so a lead-in
            // cannot hide its leading `/`.
            let mut input = crate::harness::codex::turn_input(thread, &text, &prepared.images).await.map_err(Unlogged)?;
            if let (Some(hidden), Some(items)) = (&handover.text, input.as_array_mut()) {
                let at = usize::from(items.first().is_some_and(|i| i["type"] != "text"));
                items.insert(at, json!({"type": "text", "text": hidden}));
            }
            if let (Some(quote), Some(items)) = (&quote, input.as_array_mut()) {
                let at = usize::from(items.first().is_some_and(|i| i["type"] != "text")) + usize::from(handover.text.is_some());
                items.insert(at.min(items.len()), json!({"type": "text", "text": quote}));
            }
            if let (Some(tag), Some(items)) = (&tag, input.as_array_mut()) {
                items.push(json!({"type": "text", "text": tag}));
            }
            Some((thread, input))
        }
        _ => None,
    };

    log_prompt(session_id, harness, prompt, &prepared, issues, baseline, queued, from, reply, seq, app).await?;

    // Logged, not sent: the caller holds the text and opens the turn itself.
    if !send {
        handover.sent();
        return Ok((given, Delivered::Runs));
    }

    // Codex's and fx's compactions open a turn of their own, closed as any
    // other. pi's answers once done and opens no run, so the caller closes it.
    if compact {
        match transport {
            Transport::Rpc(thread) => {
                crate::harness::codex::compact(thread).await.context(Undelivered)?;
                handover.sent();
                return Ok((given, Delivered::Runs));
            }
            Transport::Pi(client) => {
                crate::harness::pi::compact(client).await.context(Undelivered)?;
                handover.sent();
                return Ok((given, Delivered::Handled));
            }
            Transport::Fx(session) => {
                let before = crate::bots::compact::occupancy(session_id).await;
                crate::harness::fx::compact(session, before).await.context(Undelivered)?;
                handover.sent();
                return Ok((given, Delivered::Runs));
            }
            _ => {}
        }
    }
    // Codex takes a prompt as a request that opens a turn, so the write is the
    // send rather than a line the child picks up on its own schedule. Its
    // input was built above, images included, where a failure could still be
    // a no-op.
    if let Some((thread, input)) = codex {
        crate::harness::codex::start_turn(thread, input).await.context(Undelivered)?;
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    // pi takes a prompt as a command whose answer says it was accepted, so the
    // write is the send rather than a line the child picks up on its own
    // schedule.
    if let Transport::Pi(client) = transport {
        let accepted = crate::harness::pi::send_prompt(session_id, client, &given, delivery, &prepared.images)
            .await
            .context(Undelivered)?;
        let runs = match accepted {
            crate::harness::pi::Accepted::Now { runs } => runs,
            crate::harness::pi::Accepted::Held(runs) => {
                let held = HeldPrompt { runs, client: client.clone(), handover };
                return Ok((given, Delivered::Held(held)));
            }
        };
        handover.sent();
        return Ok((given, if runs { Delivered::Runs } else { Delivered::Handled }));
    }
    // grok takes a prompt into the running turn through a method of its own;
    // a second `session/prompt` would take over the id the turn settles on.
    if let (Transport::Grok(session), crate::harness::pi::Delivery::Steer) = (transport, delivery) {
        crate::harness::grok::interject(session, &given, &prepared.images)
            .await
            .context(Undelivered)?;
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    // agy takes a second `session/prompt` into the running turn.
    if let (Transport::Antigravity(session), crate::harness::pi::Delivery::Steer) = (transport, delivery) {
        crate::harness::antigravity::steer(session, &given, &prepared.images)
            .await
            .context(Undelivered)?;
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    // OpenCode 2 takes a prompt into the running turn through
    // `_session/steering`. Where that turn ended under the caller's check, the
    // prompt opens the next one instead.
    if let (Transport::OpenCode(session), crate::harness::pi::Delivery::Steer) = (transport, delivery) {
        let injected = crate::harness::opencode::steer(session, &given, &prepared.images)
            .await
            .context(Undelivered)?;
        if !injected {
            crate::harness::opencode::start_turn(session, &given, &prepared.images)
                .await
                .context(Undelivered)?;
        }
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    // An added agent's `_session/steering`, OpenCode 2's shape.
    if let (Transport::Acp(session), crate::harness::pi::Delivery::Steer) = (transport, delivery) {
        let injected = crate::harness::acp_agent::driver::steer(session, &given, &prepared.images)
            .await
            .context(Undelivered)?;
        if !injected {
            crate::harness::acp_agent::driver::start_turn(session, &given, &prepared.images)
                .await
                .context(Undelivered)?;
        }
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    // fx and grok take a prompt as a request that blocks for the turn, so the
    // write is the send and the reader settles the answer.
    if let Some(sent) = transport.open_turn(&given, &prepared.images).await {
        sent.context(Undelivered)?;
        handover.sent();
        return Ok((given, Delivered::Runs));
    }
    let stdin = transport.lines().context(Undelivered)?;

    // A bare string is the whole content when nothing is attached — the
    // shape every fixture captures, kept rather than always sending the
    // one-element block array it is sugar for.
    let content = if prepared.images.is_empty() {
        json!(given)
    } else {
        let mut blocks = Vec::new();
        if !given.is_empty() {
            blocks.push(json!({"type": "text", "text": given}));
        }
        for image in &prepared.images {
            blocks.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": image.mime_type,
                    "data": image.data,
                },
            }));
        }
        json!(blocks)
    };

    let line = json!({"type":"user","message":{"role":"user","content": content}});
    write_line(stdin, &line).await.context(Undelivered)?;
    handover.sent();
    Ok((given, Delivered::Runs))
}

/// The handles a read loop needs once its harness has stopped being relevant.
///
/// Bundled rather than passed loose because [`ingest`] takes eight of them and
/// every harness's reader holds the same set.
pub struct Ingest<'a> {
    pub session_id: &'a str,
    /// Stamped on prompts flushed from the queue, which this mints itself.
    pub harness: Harness,
    /// The session's own tree, for the turn-end snapshot. Differs from the
    /// spawn directory on a worktree creation.
    pub session_cwd: &'a str,
    pub status: &'a Arc<Mutex<StatusTracker>>,
    pub queued: &'a QueuedMessages,
    pub flush_seq: &'a Arc<AtomicU64>,
    pub flush_transport: &'a Transport,
}

/// Everything that happens to a mapped event, from the snapshot on a closing
/// turn to the queued flush at a boundary.
///
/// Lives here rather than in a harness because none of it is one harness's
/// business: which payloads are persisted, when the tree is snapshotted, where
/// a tool result's images are archived, and what counts as a boundary are all
/// properties of Dray's own event model. With a copy per harness they would
/// drift, and the drift would be silent — a second harness whose deltas were
/// persisted looks exactly like one whose logs are simply larger.
pub async fn ingest(ctx: &Ingest<'_>, agent_event: AgentEvent, app: &Sink) {
    ingest_event(ctx, agent_event, app, true).await
}

/// [`ingest`], with `tracked` false for an event whose status change the
/// caller already made under its own lock — Stop's close, which has to check
/// and close the turn in one step.
/// Each session's last main-thread reply this turn. Only Claude Code fills
/// `TurnCompleted.final_text`; Codex, fx, grok and pi say their answer in
/// `AssistantText` alone, so a report reading the closing event found nothing.
static LAST_REPLY: std::sync::LazyLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// Sessions something was posted into this turn, a merge card being the one
/// kind: drawn with no reply beside it, so the turn is not a silent one.
static POSTED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// The emoji each bot reacted with this turn. A reply saying only that emoji
/// says it twice, whatever led the agent to write it, so it is dropped.
static REACTED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// Bot chats whose turn a silent tool (`react`, `no_reply_needed`) closed,
/// with the ids of those calls not refused: one batch can hold both, and a
/// refused `react` beside a `no_reply_needed` leaves the turn closed. Anything the agent writes after it is filler: a CLI
/// that ignores `claude/endTurn`, or a batch holding an errored result, gives
/// the model one more call, and it narrated the close ("(Turn ended without a
/// reply.)"). Closed on the call itself, not on Dray's answer to it: the CLI
/// runs the tool while the response is still streaming, and a stray token the
/// model wrote after the call ("ↀ") could reach the pipe before the call did.
static CLOSED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, std::collections::HashSet<String>>>> =
    std::sync::LazyLock::new(Default::default);

/// Each bot session's streaming reply while it could still be only a silent
/// tool's name written out as text (#2311): its opening event and its text so
/// far. Kept back, or the name flashes as a bubble before it is dropped.
static HELD_NAMES: std::sync::LazyLock<std::sync::Mutex<HashMap<String, (AgentEvent, String)>>> =
    std::sync::LazyLock::new(Default::default);

/// A main-thread reply as streamed so far.
#[derive(Clone)]
struct OpenReply {
    harness: Harness,
    block: crate::events::BlockRef,
    text: String,
}

/// Each session's reply still streaming. On screen, and in no log until it
/// commits, so [`keep_open_replies`] writes it when the server stops.
static OPEN_REPLIES: std::sync::LazyLock<std::sync::Mutex<HashMap<String, OpenReply>>> =
    std::sync::LazyLock::new(Default::default);

/// Follows a main-thread event into [`OPEN_REPLIES`].
fn note_open_reply(event: &AgentEvent) {
    use crate::events::{BlockType, DeltaEvent};
    let mut open = OPEN_REPLIES.lock().unwrap();
    match &event.payload {
        AgentEventPayload::Delta(DeltaEvent::BlockStart { block, block_type: BlockType::Text }) => {
            let reply = OpenReply { harness: event.harness, block: block.clone(), text: String::new() };
            open.insert(event.session_id.clone(), reply);
        }
        AgentEventPayload::Delta(DeltaEvent::TextDelta { block, text }) => {
            if let Some(reply) = open.get_mut(&event.session_id).filter(|r| r.block == *block) {
                reply.text.push_str(text);
            }
        }
        AgentEventPayload::AssistantText { .. } | AgentEventPayload::TurnCompleted { .. } => {
            open.remove(&event.session_id);
        }
        _ => {}
    }
}

/// What a stream event does to a reply held as a possible tool name.
enum HeldName {
    /// Kept back, or part of one that was: nothing to send.
    Kept,
    /// The reply says more than a name. This opening goes out first, then the
    /// event itself, now carrying all the text held.
    Opens(Box<AgentEvent>),
    /// Not a held block's.
    Passes,
}

/// Holds a bot's reply back while it streams as a possible tool name. The
/// committed text still draws whatever was held to the end, unless it is one.
fn hold_name(event: &mut AgentEvent) -> HeldName {
    use crate::events::{BlockType, DeltaEvent};
    use crate::harness::claude_code::no_reply::may_name;
    let session_id = event.session_id.clone();
    let AgentEventPayload::Delta(delta) = &mut event.payload else { return HeldName::Passes };
    let mut held = HELD_NAMES.lock().unwrap();
    if matches!(delta, DeltaEvent::BlockStart { block_type: BlockType::Text, .. }) {
        held.insert(session_id, (event.clone(), String::new()));
        return HeldName::Kept;
    }
    let same = |block: &crate::events::BlockRef| {
        held.get(&session_id).is_some_and(|(opening, _)| {
            matches!(&opening.payload, AgentEventPayload::Delta(DeltaEvent::BlockStart { block: b, .. }) if b == block)
        })
    };
    match delta {
        DeltaEvent::TextDelta { block, text } if same(block) => {
            let so_far = &mut held.get_mut(&session_id).expect("matched above").1;
            so_far.push_str(text);
            if may_name(so_far) {
                return HeldName::Kept;
            }
            let (opening, so_far) = held.remove(&session_id).expect("matched above");
            *text = so_far;
            HeldName::Opens(Box::new(opening))
        }
        DeltaEvent::BlockStop { block } if same(block) => {
            held.remove(&session_id);
            HeldName::Kept
        }
        _ => HeldName::Passes,
    }
}

/// Whether `payload` could be a bot writing a silent tool's name as its reply,
/// so whose session it is matters. Everything else skips the look-up.
fn could_name(payload: &AgentEventPayload) -> bool {
    use crate::events::{BlockType, DeltaEvent};
    use crate::harness::claude_code::no_reply::names_only;
    match payload {
        AgentEventPayload::Delta(DeltaEvent::BlockStart { block_type: BlockType::Text, .. }) => true,
        AgentEventPayload::AssistantText { text, .. } => names_only(text),
        AgentEventPayload::TurnCompleted { final_text: Some(text), .. } => names_only(text),
        _ => false,
    }
}

/// Drops a bot's reply that is only a silent tool's name, as if it had made the
/// call: no text event, and no `final_text` for the turn's close to report.
fn drops_name(payload: &mut AgentEventPayload) -> bool {
    use crate::harness::claude_code::no_reply::names_only;
    match payload {
        AgentEventPayload::AssistantText { text, .. } => names_only(text),
        AgentEventPayload::TurnCompleted { final_text, .. } => {
            final_text.take_if(|t| names_only(t));
            false
        }
        _ => false,
    }
}

/// Drops what `session_id`'s turn noted for its close, for a turn that closes
/// without a `TurnCompleted` reaching `ingest_event`: kept, it would count
/// against the next turn.
fn forget_turn(session_id: &str) {
    LAST_REPLY.lock().unwrap().remove(session_id);
    POSTED.lock().unwrap().remove(session_id);
    REACTED.lock().unwrap().remove(session_id);
    CLOSED.lock().unwrap().remove(session_id);
    HELD_NAMES.lock().unwrap().remove(session_id);
    // A server stopping settles its children too, and still has this to write.
    if !exiting() {
        OPEN_REPLIES.lock().unwrap().remove(session_id);
    }
}

/// Records a reaction landing in `session_id`, for [`REACTED`].
fn note_reaction(session_id: &str, payload: &AgentEventPayload) {
    if let AgentEventPayload::Reaction { emoji, by_user: false, .. } = payload {
        REACTED.lock().unwrap().insert(session_id.to_string(), emoji.clone());
    }
}

/// Whether a main-thread event in `session_id` must be dropped: text after a
/// silent tool closed the turn, its stream included so no preview flashes, or
/// a reply only repeating this turn's reaction. A turn's close forgets both,
/// and takes what they dropped out of its `final_text` so the turn still counts
/// as silent.
fn drops_echo(session_id: &str, payload: &mut AgentEventPayload) -> bool {
    use crate::{bots::react::echoes, harness::claude_code::no_reply};
    note_reaction(session_id, payload);
    // A new turn opens on its own `init`, so a mark a dead child left behind
    // — replaced before its cleanup ran `forget_turn` — never reaches it.
    if matches!(payload, AgentEventPayload::TurnStarted(_)) {
        CLOSED.lock().unwrap().remove(session_id);
    }
    let closed = CLOSED.lock().unwrap().contains_key(session_id);
    let mut reacted = REACTED.lock().unwrap();
    match payload {
        AgentEventPayload::ToolCallStarted { call_id, name, .. } if no_reply::is_silent(name) => {
            CLOSED.lock().unwrap().entry(session_id.to_string()).or_default().insert(call_id.clone());
            false
        }
        // A refused `react` carries no `endTurn`, and the bot must answer it.
        AgentEventPayload::ToolCallCompleted { call_id, result } if result.is_error => {
            let mut closed = CLOSED.lock().unwrap();
            if let Some(calls) = closed.get_mut(session_id) {
                calls.remove(call_id.as_str());
                if calls.is_empty() {
                    closed.remove(session_id);
                }
            }
            false
        }
        AgentEventPayload::Delta(_) => closed,
        AgentEventPayload::AssistantText { text, .. } => {
            closed || reacted.get(session_id).is_some_and(|e| echoes(text, e))
        }
        AgentEventPayload::TurnCompleted { final_text, .. } => {
            let emoji = reacted.remove(session_id);
            let echoed = matches!((&emoji, final_text.as_deref()), (Some(e), Some(t)) if echoes(t, e));
            if CLOSED.lock().unwrap().remove(session_id).is_some() || echoed {
                *final_text = None;
            }
            false
        }
        _ => false,
    }
}

/// Sends `text` to the session that started `session_id`, where it is a bot's.
/// Counted as a send before the turn it closes is seen to end, or a restart
/// waiting on that turn exits with the report unsent.
async fn report(session_id: &str, text: String, app: &Sink) {
    let report = crate::orchestration::report_to_parent(session_id.to_string(), text, app.clone());
    let counted = Sending::enter_unless_exiting().await;
    tokio::spawn(async move {
        let _counted = counted;
        if let Err(e) = report.await {
            eprintln!("[bot report err] {e:#}");
        }
    });
}

/// Passes `text` back to whoever asked `session_id` something, counted as
/// [`report`] is.
async fn pass_back(session_id: &str, asks: Vec<crate::bots::talk::Ask>, text: String, app: &Sink) {
    if asks.is_empty() {
        return;
    }
    let pass = crate::bots::talk::pass_back(session_id.to_string(), asks, text, app.clone());
    let counted = Sending::enter_unless_exiting().await;
    tokio::spawn(async move {
        let _counted = counted;
        if let Err(e) = pass.await {
            eprintln!("[bot answer err] {e:#}");
        }
    });
}

/// Answers the asks a turn ended without reading with that turn's words, where
/// no other turn opens to read them: nothing else ever would.
async fn answer_passed(session_id: &str, status: Arc<Mutex<StatusTracker>>, text: String, app: &Sink) {
    let counted = Sending::enter_unless_exiting().await;
    let (session_id, app) = (session_id.to_string(), app.clone());
    tokio::spawn(async move {
        let _counted = counted;
        tokio::time::sleep(crate::bots::talk::NEXT_TURN).await;
        // Its own end answers them, or comes back here.
        if status.lock().await.turn_in_flight() {
            return;
        }
        pass_back(&session_id, crate::bots::talk::take_passed(&session_id), text, &app).await;
    });
}

/// Logs what a bot's turn learned and asks for a review where one is owed
/// (#973). Logged here rather than through `post_event`, whose slot lock a
/// send can hold while it waits on this read loop.
async fn after_bot_turn(ctx: &Ingest<'_>, turn: crate::bots::learn::Turn, app: &Sink) {
    if let Some(payload) = turn.learned() {
        let seq = ctx.flush_seq.fetch_add(1, Relaxed);
        let event = AgentEvent::mint(ctx.session_id.to_string(), ctx.harness, seq, None, None, payload);
        if let Err(err) = log_and_emit(ctx.session_id, &event, app).await {
            eprintln!("[learned write err] {err}");
        }
    }
    if let Some(prompt) = turn.review(ctx.session_id) {
        // Spawned: the send lands in this same session, whose read loop this is.
        let review = crate::orchestration::send_review(ctx.session_id.to_string(), prompt, app.clone());
        tokio::spawn(async move {
            if let Err(e) = review.await {
                eprintln!("[bot review err] {e:#}");
            }
        });
    }
}

/// What a child's closing turn says to the bot: its last words, or what became
/// of a turn that ended without any, so the bot is never left waiting on one.
fn report_text(status: TurnStatus, stop_reason: Option<&str>, final_text: Option<&str>) -> String {
    match final_text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => text.to_string(),
        None if status == TurnStatus::Error => {
            format!("(the turn failed: {})", stop_reason.unwrap_or("no reason given"))
        }
        None => "(the turn ended without a message)".to_string(),
    }
}

/// Whether an event is written to the session's log.
///
/// What is not is live-view only. Deltas are superseded by the
/// committed event; a usage update is a running counter whose final
/// value lands on `turn_completed` — and `thinking_tokens` alone fires
/// dozens of times per turn, which would be most of a session's log.
///
/// A permission request is left out for a different reason: it is a question,
/// and it can only be answered by the child that asked. That child does
/// not survive a restart, so a persisted request would come back as a
/// card whose buttons cannot work. Dropping it is what makes the stale
/// card impossible rather than merely unlikely. Nothing is lost — the
/// tool call it belongs to is persisted and shows the outcome either way,
/// and a live card survives re-selection because the frontend keeps a
/// loaded session in memory rather than re-reading it.
///
/// Questions are dropped on the same reasoning, and the "nothing is lost"
/// half holds harder there: the `AskUserQuestion` result the harness
/// writes carries both the questions and the answers, so the transcript
/// keeps the whole exchange without this line. What outlives the card is
/// the open question filed by `note_event` (#1937).
fn logged(payload: &AgentEventPayload) -> bool {
    !matches!(
        payload,
        AgentEventPayload::Delta(_)
            | AgentEventPayload::UsageUpdate(_)
            // Transient by the same rule: it says a request is in flight,
            // and no request survives the process that made it. Persisting
            // it would also be most of a busy session's log — it fires once
            // per turn *and* once per tool result, 89 times in one capture.
            | AgentEventPayload::ModelRequestStarted
            // A prompt to re-read git and GitHub, true only of the moment.
            | AgentEventPayload::RepoChanged { .. }
            | AgentEventPayload::PermissionRequested { .. }
            | AgentEventPayload::QuestionsAsked { .. }
            // The decision retiring a withdrawn card. Dropped for the same
            // reason as the request it retires, and to keep one rule: the
            // decision `Session::respond_permission` mints is emitted and
            // never written, so persisting this one would make "was it
            // answered" true of cancels and false of real answers.
            | AgentEventPayload::PermissionDecided { .. }
    )
}

/// Writes an event Dray minted to the session's log, then sends it out. In that
/// order for [`ingest_event`]'s reason: a client connecting between the two
/// would take it from neither. One the disk refuses is still sent.
async fn log_and_emit(session_id: &str, event: &AgentEvent, app: &Sink) -> Result<()> {
    let logged = append_session_event(session_id, event.clone()).await;
    app.emit("agent_event", event)?;
    logged
}

/// [`log_and_emit`] for what nobody can send again: a line the disk refuses is
/// written once there is room.
async fn hold_and_emit(session_id: &str, event: &AgentEvent, app: &Sink) -> Result<()> {
    let logged = append_or_hold(session_id, event.clone()).await;
    app.emit("agent_event", event)?;
    logged
}

async fn ingest_event(ctx: &Ingest<'_>, mut agent_event: AgentEvent, app: &Sink, tracked: bool) {
    crate::idle::touch(crate::idle::Kind::Agent);
    // Never logged or drawn: the `block_stop` behind it retires its preview.
    if agent_event.subagent.is_none() && drops_echo(ctx.session_id, &mut agent_event.payload) {
        return;
    }
    if agent_event.subagent.is_none() {
        let of_bot = could_name(&agent_event.payload) && crate::bots::bot_at(ctx.session_cwd).await.is_some();
        if of_bot && drops_name(&mut agent_event.payload) {
            return;
        }
        let opens = matches!(agent_event.payload, AgentEventPayload::Delta(crate::events::DeltaEvent::BlockStart { .. }));
        if of_bot || !opens {
            match hold_name(&mut agent_event) {
                HeldName::Kept => return,
                HeldName::Opens(opening) => {
                    note_open_reply(&opening);
                    app.emit("agent_event", &*opening).ok();
                }
                HeldName::Passes => {}
            }
        }
    }
    if agent_event.subagent.is_none() {
        if let AgentEventPayload::TurnCompleted { status, stop_reason, auth_failed, final_text, .. } = &agent_event.payload {
            let failed = *status == crate::events::TurnStatus::Error;
            if !failed {
                crate::analytics::turn_completed(ctx.session_id, ctx.harness);
            }
            if let Some(reason) =
                crate::analytics::turn_failure(failed, stop_reason.as_deref(), *auth_failed, final_text.as_deref())
            {
                report_turn_failure(ctx.session_id, ctx.harness, ctx.status, reason);
            }
        }
    }

    // Filled here rather than in the mapper because only the session layer
    // knows the cwd. Freezing the tree id onto the closing event is what
    // stops an idle session's diff from absorbing everything that later
    // touches the same checkout. ~20ms once per turn; a background
    // subagent's writes land after this, but its report-back turn closes
    // with its own, fresher snapshot.
    if let AgentEventPayload::TurnCompleted { ref mut head, .. } = agent_event.payload {
        *head = crate::git::snapshot_tree(ctx.session_cwd).await;
    }

    // Here for the same reason: only the session layer knows which session's
    // directory the bytes belong in. Before the emit below, so the live
    // transcript and the replayed one load the same file.
    if let AgentEventPayload::ToolCallCompleted { ref mut result, .. } = agent_event.payload {
        crate::attachments::archive_result_images(ctx.session_id, &mut result.images).await;
    }
    crate::secrets::mask(&mut agent_event);

    // Read before the event is moved into the log below. These three are
    // the turn's boundaries in the sense that matters here: each is a point
    // where handing the CLI a held prompt costs nothing. A tool starting or
    // finishing means the next tool result — where the CLI injects a
    // buffered prompt — is still ahead, and a turn ending means there is no
    // result left to absorb one, so the prompt opens the next turn instead.
    //
    // A subagent's call counts here and deliberately does not in
    // `note_tool_call` below, because the two ask different questions.
    // That one asks whether a main-thread result is close enough ahead to
    // write straight through; this asks only whether handing over now is
    // safe, and it is at any point inside a turn — a prompt written early
    // waits in the CLI's own buffer for the same main-thread result it
    // would have waited here for.
    let at_boundary = match agent_event.payload {
        AgentEventPayload::TurnCompleted { .. } => true,
        // A tool boundary is a place to hand over only where the child has a
        // buffer to absorb the prompt into; fx's next prompt is its next turn.
        AgentEventPayload::ToolCallStarted { .. } | AgentEventPayload::ToolCallCompleted { .. } => {
            !ctx.flush_transport.one_prompt_per_turn()
        }
        _ => false,
    };

    // Ahead of the emit: a client connecting between the two takes the event
    // from neither its socket nor its read of the log, and a turn's end can run
    // git below for seconds.
    if logged(&agent_event.payload) {
        let mut line = agent_event.clone();
        // The data: URL a failed archive leaves behind must not reach the
        // log: it is the whole image as base64, in a log read whole
        // on every open — the exact cost archiving exists to avoid. Stripped
        // here rather than in the archiver because the emit below must keep it:
        // the live transcript draws the picture either way, and only a reload
        // pays for the failure by showing the row without it.
        if let AgentEventPayload::ToolCallCompleted { ref mut result, .. } = line.payload {
            for image in &mut result.images {
                image.url = None;
            }
        }
        if let Err(err) = append_or_hold(ctx.session_id, line).await {
            eprintln!("[write err] {err}");
        }
    }

    if agent_event.subagent.is_none() {
        note_open_reply(&agent_event);
    }
    if let Err(err) = app.emit("agent_event", &agent_event) {
        eprintln!("[emit err] {err}");
    }

    // A bot's child reports every turn it closes. Spawned: the send lands in
    // the parent's session, which must not hold this one's read loop up.
    let mut silent_bot_turn = false;
    let mut bot_turn = None;
    let mut ask_name: Option<String> = None;
    if agent_event.subagent.is_none() {
        crate::task_pr::note_tool(ctx.session_id, &agent_event.payload);
        match &agent_event.payload {
            AgentEventPayload::AssistantText { text, .. } if crate::events::has_text(text) => {
                LAST_REPLY.lock().unwrap().insert(ctx.session_id.to_string(), text.clone());
            }
            AgentEventPayload::TurnCompleted { status, stop_reason, final_text, .. } => {
                let (id, sink) = (ctx.session_id.to_string(), app.clone());
                tokio::spawn(async move { crate::task_pr::learn(&id, &sink).await });
                let last = LAST_REPLY.lock().unwrap().remove(ctx.session_id);
                let said = final_text.as_deref().filter(|t| crate::events::has_text(t)).or(last.as_deref());
                // A bot answering a report that needs nothing from the reader
                // says nothing, and its chat draws nothing; a "Done" for it
                // would point the reader at an empty turn.
                let posted = POSTED.lock().unwrap().remove(ctx.session_id);
                let notes = crate::bots::learn::take_notes(ctx.session_id);
                if notes.auditing() && *status == TurnStatus::Success {
                    let cwd = ctx.session_cwd.to_string();
                    tokio::spawn(async move { crate::bots::audit::settle(&cwd).await });
                }
                // A review's words are hidden like its prompt, so it is silent
                // whatever the bot said; its "Learned" rows wait unannounced.
                silent_bot_turn = (said.is_none() || notes.reviewing())
                    && !posted
                    && *status == TurnStatus::Success
                    && crate::bots::bot_at(ctx.session_cwd).await.is_some();
                // A run waiting on its bot's answer has already said what it
                // needs in its question, so this turn's end reports nothing.
                let waiting =
                    crate::routines::turn_ended(ctx.session_id, said, *status == TurnStatus::Success, app).await;
                // A routine's run that found nothing new ends silent, and the
                // bot is not woken to read that (#972).
                let quiet_run = crate::routines::found_nothing(said)
                    && *status == TurnStatus::Success
                    && crate::routines::is_run(ctx.session_id).await;
                if !quiet_run && !waiting {
                    report(ctx.session_id, report_text(*status, stop_reason.as_deref(), said), app).await;
                }
                if !quiet_run && !waiting && !silent_bot_turn {
                    crate::push::notify(ctx.session_id, &agent_event.payload, said);
                }
                let asks = crate::bots::talk::take_asks(ctx.session_id);
                let text = report_text(*status, stop_reason.as_deref(), said);
                pass_back(ctx.session_id, asks, text.clone(), app).await;
                if crate::bots::talk::asked(ctx.session_id) {
                    answer_passed(ctx.session_id, ctx.status.clone(), text, app).await;
                }
                ask_name = crate::bots::take_name_ask(ctx.session_id).filter(|_| *status == TurnStatus::Success);
                // Awaited, not spawned: the queued flush below would start the
                // next turn, which could overwrite this one's notes unsaved.
                bot_turn = crate::bots::commit_turn(ctx.session_cwd, ctx.session_id, notes, app).await;
            }
            AgentEventPayload::PermissionRequested { .. } | AgentEventPayload::QuestionsAsked { .. } => {
                crate::push::notify(ctx.session_id, &agent_event.payload, None);
            }
            _ => {}
        }
    }

    // The CLI moved the session to another model for good. Recorded, or the
    // next send restates the model it left and the CLI goes back to it.
    if let AgentEventPayload::Notice { model: Some(model), .. } = &agent_event.payload {
        match crate::store::set_session_model(ctx.session_id, model.clone()).await {
            Ok(Some(item)) => {
                app.emit(crate::orchestration::SESSION_CHANGED, &item).ok();
            }
            Ok(None) => {}
            Err(e) => eprintln!("[model fallback write err] {e:#}"),
        }
    }

    // One lock for both. The tool count is fed here rather than from inside
    // `on_event` because the subagent test needs the envelope: a subagent's
    // tool call runs on its own thread, and its result is not a point where
    // the CLI injects a queued prompt.
    //
    // fx reserves its next turn here, atomically with the completion, and the
    // queue is inspected **under the status lock** — the crux. fx has a single
    // prompt id and no injection point, so a turn ending with a prompt queued
    // must hand straight to it, and between this completion and the flush below
    // sits an await (publish). A send racing that gap would read no
    // turn in flight and start a second fx prompt over the one id.
    //
    // A send decides queue-vs-deliver in `queue_if_in_flight`, which takes
    // this same status lock across its `turn_in_flight` read *and* its enqueue.
    // So this section and that one cannot interleave: whichever holds the lock
    // runs whole. Either the send queues first and this sees the message and
    // reserves, or this completes first and the send reads the completed turn
    // and delivers directly instead of queueing. Inspecting the queue outside
    // this lock is what reopened the race — a send could enqueue in the gap
    // between the inspection and this taking the lock.
    //
    // Order is status→queued, matching every other holder of both, so no
    // deadlock: nothing holds `queued` while awaiting `status`.
    let (next_status, reserved, limit_reset) = if !tracked {
        (None, false, None)
    } else {
        let mut tracker = ctx.status.lock().await;
        let before = tracker.status();
        if agent_event.subagent.is_none() {
            tracker.note_tool_call(&agent_event.payload);
        }
        tracker.on_event(&agent_event.payload);
        if silent_bot_turn {
            tracker.mark_read(true);
        }
        let limit_reset = matches!(agent_event.payload, AgentEventPayload::TurnCompleted { .. })
            .then(|| tracker.take_limit_reset())
            .flatten();
        let reserve = ctx.flush_transport.one_prompt_per_turn()
            && matches!(agent_event.payload, AgentEventPayload::TurnCompleted { .. })
            && !ctx.queued.lock().await.is_empty();
        if reserve {
            tracker.on_send();
        }
        let after = tracker.status();
        ((after != before).then_some(after), reserve, limit_reset)
    };
    if let Some(next) = next_status {
        publish_status(ctx.session_id, next, app).await;
    }
    if let Some(at) = limit_reset {
        crate::auto_continue::schedule(ctx.session_id, &at, app).await;
    }

    crate::questions::note_event(ctx.session_id, &agent_event, app);
    if !logged(&agent_event.payload) {
        return;
    }

    // A new bot's greeting, then Dray's question for the user's name as a
    // message of its own (#1076), ahead of anything the turn learned.
    if let Some(text) = ask_name {
        let payload = AgentEventPayload::AssistantText { block: None, text };
        let seq = ctx.flush_seq.fetch_add(1, Relaxed);
        let event = AgentEvent::mint(ctx.session_id.to_string(), ctx.harness, seq, None, None, payload);
        if let Err(err) = log_and_emit(ctx.session_id, &event, app).await {
            eprintln!("[name ask write err] {err}");
        }
    }

    // After the turn's close in the log, so its "Learned" rows draw under the
    // turn that made them, and ahead of any queued prompt.
    if let Some(turn) = bot_turn {
        after_bot_turn(ctx, turn, app).await;
    }

    // After the boundary event is logged, so the prompt that follows it
    // lands behind it in the file as well as by `seq`. Cheap when the queue
    // is empty, which is nearly always.
    if !at_boundary {
        return;
    }

    // A one-prompt-per-turn transport hands over only a turn reserved above.
    // With nothing reserved there is nothing to hand over, and a flush run
    // anyway would release a turn a direct send may already have started —
    // publishing `Completed` over a running prompt.
    if ctx.flush_transport.one_prompt_per_turn() && !reserved {
        return;
    }

    // On a request/response transport the flush must not run on the read loop.
    //
    // Delivering a prompt there means `turn/start`, which waits for a response
    // that only the read loop can deliver — so awaiting it here is the reader
    // waiting on itself, and the session stops dead. Reachable, not theoretical:
    // type while Codex is working and the next tool boundary hangs the session.
    //
    // Spawned rather than made fire-and-forget so the send still reports its own
    // failure. Ordering is unaffected — the queue was drained under one lock, and
    // `flush_queued` already logs rather than propagates.
    // fx for the same reason: its deferred settings are requests too, applied
    // at the flush before the queued prompt opens.
    if matches!(ctx.flush_transport, Transport::Rpc(_) | Transport::Fx(_)) {
        let session_id = ctx.session_id.to_string();
        let harness = ctx.harness;
        let queued = ctx.queued.clone();
        let seq = ctx.flush_seq.clone();
        let transport = ctx.flush_transport.clone();
        let status = ctx.status.clone();
        let app = app.clone();

        tokio::spawn(async move {
            flush_queued(
                &session_id, harness, &queued, &seq, &transport, &status, &app,
            )
            .await;
        });
        return;
    }

    flush_queued(
        ctx.session_id,
        ctx.harness,
        ctx.queued,
        ctx.flush_seq,
        ctx.flush_transport,
        ctx.status,
        app,
    )
    .await;
}

/// Puts a running child on the composer's settings, where its harness takes
/// them without a respawn. Shared by the idle send, a prompt arriving for a
/// turn that ends under it, and a mid-turn send on a harness verified to take
/// live controls while a model call is open.
#[allow(clippy::too_many_arguments)]
async fn apply_live_controls(
    s: &mut Session,
    session_id: &str,
    model: &ModelId,
    model_spec: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    app: &Sink,
) -> Result<()> {
    // The other side of `send_msg`'s respawn rule, read off the same table so
    // the two cannot disagree: a pick neither respawns for nor applies would
    // be recorded in the index and never reach the child.
    let caps = s.harness.caps();
    // fx carries the old model's level across a switch and lists it among the
    // new one's, so the ladder it teaches leaves that level out until fx is
    // seen taking it. Re-sent, fx either takes it, which teaches the ladder, or
    // refuses it, which is reported. Left alone, the next send judged the
    // level unsupported and dropped it from the index (#1492).
    let reapply_effort = matches!(s.stdin, Transport::Fx(_)) && s.model != *model && model_spec.is_some();

    if caps.applies_model_in_place && s.model != *model {
        // Claude Code names a default, so the spec is there by
        // construction. fx does not — a pick falling to "let fx
        // decide" has nothing to switch to, and the session stays on
        // whatever it is running, which is what the unset pick means.
        match model_spec {
            Some(spec) => {
                if let Err(err) = s.set_model(spec, app).await {
                    // The send still fails — the reader asked for a
                    // model they are not getting, and their prompt is
                    // better kept in the composer than run on another
                    // one. What must not survive it is `send_msg`'s
                    // optimistic index touch: fx moves the provider ahead of
                    // a cross-provider model, so a refusal can leave the child
                    // on a model neither side picked. `set_model` has already
                    // adopted what fx answered, and every field written back
                    // is the session's own, since this returns before the
                    // effort, stance and fast arms run.
                    record_picks(
                        session_id,
                        s.model.clone(),
                        s.effort,
                        s.permission_mode,
                        s.fast,
                        app,
                    )
                    .await?;
                    return Err(err);
                }
            }
            None if model.is_unset() => {}
            None => bail!("no model to switch the session to"),
        }
    }
    if caps.applies_effort_in_place && (s.effort != effort || (reapply_effort && effort.is_some())) {
        // A declined effort must not take the prompt down with it. fx
        // refuses one on a model that does no reasoning, and losing the
        // message over a level is a far worse answer than running the
        // turn on fx's own default and saying so — which is the whole
        // of DRA-221: the refusal used to reach the reader as a raw
        // `-32602` where it reached them at all, with the index and the
        // picker both left naming a level the session was not on.
        if let Err(err) = s.set_effort(effort, app).await {
            report_session_error(
                session_id,
                s.harness,
                &format!("{err:#}"),
                &s.seq,
                app,
            )
            .await;
            // Written back over the optimistic touch above, so the row
            // and `dray ls` name the effort that is running rather than
            // the one that was asked for. Every other field is still
            // the pick: fast mode is applied below this block, so
            // recording the child's current value here would drop it.
            record_picks(
                session_id,
                model.clone(),
                s.effort,
                permission_mode,
                fast,
                app,
            )
            .await?;
        }
    }
    // A stance the child cannot take is left for the respawn at the next idle
    // send, which `settings_changed` sees only while `s.permission_mode` still
    // names the old one.
    let stance_moved = s.permission_mode != permission_mode || s.stdin.stance_drifted(permission_mode);
    if stance_moved && stance_in_place(s.harness, s.launch_stance, permission_mode) {
        s.set_permission_mode(permission_mode).await?;
    }
    if caps.fast_mode == FastMode::InPlace && s.fast != fast {
        if let Err(err) = s.set_fast(fast).await {
            // fx turns fast mode down on a model with no fast lane, and that is
            // effort's case: run the turn at ordinary speed and say so, rather
            // than lose the prompt over it.
            if s.harness != Harness::Fx {
                return Err(err);
            }
            report_session_error(session_id, s.harness, &format!("{err:#}"), &s.seq, app).await;
            record_picks(session_id, s.model.clone(), s.effort, s.permission_mode, s.fast, app).await?;
        }
    }
    Ok(())
}

/// Records a send's picks on the index and tells every client where they
/// changed: a phone's selector shows the index's model, and without this a
/// pick sent from it fell back to the model the session had left.
async fn record_picks(
    session_id: &str,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    app: &Sink,
) -> Result<()> {
    if let Some(item) = touch_session_index_item(session_id, model, effort, permission_mode, fast).await? {
        app.emit(crate::orchestration::SESSION_CHANGED, &item).ok();
    }
    Ok(())
}

/// Applies an fx session's deferred settings. A refusal is drawn in the
/// transcript rather than failing the flush: the queued prompts are already on
/// screen, and running them on the old setting and saying so beats dropping
/// them. What landed is recorded on the `FxSession` for the next send to
/// catch the `Session` up on, since this runs where the `Session` is not.
async fn apply_deferred(
    fx: &crate::harness::fx::FxSession,
    controls: DeferredControls,
    session_id: &str,
    harness: Harness,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) {
    use crate::harness::fx;

    let mut landed = crate::harness::fx::AppliedControls::default();

    // Model first: a ladder is per model, so a level sent ahead of it would be
    // asked of the model being left.
    if let Some(model) = &controls.model {
        match fx::set_model(fx, model, app).await {
            Ok(()) => landed.model = Some(model.id.clone()),
            Err(err) => {
                // A cross-provider switch can land on neither model, so what
                // fx says it is on is the record, not what was asked.
                landed.model = fx::landed_model(fx);
                report_session_error(session_id, harness, &format!("{err:#}"), seq, app).await;
            }
        }
    }
    if let Some(effort) = controls.effort {
        match fx::set_effort(fx, effort).await {
            Ok(config) => {
                fx::note_effort(fx, &config, effort, app);
                landed.effort = Some(effort);
            }
            Err(err) => {
                report_session_error(session_id, harness, &format!("{err:#}"), seq, app).await;
            }
        }
    }
    match fx::set_mode(fx, controls.mode).await {
        Ok(()) => landed.mode = Some(controls.mode),
        Err(err) => report_session_error(session_id, harness, &format!("{err:#}"), seq, app).await,
    }
    // After the model, which can turn fast mode off or take the option away.
    if let Err(err) = fx::set_fast(fx, controls.fast).await {
        report_session_error(session_id, harness, &format!("{err:#}"), seq, app).await;
    }
    landed.fast = Some(fx.current_fast());

    fx.record_applied(landed);
}

static FLUSHING: std::sync::LazyLock<std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>> =
    std::sync::LazyLock::new(Default::default);

/// A session's flush lock, out of [`FLUSHING`] and back out of it on drop
/// once nobody else waits on it, so the map holds only flushes in progress.
/// Keyed on the id rather than kept on the queue, since six harnesses build
/// their queue and none of them a lock beside it.
struct FlushLock {
    id: String,
    lock: Arc<Mutex<()>>,
}

impl FlushLock {
    fn of(session_id: &str) -> Self {
        let mut map = FLUSHING.lock().unwrap_or_else(|e| e.into_inner());
        let lock = map.entry(session_id.to_string()).or_default().clone();
        FlushLock { id: session_id.to_string(), lock }
    }
}

impl Drop for FlushLock {
    fn drop(&mut self) {
        let mut map = FLUSHING.lock().unwrap_or_else(|e| e.into_inner());
        // The map's and ours: no other flush holds or waits on it.
        if Arc::strong_count(&self.lock) == 2 {
            map.remove(&self.id);
        }
    }
}

/// A session held idle for a settle's flag write, by [`SessionManager::lock_idle`].
/// Fields drop in order, the flush guard ahead of the `FlushLock` that counts
/// its holders.
pub struct Idle {
    _flush: tokio::sync::OwnedMutexGuard<()>,
    _flushing: FlushLock,
    _slot: tokio::sync::OwnedMutexGuard<Option<Session>>,
}

/// Hands every held prompt to the child, oldest first.
///
/// Called from the stdout loop on a tool call starting or finishing, or on the
/// turn ending. Those are the points where writing costs nothing: the CLI
/// buffers a mid-turn prompt and injects it at its *next* tool result, so a
/// prompt written while a tool runs lands on that tool's result rather than
/// waiting for the one after — and a turn that never calls a tool would not
/// have absorbed it at all, so flushing at the end just starts the new turn the
/// CLI would have started anyway.
///
/// Verified against the CLI: nothing is written back to say a prompt was
/// absorbed, so the boundary is the app's only handle on when to let go of one.
///
/// Failures are logged, not propagated — the stdout loop must survive anything,
/// and a prompt that cannot be written is one the user can retype.
pub async fn flush_queued(
    session_id: &str,
    harness: Harness,
    queued: &QueuedMessages,
    seq: &Arc<AtomicU64>,
    transport: &Transport,
    status: &Arc<Mutex<StatusTracker>>,
    app: &Sink,
) {
    // fx drains one prompt per turn and reserves the next in `ingest`, so its
    // release is a two-lock affair the batch model has no answer to. Its own
    // path.
    if transport.one_prompt_per_turn() {
        flush_one_per_turn(session_id, harness, queued, seq, transport, status, app).await;
        return;
    }

    // Every other transport takes the whole batch at a boundary. Drained under
    // one lock so a cancel arriving mid-flush either takes a message back before
    // any of this or finds nothing — never races a half-written batch.
    //
    // Taken and delivered under the session's flush lock: a tool starting
    // flushes from the read loop while a send seeing that tool flushes too,
    // and two batches written at once interleave (P1, P3, P2, #2122). Held
    // through `on_send` too: at a turn's end the turn reads closed until then,
    // and a settle judging it idle in that gap killed the turn this opens.
    //
    // Nothing queued returns before the lock. A direct send holds it while
    // pi answers its prompt through the very reader that flushes here, so
    // waiting would deadlock the two; and nothing can be queued meanwhile,
    // every enqueue taking the session lock that send holds.
    if queued.lock().await.is_empty() {
        return;
    }
    let flushing = FlushLock::of(session_id);
    let _in_order = flushing.lock.lock().await;
    let batch: Vec<QueuedMessage> = std::mem::take(&mut *queued.lock().await);
    if batch.is_empty() {
        return;
    }

    let mut delivered = 0;
    deliver_batch(
        batch, session_id, harness, seq, transport, app, &mut delivered,
    )
    .await;
    // After delivery, so the pending row goes as its bubble lands.
    publish_queue(session_id, queued, app).await;

    // A delivered batch at `turn_completed` opens a turn the CLI has not
    // announced yet, so without this the composer reads idle for the second or
    // so until `init` arrives — offering to send into a session that is already
    // working. Redundant at a tool boundary, where the session is in-progress
    // and `on_send` reports no change.
    //
    // Only where something actually reached the child. A batch that all failed
    // starts no turn, and reporting one would leave the session running forever
    // on a prompt the agent never received.
    if delivered == 0 {
        return;
    }
    if let Some(next) = status.lock().await.on_send() {
        publish_status(session_id, next, app).await;
    }
}

/// The fx flush: the **whole** queue as one turn, and the release symmetric to
/// the reservation `ingest` makes.
///
/// fx takes one prompt per turn — `session/prompt` blocks for the turn and a
/// second one written meanwhile takes over the id the read loop settles on — so
/// draining one message per boundary made a reader's second sentence wait out a
/// whole turn answering their first. Every held message is still its own bubble
/// and its own line in the log; what they share is the turn they open.
///
/// The empty-check and the release of the reservation are done **while holding
/// both status and queued** — the crux, symmetric to `queue_if_in_flight` on
/// the send side. Release the queue lock before marking the turn Completed
/// and a send can enqueue in the gap, leaving a prompt with no turn to flush
/// it. Holding both, a send either lands its message before the take (drained
/// here, or reserved for the next turn) or reads the released Completed after
/// and delivers directly.
///
/// A batch that fails to reach the child starts no turn and so no flush to
/// reach the next, hence the loop: keep taking until something is delivered or
/// the queue is empty under both locks. Locks are dropped across each attempt,
/// so a cancel or a send can move the queue between them — which the next round
/// re-reads.
///
/// Order is status -> queued, as everywhere; nothing holds queued while
/// awaiting status, so no deadlock.
async fn flush_one_per_turn(
    session_id: &str,
    harness: Harness,
    queued: &QueuedMessages,
    seq: &Arc<AtomicU64>,
    transport: &Transport,
    status: &Arc<Mutex<StatusTracker>>,
    app: &Sink,
) {
    loop {
        let (batch, deferred) = {
            let mut tracker = status.lock().await;
            let mut held = queued.lock().await;
            let batch = std::mem::take(&mut *held);
            // Nothing to hand over: the whole queue failed to send, or a cancel
            // emptied it. Give the reserved turn back under both locks, or the
            // session hangs `InProgress` on a prompt no child holds — and a send
            // racing this either queued before the take (so it is in the batch)
            // or reads Completed after and delivers.
            if batch.is_empty() {
                let released = tracker.release_reserved_turn();
                drop(held);
                drop(tracker);
                if let Some(next) = released {
                    publish_status(session_id, next, app).await;
                }
                return;
            }
            // Under the queue lock with the batch: a send defers before it
            // enqueues, so every prompt drained here has its settings here too.
            let deferred = match transport {
                Transport::Fx(fx) => fx.take_deferred(),
                _ => None,
            };
            (batch, deferred)
        };

        // Off the read loop: `ingest` spawns every fx flush.
        if let (Some(controls), Transport::Fx(fx)) = (deferred, transport) {
            apply_deferred(fx, controls, session_id, harness, seq, app).await;
        }

        // Logged outside the locks — attachment prep and the log write both
        // await. Each message mints its own `user_message`, so the transcript
        // draws what the reader typed, separately, in the order they typed it.
        // The text comes back prepared — a non-image attachment is an `@path` on
        // it by now — which is what may be joined.
        let mut texts = Vec::new();
        for message in batch {
            match deliver_prompt(
                session_id,
                harness,
                &message.text,
                &message.attachment_paths,
                &message.issues,
                // No baseline, for `deliver_batch`'s reason.
                None,
                true,
                crate::harness::pi::Delivery::WhenIdle,
                false,
                message.from.clone(),
                message.origin.clone(),
                seq,
                transport,
                app,
            )
            .await
            {
                Ok((text, _)) => texts.push(text),
                Err(err) => {
                    log_if_unlogged(&err, session_id, harness, &message, seq, app).await;
                    let err = undelivered_reason(err);
                    eprintln!("[queued flush err] {err}");
                    report_send_failure(session_id, harness, &err.to_string(), seq, app)
                        .await;
                }
            }
        }
        publish_queue(session_id, queued, app).await;

        // One prompt, blank-line separated, because one is all fx takes. On
        // success the reservation stands as `InProgress` and the turn is this
        // batch's; on failure every message is already on screen and in the log,
        // so the sentence saying why is the only thing still owing.
        let mut handover = HandoverGuard { session_id: session_id.to_string(), text: None, ask: false };
        if !texts.is_empty() {
            handover.text = take_hidden(session_id).await;
        }
        let joined = texts.join("\n\n");
        let given = lead_in_around(handover.text.as_deref(), &joined, joined.starts_with('/'));
        if let (false, Some(sent)) = (texts.is_empty(), transport.open_turn(&given, &[]).await) {
            match sent {
                Ok(()) => {
                    handover.sent();
                    return;
                }
                Err(err) => {
                    eprintln!("[queued flush err] {err}");
                    // Each message armed its ask as it was logged; the turn
                    // that would answer them never opened.
                    crate::bots::talk::take_asks(session_id);
                    report_send_failure(session_id, harness, &err.to_string(), seq, app)
                        .await;
                }
            }
        }

        // Nothing reached the child, so nothing will flush whatever queued
        // behind this. Round again: the reservation is only given back where the
        // queue is empty under both locks.
    }
}

/// Hands one drained batch to the child, oldest first, counting what landed.
async fn deliver_batch(
    batch: Vec<QueuedMessage>,
    session_id: &str,
    harness: Harness,
    seq: &Arc<AtomicU64>,
    transport: &Transport,
    app: &Sink,
    delivered: &mut usize,
) {
    for message in batch {
        // No baseline, and this is the load-bearing half of the queued case:
        // the changes panel pairs the newest baseline with the newest head
        // after it, so a snapshot taken here would cut the running turn's
        // range in two and credit it with only the work that came after this
        // prompt. `None` makes `changeRange` walk past it to the real prompt.
        match deliver_prompt(
            session_id,
            harness,
            &message.text,
            &message.attachment_paths,
            &message.issues,
            None,
            true,
            // A flush runs at a boundary, so there is no turn to steer into.
            crate::harness::pi::Delivery::WhenIdle,
            true,
            message.from.clone(),
            message.origin.clone(),
            seq,
            transport,
            app,
        )
        .await
        {
            Ok(_) => *delivered += 1,
            Err(err) => {
                log_if_unlogged(&err, session_id, harness, &message, seq, app).await;
                let err = undelivered_reason(err);
                eprintln!("[queued flush err] {err}");
                // Drawn, not only logged. The prompt is on screen and in the log
                // by now, so silence here leaves a message sitting above a
                // session that will never answer it, with nothing saying why.
                // It is out of the queue for good: retrying would mean a second
                // copy of an event already persisted.
                report_send_failure(session_id, harness, &err.to_string(), seq, app).await;
            }
        }
    }
}

/// A queued prompt whose delivery failed before it was logged, put in the
/// transcript: the composer let go of it when it was queued.
async fn log_if_unlogged(
    err: &anyhow::Error,
    session_id: &str,
    harness: Harness,
    message: &QueuedMessage,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) {
    if !message.hidden && err.is::<Unlogged>() {
        if let Err(e) = log_unsent(session_id, harness, message, seq, app).await {
            eprintln!("[unsent log err] {e:#}");
        }
    }
}

/// Files a prompt that could not be handed to the child as an error in the
/// transcript, beside the message it belongs to.
///
/// Persisted like the prompt above it, so reopening the session still explains
/// why that message was never answered. Not fatal: the session is intact and
/// the next prompt may well go through — the write is what failed, not the
/// conversation.
async fn report_send_failure(
    session_id: &str,
    harness: Harness,
    message: &str,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) {
    let message = format!("{UNSENT}{message}");
    report_session_error(session_id, harness, &message, seq, app).await;
}

/// Files a sentence about the session itself — not about a turn — as a
/// non-fatal error row, emitted and persisted like any other event.
///
/// For what went wrong *around* the conversation rather than in it: a prompt
/// that never reached the child, a setting the harness declined. Non-fatal
/// because the session is intact either way, and the reader needs the sentence
/// far more than the turn needs to be marked failed.
pub(crate) async fn report_session_error(
    session_id: &str,
    harness: Harness,
    message: &str,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) {
    let agent_event = AgentEvent::mint(
        session_id.to_string(),
        harness,
        seq.fetch_add(1, Relaxed),
        None,
        None,
        AgentEventPayload::Error {
            source: ErrorSource::Process,
            message: message.to_string(),
            fatal: false,
        },
    );

    if let Err(err) = hold_and_emit(session_id, &agent_event, app).await {
        eprintln!("[session error log err] {err}");
    }
}

/// Drops a child that exited on its own from its slot, stranding what was
/// queued behind its dead turn first. The dead child's reader strands it too,
/// but only while the slot still holds that child, so a send getting here
/// first took the queue away with the `Session` and the prompt sat pending
/// forever, never logged (#2134). Both drain one queue under its lock, so a
/// prompt is stranded once whichever comes first.
async fn drop_exited(slot: &mut Option<Session>, app: &Sink) {
    if !slot.as_mut().is_some_and(|s| matches!(s.child.try_wait(), Ok(Some(_)))) {
        return;
    }
    if let Some(dead) = slot.take() {
        strand_queue_on_exit(&dead.id, dead.harness, &dead.queued, &dead.seq, app).await;
        dead.retire(withdraw_all(&dead.pending_permissions), app);
    }
}

/// A read loop calls this when its child's stdout ends, before ingesting the
/// closing turn. Two failures to head off: a turn in flight never gets its
/// answer, so the session would hang `in_progress`; and prompts queued behind
/// it would be handed to the *dead* child by the turn-end boundary flush —
/// `start_turn` there sends into a writer whose child is gone and waits on a
/// response that never comes, hanging the session again. So the queue is
/// drained and reported here, and the caller ingests the closing turn with the
/// queue already empty, which is what stops that flush from firing into a
/// corpse.
///
/// Each stranded prompt gets its own bubble and a failure beside it, so a queued
/// row the composer is showing resolves into the transcript rather than sitting
/// pending forever, and the reader sees the prompt was lost and can resend it.
pub async fn strand_queue_on_exit(
    session_id: &str,
    harness: Harness,
    queued: &QueuedMessages,
    seq: &Arc<AtomicU64>,
    app: &Sink,
) {
    let stranded: Vec<QueuedMessage> = std::mem::take(&mut *queued.lock().await);
    for message in stranded {
        if let Err(err) = strand(session_id, harness, &message, seq, app).await {
            eprintln!("[strand log err] {err}");
        }
    }
    publish_queue(session_id, queued, app).await;
}

/// One prompt no agent took, as its bubble and the sentence saying so.
async fn strand(session_id: &str, harness: Harness, message: &QueuedMessage, seq: &Arc<AtomicU64>, app: &Sink) -> Result<()> {
    log_unsent(session_id, harness, message, seq, app).await?;
    report_send_failure(
        session_id,
        harness,
        "the agent exited before this queued message was sent — send it again to retry",
        seq,
        app,
    )
    .await;
    Ok(())
}

/// The bubble of a queued prompt that never went out, prepared as delivery
/// does, so it carries exactly what would have been sent: images resolved to
/// `ImageRef`, non-image attachments folded into the text as `@path` mentions.
/// A failed prep still surfaces the text rather than losing the prompt.
async fn log_unsent(session_id: &str, harness: Harness, message: &QueuedMessage, seq: &Arc<AtomicU64>, app: &Sink) -> Result<()> {
    let (text, images) =
        match attachments::prepare(session_id, &message.text, &message.attachment_paths, harness).await {
            Ok(prepared) => (
                prepared.text,
                prepared
                    .images
                    .iter()
                    .map(|i| ImageRef {
                        path: Some(i.stored_path.clone()),
                        url: None,
                        mime_type: Some(i.mime_type.clone()),
                    })
                    .collect(),
            ),
            Err(err) => {
                eprintln!("[unsent prepare err] {err:#}");
                (message.text.clone(), Vec::new())
            }
        };
    let bubble = AgentEvent::mint(
        session_id.to_string(),
        harness,
        seq.fetch_add(1, Relaxed),
        None,
        None,
        AgentEventPayload::UserMessage {
            text,
            issues: message.issues.clone(),
            images,
            baseline: None,
            queued: true,
            from: message.from.clone(),
            cwd: None,
            kickoff: false,
            reply_to: message.origin.as_ref().and_then(|o| o.reply.clone()),
        },
    );
    hold_and_emit(session_id, &bubble, app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::claude_code::{mapper::Mapper, no_reply, parser};

    #[test]
    fn a_lead_in_never_hides_a_leading_slash() {
        let hidden = Some("[Since your last turn: x]\n\n");
        assert_eq!(lead_in_around(hidden, "hi", false), "[Since your last turn: x]\n\nhi");
        assert_eq!(lead_in_around(hidden, "/hello", true), "/hello\n\n[Since your last turn: x]");
        assert_eq!(lead_in_around(None, "/hello", true), "/hello");
        // After the words, a hand-over no longer points at them as coming next.
        let replay = Some("[Dray: …]\n\n<conversation>\nx\n</conversation>\n\nThe user's new message:\n\n");
        assert_eq!(lead_in_around(replay, "/fix", true), "/fix\n\n[Dray: …]\n\n<conversation>\nx\n</conversation>");
    }

    #[test]
    fn a_reply_repeating_this_turns_reaction_is_dropped() {
        let session = "echo-test";
        let text = |t: &str| AgentEventPayload::AssistantText { block: None, text: t.into() };
        let close = |t: &str| -> AgentEventPayload {
            serde_json::from_value(serde_json::json!({"type": "turn_completed", "status": "success", "finalText": t}))
                .unwrap()
        };
        let reaction = AgentEventPayload::Reaction { message_id: "m".into(), emoji: "❤️".into(), by_user: false };

        assert!(!drops_echo(session, &mut text("❤️")), "no reaction yet");
        assert!(!drops_echo(session, &mut reaction.clone()));
        assert!(drops_echo(session, &mut text("❤")));
        assert!(!drops_echo(session, &mut text("❤️ anytime")));
        let mut closing = close("❤️");
        assert!(!drops_echo(session, &mut closing));
        assert!(matches!(closing, AgentEventPayload::TurnCompleted { final_text: None, .. }));

        assert!(!drops_echo(session, &mut text("❤️")), "the next turn has not reacted");
        let mut closing = close("❤️");
        drops_echo(session, &mut closing);
        assert!(matches!(closing, AgentEventPayload::TurnCompleted { final_text: Some(_), .. }));
    }

    #[test]
    fn a_tool_name_written_as_the_reply_counts_as_none() {
        let text = |t: &str| drops_name(&mut AgentEventPayload::AssistantText { block: None, text: t.into() });
        assert!(text("mcp__dray__no_reply_needed"));
        assert!(!text("I used mcp__dray__no_reply_needed there."));
        let close = |t: &str| {
            let mut payload: AgentEventPayload = serde_json::from_value(
                serde_json::json!({"type": "turn_completed", "status": "success", "finalText": t}),
            )
            .unwrap();
            assert!(!drops_name(&mut payload), "the turn still closes");
            match payload {
                AgentEventPayload::TurnCompleted { final_text, .. } => final_text,
                _ => unreachable!(),
            }
        };
        assert_eq!(close("`mcp__dray__react`"), None);
        assert_eq!(close("Merged it.").as_deref(), Some("Merged it."));
    }

    #[test]
    fn a_reply_streaming_as_a_tool_name_is_held_until_it_says_more() {
        use crate::events::{BlockRef, BlockType, DeltaEvent};
        let block = |index| BlockRef { message_id: "m".into(), index };
        let event = |delta| {
            AgentEvent::mint("held-name".into(), Harness::ClaudeCode, 0, None, None, AgentEventPayload::Delta(delta))
        };
        let open = |index| event(DeltaEvent::BlockStart { block: block(index), block_type: BlockType::Text });
        let more = |index, text: &str| event(DeltaEvent::TextDelta { block: block(index), text: text.into() });

        assert!(matches!(hold_name(&mut open(0)), HeldName::Kept));
        for part in ["mcp", "__dray__", "no_reply_needed"] {
            assert!(matches!(hold_name(&mut more(0, part)), HeldName::Kept), "{part}");
        }
        assert!(matches!(hold_name(&mut event(DeltaEvent::BlockStop { block: block(0) })), HeldName::Kept));

        assert!(matches!(hold_name(&mut open(1)), HeldName::Kept));
        assert!(matches!(hold_name(&mut more(1, "mcp")), HeldName::Kept));
        let mut said = more(1, " is a protocol");
        assert!(matches!(hold_name(&mut said), HeldName::Opens(_)));
        assert!(matches!(
            said.payload,
            AgentEventPayload::Delta(DeltaEvent::TextDelta { text, .. }) if text == "mcp is a protocol"
        ));
        assert!(matches!(hold_name(&mut more(1, " for")), HeldName::Passes));
    }

    #[test]
    fn a_reply_cut_off_by_the_server_keeps_its_text() {
        use crate::events::{BlockRef, BlockType, DeltaEvent};
        let session = "open-reply";
        let block = |index| BlockRef { message_id: "m".into(), index };
        let note = |payload| {
            note_open_reply(&AgentEvent::mint(session.into(), Harness::ClaudeCode, 0, None, None, payload))
        };
        let start = |index, block_type| {
            note(AgentEventPayload::Delta(DeltaEvent::BlockStart { block: block(index), block_type }))
        };
        let more = |index, text: &str| {
            note(AgentEventPayload::Delta(DeltaEvent::TextDelta { block: block(index), text: text.into() }))
        };
        let take = || OPEN_REPLIES.lock().unwrap().remove(session);

        start(0, BlockType::Thinking);
        more(0, "hmm");
        assert!(take().is_none(), "a thought is not a reply");

        start(1, BlockType::Text);
        more(1, "Half a ");
        more(0, "not this block");
        more(1, "sentence");
        let events = cut_off_reply(session, 7, take().unwrap());
        assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), [7, 8]);
        assert!(matches!(
            &events[0].payload,
            AgentEventPayload::AssistantText { block: Some(b), text } if *b == block(1) && text == "Half a sentence"
        ));
        assert!(matches!(
            &events[1].payload,
            AgentEventPayload::TurnCompleted { status: TurnStatus::Error, final_text: Some(_), .. }
        ));

        start(1, BlockType::Text);
        assert!(cut_off_reply(session, 0, take().unwrap()).is_empty(), "nothing said yet");

        start(1, BlockType::Text);
        more(1, "Done.");
        note(AgentEventPayload::AssistantText { block: Some(block(1)), text: "Done.".into() });
        assert!(take().is_none(), "the committed text is in the log");
    }

    #[test]
    fn nothing_written_after_a_silent_tool_closed_the_turn_is_drawn() {
        let session = "closed-test";
        let text = |t: &str| AgentEventPayload::AssistantText { block: None, text: t.into() };
        let close = |t: &str| -> AgentEventPayload {
            serde_json::from_value(serde_json::json!({"type": "turn_completed", "status": "success", "finalText": t}))
                .unwrap()
        };
        let delta = || {
            AgentEventPayload::Delta(crate::events::DeltaEvent::TextDelta {
                block: crate::events::BlockRef { message_id: "m".into(), index: 0 },
                text: "(Turn".into(),
            })
        };

        assert!(!drops_echo(session, &mut text("Checking.")), "the turn is still open");
        assert!(!drops_echo(session, &mut delta()));
        assert!(!drops_echo(session, &mut call("c1", "Bash")), "an ordinary tool closes nothing");
        assert!(!drops_echo(session, &mut text("Ran it.")));
        assert!(!drops_echo(session, &mut call("c2", no_reply::TOOL_NAME)), "the call itself is drawn");
        // Before Dray has even answered the call: the CLI runs it mid-stream.
        assert!(drops_echo(session, &mut delta()));
        assert!(drops_echo(session, &mut text("ↀ")));
        assert!(drops_echo(session, &mut text("(Turn ended without a reply.)")));
        let mut closing = close("ↀ");
        assert!(!drops_echo(session, &mut closing));
        assert!(matches!(closing, AgentEventPayload::TurnCompleted { final_text: None, .. }));

        assert!(!drops_echo(session, &mut text("Hi again.")), "the next turn is open");
        drops_echo(session, &mut call("c3", no_reply::REACT_NAME));
        forget_turn(session);
        assert!(!drops_echo(session, &mut text("Resumed.")), "a dead child's close is forgotten");

        drops_echo(session, &mut call("c4", no_reply::TOOL_NAME));
        let mut opening = AgentEventPayload::TurnStarted(Default::default());
        assert!(!drops_echo(session, &mut opening));
        assert!(!drops_echo(session, &mut text("Answer.")), "a replacement child's turn opens clear");
    }

    #[test]
    fn a_refused_reaction_leaves_the_turn_open_for_an_answer() {
        let session = "refused-react";
        let text = |t: &str| AgentEventPayload::AssistantText { block: None, text: t.into() };
        drops_echo(session, &mut call("r1", no_reply::REACT_NAME));
        assert!(!drops_echo(session, &mut result("other", true)), "another call's error reopens nothing");
        assert!(drops_echo(session, &mut text("ↀ")));
        assert!(!drops_echo(session, &mut result("r1", true)));
        assert!(!drops_echo(session, &mut text("Noted, thanks.")), "the bot answers the refusal");

        drops_echo(session, &mut call("r2", no_reply::REACT_NAME));
        drops_echo(session, &mut result("r2", false));
        assert!(drops_echo(session, &mut text("👍")), "a reaction that landed keeps the turn closed");
        forget_turn(session);

        drops_echo(session, &mut call("n1", no_reply::TOOL_NAME));
        drops_echo(session, &mut call("r3", no_reply::REACT_NAME));
        drops_echo(session, &mut result("r3", true));
        assert!(drops_echo(session, &mut text("ↀ")), "the batch's no_reply_needed still closes it");
        forget_turn(session);
    }

    fn call(id: &str, name: &str) -> AgentEventPayload {
        serde_json::from_value(serde_json::json!({
            "type": "tool_call_started", "callId": id, "name": name, "toolType": "mcp", "input": {},
        }))
        .unwrap()
    }

    fn result(id: &str, is_error: bool) -> AgentEventPayload {
        serde_json::from_value(serde_json::json!({
            "type": "tool_call_completed", "callId": id, "result": {"text": "", "isError": is_error},
        }))
        .unwrap()
    }

    #[test]
    fn a_queued_dray_prompt_is_neither_drawn_nor_cancelled() {
        let session = "queued-dray-prompt";
        let note = "The user reacted 👍 (like) to your message";
        crate::bots::mark_dray_prompt(session, note);
        assert!(crate::bots::is_dray_prompt(session, note));
        // Peeked, the mark is still there for the flush that logs it.
        assert!(crate::bots::take_dray_prompt(session, note));
        assert!(!crate::bots::is_dray_prompt(session, note));

        let held = |hidden: bool| QueuedMessage {
            id: "q".into(),
            session_id: session.into(),
            text: note.into(),
            attachment_paths: vec![],
            from: None,
            issues: vec![],
            hidden,
            origin: None,
        };
        assert!(held(false).typed());
        assert!(!held(true).typed());
    }

    #[test]
    fn a_turn_its_child_died_in_forgets_its_reaction() {
        let session = "echo-dead-child";
        let reaction = AgentEventPayload::Reaction { message_id: "m".into(), emoji: "👍".into(), by_user: false };
        assert!(!drops_echo(session, &mut reaction.clone()));
        forget_turn(session);
        let mut reply = AgentEventPayload::AssistantText { block: None, text: "👍".into() };
        assert!(!drops_echo(session, &mut reply), "the resumed turn never reacted");
    }

    #[test]
    fn a_report_says_something_whatever_the_turn_left() {
        assert_eq!(report_text(TurnStatus::Success, None, Some(" pong ")), "pong");
        assert_eq!(
            report_text(TurnStatus::Error, Some("max_tokens"), None),
            "(the turn failed: max_tokens)"
        );
        assert_eq!(report_text(TurnStatus::Success, None, Some("  ")), "(the turn ended without a message)");
    }

    /// `steer` tells a send that failed after the bubble was logged from one
    /// that failed before it by the marker alone, so it has to survive as
    /// context over the harness's own error and not match a plain one.
    #[test]
    fn a_failed_send_is_told_from_a_failed_prepare() {
        let sent = Err::<(), _>(anyhow::anyhow!("broken pipe")).context(Undelivered).unwrap_err();
        assert!(sent.is::<Undelivered>());
        assert_eq!(format!("{sent:#}"), "couldn't hand the prompt to the agent: broken pipe");
        assert!(!anyhow::anyhow!("attachment unreadable").is::<Undelivered>());
    }

    /// Only a refusal is the agent's own words: one that died left an io error
    /// or an unanswered request, and the reader keeps the plain sentence.
    #[tokio::test]
    async fn a_failed_send_shows_the_agents_reason_only_where_it_gave_one() {
        let pending = crate::harness::rpc::Pending::<u8, String>::new();
        let wait = |rx| pending.wait(&1, rx, Duration::from_secs(30), "prompt", "pi");
        let shown = |sent: Result<serde_json::Value>| {
            undelivered_reason(sent.context(Undelivered).unwrap_err()).to_string()
        };

        let rx = pending.register(1);
        pending.settle(&1, Err("No API key found".into()));
        assert_eq!(shown(wait(rx).await), "prompt failed: No API key found");

        let rx = pending.register(1);
        pending.fail_all();
        assert_eq!(shown(wait(rx).await), "couldn't hand the prompt to the agent");

        let broken = std::io::Error::from_raw_os_error(32);
        assert_eq!(shown(Err(broken.into())), "couldn't hand the prompt to the agent");
    }

    /// A send holding one session's lock across a respawn — seconds of kill,
    /// spawn and git — must not hold up Stop in another, and must still order
    /// its own session's calls behind it.
    #[tokio::test]
    async fn a_busy_session_holds_up_only_itself() {
        use std::time::{Duration, Instant};

        let manager = SessionManager::default();
        let busy = manager.slot("busy").await;
        let _respawning = busy.lock().await;

        let started = Instant::now();
        let other = tokio::time::timeout(Duration::from_secs(1), manager.stop_task("other", "t")).await;
        eprintln!("stop on another session answered in {:?}", started.elapsed());
        assert!(other.expect("held up by another session's lock").is_err());

        let same = tokio::time::timeout(Duration::from_millis(50), manager.stop_task("busy", "t")).await;
        assert!(same.is_err(), "ran over its own session's send");
    }

    /// A live child over `cat`, its tracker as given.
    #[cfg(unix)]
    async fn child_with(manager: &SessionManager, id: &str, tracker: StatusTracker) -> Slot {
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let slot = manager.slot(id).await;
        *slot.lock().await = Some(Session {
            id: id.to_string(),
            child,
            stdin: Transport::Lines(Arc::new(Mutex::new(stdin))),
            harness: Harness::ClaudeCode,
            model: ModelId::new("m"),
            effort: None,
            permission_mode: ApprovalPolicy::default(),
            launch_stance: ApprovalPolicy::default(),
            fast: false,
            seq: Default::default(),
            status: Arc::new(Mutex::new(tracker)),
            pending_permissions: Default::default(),
            queued: Default::default(),
        });
        slot
    }

    /// What `id`'s log holds, as `(type, words)`, with the log then removed.
    #[cfg(unix)]
    async fn logged_words(id: &str) -> Vec<(&'static str, String)> {
        let events = crate::store::list_session_events(id).await.unwrap();
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        let _ = std::fs::remove_file(log);
        let seqs: Vec<u64> = events.iter().map(|e| e.seq).collect();
        assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
        events
            .into_iter()
            .map(|e| match e.payload {
                AgentEventPayload::UserMessage { text, .. } => ("prompt", text),
                AgentEventPayload::Error { message, .. } => ("error", message),
                AgentEventPayload::TurnCompleted { final_text, .. } => ("turn", final_text.unwrap_or_default()),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// The agent died before the prompt reached it: the prompt stays with why
    /// under it, once, and the caller can tell the words need not go back.
    #[tokio::test]
    #[cfg(unix)]
    async fn a_prompt_a_dead_agent_never_took_is_saved_with_the_error() {
        let manager = SessionManager::default();
        let id = format!("dead-agent-{}", Uuid::now_v7());
        let slot = child_with(&manager, &id, StatusTracker::default()).await;
        let statuses = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = {
            let statuses = statuses.clone();
            Sink::new(move |event, payload| {
                if event == "session_status" {
                    statuses.lock().unwrap().push(payload["status"].clone());
                }
            })
        };
        let mut guard = slot.lock().await;
        let session = guard.as_mut().unwrap();
        session.child.kill().await.unwrap();
        // Another test's spawn holds a copy of the pipe until it execs, and a
        // write meanwhile goes through with nobody left to read it.
        let Transport::Lines(stdin) = &session.stdin else { unreachable!() };
        while stdin.lock().await.write_all(b"\n").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let err = session.send_msg("hi", &[], &[], None, None, None, &sink).await.unwrap_err();
        assert!(err.is::<KeptInChat>(), "{err:#}");
        let logged = logged_words(&id).await;
        assert_eq!(logged[0], ("prompt", "hi".to_string()));
        assert_eq!(logged[1], ("error", "This message could not be sent: the agent exited".to_string()));
        assert_eq!(logged.len(), 2);
        assert_eq!(*statuses.lock().unwrap(), vec![json!("idle")]);
    }

    #[test]
    fn an_agent_that_exited_says_only_that() {
        let gone = anyhow::anyhow!("initialize was never answered — the agent exited");
        assert_eq!(unsent_reason(gone), "the agent exited");
        assert_eq!(unsent_reason(anyhow::anyhow!("couldn't start claude")), "couldn't start claude");
    }

    /// One that never started has no child to write to, so the prompt is saved
    /// without one.
    #[tokio::test]
    #[cfg(unix)]
    async fn a_prompt_whose_agent_never_started_is_saved_with_the_error() {
        let id = format!("no-agent-{}", Uuid::now_v7());
        let sink = Sink::new(|_, _| {});
        let why = anyhow::anyhow!("No such file").context("couldn't start claude");
        let err = keep_unsent(&id, Harness::ClaudeCode, "hi", &[], &[], None, None, None, why, &sink).await;
        assert!(err.is::<KeptInChat>());
        assert_eq!(format!("{err:#}"), "couldn't start claude: No such file");
        let error = "This message could not be sent: couldn't start claude: No such file".to_string();
        assert_eq!(logged_words(&id).await, vec![("prompt", "hi".to_string()), ("error", error)]);
    }

    /// An agent that dies with a turn open leaves why under the prompt, whether
    /// or not it had said it started. One Dray took out of the slot leaves
    /// nothing, since its log may be gone.
    #[tokio::test]
    #[cfg(unix)]
    async fn an_agent_that_died_mid_turn_leaves_the_reason() {
        for (announced, taken, kept) in [(false, false, 1), (true, false, 1), (true, true, 0)] {
            let id = format!("died-mid-turn-{}", Uuid::now_v7());
            let mut tracker = StatusTracker::default();
            tracker.on_send();
            tracker.announced = announced;
            let slot = child_with(manager(), &id, tracker).await;
            let (seq, status, queued) = {
                let guard = slot.lock().await;
                let s = guard.as_ref().unwrap();
                (s.seq.clone(), s.status.clone(), s.queued.clone())
            };
            let _gone = match taken {
                true => slot.lock().await.take(),
                false => None,
            };
            settle_dead_child(&id, Harness::ClaudeCode, &seq, &status, &queued, "claude exited", &Sink::new(|_, _| {})).await;
            slot.lock().await.take();
            let logged = logged_words(&id).await;
            assert_eq!(logged, vec![("turn", "claude exited".to_string()); kept], "announced: {announced}, taken: {taken}");
        }
    }

    /// A start sent again under its own id, its reply lost, is the session it
    /// made. One whose prompt never got there is refused, not listed twice.
    #[tokio::test]
    async fn a_start_sent_again_answers_with_its_session() {
        let id = format!("started-{}", Uuid::now_v7());
        let item = SessionIndexItem::new(
            &id, Harness::ClaudeCode, "/tmp", "/tmp", None, None, "hi", ModelId::new("haiku"), None, ApprovalPolicy::Auto, false, None,
        );
        append_session_index_item(item).await.unwrap();
        assert!(started_already(&id).await.is_err());
        let prompt = AgentEvent::mint(id.clone(), Harness::ClaudeCode, 0, None, None, prompt_event("hi"));
        append_session_event(&id, prompt).await.unwrap();
        let outcome = started_already(&id).await.unwrap();
        assert_eq!(outcome.snapshot.unwrap().index_item.session_id, id);
        delete_session(&id).await.unwrap();
    }

    /// Only a log whose every prompt failed to reach the agent says there is no
    /// conversation to resume.
    #[test]
    fn a_chat_no_agent_ever_answered_starts_one_afresh() {
        let prompt = || prompt_event("hi");
        let unsent = || AgentEventPayload::Error {
            source: ErrorSource::Process,
            message: format!("{UNSENT}couldn't start claude"),
            fatal: false,
        };
        let text = || AgentEventPayload::AssistantText { block: None, text: "hello".into() };
        let unstarted = |log: Vec<AgentEventPayload>| {
            let read = Unstarted::default();
            !log.iter().any(|p| read.joins(p)) && read.failed()
        };
        assert!(unstarted(vec![prompt(), unsent()]));
        assert!(unstarted(vec![prompt(), closing_turn(PROCESS_EXITED, None)]));
        assert!(unstarted(vec![text(), prompt(), unsent(), prompt(), unsent()]), "a bot's welcome is Dray's own");
        assert!(!unstarted(vec![]));
        assert!(!unstarted(vec![prompt()]), "it may have got through");
        assert!(!unstarted(vec![prompt(), prompt(), unsent()]));
        assert!(!unstarted(vec![prompt(), text(), prompt(), unsent()]));
        assert!(!unstarted(vec![prompt(), closing_turn("aborted_streaming", None)]));
    }

    fn prompt_event(text: &str) -> AgentEventPayload {
        AgentEventPayload::UserMessage {
            text: text.into(),
            issues: vec![],
            images: vec![],
            baseline: None,
            queued: false,
            from: None,
            cwd: None,
            kickoff: false,
            reply_to: None,
        }
    }

    /// The device tag reaches the agent after the prompt and never the logged
    /// event, and is left off a relay, a slash command and an unknown device.
    #[tokio::test]
    #[cfg(unix)]
    async fn the_device_tag_reaches_the_agent_and_not_the_transcript() {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = Transport::Lines(Arc::new(Mutex::new(child.stdin.take().unwrap())));
        let mut echoed = BufReader::new(child.stdout.take().unwrap()).lines();
        let logged = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = {
            let logged = logged.clone();
            Sink::new(move |_, event| logged.lock().unwrap().extend(event["payload"]["text"].as_str().map(String::from)))
        };
        let id = format!("device-tag-{}", Uuid::now_v7());
        let seq = Arc::new(AtomicU64::new(0));
        let relay = MessageSender { session_id: "t".into(), title: "T".into(), ..Default::default() };
        let on = |device| Some(Origin { device, time: None, reply: None, client: None });
        let timed = Some(Origin { device: Device::Iphone, time: Some("14:32".into()), reply: None, client: None });
        let sends = [
            ("hi", None, on(Device::Iphone), "hi\n\n[sent from iPhone]"),
            ("hi", None, on(Device::Mac), "hi\n\n[sent from Mac app]"),
            ("hi", None, timed, "hi\n\n[sent from iPhone, 14:32]"),
            ("done", Some(relay), on(Device::Android), "done"),
            ("/compact", None, on(Device::Island), "/compact"),
            ("hi", None, on(Device::Other), "hi"),
            ("hi", None, None, "hi"),
        ];
        for (prompt, from, origin, given) in sends {
            deliver_prompt(
                &id, Harness::ClaudeCode, prompt, &[], &[], None, false,
                crate::harness::pi::Delivery::WhenIdle, true, from, origin, &seq, &transport, &sink,
            )
            .await
            .unwrap();
            let line: serde_json::Value = serde_json::from_str(&echoed.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(line["message"]["content"], given);
            assert_eq!(logged.lock().unwrap().last().unwrap(), prompt, "the transcript keeps the text as typed");
        }
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        assert!(!std::fs::read_to_string(&log).unwrap().contains("sent from"));
        let _ = std::fs::remove_file(log);
    }

    /// A client that connects as an event goes out has only the log to read it
    /// from, so the line must be there before anyone hears of it.
    #[tokio::test]
    #[cfg(unix)]
    async fn an_event_is_in_the_log_before_anyone_hears_it() {
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = Transport::Lines(Arc::new(Mutex::new(child.stdin.take().unwrap())));
        let id = format!("log-first-{}", Uuid::now_v7());
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        let missing = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = {
            let (log, missing) = (log.clone(), missing.clone());
            Sink::new(move |event, payload| {
                let read = std::fs::read_to_string(&log).unwrap_or_default();
                if event == "agent_event" && !read.contains(payload["id"].as_str().unwrap()) {
                    missing.lock().unwrap().push(payload["payload"]["type"].as_str().unwrap().to_string());
                }
            })
        };
        let (status, queued, seq) = (Default::default(), Default::default(), Default::default());
        let cwd = std::env::temp_dir();
        let ctx = Ingest {
            session_id: &id,
            harness: Harness::ClaudeCode,
            session_cwd: cwd.to_str().unwrap(),
            status: &status,
            queued: &queued,
            flush_seq: &seq,
            flush_transport: &transport,
        };
        let said = AgentEventPayload::AssistantText { block: None, text: "done".into() };
        let minted = AgentEvent::mint(id.clone(), Harness::ClaudeCode, 9, None, None, said.clone());
        log_and_emit(&id, &minted, &sink).await.unwrap();
        for (seq, payload) in [said, closing_turn("end_turn", None)].into_iter().enumerate() {
            ingest(&ctx, AgentEvent::mint(id.clone(), Harness::ClaudeCode, seq as u64, None, None, payload), &sink).await;
        }
        let written = std::fs::read_to_string(&log).unwrap();
        let _ = std::fs::remove_file(log);
        assert_eq!(*missing.lock().unwrap(), Vec::<String>::new(), "heard before they were logged");
        assert_eq!(written.lines().count(), 3, "each is logged once");
    }

    #[test]
    fn a_device_from_a_newer_client_is_no_device() {
        assert_eq!(serde_json::from_value::<Device>(json!("iphone")).unwrap(), Device::Iphone);
        assert_eq!(Origin { device: Device::Ipad, time: None, reply: None, client: None }.tag().unwrap(), "[sent from iPad]");
        assert_eq!(serde_json::from_value::<Device>(json!("vision_pro")).unwrap(), Device::Other);
        assert_eq!(Origin { device: Device::Other, time: None, reply: None, client: None }.tag(), None);
    }

    /// The reader's own wall clock, and their date only where it is not the
    /// harness's.
    #[test]
    fn a_bot_chat_tag_carries_the_readers_time() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 24).unwrap();
        let at = |sent| Origin::new(Device::Mac, Some(sent), today).tag().unwrap();
        assert_eq!(at("2026-11-24T14:32:10+05:45"), "[sent from Mac app, 14:32]");
        assert_eq!(at("2026-11-25T09:10:00-08:00"), "[sent from Mac app, Nov 25 09:10]");
        assert_eq!(Origin::new(Device::Mac, Some("soon"), today).tag().unwrap(), "[sent from Mac app]");
    }

    /// A task's report waits in the bot's queue unseen: no client draws it,
    /// and Esc takes back the reader's own prompt from under it.
    #[tokio::test]
    #[cfg(unix)]
    async fn a_relayed_message_is_held_but_never_shown_or_cancelled() {
        let manager = SessionManager::default();
        let slot = child_with(&manager, "bot", StatusTracker::default()).await;
        let shown = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let sink = {
            let shown = shown.clone();
            Sink::new(move |_, payload| shown.lock().unwrap().push(payload["queued"].clone()))
        };
        let guard = slot.lock().await;
        let session = guard.as_ref().unwrap();
        let report = MessageSender { session_id: "t".into(), title: "T".into(), machine: None, bot_id: None, routine: None, ..Default::default() };
        session.queue_msg("mine", &[], &[], None, None, &sink).await.unwrap();
        session.queue_msg("done", &[], &[], Some(report), None, &sink).await.unwrap();

        let last = shown.lock().unwrap().last().unwrap().clone();
        assert_eq!(last.as_array().unwrap().len(), 1);
        assert_eq!(last[0]["text"], "mine");

        assert_eq!(session.cancel_queued(&sink).await.unwrap().text, "mine");
        assert!(session.cancel_queued(&sink).await.is_none());
        assert_eq!(session.queued.lock().await[0].text, "done", "the report still reaches the bot");
        assert_eq!(shown.lock().unwrap().last().unwrap(), &serde_json::json!([]));
    }

    /// The send path read the turn as running, then awaited long enough for it
    /// to end and flush an empty queue. Queued now, the prompt would wait on a
    /// boundary already past, so the re-read under the lock must refuse it and
    /// leave the queue empty for the direct send. While the turn still runs it
    /// queues, and the turn-end flush that follows drains it.
    #[tokio::test]
    #[cfg(unix)]
    async fn a_prompt_is_never_queued_behind_a_turn_that_ended() {
        let manager = SessionManager::default();
        let mut running = StatusTracker::default();
        running.on_send();
        let slot = child_with(&manager, "s", running).await;
        let sink = Sink::new(|_, _| {});
        let guard = slot.lock().await;
        let session = guard.as_ref().unwrap();

        let stale = session.status.lock().await.turn_in_flight();
        assert!(stale, "the send's first read sees the turn running");
        assert!(session.queue_if_in_flight("early", &[], &[], None, None, &sink).await.unwrap().is_some());
        assert_eq!(session.queued.lock().await.len(), 1, "held for the turn-end flush");
        session.queued.lock().await.clear();

        session.status.lock().await.on_event(&turn_completed());
        assert!(session.queue_if_in_flight("late", &[], &[], None, None, &sink).await.unwrap().is_none());
        assert!(session.queued.lock().await.is_empty(), "nothing left for a flush that already ran");
    }

    /// A tool starting flushes from the read loop while a send that saw the
    /// tool flushes too. The second batch waits for the first, so the agent
    /// gets the prompts in the order they were sent, never P1, P3, P2 (#2122).
    #[tokio::test]
    #[cfg(unix)]
    async fn two_flushes_at_once_deliver_in_the_order_sent() {
        use std::time::Duration;
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pipe = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let transport = Transport::Lines(pipe.clone());
        let mut echoed = BufReader::new(child.stdout.take().unwrap()).lines();
        let id = format!("flush-order-{}", Uuid::now_v7());
        let seq = Arc::new(AtomicU64::new(0));
        let queued: QueuedMessages = Default::default();
        let status = Arc::new(Mutex::new(StatusTracker::default()));
        let held = |text: &str| QueuedMessage {
            id: text.into(),
            session_id: id.clone(),
            text: text.into(),
            attachment_paths: Vec::new(),
            from: None,
            issues: Vec::new(),
            hidden: false,
            origin: None,
        };
        let flush = || {
            let (id, queued, seq, transport, status) =
                (id.clone(), queued.clone(), seq.clone(), transport.clone(), status.clone());
            tokio::spawn(async move {
                let sink = Sink::new(|_, _| {});
                flush_queued(&id, Harness::ClaudeCode, &queued, &seq, &transport, &status, &sink).await;
            })
        };
        queued.lock().await.extend([held("P1"), held("P2")]);

        // The pipe held, so the first flush stops on P1 with P2 still in hand
        // when the send queues P3 and flushes it.
        let writing = pipe.lock().await;
        let first = flush();
        tokio::time::sleep(Duration::from_millis(200)).await;
        queued.lock().await.push(held("P3"));
        let second = flush();
        tokio::time::sleep(Duration::from_millis(200)).await;
        drop(writing);
        first.await.unwrap();
        second.await.unwrap();

        let mut got = Vec::new();
        for _ in 0..3 {
            let line: serde_json::Value = serde_json::from_str(&echoed.next_line().await.unwrap().unwrap()).unwrap();
            got.push(line["message"]["content"].as_str().unwrap().to_string());
        }
        assert_eq!(got, ["P1", "P2", "P3"]);
        assert!(FLUSHING.lock().unwrap().get(&id).is_none(), "the flush lock outlived its flushes");
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        let _ = std::fs::remove_file(log);
    }

    /// A live `cat` child whose turn just ended with P1 and P2 still queued
    /// behind it, the pipe held so a flush of them stops on P1, and what it
    /// echoes back.
    #[cfg(unix)]
    async fn turn_end_with_queue(
        manager: &SessionManager,
        id: &str,
    ) -> (Slot, tokio::sync::OwnedMutexGuard<tokio::process::ChildStdin>, tokio::io::Lines<tokio::io::BufReader<tokio::process::ChildStdout>>) {
        use tokio::io::AsyncBufReadExt;
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pipe = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let echoed = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let mut ended = StatusTracker::default();
        ended.on_send();
        ended.on_event(&turn_completed());
        let slot = manager.slot(id).await;
        let sink = Sink::new(|_, _| {});
        let session = Session {
            id: id.to_string(),
            child,
            stdin: Transport::Lines(pipe.clone()),
            harness: Harness::ClaudeCode,
            model: ModelId::new("m"),
            effort: None,
            permission_mode: ApprovalPolicy::default(),
            launch_stance: ApprovalPolicy::default(),
            fast: false,
            seq: Default::default(),
            status: Arc::new(Mutex::new(ended)),
            pending_permissions: Default::default(),
            queued: Default::default(),
        };
        session.queue_msg("P1", &[], &[], None, None, &sink).await.unwrap();
        session.queue_msg("P2", &[], &[], None, None, &sink).await.unwrap();
        *slot.lock().await = Some(session);
        (slot, pipe.lock_owned().await, echoed)
    }

    /// The turn-end flush of the queue, as `ingest` runs it, off the slot lock.
    #[cfg(unix)]
    async fn flush_from_reader(slot: &Slot) -> tokio::task::JoinHandle<()> {
        let (id, queued, seq, transport, status) = {
            let guard = slot.lock().await;
            let s = guard.as_ref().unwrap();
            (s.id.clone(), s.queued.clone(), s.seq.clone(), s.stdin.clone(), s.status.clone())
        };
        tokio::spawn(async move {
            flush_queued(&id, Harness::ClaudeCode, &queued, &seq, &transport, &status, &Sink::new(|_, _| {})).await;
        })
    }

    /// A turn reads closed before its flush has written what was queued
    /// behind it. A send in that gap goes direct, and must still land after
    /// the queue, whether or not the flush has taken it yet (#2122).
    #[tokio::test]
    #[cfg(unix)]
    async fn a_send_at_a_turns_end_waits_behind_its_queue() {
        use std::time::Duration;
        for flush_first in [true, false] {
            let manager = SessionManager::default();
            let id = format!("turn-end-send-{}", Uuid::now_v7());
            let (slot, writing, mut echoed) = turn_end_with_queue(&manager, &id).await;
            let flush = match flush_first {
                true => Some(flush_from_reader(&slot).await),
                false => None,
            };
            tokio::time::sleep(Duration::from_millis(100)).await;
            let send = tokio::spawn({
                let slot = slot.clone();
                async move {
                    let mut guard = slot.lock().await;
                    let sink = Sink::new(|_, _| {});
                    guard.as_mut().unwrap().send_msg("P3", &[], &[], None, None, None, &sink).await.unwrap();
                }
            });
            tokio::time::sleep(Duration::from_millis(100)).await;
            drop(writing);
            send.await.unwrap();
            if let Some(flush) = flush {
                flush.await.unwrap();
            }
            let mut got = Vec::new();
            for _ in 0..3 {
                let line: serde_json::Value = serde_json::from_str(&echoed.next_line().await.unwrap().unwrap()).unwrap();
                got.push(line["message"]["content"].as_str().unwrap().to_string());
            }
            assert_eq!(got, ["P1", "P2", "P3"], "flush first: {flush_first}");
            let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
            let _ = std::fs::remove_file(log);
        }
    }

    /// A read loop's flush with nothing queued never waits on the flush lock: a
    /// direct send to pi holds it while that same loop reads pi's answer.
    #[tokio::test]
    #[cfg(unix)]
    async fn an_empty_flush_never_waits_on_a_send() {
        let id = format!("empty-flush-{}", Uuid::now_v7());
        let flushing = FlushLock::of(&id);
        let _sending = flushing.lock.lock().await;
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = Transport::Lines(Arc::new(Mutex::new(child.stdin.take().unwrap())));
        let (queued, seq, status) = (QueuedMessages::default(), Arc::default(), Arc::default());
        let sink = Sink::new(|_, _| {});
        let flush = flush_queued(&id, Harness::ClaudeCode, &queued, &seq, &transport, &status, &sink);
        let waited = tokio::time::timeout(std::time::Duration::from_millis(200), flush).await;
        assert!(waited.is_ok(), "the reader waited on a send that waits on the reader");
    }

    /// A settle in the gap between a turn closing and its flush opening the
    /// next turn from the queue: refused while the prompts wait, and after the
    /// flush has them, waits it out and refuses the turn it opened.
    #[tokio::test]
    #[cfg(unix)]
    async fn a_settle_at_a_turns_end_refuses_the_queued_turn() {
        use std::time::Duration;
        let manager = SessionManager::default();
        let id = format!("turn-end-settle-{}", Uuid::now_v7());
        let (slot, writing, _echoed) = turn_end_with_queue(&manager, &id).await;
        assert!(manager.lock_idle(&id).await.is_err(), "settled over prompts about to open a turn");

        let flush = flush_from_reader(&slot).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let settle = tokio::time::timeout(Duration::from_millis(200), manager.lock_idle(&id)).await;
        assert!(settle.is_err(), "judged idle while a flush was opening a turn");
        drop(writing);
        flush.await.unwrap();
        assert!(manager.lock_idle(&id).await.is_err(), "settled over the turn the flush opened");
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        let _ = std::fs::remove_file(log);
    }

    /// A send that finds the child dead drops it from the slot, and what was
    /// queued behind its turn is drawn as sent and failed rather than going
    /// with the `Session`, never logged and pending for good (#2134).
    #[tokio::test]
    #[cfg(unix)]
    async fn a_dead_childs_queue_is_stranded_when_a_send_replaces_it() {
        let manager = SessionManager::default();
        let id = format!("dead-queue-{}", Uuid::now_v7());
        let mut running = StatusTracker::default();
        running.on_send();
        let slot = child_with(&manager, &id, running).await;
        let shown = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let sink = {
            let shown = shown.clone();
            Sink::new(move |_, payload| shown.lock().unwrap().push(payload.clone()))
        };
        let mut guard = slot.lock().await;
        let session = guard.as_mut().unwrap();
        session.queue_msg("P1", &[], &[], None, None, &sink).await.unwrap();
        session.child.kill().await.unwrap();

        drop_exited(&mut guard, &sink).await;
        assert!(guard.is_none(), "the dead child stayed in the slot");
        let shown = shown.lock().unwrap().clone();
        let of = |kind: &str| shown.iter().filter(|e| e["payload"]["type"] == kind).cloned().collect::<Vec<_>>();
        assert_eq!(of("user_message").len(), 1, "{shown:?}");
        assert_eq!(of("user_message")[0]["payload"]["text"], "P1");
        assert_eq!(of("error").len(), 1, "nothing said the prompt was lost: {shown:?}");
        assert_eq!(shown.iter().filter_map(|e| e.get("queued")).last(), Some(&json!([])), "still drawn as pending");
        let log = crate::store::get_home_app_dir().await.unwrap().join("sessions").join(format!("{id}.jsonl"));
        let _ = std::fs::remove_file(log);
    }

    /// A settle takes the session's lock only between turns, and keeps it for
    /// its flag write, so a send cannot start a turn the settle then kills
    /// (#2123).
    #[tokio::test]
    #[cfg(unix)]
    async fn a_settle_refuses_a_turn_and_holds_off_a_send() {
        let manager = SessionManager::default();
        let mut running = StatusTracker::default();
        running.on_send();
        let slot = child_with(&manager, "s", running).await;
        let refused = manager.lock_idle("s").await.err().expect("settled over a running turn");
        assert!(refused.to_string().contains("mid-turn"), "{refused}");

        slot.lock().await.as_ref().unwrap().status.lock().await.on_event(&turn_completed());
        let settling = manager.lock_idle("s").await.expect("an idle session settles");
        assert!(slot.try_lock().is_err(), "a send could take the session under the settle");
        drop(settling);
        assert!(manager.lock_idle("never-ran").await.is_ok(), "a session with no child settles");
    }

    /// A settled row refuses the send read under the session's lock, as a
    /// moved one does and one never written; an open one sends (#2124).
    #[test]
    fn a_settled_task_takes_no_send() {
        let row = |archived: bool, harness: &str| -> SessionIndexItem {
            serde_json::from_value(json!({
                "sessionId": "s", "harness": harness, "cwd": "/p", "projectPath": "/p",
                "title": "s", "status": "idle", "created": "2026-01-01T00:00:00Z",
                "modified": "2026-01-01T00:00:00Z", "archived": archived, "pinned": false,
            }))
            .unwrap()
        };
        let settled = refuse_send(Some(&row(true, "claude_code")), Harness::ClaudeCode).unwrap_err();
        assert_eq!(settled.to_string(), "This task is settled. Unsettle it to send.");
        assert!(refuse_send(Some(&row(false, "codex")), Harness::ClaudeCode).unwrap_err().to_string().contains("moved"));
        assert!(refuse_send(Some(&row(false, "claude_code")), Harness::ClaudeCode).is_ok());
        assert!(refuse_send(None, Harness::ClaudeCode).unwrap_err().to_string().contains("didn't start"));
    }

    /// A send right after a start finds the folder `-w` has yet to make, and
    /// only then is a missing folder not a missing one (#2399).
    #[tokio::test]
    #[cfg(unix)]
    async fn a_worktree_on_its_way_is_not_a_missing_one() {
        let row = |worktree: Option<&str>, cwd: &str| -> SessionIndexItem {
            serde_json::from_value(json!({
                "sessionId": "s", "harness": "claude_code", "cwd": cwd, "projectPath": "/p",
                "title": "s", "status": "idle", "created": "2026-01-01T00:00:00Z",
                "modified": "2026-01-01T00:00:00Z", "worktreeName": worktree, "archived": false, "pinned": false,
            }))
            .unwrap()
        };
        let coming = row(Some("w"), "/nowhere/w");
        let manager = SessionManager::default();
        let mut tracker = StatusTracker::default();
        tracker.on_send();
        let slot = child_with(&manager, "s", tracker).await;
        let mut guard = slot.lock().await;

        assert!(making_tree(guard.as_ref(), Some(&coming)).await);
        // Stop can close the turn first.
        let status = guard.as_ref().unwrap().status.clone();
        status.lock().await.on_event(&turn_completed());
        assert!(making_tree(guard.as_ref(), Some(&coming)).await);

        assert!(!making_tree(guard.as_ref(), Some(&row(None, "/nowhere"))).await, "a folder no child makes");
        assert!(!making_tree(guard.as_ref(), Some(&row(Some("w"), "/"))).await, "a tree already there");
        assert!(!making_tree(None, Some(&coming)).await, "no child to make it");
        guard.as_mut().unwrap().harness = Harness::Codex;
        assert!(!making_tree(guard.as_ref(), Some(&coming)).await, "Dray makes Codex's before the row");
        guard.as_mut().unwrap().harness = Harness::ClaudeCode;

        status.lock().await.on_event(&AgentEventPayload::TurnStarted(Default::default()));
        assert!(!making_tree(guard.as_ref(), Some(&coming)).await, "made, then deleted");
    }

    /// Only a child with nothing running and nothing waiting on it is stopped,
    /// and its slot left empty for the next send to resume into.
    #[tokio::test]
    #[cfg(unix)]
    async fn the_idle_sweep_stops_only_a_quiet_child() {
        let manager = SessionManager::default();
        let done = || {
            let mut tracker = StatusTracker::default();
            tracker.on_send();
            tracker.on_event(&turn_completed());
            tracker
        };
        let idle = child_with(&manager, "idle", done()).await;
        let mut with_task = done();
        with_task.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![crate::events::BackgroundTask {
                task_id: "b1".to_string(),
                task_type: "local_bash".to_string(),
                description: "pnpm dev".to_string(),
            }],
        });
        let tasked = child_with(&manager, "tasked", with_task).await;
        let mut running = StatusTracker::default();
        running.on_send();
        let running = child_with(&manager, "running", running).await;
        let sending = child_with(&manager, "sending", done()).await;
        let _held = sending.try_lock().unwrap();
        let carded = child_with(&manager, "carded", done()).await;
        carded.lock().await.as_ref().unwrap().pending_permissions.lock().unwrap().insert(
            "r1".to_string(),
            crate::harness::claude_code::permissions::PendingRequest {
                tool_use_id: "t1".to_string(),
                tool_name: "Write".to_string(),
                input: serde_json::Value::Null,
                options: HashMap::new(),
                reply: crate::harness::claude_code::permissions::Reply::Control,
            },
        );
        let queued = child_with(&manager, "queued", done()).await;
        queued.lock().await.as_ref().unwrap().queued.lock().await.push(QueuedMessage {
            id: "q1".to_string(),
            session_id: "queued".to_string(),
            text: "next".to_string(),
            attachment_paths: vec![],
            from: None,
            issues: vec![],
            hidden: false,
            origin: None,
        });

        manager.reap_idle(Instant::now()).await;
        assert!(idle.lock().await.is_some(), "not idle long enough yet");

        let mine = idle.lock().await.as_ref().unwrap().harness;
        let other = if mine == Harness::Fx { Harness::Pi } else { Harness::Fx };
        manager.retire_idle(other).await;
        assert!(idle.lock().await.is_some(), "another agent's update");
        let updated = child_with(&manager, "updated", done()).await;
        manager.retire_idle(mine).await;
        assert!(updated.lock().await.is_none(), "its agent was updated");
        assert!(tasked.lock().await.is_some() && running.lock().await.is_some());
        assert!(carded.lock().await.is_some() && queued.lock().await.is_some());
        let idle = child_with(&manager, "idle", done()).await;

        manager.reap_idle(Instant::now() + IDLE_LIMIT).await;
        assert!(idle.lock().await.is_none());
        assert!(tasked.lock().await.is_some(), "a dev server keeps its child");
        assert!(running.lock().await.is_some(), "a turn in flight keeps its child");
        assert!(carded.lock().await.is_some(), "an open card keeps the only child that can answer it");
        assert!(queued.lock().await.is_some(), "a queued prompt keeps its child");
        drop(_held);
        assert!(sending.lock().await.is_some(), "a send holding the slot keeps its child");
    }

    /// The clock restarts when the task set drains, so a session is not stopped
    /// the moment its last background task ends.
    #[test]
    fn idle_counts_from_the_last_thing_that_ran() {
        let mut tracker = StatusTracker::default();
        assert_eq!(tracker.idle_for(Instant::now()), None, "never sent to");
        tracker.on_send();
        assert_eq!(tracker.idle_for(Instant::now()), None, "turn running");
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![crate::events::BackgroundTask {
                task_id: "b1".to_string(),
                task_type: "local_bash".to_string(),
                description: "sleep 300".to_string(),
            }],
        });
        tracker.on_event(&turn_completed());
        assert_eq!(tracker.idle_for(Instant::now()), None, "task running");
        let drained = Instant::now();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![] });
        let idle = tracker.idle_for(drained + Duration::from_secs(60)).unwrap();
        assert!(idle <= Duration::from_secs(60));
    }

    /// Drives the real capture through the counter that decides whether a
    /// prompt is written now or held. Two things have to hold across it: a call
    /// in flight is visible while it runs, and nothing is left in flight once
    /// the turns are over — a counter that drifted up would make every later
    /// prompt skip the queue and lose its cancel window for the rest of the
    /// session.
    #[test]
    fn tool_flight_tracks_calls_and_settles_at_zero() {
        let mut mapper = Mapper::default();
        let mut tracker = StatusTracker::default();
        let mut ever_in_flight = false;

        for line in include_str!("harness/claude_code/fixtures/complex.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let Ok(Some(event)) = mapper.map(parser::parse_line(line).unwrap()) else {
                continue;
            };
            // Mirrors `read_stdout`: a subagent's call is not a boundary the CLI
            // injects a queued prompt at, so it must not count.
            if event.subagent.is_none() {
                tracker.note_tool_call(&event.payload);
            }
            ever_in_flight |= tracker.tool_in_flight();
        }

        assert!(ever_in_flight, "the fixture runs main-thread tool calls");
        assert!(
            !tracker.tool_in_flight(),
            "every call is closed by the end of the capture"
        );
    }

    /// An interrupt ends a turn with its calls still open, so `turn_completed`
    /// is what clears them. Without it the count only ever climbs.
    #[test]
    fn an_interrupted_turn_clears_its_open_calls() {
        let mut mapper = Mapper::default();
        let mut tracker = StatusTracker::default();

        for line in include_str!("harness/claude_code/fixtures/interrupted_tools.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let Ok(Some(event)) = mapper.map(parser::parse_line(line).unwrap()) else {
                continue;
            };
            if event.subagent.is_none() {
                tracker.note_tool_call(&event.payload);
            }
        }

        assert!(!tracker.tool_in_flight());
    }

    /// fx reserves its next turn the instant one ends with a prompt queued, so
    /// the tracker never reads idle in the window before the flush hands the
    /// queued prompt over — a send racing that window would otherwise start a
    /// second fx prompt over the one id. The reservation nets `InProgress`, and
    /// a flush that then delivers nothing gives the turn back to `Completed`.
    #[test]
    fn an_fx_reservation_holds_the_turn_across_the_flush() {
        let done = AgentEventPayload::TurnCompleted {
            status: TurnStatus::Success,
            stop_reason: None,
            final_text: None,
            usage: None,
            duration_ms: None,
            head: None,
            auth_failed: false,
        };

        let mut tracker = StatusTracker::default();
        tracker.on_send();

        // The completion followed at once by the reservation, as `ingest` does
        // it under one lock: net `InProgress`, and the turn still in flight, so
        // a racing send queues rather than sending.
        assert_eq!(tracker.on_event(&done), Some(SessionStatus::Completed));
        assert_eq!(tracker.on_send(), Some(SessionStatus::InProgress));
        assert!(tracker.turn_in_flight());

        // The flush delivered nothing — every queued prompt failed, or a cancel
        // emptied the queue — so the reservation is given back.
        assert_eq!(
            tracker.release_reserved_turn(),
            Some(SessionStatus::Completed)
        );
        assert!(!tracker.turn_in_flight());
    }

    /// omp's read loop can close a prompt's turn before `send_msg` gets to mark
    /// the send, and that send must not reopen it.
    #[test]
    fn a_send_already_settled_does_not_reopen_the_turn() {
        let done = AgentEventPayload::TurnCompleted {
            status: TurnStatus::Success,
            stop_reason: None,
            final_text: None,
            usage: None,
            duration_ms: None,
            head: None,
            auth_failed: false,
        };
        let mut tracker = StatusTracker::default();
        let since = tracker.epoch();
        tracker.on_event(&done);
        assert_eq!(tracker.on_send_since(since), None);
        assert_eq!(tracker.status(), SessionStatus::Completed);
        assert!(!tracker.turn_in_flight());

        let since = tracker.epoch();
        assert_eq!(tracker.on_send_since(since), Some(SessionStatus::InProgress));
    }

    /// What Stop's watchdog reads: the epoch moves on a send and on every turn
    /// edge, so a turn the CLI closed or reopened after the interrupt is left
    /// alone, and Dray's own closing payload closes the turn it is handed.
    #[test]
    fn the_epoch_moves_on_every_turn_edge_and_a_synthetic_close_ends_the_turn() {
        let mut tracker = StatusTracker::default();

        tracker.on_send();
        let at_stop = tracker.epoch();
        assert!(tracker.turn_in_flight());

        tracker.on_event(&closing_turn("aborted", None));
        assert!(!tracker.turn_in_flight());
        assert_eq!(tracker.status(), SessionStatus::Completed);
        assert_ne!(tracker.epoch(), at_stop);
    }

    /// The fixture's second turn spawns a background agent: its `result`
    /// arrives while a task is outstanding, the set drains later, and the CLI
    /// opens a promptless turn to report. The trajectory pins all of it — most
    /// importantly that the mid-flight `result` completes the turn, and that
    /// the set draining moves nothing.
    #[test]
    fn a_result_completes_the_turn_whatever_tasks_are_outstanding() {
        let mut mapper = Mapper::default();
        let mut tracker = StatusTracker::default();

        let mut transitions = vec![tracker.on_send().expect("a send starts work")];

        for line in include_str!("harness/claude_code/fixtures/multi_turn.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let Ok(Some(event)) = mapper.map(parser::parse_line(line).unwrap()) else {
                continue;
            };
            if let Some(next) = tracker.on_event(&event.payload) {
                transitions.push(next);
            }
        }

        use SessionStatus::*;
        assert_eq!(
            transitions,
            vec![
                InProgress, // the send
                Completed,  // turn 1: result with nothing outstanding
                InProgress, // turn 2 opens
                Completed,  // turn 2's result, with a background task still open
                // the task set draining is *absent*: it is not a status input
                InProgress, // the promptless report-back turn
                Completed,  // its result
            ]
        );
    }

    /// The capture that settled the rule. Background Bash and Monitor both
    /// register as `local_bash`, and a `result` lands with both still open —
    /// so the turn completes with two tasks outstanding, and the reader is not
    /// left clicking Stop to end a turn that already ended.
    #[test]
    fn a_monitor_is_a_local_bash_task_and_holds_nothing() {
        let mut mapper = Mapper::default();
        let mut tracker = StatusTracker::default();
        tracker.on_send();

        let mut kinds = Vec::new();
        let mut outstanding_at_result = None;

        for line in include_str!("harness/claude_code/fixtures/background_bash_monitor.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let Ok(Some(event)) = mapper.map(parser::parse_line(line).unwrap()) else {
                continue;
            };
            if let AgentEventPayload::BackgroundTasksChanged { tasks } = &event.payload {
                kinds.extend(tasks.iter().map(|t| t.task_type.clone()));
            }
            let next = tracker.on_event(&event.payload);
            if matches!(event.payload, AgentEventPayload::TurnCompleted { .. }) {
                outstanding_at_result = Some((next, tracker.background_task_ids().len()));
            }
        }

        assert!(!kinds.is_empty() && kinds.iter().all(|k| k == "local_bash"));
        assert_eq!(
            outstanding_at_result,
            Some((Some(SessionStatus::Completed), 2)),
            "the result completes the turn with both tasks still running"
        );
    }

    fn turn_completed() -> AgentEventPayload {
        turn_completed_auth(false)
    }

    /// A limit that refused the turn schedules the auto-continue, once. Overage
    /// in use, or a turn that finished under the report, schedules nothing: with
    /// v2.1.340 against a stand-in API, a surfaced limit can precede either end.
    #[test]
    fn only_a_blocking_limit_schedules_a_continue() {
        let limited = |using_overage| AgentEventPayload::RateLimited {
            status: Some("rejected".into()),
            resets_at: Some("2026-10-12T20:00:00.000Z".into()),
            limit_type: Some("five_hour".into()),
            overage_status: None,
            using_overage,
            overage_disabled_reason: None,
        };
        let mut tracker = StatusTracker::default();

        tracker.on_event(&limited(true));
        tracker.on_event(&turn_completed());
        assert_eq!(tracker.take_limit_reset(), None, "overage kept the turn going");

        tracker.on_event(&limited(false));
        tracker.on_event(&turn_completed());
        assert_eq!(tracker.take_limit_reset(), None, "the turn finished anyway");

        tracker.on_event(&limited(false));
        tracker.on_event(&turn_refused());
        assert_eq!(tracker.take_limit_reset().as_deref(), Some("2026-10-12T20:00:00.000Z"));
        assert_eq!(tracker.take_limit_reset(), None, "taken once");
    }

    fn turn_refused() -> AgentEventPayload {
        let mut refused = turn_completed();
        if let AgentEventPayload::TurnCompleted { status, .. } = &mut refused {
            *status = TurnStatus::Error;
        }
        refused
    }

    fn turn_completed_auth(auth_failed: bool) -> AgentEventPayload {
        AgentEventPayload::TurnCompleted {
            status: TurnStatus::Success,
            stop_reason: None,
            auth_failed,
            final_text: None,
            usage: None,
            duration_ms: None,
            head: None,
        }
    }

    /// The asymmetry between the two reasons to replace a child. A setting
    /// change defers to a background task; an auth failure cannot, since a
    /// `local_bash` task never ends and the session would stay logged out for
    /// as long as it ran.
    #[test]
    fn only_an_auth_failure_outranks_a_background_task() {
        // auth_failed, turn_in_flight, busy, settings_changed
        assert!(!respawn_needed(false, false, false, false), "nothing to do");
        assert!(
            respawn_needed(false, false, false, true),
            "an idle pick applies"
        );
        assert!(
            !respawn_needed(false, false, true, true),
            "a pick waits for the task rather than killing it"
        );
        assert!(
            respawn_needed(true, false, true, false),
            "a login does not wait for a task that may never end"
        );
        assert!(
            !respawn_needed(true, true, true, true),
            "nothing replaces a child mid-turn"
        );
    }

    /// Claude Code answers `bypass_not_launched` to Bypass on a child spawned
    /// on anything else, and that reply is never read, so only a respawn moves it.
    #[test]
    fn bypass_on_claude_code_respawns_unless_launched_on_it() {
        use ApprovalPolicy::{Auto, BypassPermissions as Bypass, Manual, Plan};
        let cc = Harness::ClaudeCode;
        for launched in [Manual, Auto, Plan] {
            assert!(!stance_in_place(cc, launched, Bypass), "{launched:?} → Bypass respawns");
            assert!(stance_in_place(cc, launched, Plan), "{launched:?} → Plan is in place");
        }
        assert!(stance_in_place(cc, Bypass, Manual), "off Bypass is in place");
        assert!(stance_in_place(cc, Bypass, Bypass), "back onto Bypass is in place");
        assert!(stance_in_place(cc, Manual, Auto));
        assert!(stance_in_place(Harness::Fx, Manual, Bypass), "only Claude Code refuses");
        assert!(!stance_in_place(Harness::Pi, Manual, Auto), "follows the caps table");
    }

    /// What makes a logged-out session curable without restarting the app. The
    /// child answers every later prompt "not logged in" from its own memory, so
    /// `send_msg` replaces it — and it must stop doing that the moment a turn
    /// completes, or every send respawns for the rest of the session.
    #[test]
    fn an_auth_failure_lasts_until_the_next_turn_completes() {
        let mut tracker = StatusTracker::default();
        assert!(!tracker.auth_failed(), "a fresh session has not failed");

        tracker.on_send();
        tracker.on_event(&turn_completed_auth(true));
        assert!(tracker.auth_failed());

        tracker.on_send();
        assert!(tracker.auth_failed(), "sending is not logging in");

        tracker.on_event(&turn_completed());
        assert!(
            !tracker.auth_failed(),
            "a turn that completed says so itself"
        );
    }

    /// The reason the two readings exist separately. A background task keeps
    /// the child from being replaced after its turn ended, but must not hold
    /// the turn: a `local_bash` task — dev server, Monitor, poll loop — may
    /// never end, and the CLI's main thread is idle meanwhile (verified against
    /// v2.1.232, a prompt written in this state is answered in under two
    /// seconds).
    /// Serving is asked only of a finished turn with shells alone behind it,
    /// and a moved task set forgets the last answer.
    #[test]
    fn serving_is_asked_of_shells_behind_a_finished_turn() {
        let task = |id: &str, kind: &str| crate::events::BackgroundTask {
            task_id: id.to_string(),
            task_type: kind.to_string(),
            description: String::new(),
        };
        let mut tracker = StatusTracker::default();
        tracker.on_send();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![task("b1", "local_bash")] });
        assert_eq!(tracker.serving_question(), None, "the turn is still running");
        tracker.on_event(&turn_completed());
        let ask = tracker.serving_question().unwrap();
        assert_eq!(ask.shells, 1);
        assert!(tracker.set_serving(ask, vec![1420]));
        assert!(!tracker.set_serving(ask, vec![1420]), "the same answer is no news");

        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![task("b1", "local_bash"), task("a1", "local_agent")],
        });
        assert_eq!(tracker.serving_question(), None, "a subagent is the agent working");
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![task("b1", "local_bash")] });
        let ask = tracker.serving_question().unwrap();
        assert!(tracker.set_serving(ask, vec![1420]), "the moved set dropped the old answer");
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![] });
        assert_eq!(tracker.serving_question(), None);
    }

    /// The idle report names each task's kind, so a dev server reads apart
    /// from a subagent.
    #[test]
    fn background_tasks_keep_their_kind() {
        let task = |id: &str, kind: &str| crate::events::BackgroundTask {
            task_id: id.to_string(),
            task_type: kind.to_string(),
            description: String::new(),
        };
        let mut tracker = StatusTracker::default();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![task("b1", "local_bash"), task("a1", "local_agent")],
        });
        assert_eq!(
            tracker.background_tasks(),
            vec![("b1".to_string(), "local_bash".to_string()), ("a1".to_string(), "local_agent".to_string())]
        );
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![] });
        assert!(tracker.background_tasks().is_empty());
    }

    /// A scan answers the set it was asked of. A turn that adds a build and
    /// ends while the scan runs leaves the same question shape behind, and the
    /// old answer must not land on it.
    #[test]
    fn a_verdict_for_a_replaced_task_set_is_dropped() {
        let shell = |id: &str| crate::events::BackgroundTask {
            task_id: id.to_string(),
            task_type: "local_bash".to_string(),
            description: String::new(),
        };
        let mut tracker = StatusTracker::default();
        tracker.on_send();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![shell("dev")] });
        tracker.on_event(&turn_completed());
        let ask = tracker.serving_question().unwrap();

        tracker.on_send();
        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![shell("build")] });
        tracker.on_event(&turn_completed());
        assert_eq!(tracker.serving_question().map(|a| a.shells), Some(1));
        assert!(!tracker.set_serving(ask, vec![5173]), "said of the dev server, not the build");
    }

    #[test]
    fn a_background_task_holds_the_child_but_not_the_turn() {
        let mut tracker = StatusTracker::default();
        tracker.on_send();

        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![crate::events::BackgroundTask {
                task_id: "b0n57ez9b".to_string(),
                task_type: "local_bash".to_string(),
                description: "sleep 300".to_string(),
            }],
        });
        assert!(tracker.turn_in_flight(), "the turn that spawned it is open");
        assert_eq!(
            tracker.background_task_ids(),
            vec!["b0n57ez9b".to_string()],
            "recorded as sent — Stop deliberately leaves it running"
        );

        assert_eq!(
            tracker.on_event(&turn_completed()),
            Some(SessionStatus::Completed),
            "the turn is over whatever the task is doing"
        );
        assert!(
            tracker.has_outstanding_work(),
            "but the child must not be replaced while it carries the task"
        );
        assert!(
            !tracker.turn_in_flight(),
            "and the main thread is idle, so a prompt goes straight out"
        );

        // Stopping it drains the set, which is what the CLI republishes. Not a
        // status change: the turn already ended.
        assert_eq!(
            tracker.on_event(&AgentEventPayload::BackgroundTasksChanged { tasks: vec![] }),
            None
        );
        assert!(!tracker.has_outstanding_work());
    }

    /// What [`SessionManager::fork`] reads. A dev server, a Monitor, a poll
    /// loop — a `local_bash` task never ends, so guarding fork on the wide
    /// reading took Fork away from that session for the rest of its life. The
    /// transcript it copies is not being appended to mid-turn here; the turn
    /// ended, and a task reporting back later opens a turn of its own.
    #[test]
    fn a_session_carrying_a_background_task_can_still_be_forked() {
        let mut tracker = StatusTracker::default();
        tracker.on_send();

        tracker.on_event(&AgentEventPayload::BackgroundTasksChanged {
            tasks: vec![crate::events::BackgroundTask {
                task_id: "b0n57ez9b".to_string(),
                task_type: "local_bash".to_string(),
                description: "pnpm dev".to_string(),
            }],
        });
        assert!(tracker.turn_in_flight(), "mid-turn, fork is refused");

        tracker.on_event(&turn_completed());
        assert!(
            tracker.has_outstanding_work(),
            "the child still carries the task, so it must not be replaced"
        );
        assert!(
            !tracker.turn_in_flight(),
            "but no model call is open, so there is no half a turn to inherit"
        );
    }

    /// The two guards on Fork are one question, and this is what keeps them so.
    /// The backend refuses on `turn_in_flight`; the sidebar disables the menu
    /// item on `status === "in_progress"`. Neither side can call the other, so
    /// the rule is stated twice — and a disabled item disagreeing with a
    /// refusal is exactly what made Fork read as broken rather than busy.
    #[test]
    fn the_fork_guard_is_the_status_the_sidebar_reads() {
        let mut mapper = Mapper::default();
        let mut tracker = StatusTracker::default();

        let check = |tracker: &StatusTracker| {
            assert_eq!(
                tracker.turn_in_flight(),
                tracker.status() == SessionStatus::InProgress,
                "the backend's fork guard and the word the sidebar reads have drifted"
            );
        };

        check(&tracker);
        tracker.on_send();
        check(&tracker);

        // The state this is all about: the turn over, tasks still running.
        let mut forkable_with_a_task_running = false;

        for line in include_str!("harness/claude_code/fixtures/background_bash_monitor.jsonl")
            .lines()
            .filter(|line| !line.trim().is_empty())
        {
            let Ok(Some(event)) = mapper.map(parser::parse_line(line).unwrap()) else {
                continue;
            };
            tracker.on_event(&event.payload);
            check(&tracker);
            forkable_with_a_task_running |=
                !tracker.turn_in_flight() && tracker.has_outstanding_work();
        }

        // Reading the finished session moves it off `Completed`, the one
        // transition that touches the status without touching the turn.
        tracker.mark_read(true);
        check(&tracker);
        assert!(
            forkable_with_a_task_running,
            "the fixture runs its turn out with both tasks outstanding, which is the case that was refused"
        );
    }


    /// Only a finished-and-unread session clears on read; selecting a running
    /// one must not stop it reading as busy. Unread is the same rule mirrored:
    /// only an idle session takes the mark back.
    #[test]
    fn mark_read_moves_only_the_resting_states() {
        let mut tracker = StatusTracker::default();
        assert_eq!(tracker.mark_read(true), None, "idle has nothing to clear");

        tracker.on_send();
        assert_eq!(tracker.mark_read(true), None, "a running session stays busy");
        assert_eq!(tracker.mark_read(false), None, "and cannot be marked unread");

        tracker.on_event(&turn_completed());
        assert_eq!(tracker.mark_read(true), Some(SessionStatus::Idle));
        assert_eq!(tracker.mark_read(true), None, "already read");

        assert_eq!(tracker.mark_read(false), Some(SessionStatus::Completed));
        assert_eq!(tracker.mark_read(false), None, "already unread");
    }

    /// Stop with a card up, and an agent that exits with one: the card goes.
    /// ACP has the client answer it `cancelled`; grok ends the turn without
    /// waiting and says nothing more, so the card stayed with dead buttons.
    #[tokio::test]
    #[cfg(unix)]
    async fn stop_and_an_exit_take_down_an_open_card() {
        use crate::harness::claude_code::permissions::PendingRequest;
        let id = format!("card-{}", Uuid::now_v7());
        let shown = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let sink = {
            let shown = shown.clone();
            Sink::new(move |_, event| shown.lock().unwrap().push(event["payload"].clone()))
        };
        let mut running = StatusTracker::default();
        running.on_send();
        let slot = child_with(manager(), &id, running).await;
        let raise = |card: &'static str| {
            let choice = |id: &str, kind: &str| crate::harness::acp::PermissionChoice {
                option_id: id.into(),
                name: id.into(),
                kind: kind.into(),
            };
            let (held, _) =
                crate::harness::acp::pending_for("grok", "c1", "bash", &[choice("y", "allow_once"), choice("n", "reject_once")], 4);
            (card.to_string(), held)
        };
        let question = PendingRequest {
            tool_use_id: "c2".into(),
            tool_name: "ask_user_question".into(),
            input: serde_json::Value::Null,
            options: HashMap::new(),
            reply: Reply::Rpc(5),
        };
        let (tx, mut wrote) = tokio::sync::mpsc::unbounded_channel();
        let (pending, status, queued, seq) = {
            let mut guard = slot.lock().await;
            let s = guard.as_mut().unwrap();
            s.harness = Harness::Grok;
            s.stdin = Transport::Grok(crate::harness::grok::GrokSession::over(crate::harness::codex::rpc::RpcClient::over(tx), "s1"));
            (s.pending_permissions.clone(), s.status.clone(), s.queued.clone(), s.seq.clone())
        };
        let down = || shown.lock().unwrap().iter().filter(|e| e["type"] == "permission_decided").count();

        pending.lock().unwrap().extend([raise("asked"), ("question".to_string(), question)]);
        manager().interrupt(&id, &sink).await.unwrap();
        assert!(pending.lock().unwrap().is_empty());
        assert_eq!(down(), 2, "{shown:?}");
        let mut replies = Vec::new();
        while let Ok(crate::harness::rpc::Outbound::Line(line)) = wrote.try_recv() {
            replies.push(serde_json::from_str::<serde_json::Value>(&line).unwrap());
        }
        assert_eq!(replies[0]["method"], "session/cancel");
        let to = |id: i64| replies.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("{id} was not answered: {replies:?}"));
        assert_eq!(to(4)["result"], json!({"outcome": {"outcome": "cancelled"}}));
        assert!(to(5)["error"].is_object());

        pending.lock().unwrap().extend([raise("as it died")]);
        settle_dead_child(&id, Harness::Grok, &seq, &status, &queued, "gone", &sink).await;
        assert!(pending.lock().unwrap().is_empty());
        assert_eq!(down(), 3, "{shown:?}");
        *slot.lock().await = None;
    }
}
