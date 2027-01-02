use crate::{
    events::ApprovalPolicy,
    harness::claude_code::commands::SlashCommand,
    models::{Effort, Model, ModelId},
    session::{manager, Harness, QueuedMessage, SendOutcome},
    sink::Sink,
    store::{SessionIndexItem, SessionSnapshot, SessionStatus},
};
use std::collections::HashMap;
#[cfg(feature = "desktop")]
use tauri::{Emitter, Manager, WindowEvent};

/// `anyhow::bail!` for a function returning [`Fail`]: `bail!` returns the bare
/// `anyhow::Error`, which does not coerce, where `?` would have converted it.
macro_rules! fail {
    ($($t:tt)*) => {
        return Err(anyhow::anyhow!($($t)*).into())
    };
}

// The server's static engine under the app's name, so the transcription
// module spells one crate whichever build it is in. See Cargo.toml.
#[cfg(all(feature = "serve", not(feature = "desktop")))]
extern crate transcribe_serve as transcribe_cpp;

pub mod about;
pub mod accounts;
mod agent_keep;
pub mod agent_updates;
pub mod agent_upkeep;
pub mod analytics;
pub mod script_errors;
pub mod apps;
pub mod attachments;
pub mod auto_continue;
pub mod binpath;
pub mod crash;
#[cfg(feature = "cef")]
#[path = "cef/cef.rs"]
pub mod cef;
// Without CEF too, so its tests run in a bare `cargo test`.
#[cfg(feature = "desktop")]
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
#[path = "browser/profiles.rs"]
pub mod browser_profiles;
// Compiled without the feature too: it needs nothing of CEF's, and that is
// what keeps its types in `events.ts` and its tests in a bare `cargo test`.
#[cfg(feature = "desktop")]
pub mod chromium;
#[cfg(all(feature = "desktop", target_os = "macos"))]
mod trackpad;
#[cfg(all(feature = "desktop", any(target_os = "linux", windows)))]
mod island;
#[cfg(feature = "desktop")]
mod cli;
#[cfg(feature = "desktop")]
mod deep_link;
// `dray browser` on a server: a headless Chromium under the same verbs the
// Mac's CEF answers. In the desktop build too, since that binary is also the
// Mac's background server. See HEADLESS-PLAN.md.
#[cfg(any(feature = "serve", feature = "desktop"))]
#[path = "headless/headless.rs"]
pub mod headless;
// Without a browser too, for the same reason: its tests need no Chromium.
#[cfg_attr(not(any(feature = "cef", feature = "serve")), allow(dead_code))]
pub mod recording;
mod local_servers;
pub mod platform;
mod process_tree;
pub mod docs;
pub mod download;
#[path = "events/events.rs"]
pub mod events;
pub mod files;
pub mod git;
pub mod idle;
pub mod github;
pub mod install_error;
pub mod tool_install;
pub mod gitlab;
#[path = "harness/harness.rs"]
pub mod harness;
#[cfg(target_os = "linux")]
pub mod ibus;
#[path = "issues/issues.rs"]
pub mod issues;
pub mod keyring;
#[path = "models/models.rs"]
pub mod models;
#[cfg(feature = "desktop")]
pub mod notifications;
pub mod orchestration;
pub mod bots;
pub mod cheap_model;
pub mod drafts;
pub mod projects;
pub mod questions;
pub mod push;
pub mod remote_reports;
pub mod remote_asks;
pub mod secrets;
pub mod vault;
pub mod vault_tries;
pub mod held_flags;
pub mod library;
pub mod routines;
#[cfg(feature = "desktop")]
pub mod quit;
#[cfg(feature = "desktop")]
pub mod launchd;
// The desktop binary is the Mac's server too, run with `--serve`.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod serve;
#[cfg(any(feature = "serve", feature = "desktop"))]
mod open_chats;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod heap;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod remote_access;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod relay;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod releases;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod tailscale;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod stalls;
#[cfg(any(feature = "serve", feature = "desktop"))]
#[path = "mcp/mcp.rs"]
pub mod mcp;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod org_link;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod dray_account;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod agent_login;
pub mod cloud_setup;
// Every server reaches other machines on its own (#760).
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod machines;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod wire;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod cloud_machine;
#[cfg(any(feature = "serve", feature = "desktop"))]
#[path = "byo_boat/byo_boat.rs"]
pub mod byo_boat;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod archive;
#[cfg(any(feature = "serve", feature = "desktop"))]
#[path = "import/import.rs"]
pub mod import;
// A client's half of the wire: the app's own, and any other built on the core.
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod boat;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod cloud;
#[cfg(feature = "desktop")]
pub mod file_picker;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod network;
#[cfg(feature = "desktop")]
mod page_batch;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod presence;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod servers;
pub mod scratch;
pub mod session;
pub mod share;
mod netwatch;
#[cfg(any(feature = "serve", feature = "desktop"))]
pub mod ssh;
pub mod settings;
pub mod sink;
#[cfg(feature = "desktop")]
pub mod star;
pub mod store;
pub mod task_pr;
pub mod terminal;
pub mod thin;
pub mod title;
#[cfg(any(feature = "serve", feature = "desktop"))]
#[path = "transcription/transcription.rs"]
pub mod transcription;
mod untracked;
#[cfg(feature = "desktop")]
pub mod updater;
#[cfg(all(feature = "desktop", target_os = "linux"))]
mod web_storage;

/// Whether this is a `tauri dev` build. Always false off the desktop: the dev
/// split exists so a dev app can run beside the release one, and a server
/// gets the same through `DRAY_HOME`.
pub fn is_dev() -> bool {
    #[cfg(feature = "desktop")]
    let dev = tauri::is_dev();
    #[cfg(not(feature = "desktop"))]
    let dev = false;
    dev
}

pub(crate) static SERVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this process is a server — `dray-serve`, or the app's binary run
/// as the Mac's background server — rather than the app with a window. One
/// binary is both on a Mac, so this is a reading at runtime, not a feature.
pub fn is_server() -> bool {
    SERVER.load(std::sync::atomic::Ordering::Relaxed)
}

/// Spawns onto the async runtime from anywhere, including a thread that is
/// not one of its workers — CEF's main thread calls `analytics::track`.
/// Tauri's runtime is global for that reason.
///
/// The server's is not, and one caller there is off it: the panic hook reports
/// through here from whichever thread panicked. `tokio::spawn` panics with no
/// runtime entered, and a panic inside the hook aborts the process — every
/// running agent with it — so such a task is dropped instead.
pub fn spawn<F>(task: F)
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    #[cfg(feature = "desktop")]
    tauri::async_runtime::spawn(task);
    #[cfg(not(feature = "desktop"))]
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(task);
    }
}

/// A command's failure as the frontend sees it: the outermost message, as a
/// string. `anyhow::Error` cannot cross the bridge itself, and the alternative
/// was a wrapper per command mapping it to `String`. Converts both ways, so a
/// function returning this still reads as `anyhow` to every caller in the crate.
pub struct Fail(anyhow::Error);

impl From<anyhow::Error> for Fail {
    fn from(e: anyhow::Error) -> Self {
        Self(e)
    }
}

impl From<Fail> for anyhow::Error {
    fn from(f: Fail) -> Self {
        f.0
    }
}

impl std::fmt::Debug for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl serde::Serialize for Fail {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.to_string())
    }
}

/// Makes aws-lc-rs the process's rustls provider, for X25519MLKEM768 on
/// every connection that takes the default: reqwest, the updater, `wss://`.
/// Called first thing in `main`, since the first install wins.
pub fn install_tls() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// The app's one HTTP client, shared because a `Client` owns the connection
/// pool. No timeout here: each caller sets its own on the request. Every
/// request goes through it, never `reqwest::Client::new()` or `reqwest::get`:
/// `reqwest` is built with `rustls-no-provider` and panics building a client
/// before a provider is installed.
pub fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();

    CLIENT.get_or_init(|| {
        install_tls();
        reqwest::Client::builder()
            .user_agent(about::user_agent())
            .build()
            .expect("reqwest client")
    })
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn send_msg(
    session_id: &str,
    prompt: &str,
    attachment_paths: Vec<String>,
    // Deserialized straight into the enum rather than matched off a string: the
    // wire spelling is `Harness`'s own `snake_case`, so a third arm here was a
    // third list to keep in step and its failure was one word — "invalid
    // harness" — for a name the enum could have named.
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: &str,
    branch: Option<&str>,
    use_worktree: bool,
    worktree_name: Option<&str>,
    // A draft `dray draft new --base` saved, opened and sent from the
    // composer. `None` for everything else the composer sends.
    base_ref: Option<&str>,
    is_new_session: bool,
    // Issues a task is started *for*, from the issues page: named here so the
    // task is filed under them, where a `#` tag in the text only mentions.
    issue_ids: Option<Vec<String>>,
    // Where the reader typed it, handed to the agent beside the prompt. Absent
    // from a client older than the tag, and from a button's prompt.
    device: Option<session::Device>,
    // The client's clock with its offset, told to a bot alone.
    sent_at: Option<String>,
    // The message or open question this replies to, from the composer's quote.
    reply_to: Option<events::ReplyRef>,
    // The client's composer opened a bot on its `firstPick`, so what it sends
    // is the reader's own. Absent from a phone or an older app, which send
    // their defaults with the bot's pick never shown.
    first_pick_shown: Option<bool>,
    // A new session started from a saved draft, which stays on the list if the
    // start fails.
    from_draft: Option<bool>,
    sink: Sink,
) -> Result<SendOutcome, Fail> {
    // The tolerant `Deserialize` reads a name this build doesn't know as
    // `Other`, which is right off the index and wrong here: this is the
    // composer naming a harness to *start*, so an unknown one is a caller
    // error rather than a session some other build wrote.
    if !harness.names_a_cli() {
        fail!("invalid harness");
    }

    // Reported here rather than inside `SessionManager::send_msg`, which is the
    // chokepoint for *prompts* and not for people: the orchestration socket
    // reaches that function directly, both to relay a `dray session send` and
    // to start a session `dray session new` asked for, and an agent finishing
    // at 3am would mark the day active with nobody in the room. Only a client
    // somebody is typing into reaches this command — the app, the island, a
    // phone — so getting here means somebody pressed send. Not for another
    // Mac's app sending here: that reader was active on their own install, not
    // this one.
    // A phone from before its hello named its kind still says its device.
    let client = analytics::client().or_else(|| device.and_then(analytics::Client::of_device));
    if analytics::client().is_none() {
        analytics::client_used(client, "send_msg", &serde_json::Value::Null);
    }
    if !analytics::client_counts() {
        analytics::active_day_from(client);
    }

    let kept = match is_new_session && first_pick_shown != Some(true) {
        true => bots::bot_at(cwd).await.and_then(|b| b.first_pick),
        false => None,
    };
    let (harness, model, effort, permission_mode, fast) = match kept {
        Some(p) => (p.harness, p.model, p.effort, orchestration::stance_on(p.harness, permission_mode), false),
        None => (harness, model, effort, permission_mode, fast),
    };

    // A draft keeps its base as written, a session id among the spellings, so
    // it is resolved here the way `dray draft start` resolves it. The worktree
    // branch picker sends its branch here too, so the two follow one set of
    // rules.
    let base = match base_ref {
        Some(base) if is_new_session => Some(orchestration::resolve_base(base, cwd).await?),
        _ => None,
    };

    // A bot's chat runs in its folder, its tasks elsewhere: only the chat is
    // told the time, a bot being the one that keeps track of the reader's day.
    let origin = match device {
        Some(device) => {
            let dir = match is_new_session {
                true => None,
                false => store::get_session_index_item(session_id).await.ok().flatten().map(|i| i.cwd),
            };
            let in_chat = bots::bot_at(dir.as_deref().unwrap_or(cwd)).await.is_some();
            let sent_at = sent_at.as_deref().filter(|_| in_chat);
            Some(session::Origin::new(device, sent_at, chrono::Local::now().date_naive()))
        }
        None => None,
    };
    let origin = match (origin, reply_to) {
        (Some(origin), reply) => Some(session::Origin { reply, client, ..origin }),
        (None, reply) if reply.is_some() || client.is_some() => {
            Some(session::Origin { device: session::Device::Other, time: None, reply, client })
        }
        (None, _) => None,
    };

    // The session reports its start inside, so it learns its source there.
    let sending = manager()
        .send_msg(
            session_id,
            prompt,
            &attachment_paths,
            // Empty from the composer, which tags its issues in the prompt
            // text. The issues page names the one it starts a task for, as
            // `--issue` on the CLI does, since a start is not a mention.
            issue_ids.as_deref().unwrap_or_default(),
            harness,
            model,
            effort,
            permission_mode,
            fast,
            cwd,
            branch,
            use_worktree,
            worktree_name,
            base.as_ref(),
            is_new_session,
            // The composer never has a parent, and its prompts are the user's
            // own; only the orchestration socket sets either — or hides one.
            None,
            false,
            None,
            None,
            origin,
            None,
            &sink,
        );
    let outcome = match analytics::CLIENT.scope(client, sending).await {
        Ok(outcome) => outcome,
        Err(e) => {
            // No `session_deleted`: the app reads the row's absence off this
            // error, and may retry under the same id.
            if is_new_session && from_draft == Some(true) {
                manager().undo_start(session_id).await;
                return Err(e.into());
            }
            if !e.is::<session::KeptInChat>() {
                return Err(e.into());
            }
            let kept = session::kept_outcome(session_id, is_new_session).await?;
            if let Some(snap) = &kept.snapshot {
                sink.emit(orchestration::SESSION_CREATED, &snap.index_item).ok();
            }
            return Ok(kept);
        }
    };
    if !analytics::client_counts() {
        analytics::message_sent(session_id.to_string());
    }
    // The new entry rides back to the caller alone, so every other client — the
    // app beside an Island or a phone that started it — hears of it as `dray new`'s
    // sessions are heard of. The caller's own copy replaces itself.
    if let Some(snap) = &outcome.snapshot {
        sink.emit(orchestration::SESSION_CREATED, &snap.index_item).ok();
    }
    Ok(outcome)
}

/// Starts a session on a pull request's own branch, from the pull requests
/// page, in a tree Dray checks out on the head so the agent's push updates that
/// PR. With `bot`, it is that bot's task instead: hidden under its chat, on
/// the chat's own agent and picks, reporting back like a task the bot started,
/// and the bot is told the reader started it.
///
/// Its own command rather than a field on `send_msg`, so a server older than
/// the page answers `unknown command` before anything is made, instead of
/// ignoring the head and forking from the default branch.
#[cfg_attr(feature = "desktop", tauri::command)]
#[allow(clippy::too_many_arguments)]
async fn start_pr_session(
    session_id: String,
    prompt: String,
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: String,
    pr_head: git::PrHead,
    pr_number: u64,
    bot: Option<String>,
    sink: Sink,
) -> Result<store::SessionIndexItem, Fail> {
    if !harness.names_a_cli() {
        fail!("invalid harness");
    }
    if !analytics::client_counts() {
        analytics::active_day_from(analytics::client());
    }

    let (parent, harness, model, effort, permission_mode, fast) = match bot.as_deref() {
        Some(key) => {
            let bot = bots::find_bot(key).await?;
            let Some(chat) = bots::chat_of(&bot).await else {
                fail!("{} has no chat yet. Write to it once, then send it the pull request.", bot.name);
            };
            // A task inherits its bot's agent and picks, as one the bot starts
            // with `dray session new` does.
            (Some(chat.session_id), chat.harness, chat.model, chat.effort, chat.permission_mode, chat.fast)
        }
        None => (None, harness, model, effort, permission_mode, fast),
    };

    // Ours where a task of this checkout already recorded the branch: its
    // unpushed commits are work to carry on from, not a stale copy.
    let mut pr_head = pr_head;
    pr_head.ours = store::read_index()
        .await
        .unwrap_or_default()
        .iter()
        .any(|i| i.project_path == cwd && i.branch.as_deref() == Some(pr_head.branch.as_str()));
    let held = git::branch_checked_out(&cwd, &pr_head.branch).await;
    let remote = git::remote_for(&cwd, &pr_head.repo).await.unwrap_or_else(|| "origin".into());
    let prompt = with_push_line(&prompt, &pr_head.branch, &remote, held);

    let outcome = manager()
        .send_msg(
            &session_id,
            &prompt,
            &[],
            &[],
            harness,
            model,
            effort,
            permission_mode,
            fast,
            &cwd,
            None,
            true,
            None,
            Some(&git::Base::Pr(pr_head)),
            true,
            parent.as_deref(),
            parent.is_some(),
            None,
            None,
            // No device to name, only the client kind its first turn counts by.
            session::Origin::of_client(analytics::client()),
            None,
            &sink,
        )
        .await;
    let outcome = match outcome {
        Err(e) if e.is::<session::KeptInChat>() => session::kept_outcome(&session_id, true).await?,
        sent => sent?,
    };
    let Some(item) = outcome.snapshot.map(|s| s.index_item) else {
        fail!("the session started but returned no index entry");
    };
    sink.emit(orchestration::SESSION_CREATED, &item).ok();
    if parent.is_some() {
        // Named by number alone: the note is a list the bot trusts, and the
        // title, read off the prompt's first line, carries the PR's own, which
        // is the PR author's words. So would the branch.
        let named = store::SessionIndexItem { title: format!("PR #{pr_number}"), ..item.clone() };
        bots::note_since(&named, format!("the user started it on PR #{pr_number} from the pull requests page"), None, &sink)
            .await;
    }
    Ok(item)
}

/// The page's prompt with how this task pushes put after its first paragraph,
/// the PR's header. Said here, not by the page: only the server knows whether
/// another tree holds the branch, which leaves this one detached
/// ([`git::PrTree::Detached`]) and pushing by `HEAD:<branch>`.
fn with_push_line(prompt: &str, branch: &str, remote: &str, held: bool) -> String {
    let line = if held {
        format!(
            "Another task has {branch} checked out, so this tree is detached at its tip. Commit here and push with \
             `git push {remote} HEAD:{branch}` to update the pull request; do not open another. If the push is refused, \
             fetch and rebase onto {remote}/{branch} first."
        )
    } else {
        format!("This tree is on {branch}, the pull request's own branch. Push to it to update the pull request; do not open another.")
    };
    match prompt.split_once("\n\n") {
        Some((header, rest)) => format!("{header}\n\n{line}\n\n{rest}"),
        None => format!("{prompt}\n\n{line}"),
    }
}

/// Which agents can actually be run on this machine, and what to say about
/// one that can't.
///
/// Read when the composer mounts, so an agent with no CLI behind it is marked
/// before anybody writes a prompt for it. The resolution is cached in
/// `binpath`, so this is a filesystem check on the first call and free after —
/// but the first call can spawn a login shell, hence `async` and hence a
/// command rather than something the picker computes per render.
///
/// The cure travels with the answer. A row saying "not installed" and nothing
/// else is the errno reworded; naming the command and the page is the whole
/// point of asking.
/// Readies a warm agent for the reader's next new thread on these picks, or
/// with `worktree` their next task. See [`session::prewarm`].
#[cfg_attr(feature = "desktop", tauri::command)]
async fn prewarm_session(
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: String,
    worktree: Option<bool>,
) -> Result<(), Fail> {
    session::prewarm(harness, &model, effort, permission_mode, fast, &cwd, worktree.unwrap_or(false)).await?;
    Ok(())
}

/// Stops the warm agent held for a new thread in `cwd`: the reader stopped
/// writing it.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn drop_prewarm(cwd: String) {
    harness::warm::drop_in(&cwd).await;
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn agent_availability(sink: Sink) -> Vec<AgentAvailability> {
    let mut out = Vec::new();
    for harness in harness::Harness::ALL {
        let (reason, curable) = unavailable_reason(harness).await;

        out.push(AgentAvailability {
            harness,
            available: binpath::agent_available(harness).await,
            label: harness.label().to_string(),
            reason,
            // None where there is no command, as for fx on Windows: the notice
            // then offers the docs alone rather than copying nothing.
            install_command: (curable && !harness.install_command().is_empty())
                .then(|| harness.install_command().to_string()),
            docs_url: curable.then(|| harness.docs_url().to_string()),
            login_command: accounts::notice_login_command(harness).to_string(),
            login_hint: harness.login_hint().map(str::to_string),
            acp: None,
        });
    }
    for agent in harness::acp_agent::list().await {
        let harness = agent.harness();
        let installed = harness::acp_agent::installed(&agent).await;
        let known = harness::acp_agent::options::known(&agent.id);
        if installed && known.is_none() {
            // Learnt once per process, then said again on the event.
            let (id, sink) = (agent.id.clone(), sink.clone());
            tokio::spawn(async move {
                if harness::acp_agent::options::offered(&id).await.is_some() {
                    harness::acp_agent::notify_changed(&sink);
                }
            });
        }
        let mut command = vec![agent.command.clone()];
        command.extend(agent.args.iter().cloned());
        out.push(AgentAvailability {
            harness,
            available: installed,
            label: agent.label.clone(),
            reason: format!("{} isn't on this machine anymore. Remove it and add it again.", agent.label),
            install_command: None,
            docs_url: None,
            login_command: String::new(),
            login_hint: None,
            acp: Some(AcpInfo {
                icon: agent.icon.clone(),
                command: if agent.from_registry { None } else { Some(command.join(" ")) },
                version: agent.version.clone(),
                stances: known
                    .as_ref()
                    .map(harness::acp_agent::options::stances)
                    .unwrap_or_else(|| vec![ApprovalPolicy::Manual, ApprovalPolicy::BypassPermissions]),
                sign_in: harness::acp_agent::auth::methods(&agent.id).into_iter().filter(|m| m.runnable()).collect(),
                signed_out: harness::acp_agent::auth::signed_out(&agent.id),
            }),
        });
    }
    out
}

/// What the app draws for an agent added over ACP.
#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
struct AcpInfo {
    /// The registry's icon as a `data:` URL.
    icon: Option<String>,
    /// The command a custom agent runs, as typed.
    command: Option<String>,
    version: Option<String>,
    /// The stances it can honour, read off the modes it offers.
    stances: Vec<ApprovalPolicy>,
    /// The ways it offers to be signed in that Dray can run.
    sign_in: Vec<harness::acp_agent::auth::AuthMethod>,
    /// It last said it needs signing in on this machine.
    signed_out: bool,
}

/// What a sign-in asks of the app: a line to run in a terminal on this
/// machine, or nothing where the agent signed itself in.
#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
struct AcpSignIn {
    command: Option<String>,
}

/// The ACP registry's agents this machine can install.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_registry() -> Result<Vec<harness::acp_agent::registry::RegistryAgent>, Fail> {
    Ok(harness::acp_agent::registry::agents().await?)
}

/// Installs a registry agent here and adds it.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_agent_add(sink: Sink, id: String) -> Result<harness::acp_agent::AcpAgent, Fail> {
    let agent = harness::acp_agent::registry::install(&id).await?;
    harness::acp_agent::save(agent.clone()).await?;
    harness::acp_agent::options::forget(&agent.id);
    harness::acp_agent::notify_changed(&sink);
    Ok(agent)
}

/// Adds a command the reader typed, once it answers ACP's handshake.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_agent_add_custom(sink: Sink, command: String) -> Result<harness::acp_agent::AcpAgent, Fail> {
    let agent = harness::acp_agent::driver::check_custom(&command).await?;
    harness::acp_agent::save(agent.clone()).await?;
    harness::acp_agent::options::forget(&agent.id);
    harness::acp_agent::notify_changed(&sink);
    Ok(agent)
}

/// The agents added on this machine, as their list file holds them.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_agents() -> Vec<harness::acp_agent::AcpAgent> {
    harness::acp_agent::list().await
}

/// Adds an agent another machine added, under its own id, for a task placed here.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_agent_adopt(sink: Sink, agent: harness::acp_agent::AcpAgent) -> Result<harness::acp_agent::AcpAgent, Fail> {
    let agent = harness::acp_agent::adopt(agent).await?;
    harness::acp_agent::notify_changed(&sink);
    Ok(agent)
}

/// Signs an added agent in by one of its own methods, on this machine.
#[cfg_attr(feature = "desktop", tauri::command)]
///
/// A terminal method runs in terminal `n` of `row` (a session, or `home` one
/// at this machine's home), opened here so the app only has to show it.
async fn acp_agent_sign_in(
    sink: Sink,
    id: String,
    method: Option<String>,
    row: Option<String>,
    home: bool,
    n: Option<u32>,
) -> Result<AcpSignIn, Fail> {
    let agent = harness::acp_agent::find(&id).await?;
    // A machine that never ran the agent has no method list yet.
    if harness::acp_agent::auth::methods(&id).is_empty() {
        let _ = harness::acp_agent::driver::probe(&id).await;
    }
    let methods = harness::acp_agent::auth::methods(&id);
    let found = match &method {
        Some(m) => methods.into_iter().find(|f| &f.id == m),
        None => methods.iter().find(|f| f.kind == "terminal").or_else(|| methods.iter().find(|f| f.runnable())).cloned(),
    };
    let Some(found) = found.filter(|m| m.runnable()) else {
        return Err(anyhow::anyhow!("{} offers no sign-in Dray can run", agent.label).into());
    };
    if found.kind == "terminal" {
        let line = harness::acp_agent::driver::sign_in_line(&agent, &found).await?;
        if let Some(row) = row {
            let n = n.unwrap_or(1);
            terminal::terminal_open(row.clone(), home, n, 30, 100, sink.clone()).await.map_err(anyhow::Error::msg)?;
            terminal::terminal_write(row, home, n, format!("{line}\r")).await.map_err(anyhow::Error::msg)?;
        }
        harness::acp_agent::auth::watch(id, sink);
        return Ok(AcpSignIn { command: Some(line) });
    }
    harness::acp_agent::driver::authenticate(&agent, &found.id).await?;
    // The models read signed out may be none; read them again now.
    let offered = harness::acp_agent::driver::probe(&id).await.unwrap_or_default();
    harness::acp_agent::auth::landed(&id, offered, &sink);
    Ok(AcpSignIn { command: None })
}

/// Takes an added agent off this machine.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn acp_agent_remove(sink: Sink, id: String) -> Result<(), Fail> {
    harness::acp_agent::remove(&id).await?;
    harness::acp_agent::notify_changed(&sink);
    Ok(())
}

/// What to say about an agent that cannot run, and whether the install command
/// is what fixes it.
///
/// Two answers, each with its own cure. A CLI that is not on the machine — or
/// a Codex too old to speak `app-server`, which resolves the same way — is
/// fixed by the installer, so the buttons ride along. One that is installed
/// draws the sentence alone, since an installer for a CLI sitting right there
/// cures nothing; every harness in `Harness::ALL` is drivable today, so that
/// one is built for each installed agent and drawn for none.
async fn unavailable_reason(harness: harness::Harness) -> (String, bool) {
    let label = harness.label();

    // Asked first: a CLI that is not on the machine is missing whatever this
    // build could do with it, and the install command is the answer.
    if !binpath::agent_installed(harness).await {
        return (
            format!("{label} isn't installed, so this session can't start."),
            true,
        );
    }

    (format!("Dray can't run {label} sessions yet."), false)
}

#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
struct AgentAvailability {
    harness: harness::Harness,
    available: bool,
    label: String,
    /// The sentence the composer's notice draws. Built here for the reason the
    /// cure travels with the answer: a row saying "unavailable" and nothing
    /// else is the errno reworded.
    reason: String,
    /// What fixes it, where installing is what fixes it. `None` where the CLI
    /// is not the problem, so the notice draws no buttons rather than buttons
    /// that change nothing.
    install_command: Option<String>,
    docs_url: Option<String>,
    /// Read by a different notice from the two fields above it: those cure a
    /// CLI that is missing, this cures one that is logged out. Both are facts
    /// about the harness rather than about the machine, so they ride one read.
    login_command: String,
    /// What is left to do once `login_command` has run, for a harness whose
    /// command is not the whole cure. `None` for the two whose command is.
    login_hint: Option<String>,
    /// Set for an agent added over ACP, `None` for a built-in.
    acp: Option<AcpInfo>,
}

/// The models a harness can run here.
///
/// Async because one harness's answer is not a table: pi is multi-provider, so
/// its list depends on which providers the reader has logged into and only pi
/// can say. That read is cached and cheap after the first, and it answers empty
/// rather than erroring — a reader with no provider configured is in an
/// ordinary state, and the picker draws its own empty row for it.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn list_models(sink: Sink, harness: Option<harness::Harness>) -> Vec<Model> {
    // Defaulted rather than required so a caller that predates the second
    // harness still gets the list it always got.
    match harness.unwrap_or(harness::Harness::ClaudeCode) {
        harness::Harness::Pi => harness::pi::models::list().await,
        harness::Harness::Omp => harness::omp::models::list().await,
        harness::Harness::Fx => {
            harness::fx::models::check_table(&sink).await;
            harness::fx::models::list().await
        }
        harness::Harness::Grok => harness::grok::models::list().await,
        harness::Harness::OpenCode => harness::opencode::models::list().await,
        harness::Harness::Antigravity => harness::antigravity::models::list().await,
        harness::Harness::Codex => harness::codex::models::list().await,
        harness::Harness::ClaudeCode => harness::claude_code::models::list(&sink).await,
        harness::Harness::Acp(id) => match harness::acp_agent::options::offered(id).await {
            Some(offered) => harness::acp_agent::options::models(&offered),
            None => Vec::new(),
        },
        other => models::models_for(other),
    }
}

/// Drops pi's cached model list, so the next read asks pi again.
///
/// For the refresh a reader asks for by hand: they have just logged a provider
/// in, and waiting out the freshness window would read as the list being wrong.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn refresh_models() {
    harness::pi::models::forget();
    harness::omp::models::forget();
    // Not just `forget`: fx serves the subscription providers from static
    // tables, so dropping the cache alone would still answer from a table. A
    // manual Refresh means "ask fx again", so probe the active provider now.
    harness::fx::models::refresh().await;
    // grok's is one `initialize` on a throwaway child, so the next read simply
    // asks again.
    harness::grok::models::forget();
    harness::opencode::models::forget();
    harness::antigravity::models::forget();
    for agent in harness::acp_agent::list().await {
        harness::acp_agent::options::forget(&agent.id);
    }
    harness::codex::models::forget();
    harness::claude_code::models::forget();
}

/// Switches fx's active provider, which is what its model list is drawn from.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_fx_provider(provider: String) -> Result<(), String> {
    harness::fx::models::set_provider(&provider)
        .await
        .map_err(|e| format!("{e:#}"))
}


/// Reports a feature whose only chokepoint is in the frontend.
///
/// The backend reports its own — this exists for the handful, like the handoff
/// row's buttons, where the thing being measured is a click handler and nothing
/// in Rust can see it happen. Consent and the install id are still read inside
/// [`analytics::track`], so a call from the webview cannot report anything a
/// call from here would not.
///
/// Takes the feature as a `String` and does not validate it. The only caller is
/// this app's own frontend, and a list of permitted names here would be a
/// second copy of one the call sites already are. `target` is the one property
/// it carries, and it is an enum so the webview can only ever send its two
/// words — never a URL or a host.
#[cfg_attr(feature = "desktop", tauri::command)]
fn track_feature(feature: String, target: Option<BrowserTarget>) {
    let mut props = serde_json::json!({ "feature": feature });
    if let Some(target) = target {
        props["target"] = serde_json::json!(target);
    }
    analytics::track("feature_used", props);
}

/// What a page the reader opened in Dray's browser was, as `browser_open`
/// reports it: a dev server on this machine or its network, or anything else.
#[derive(serde::Deserialize, serde::Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum BrowserTarget {
    Localhost,
    Site,
}

/// The slash commands available in a directory, for the harness that will run
/// there. Cached per directory in the backend, so the composer may call this
/// whenever the project or the harness changes.
///
/// The harness is what makes this answer anything true. Every picker used to be
/// filled from Claude Code's `initialize` whatever the session ran on, so a pi
/// session offered `/compact`, `/dataviz` and 145 others pi has never heard of
/// — and typing one sent it as a prompt, because pi expands no command it does
/// not know.
///
/// Codex and fx answer with their **skills**, since the rest of what each draws
/// behind a slash is TUI actions Dray already owns in its chrome. Codex is asked
/// (`skills/list`); fx publishes nothing on the wire at all, so its roots are
/// walked on disk. Only `Other` answers none, which is the honest picker for a
/// CLI this build has never heard of.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn list_slash_commands(cwd: &str, harness: Harness) -> Result<Vec<SlashCommand>, Fail> {
    Ok(match harness {
        Harness::ClaudeCode => harness::claude_code::commands::list_commands(cwd).await?,
        Harness::Pi => harness::pi::commands::list_commands(cwd).await,
        Harness::Omp => harness::omp::commands::list_commands(cwd).await,
        Harness::Codex => harness::codex::commands::list_commands(cwd).await,
        Harness::Fx => harness::fx::commands::list_commands(cwd).await,
        // grok's list is the *wire's* — its own built-ins plus every skill it
        // found, published once a session opens — so it is read out of what a
        // live session last said rather than probed for. A directory no grok
        // session has run in answers an error, which the picker reads as a
        // probe that has not landed: the menu stays shut rather than claiming
        // grok has no commands. See `harness/grok/commands.rs`.
        Harness::Grok => harness::grok::commands::list_commands(cwd).await?,
        // grok's shape: the wire's list, cached once a session opens.
        Harness::OpenCode => harness::opencode::commands::list_commands(cwd).await?,
        // Published with a session's first prompt, so borrowed from the last
        // folder that published until this one has.
        Harness::Antigravity => harness::antigravity::commands::list_commands(cwd).await?,
        // The wire's list once a session opens, probed for a folder with none.
        Harness::Acp(id) => harness::acp_agent::commands::list_commands(id, cwd).await?,
        Harness::Other(_) => Vec::new(),
    })
}

/// The committed side of the repo view's uncommitted list. Paired with a `None`
/// head on [`changes_since`], which snapshots the working tree to answer — so
/// the two together are "what have I changed but not committed".
///
/// Takes an owned `cwd` where every command around it borrows: an async command
/// with a borrowed argument has to return `Result`, and this cannot fail — a
/// `Result` here would be a lie the caller then has to handle.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn head_tree(cwd: String) -> Option<String> {
    git::head_tree(&cwd).await
}

#[cfg_attr(feature = "desktop", tauri::command)]
async fn work_status(cwd: String) -> git::WorkStatus {
    git::work_status(&cwd).await
}

/// One session's index entry, settled or not. The frontend holds one side of
/// the settled split, so a notice about a session on the other side asks here.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn session_index_item(session_id: &str) -> Result<Option<SessionIndexItem>, Fail> {
    Ok(store::get_session_index_item(session_id).await?)
}

/// Whether settling or deleting this session leaves its hidden children
/// running: a bot's task does. Asked before the act by a client holding a
/// child on another server, which the act here cannot reach.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn session_keeps_children(session_id: &str) -> Result<bool, Fail> {
    Ok(match store::get_session_index_item(session_id).await? {
        Some(item) => bots::keeps_children(&item).await,
        None => false,
    })
}

/// What removing this session's worktree would cost, for the dialog that asks.
///
/// Answers for a session with no worktree too — an all-zero, `exists: false`
/// reading — so the caller has one shape to render rather than a null to
/// branch on.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn worktree_disposition(session_id: &str) -> Result<git::WorktreeDisposition, Fail> {
    Ok(match store::get_session_index_item(session_id).await? {
        Some(item) => session::worktree_cost(&item).await?,
        None => git::WorktreeDisposition::default(),
    })
}

/// Deletes the session's worktree and its branch, and moves the session to its
/// project root. The session, its transcript and its log all survive.
///
/// Returns the relocated index entry so the frontend replaces its row from
/// what the disk holds rather than from what it hoped the write would do —
/// `set_session_flags` makes the same bargain.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn remove_session_worktree(
    session_id: &str,
) -> Result<SessionIndexItem, Fail> {
    Ok(manager().remove_worktree(session_id).await?)
}

/// The reader's rename: written, locked against later generated titles, and
/// announced on `session_title` like any other title so every row follows.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn rename_session(session_id: String, title: String, sink: Sink) -> Result<(), Fail> {
    let title = title.trim().to_string();
    if title.is_empty() {
        return Err(anyhow::anyhow!("A session title cannot be empty").into());
    }
    if store::rename_session(&session_id, &title).await?.is_some() {
        let event = title::SessionTitleEvent { session_id, title, title_locked: true };
        if let Err(e) = sink.emit("session_title", &event) {
            eprintln!("[rename emit err] {e}");
        }
    }
    Ok(())
}

/// Writes the flags, and on settle stops the session — child, its process
/// tree, browser tabs. The stop is best-effort and after the write: the flag
/// has landed either way, and failing the command would tell the frontend a
/// settle that happened did not. A settle mid-turn is refused: the sidebar's
/// own check reads a status that can be a send behind (#2123).
#[cfg_attr(feature = "desktop", tauri::command)]
async fn set_session_flags(
    session_id: &str,
    archived: Option<bool>,
    pinned: Option<bool>,
    hidden: Option<bool>,
    aside: Option<bool>,
    sink: Sink,
) -> Result<Option<SessionIndexItem>, Fail> {
    write_session_flags(session_id, archived, pinned, hidden, aside, MidTurn::Refuse, sink).await
}

/// What a settle does about a turn running in the session it settles.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MidTurn {
    /// Refused, for the reader's settle and `dray session settle`.
    Refuse,
    /// Stopped, for a settle that must land whatever runs: a bot deleted.
    Stop,
}

/// [`set_session_flags`], naming what a turn running in the session does to
/// a settle.
pub(crate) async fn write_session_flags(
    session_id: &str,
    archived: Option<bool>,
    pinned: Option<bool>,
    hidden: Option<bool>,
    aside: Option<bool>,
    mid_turn: MidTurn,
    sink: Sink,
) -> Result<Option<SessionIndexItem>, Fail> {
    // Held across the flag write alone: a send waits on it, then finds the
    // session settled. Dropped before anything below takes the lock again.
    let idle = match (archived, mid_turn) {
        (Some(true), MidTurn::Refuse) => Some(manager().lock_idle(session_id).await?),
        _ => None,
    };
    // Read first: settling an already settled session from an older chat must
    // not reach the chat the bot moved on to.
    let was_open = archived == Some(true)
        && store::get_session_index_item(session_id).await?.is_some_and(|i| !i.archived);
    let updated = store::set_session_flags(session_id, archived, pinned, hidden, aside).await?;
    drop(idle);
    if updated.is_none() {
        return Ok(None);
    }
    // A hidden child settles and unsettles with its parent, since nothing on
    // screen lists it. Here off the whole index, where the frontend
    // holds one side of the split and can miss a child on the other.
    let mut settling = vec![session_id.to_string()];
    // A bot chat that switched agent spans several sessions, and settling it
    // settles them all: left open, the previous one would be the chat again.
    if was_open {
        if let Some(item) = &updated {
            for id in bots::rest_of_chat(item).await {
                store::set_session_flags(&id, Some(true), None, None, None).await?;
                settling.push(id);
            }
        }
    }
    // A bot's task is the exception: its sub-tasks keep running and report to
    // whatever above it is still live.
    let mut adopted = Vec::new();
    if let Some(archived) = archived {
        let keeps = match &updated {
            Some(item) => bots::keeps_children(item).await,
            None => false,
        };
        for id in settling.clone() {
            if keeps && id == session_id {
                adopted = store::readopt(&id, None).await?;
            } else {
                settling.extend(store::archive_hidden_descendants(&id, archived).await?);
            }
        }
    }
    // The answer reaches the caller alone, and a server has other clients.
    // Ahead of the stop, which can take seconds.
    orchestration::announce_change(&[settling.as_slice(), adopted.as_slice()].concat(), &sink).await;
    if archived == Some(true) {
        for id in &settling {
            // Its shells go with it, and the dev servers they were running.
            terminal::close_session(id, &sink).await;
            if let Err(e) = manager().settle(id).await {
                eprintln!("could not stop settled session {id}: {e}");
            }
        }
    }
    Ok(updated)
}

/// Removes a session for good: its child, its index entry, and its log. `false`
/// means the index never held the id, which the sidebar treats the same as a
/// success — either way the row it was asked to remove is gone.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn delete_session(
    session_id: &str,
    sink: Sink,
) -> Result<bool, Fail> {
    // A bot's task leaves its sub-tasks running, adopted by what is live above
    // it. Adopted first, while the parent's title is still there to name.
    let keeps = match store::get_session_index_item(session_id).await? {
        Some(item) => bots::keeps_children(&item).await,
        None => false,
    };
    let adopted = match keeps {
        true => store::readopt(session_id, Some(session_id)).await?,
        false => Vec::new(),
    };
    // Its tasks on other machines are tracked here under its id, not adopted.
    #[cfg(any(feature = "serve", feature = "desktop"))]
    let remote = match keeps {
        true => match store::get_session_index_item(session_id).await? {
            Some(item) => match store::live_ancestor(&item).await? {
                Some(above) => remote_reports::retarget(session_id, &above.session_id).await?,
                None => Vec::new(),
            },
            None => Vec::new(),
        },
        false => Vec::new(),
    };
    terminal::close_session(session_id, &sink).await;
    let deleted = manager().delete(session_id, !keeps, &sink).await;
    // A delete that failed before the entry went leaves the parent live, and
    // its children back under it. One that failed after keeps the adoption.
    let survived = deleted.is_err() && store::get_session_index_item(session_id).await.ok().flatten().is_some();
    let adopted = match (survived, keeps) {
        (true, true) => {
            #[cfg(any(feature = "serve", feature = "desktop"))]
            if let Err(e) = remote_reports::reparent(&remote, session_id).await {
                eprintln!("could not put {session_id}'s remote tasks back: {e:#}");
            }
            store::readopt(session_id, None).await.unwrap_or(adopted)
        }
        _ => adopted,
    };
    orchestration::announce_change(&adopted, &sink).await;
    Ok(deleted?)
}

/// Copies a session onto `fork_id`, to be carried on separately from the one it
/// came from. `worktree` gives the fork a tree of its own rather than leaving it
/// in the parent's directory.
///
/// The id comes from the caller for the same reason a new session's does: this
/// app chooses session ids and the CLI adopts them. Claude Code's
/// `--fork-session` honours `--session-id` like any other spawn, and grok's
/// `_x.ai/session/fork` takes a `newSessionId`; both are checked against the id
/// asked for rather than taken on trust.
///
/// Returns what the fork replays — the parent's log, already copied — so the
/// frontend can open it without a second read. Other clients hear of it on
/// `session_created`, as of any session they did not make.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn fork_session(
    session_id: &str,
    fork_id: &str,
    worktree: bool,
    sink: Sink,
) -> Result<SessionSnapshot, Fail> {
    let snapshot = manager().fork(session_id, fork_id, worktree).await?;
    sink.emit(orchestration::SESSION_CREATED, &snapshot.index_item).ok();

    analytics::feature_used("fork");

    Ok(snapshot)
}

/// Cuts a session loose from its parent, and says so to every client.
async fn detach_session(session_id: &str, sink: Sink) -> Result<Option<SessionIndexItem>, Fail> {
    let item = store::detach_session(session_id).await?;
    if let Some(item) = &item {
        sink.emit(orchestration::SESSION_CHANGED, item).ok();
    }
    Ok(item)
}

/// Stops the in-flight turn without killing the session — the CLI aborts its
/// tools and streaming, ends the turn, and stays alive for the next prompt.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn interrupt_session(
    session_id: &str,
    sink: Sink,
) -> Result<(), Fail> {
    Ok(manager().interrupt(session_id, &sink).await?)
}

/// Stops one background task without touching the rest of the session.
///
/// Not reachable through `interrupt_session`, which ends the turn and leaves
/// every running task alone — a task is backgrounded to outlive its turn, so
/// killing one is its own ask. Idempotent — the CLI answers success for a task
/// it no longer holds.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn stop_task(
    session_id: &str,
    task_id: &str,
) -> Result<(), Fail> {
    Ok(manager().stop_task(session_id, task_id).await?)
}

/// Moves a task onto another agent ahead of the send that picked it (#1414).
/// Its own command so a server from before the switch answers `unknown
/// command` and the app sends nothing, rather than the old agent answering.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn switch_agent(
    session_id: &str,
    harness: Harness,
    model: ModelId,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    sink: Sink,
) -> Result<(), Fail> {
    let item = store::get_session_index_item(session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("no session {session_id}"))?;
    if item.harness != harness {
        session::runnable_model_spec(harness, &model).await?;
        let pick = store::AgentPick { model, effort, permission_mode, fast };
        manager().switch_agent(&item.session_id, harness, pick, &sink).await?;
    }
    Ok(())
}

/// Takes back the newest prompt still held for a running turn, returning its
/// text so the composer can restore it. `None` once the flush has written it —
/// past that point the CLI owns the prompt and there is no way to retract it.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn cancel_queued(
    session_id: &str,
    sink: Sink,
) -> Result<Option<QueuedMessage>, Fail> {
    Ok(manager().cancel_queued(session_id, &sink).await)
}

/// Answers a permission request the agent is blocked on. `option_id` names one
/// of the options carried on the `permission_requested` event — the standing
/// rule it may apply never leaves the backend, so the frontend cannot widen a
/// grant beyond what the CLI proposed.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn respond_permission(
    session_id: &str,
    request_id: &str,
    option_id: &str,
    sink: Sink,
) -> Result<(), Fail> {
    Ok(manager()
        .respond_permission(session_id, request_id, option_id, &sink)
        .await?)
}

/// Answers the questions on a `questions_asked` event. `answers` is keyed by
/// each question's verbatim text — the CLI matches on the string — and a
/// question left out of it is one the user skipped, which is a real answer
/// rather than a refusal.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn answer_questions(
    session_id: &str,
    request_id: &str,
    answers: HashMap<String, String>,
    sink: Sink,
) -> Result<(), Fail> {
    Ok(manager()
        .answer_questions(session_id, request_id, answers, &sink)
        .await?)
}

/// Moves a session's unread mark. The frontend calls this with `read` when the
/// user views the session — a `completed` badge is "finished and unread", so
/// reading is what retires it — and without it when they ask for the mark back
/// from the row's menu. Returns the status as written, `None` when nothing
/// changed: the session was not in the state that moves, or the id is unknown.
#[cfg_attr(feature = "desktop", tauri::command)]
async fn mark_session_read(
    session_id: &str,
    read: bool,
    sink: Sink,
) -> Result<Option<SessionStatus>, Fail> {
    let next = manager().mark_read(session_id, read).await?;
    // Unread rides the entry, never `session_status`: every listener there
    // reads `completed` as a turn finishing and would announce one.
    if next == Some(SessionStatus::Completed) {
        orchestration::announce_change(&[session_id.to_string()], &sink).await;
    }
    // The island keeps its own unread marks and hears of a read only here.
    if next == Some(SessionStatus::Idle) {
        let event = session::SessionStatusEvent {
            session_id: session_id.to_string(),
            status: SessionStatus::Idle,
            modified: None,
        };
        if let Err(e) = sink.emit("session_status", &event) {
            eprintln!("[status emit err] {e}");
        }
    }
    Ok(next)
}

#[cfg(feature = "desktop")]
pub fn run() {
    // Before the builder, so a panic while the app is still coming up — the
    // window nobody could report from — is covered like any other.
    analytics::install_panic_hook();

    let builder = deep_link::plugins(tauri::Builder::default());
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(web_storage::plugin());
    builder
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Saves on `RunEvent::Exit`, which plugins see before the callback
        // below ends the process with `_exit`. On a Mac `setup` restores the
        // main window itself, to decide on full screen.
        .plugin({
            let state = tauri_plugin_window_state::Builder::new();
            #[cfg(target_os = "macos")]
            let state = state.skip_initial_state("main");
            // The window never has the system's bar. A build that still had it
            // saved the flag, and restoring one draws it, then takes it away.
            #[cfg(target_os = "linux")]
            let state = state.with_state_flags(
                tauri_plugin_window_state::StateFlags::all() - tauri_plugin_window_state::StateFlags::DECORATIONS,
            );
            state.build()
        })
        .manage(updater::PendingUpdate::default())
        .manage(quit::PendingQuit::default())
        .manage(transcription::recorder::TranscriptionState::default())
        .menu(quit::menu)
        .on_menu_event(|app, event| {
            if event.id() == quit::QUIT_ID {
                quit::request(app);
            } else if event.id() == updater::CHECK_UPDATE_ID {
                if let Err(e) = app.emit(updater::CHECK_UPDATE_REQUESTED, ()) {
                    eprintln!("[check update emit err] {e}");
                }
            }
        })
        .on_window_event(|window, event| {
            // The dialog answers with `confirm_quit`, which exits outright — so
            // this arm never has to let a close through.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                quit::request(window.app_handle());
            }
        })
        .setup(|app| {
            deep_link::setup(app.handle());
            // The configured scope names every home but one `DRAY_HOME` moved.
            // Both things the webview loads from disk: recordings alone left
            // every sent and tool-returned image broken under a moved home.
            if let Some(home) = store::home_override() {
                for dir in ["browser/recordings", "attachments"] {
                    let dir = home.join(dir);
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = app.asset_protocol_scope().allow_directory(&dir, true);
                }
            }
            // Chromium first: it patches NSApp and starts its pump, and every
            // window already exists here for it to parent a view into.
            #[cfg(feature = "cef")]
            cef::init(app.handle());
            // Mac only: X11 reports a two-finger scroll with no phases, so a
            // swipe's start and lift could only be guessed from timing, the
            // route #445 took out.
            #[cfg(target_os = "macos")]
            trackpad::watch(app.handle());
            // GTK draws the menu as a bar inside the window, over the app's own
            // titlebar strip. The webview answers the edit chords without it.
            // The window manager's bar sat above that strip too, so it goes and
            // `WindowControls` draws its buttons. The platform's config already
            // says so; this is for a config that replaces its window, and on
            // Windows for the window-state plugin, which restores a `decorated`
            // flag saved by a build that still had the bar.
            #[cfg(any(target_os = "linux", windows))]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.remove_menu();
                let _ = window.set_decorations(false);
                // Made hidden (tauri.linux.conf.json). tao shows a visible one
                // first and drops its bar after, and Mutter, by then making a
                // frame for it, never hands it a click again (#2697).
                #[cfg(target_os = "linux")]
                {
                    platform::report_covered(&window);
                    let _ = window.show();
                }
            }
            // The window opens in full screen on the very first launch (no
            // state file yet) and after quitting in full screen. The plugin
            // saves the full-screen frame as the window's size, so restoring
            // it left a screen-sized window behind full screen; the configured
            // size, centred, is what leaving full screen gives instead.
            #[cfg(target_os = "macos")]
            if let Some(window) = app.get_webview_window("main") {
                use tauri_plugin_window_state::{AppHandleExt, StateFlags, WindowExt};
                let full = app.path().app_config_dir().is_ok_and(|dir| {
                    match std::fs::read(dir.join(app.handle().filename())) {
                        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                        Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)
                            .is_ok_and(|v| v["main"]["fullscreen"] == true),
                    }
                });
                if full {
                    let frame = StateFlags::SIZE | StateFlags::POSITION | StateFlags::FULLSCREEN;
                    let _ = window.restore_state(StateFlags::all() - frame);
                    let _ = window.set_fullscreen(true);
                } else {
                    let _ = window.restore_state(StateFlags::all());
                }
            }
            cli::install();
            // Dictations kept past a failure. Pruning on write alone left the
            // last one on disk forever, since nothing else sweeps them and a
            // reader who gives up after one failure writes no more.
            tauri::async_runtime::spawn(transcription::recordings::prune());
            transcription::serve_host(app.handle());
            transcription::stop_on_sleep(app.handle());

            // Sessions live in the background server launchd runs from this
            // binary, which owns the data, the orchestration socket and
            // Remote access. The app is its client, through the same
            // connections remote servers use — a dead one costs its own row.
            // See MAC-SERVER-PLAN.md.
            let sink = Sink::from(app.handle());
            tauri::async_runtime::spawn(async move {
                if let Err(e) = launchd::ensure().await {
                    eprintln!("[launchd err] {e:#}");
                }
                servers::start(sink).await;
            });

            // Returns immediately: the id is minted inside the task `track`
            // spawns, so nothing on screen waits on a file read. The install
            // and version signal, never the activity one: this app is left open
            // for days, so launches undercount use badly.
            analytics::track("app_started", serde_json::json!({}));
            // Here rather than beside the panic hook: single-instance has sent a
            // second launch away by now, so it never takes the first's marker.
            tauri::async_runtime::spawn(crash::arm("app"));
            // The guaranteed half of `track_active_day`: `focus.ts` reports focus
            // *changes*, so a window that comes up already frontmost never
            // reports gaining it, and somebody who opens Dray, works and quits
            // without switching apps would go uncounted. Free to state beside
            // the other two sites — all three claim one daily key.
            analytics::track_active_day();
            // Days of other servers' turns this app folded in and never sent:
            // the app may not connect to them again.
            crate::spawn(analytics::flush_remote_turns());

            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("drayserver", |_ctx, request, responder| {
            // `drayserver://localhost/?server=<id>&path=<path>`: a remote
            // server's file, fetched with its token in a header.
            let query = request.uri().query().unwrap_or_default().to_string();
            let range = request
                .headers()
                .get(tauri::http::header::RANGE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            tauri::async_runtime::spawn(async move {
                let (mut server, mut path) = (String::new(), String::new());
                for (key, value) in form_urlencoded::parse(query.as_bytes()) {
                    match &*key {
                        "server" => server = value.into_owned(),
                        "path" => path = value.into_owned(),
                        _ => {}
                    }
                }
                let fetched = match range {
                    Some(range) => servers::fetch_range(&server, &path, &range).await,
                    None => servers::fetch_file(&server, &path).await.map(|(kind, body)| servers::FetchedFile {
                        status: 200,
                        kind,
                        content_range: None,
                        body,
                    }),
                };
                let response = match fetched {
                    Ok(file) => {
                        let mut response = tauri::http::Response::builder()
                            .status(file.status)
                            .header("Content-Type", file.kind)
                            .header("Accept-Ranges", "bytes");
                        if let Some(content_range) = file.content_range {
                            response = response.header("Content-Range", content_range);
                        }
                        response.body(file.body)
                    }
                    Err(e) => {
                        eprintln!("[drayserver {server}] {path}: {e}");
                        tauri::http::Response::builder().status(404).body(Vec::new())
                    }
                };
                responder.respond(response.unwrap_or_default());
            });
        })
        .invoke_handler(tauri::generate_handler![
            // The app's own commands alone: what needs this Mac's screen, and
            // the connections to servers. Every core command goes to the
            // background server through `server_invoke`; `transport.ts`
            // lists these names again to tell the two apart, and a test holds
            // the two lists together.
            servers::list_servers,
            servers::local_server,
            servers::add_server,
            servers::remove_server,
            servers::server_unfinished,
            servers::save_server_cache,
            servers::server_caches,
            servers::reconnect_servers,
            servers::server_invoke,
            servers::server_cancel,
            servers::terminal_events,
            servers::update_server,
            servers::restart_server_now,
            servers::servers_behind,
            servers::set_server_beta,
            servers::ignore_server_update,
            servers::check_server_update,
            servers::latest_dray,
            servers::forward_port,
            servers::add_ssh_server,
            servers::cancel_add_server,
            servers::set_server_on,
            network::network_offline,
            network::network_hint,
            platform::draws_in_software,
            servers::rename_server,
            servers::set_server_address,
            servers::trust_host_key,
            servers::survey_server,
            servers::install_on_server,
            servers::run_server_login,
            servers::run_gh_login,
            star::note_merge_for_star,
            star::star_dray,
            servers::upload_attachment,
            servers::carry_bot,
            servers::resume_boat,
            servers::extend_boat,
            servers::cloud_info,
            servers::cloud_bot_size,
            servers::set_cloud_bot_size,
            servers::start_cloud_machine,
            servers::drop_cloud_machine,
            servers::save_cloud_transcript,
            servers::cloud_transcript,
            attachments::paste_attachments,
            file_picker::pick_paths,
            // Here and not on the server: a video plays through this
            // webview's asset protocol, which only this process can widen.
            files::read_file,
            #[cfg(feature = "cef")]
            cef::browser_open,
            #[cfg(feature = "cef")]
            cef::browser_tabs,
            #[cfg(feature = "cef")]
            cef::browser_history,
            #[cfg(feature = "cef")]
            cef::browser_activate,
            #[cfg(feature = "cef")]
            cef::browser_close,
            #[cfg(feature = "cef")]
            cef::browser_move,
            #[cfg(feature = "cef")]
            cef::browser_nav,
            #[cfg(feature = "cef")]
            cef::browser_layout,
            #[cfg(feature = "cef")]
            cef::browser_pins,
            #[cfg(feature = "cef")]
            cef::browser_shutter_ready,
            #[cfg(feature = "cef")]
            cef::browser_devtools,
            #[cfg(feature = "cef")]
            cef::browser_pick,
            #[cfg(feature = "cef")]
            cef::browser_snapshot,
            #[cfg(feature = "cef")]
            cef::browser_profiles,
            #[cfg(feature = "cef")]
            cef::browser_profile_create,
            #[cfg(feature = "cef")]
            cef::browser_profile_rename,
            #[cfg(feature = "cef")]
            cef::browser_profile_delete,
            #[cfg(feature = "cef")]
            cef::browser_profile_per_task,
            #[cfg(feature = "cef")]
            cef::browser_profile_pick,
            #[cfg(feature = "cef")]
            cef::browser_profile_space,
            #[cfg(feature = "cef")]
            cef::browser_profile_space_rename,
            #[cfg(feature = "cef")]
            cef::browser_session_spaces,
            #[cfg(feature = "cef")]
            chromium::chromium_status,
            #[cfg(feature = "cef")]
            chromium::chromium_download,
            #[cfg(feature = "cef")]
            chromium::chromium_remove,
            notifications::notify_session,
            notifications::set_window_urgent,
            updater::check_update,
            updater::install_update,
            quit::confirm_quit,
            quit::dismiss_quit,
            apps::list_open_apps,
            apps::open_in_app,
            apps::configure_island,
            apps::island_running,
            apps::set_app_selection,
            page_batch::set_shown_chats,
            apps::idle_seconds,
            apps::machine_name,
            apps::island_done,
            apps::island_prefs,
            apps::set_island_pref,
            apps::island_voice_model,
            apps::download_island_voice_model,
            apps::delete_island_voice_model,
            apps::open_login_terminal,
            accounts::run_agent_login,
            agent_updates::update_agent_in_terminal,
            agent_updates::install_agent_in_terminal,
            github::install_gh_in_terminal,
            transcription::transcription_status,
            transcription::download_transcription_model,
            transcription::cancel_transcription_download,
            transcription::delete_transcription_model,
            transcription::select_transcription_model,
            transcription::recorder::select_transcription_device,
            transcription::recorder::set_transcription_mute,
            transcription::recorder::set_transcribe_on,
            transcription::recorder::start_transcription,
            transcription::recorder::transcription_level,
            transcription::recorder::stop_transcription,
            transcription::recorder::retry_transcription,
            transcription::recorder::discard_recording,
            transcription::recorder::cancel_transcription,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // The record of what the output was before a dictation muted it
            // lives in this process and nowhere else, so quitting mid-recording
            // is the one ordinary way to leave a machine silent with nothing
            // left to undo it. Synchronous and blocking, since the runtime is
            // already going down and there is nothing to spawn onto. A hard
            // kill still gets past this — see `Known issues`.
            if matches!(event, tauri::RunEvent::Exit) {
                crash::clean_exit();
                transcription::audio::restore_other_audio();
                #[cfg(feature = "cef")]
                cef::save_now();
                // Tao ends the process with `process::exit`, which runs the C
                // atexit chain — and ggml-metal's global device registry frees
                // its Metal residency sets there, after the Metal runtime is
                // already down, and `ggml_abort`s. So every quit filed a crash
                // report. `process::exit` skips every Rust destructor anyway,
                // so skipping the C half too costs nothing we still rely on.
                //
                // It skips the rest of Tauri's own exit arm too, which is where
                // `AppHandle::restart` relaunches from — so `restart` here is a
                // quit that never comes back. That was DRA-160; the updater
                // sets up its own relaunch before asking to exit.
                unsafe { libc::_exit(0) }
            }
        });
}

#[cfg(all(test, unix))]
mod test_accept;
#[cfg(all(test, unix))]
mod test_script;

#[cfg(test)]
mod tests {
    use super::with_push_line;

    /// The line lands after the PR's header, and says how this tree pushes.
    #[test]
    fn the_push_line_follows_the_header() {
        let prompt = "Pull request #7 \"Fix\" — url\nBranch fix into main.\n\n`gh pr view 7 --comments` has the rest.\n\nDo it.";
        let own = with_push_line(prompt, "fix", "upstream", false);
        assert!(own.starts_with("Pull request #7"));
        assert!(own.contains("into main.\n\nThis tree is on fix, the pull request's own branch."));
        assert!(own.ends_with("Do it."));

        let detached = with_push_line(prompt, "fix", "upstream", true);
        assert!(detached.contains("`git push upstream HEAD:fix`"), "{detached}");
        assert!(!detached.contains("This tree is on fix"));
    }

    /// Cloudflare's trace names the key exchange the client got.
    #[tokio::test]
    #[ignore = "reaches pq.cloudflareresearch.com"]
    async fn the_app_client_offers_post_quantum_tls() {
        let trace = super::http().get("https://pq.cloudflareresearch.com/cdn-cgi/trace").send().await.unwrap().text().await.unwrap();
        assert!(trace.lines().any(|l| l == "kex=X25519MLKEM768"), "{trace}");
    }
}
