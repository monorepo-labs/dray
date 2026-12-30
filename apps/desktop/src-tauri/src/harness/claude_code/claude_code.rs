use crate::events::ApprovalPolicy;
use crate::harness::{claude_code, read_stderr, record_failure, record_unsupported_request, Harness::ClaudeCode};
use crate::harness::rpc::AgentLines;
use crate::models::{Effort, Model};
use crate::session::{QueuedMessages, Session, StatusTracker};
use crate::store::next_seq_by_session_id;
use anyhow::{Context, Result};
use std::process::Stdio;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use crate::sink::Sink;
use tokio::{
    process::{ChildStdin, ChildStdout},
    sync::Mutex,
};
pub mod parser;
pub use parser::ClaudeCodeEvent;
pub mod commands;
pub mod control;
pub mod mapper;
pub mod models;
pub mod no_reply;
pub mod nudge;
pub mod permissions;
pub mod warm;
use permissions::PendingPermissions;

/// Appended to the CLI's own system prompt, never replacing it — `--system-prompt`
/// would drop the tool docs and environment preamble the harness depends on.
/// Applied on every spawn, resume included: a system prompt is per-process and
/// the CLI does not carry one across `--resume`.
const APPEND_SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

/// Tools the agent may use without being asked. Only `dray`, and only because
/// orchestration is meant to run unattended — the user approved the fan-out
/// when they asked for it, and a card per session would make three issues three
/// interruptions.
///
/// Verified against v2.1.241 rather than assumed, because a pattern that fails
/// to match fails *silently* — as an unexpected consent card, not an error.
/// Measured with `mkdir` under `--permission-mode manual`: `Bash(mkdir:*)` and
/// `Bash(mkdir *)` both ran it, `Bash(git *)` reported
/// `system`/`permission_denied`. Test it with a command that *mutates* — a
/// read-only one like `echo` is auto-allowed whatever the rule says, so it
/// reports success for a pattern that matches nothing.
const ALLOWED_TOOLS: &str = "Bash(dray:*)";

/// The CLI's own schedulers, off in every session: a wake-up or cron job
/// Dray never shows is work the user cannot see or stop, and their schemas
/// were ~1.7K tokens on every request.
const DISALLOWED_TOOLS: &str = "CronCreate,CronDelete,CronList,ScheduleWakeup";

/// A bot schedules through `dray bot routine`, which the reader can see and
/// stop, so it also loses the cloud scheduler and the skills that drive them
/// (#972), OpenBot's list.
const BOT_DISALLOWED_TOOLS: &str =
    "CronCreate,CronDelete,CronList,ScheduleWakeup,RemoteTrigger,Skill(schedule),Skill(loop)";

/// Takes a resolved [`Model`] rather than an id: there's no way to build one
/// outside `models`, so an unknown model can't reach the spawn and this doesn't
/// re-validate what the caller already checked.
pub async fn init(
    session_id: &str,
    model: &Model,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    fast: bool,
    cwd: &str,
    // Where the session's tree lives — differs from `cwd` on a worktree
    // creation, where the child spawns at the project root but the turn's
    // closing snapshot must describe the worktree the CLI moves into.
    session_cwd: &str,
    worktree_name: Option<&str>,
    // The fetch of the commit `-w` starts from, still running: the child makes
    // its tree meanwhile, and is started over where the commit moved.
    start: Option<crate::git::Start>,
    is_new_session: bool,
    // The session to fork from, on the one spawn that carries out a fork. See
    // [`SessionIndexItem::fork_from`](crate::store::SessionIndexItem::fork_from).
    fork_from: Option<&str>,
    app: &Sink,
) -> Result<Session> {
    let system_prompt = system_prompt(session_id, session_cwd).await;
    let bot = crate::bots::bot_at(session_cwd).await.is_some();
    let launch = Launch { model, effort, permission_mode, fast, bot };
    let (mut command, suggests) = launch.command().await;
    command.args(["--append-system-prompt", &system_prompt]);

    // A session started on a spare runs under the spare's id, and a fork not
    // yet spawned names its parent's that way. Not read for a new session,
    // which has nothing filed yet.
    let filed_as = match is_new_session {
        true => None,
        false => crate::store::get_session_index_item(session_id).await?.and_then(|i| i.claude_id),
    };

    // Three ways in, and the fork is the only one naming two ids: it resumes the
    // parent's conversation but records it under this session's own id. Verified
    // against v2.1.246 — `--fork-session` honours `--session-id` rather than
    // minting one of its own, which is what lets the app choose the id here the
    // same way it does for a new session, and the CLI writes the fork a complete
    // standalone transcript holding the parent's history.
    if let Some(parent) = fork_from {
        let parent = filed_as.as_deref().unwrap_or(parent);
        command.args(["--resume", parent, "--fork-session", "--session-id", session_id]);
    } else if is_new_session {
        command.args(["--session-id", session_id]);
    } else {
        command.args(["--resume", filed_as.as_deref().unwrap_or(session_id)]);
    };

    // Only on creation: the CLI resolves the tree relative to its own cwd, so
    // the child must start at the project root even though the session's
    // recorded `cwd` is the worktree it ends up in.
    if let Some(name) = worktree_name {
        command.args(["-w", name]);
    }

    command
        .current_dir(cwd)
        // How the CLI knows which session is calling it, which is what links a
        // spawned session to its parent and what the depth cap reads.
        .env("DRAY_SESSION_ID", session_id);
    let mut child = command.spawn().context("couldn't start claude")?;
    #[cfg(unix)]
    if let (Some(start), Some(name)) = (start, worktree_name) {
        if start.moved().await.is_some() {
            if let Err(e) = undo_start(child, cwd, session_cwd, name).await {
                eprintln!("[worktree] couldn't take away {session_cwd} to make it again: {e:#}");
            }
            child = command.spawn().context("couldn't start claude")?;
        }
    }
    #[cfg(not(unix))]
    drop(start);
    let (stdin, stdout) = take_pipes(&mut child)?;
    let launched = Launched { model: model.id.clone(), effort, permission_mode, fast, suggests };
    attach(child, stdin, stdout, session_id, session_cwd, launched, app).await
}

/// Whether `-w` in `cwd` may hand making the tree to a `WorktreeCreate` hook:
/// the reader's, the repo's, a company policy's or a plugin's, on or off.
pub(crate) async fn hooks_worktree(cwd: &str) -> bool {
    let cwd = std::path::PathBuf::from(cwd);
    let config = crate::accounts::claude_settings_path().and_then(|file| Some(file.parent()?.to_path_buf()));
    tokio::task::spawn_blocking(move || {
        hook_files(&cwd, config.as_deref())
            .iter()
            .filter_map(|file| std::fs::read(file).ok())
            .any(|text| memchr::memmem::find(&text, b"WorktreeCreate").is_some())
    })
    .await
    .unwrap_or(true)
}

/// Every file Claude Code may read a hook from, `config` being its own folder.
fn hook_files(cwd: &std::path::Path, config: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
    let within = |dir: std::path::PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|file| file.path());
    let mut files = vec![
        cwd.join(".claude/settings.json"),
        cwd.join(".claude/settings.local.json"),
        "/Library/Managed Preferences/com.anthropic.claudecode.plist".into(),
    ];
    for policy in ["/etc/claude-code", "/Library/Application Support/ClaudeCode"].map(std::path::Path::new) {
        files.push(policy.join("managed-settings.json"));
        files.extend(within(policy.join("managed-settings.d")));
    }
    let Some(config) = config else { return files };
    files.extend(["settings.json", "remote-settings.json"].map(|name| config.join(name)));
    let installed = std::fs::read(config.join("plugins/installed_plugins.json")).ok();
    let installed = installed.and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok()).unwrap_or_default();
    let installs = installed["plugins"].as_object().into_iter().flat_map(|plugins| plugins.values());
    for install in installs.filter_map(|installs| installs.as_array()).flatten() {
        if let Some(plugin) = install["installPath"].as_str().map(std::path::Path::new) {
            files.push(plugin.join(".claude-plugin/plugin.json"));
            files.extend(within(plugin.join("hooks")));
        }
    }
    files
}

/// Ends a child no prompt has reached and takes away the tree it was making.
/// Stopped first, so it starts no more `git`, and the one it is running is let
/// finish: killed part way, it leaves locks the next start trips on.
#[cfg(unix)]
async fn undo_start(mut child: tokio::process::Child, cwd: &str, tree: &str, name: &str) -> Result<()> {
    if let Some(pid) = child.id() {
        // SAFETY: signals a child this still owns, so the pid is its own.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) };
        for _ in 0..200 {
            let busy = tokio::task::spawn_blocking(move || crate::local_servers::runs_git(pid)).await;
            if !busy.unwrap_or(false) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
    child.kill().await.ok();
    crate::git::remove_worktree(cwd, tree, Some(&crate::git::worktree_branch(name))).await?;
    Ok(())
}

/// Whether Claude Code has written a conversation down under `id`, whichever
/// folder it ran in.
pub(crate) async fn has_transcript(id: &str) -> bool {
    let Ok(homes) = crate::archive::Homes::here().await else { return false };
    let Ok(mut dirs) = tokio::fs::read_dir(homes.claude.join("projects")).await else { return false };
    while let Ok(Some(dir)) = dirs.next_entry().await {
        if tokio::fs::try_exists(dir.path().join(format!("{id}.jsonl"))).await.unwrap_or(false) {
            return true;
        }
    }
    false
}

/// The prompt appended to the CLI's own for `session_id`.
pub(crate) async fn system_prompt(session_id: &str, session_cwd: &str) -> String {
    crate::bots::system_prompt(APPEND_SYSTEM_PROMPT, session_id, session_cwd, ClaudeCode).await
}

/// How a child is spawned, short of the session it is for: everything a spare
/// must already have been started with to stand in for a cold spawn.
pub(crate) struct Launch<'a> {
    pub model: &'a Model,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
    pub bot: bool,
}

impl Launch<'_> {
    /// The command with every flag and variable that does not name a session,
    /// and whether it asks for prompt suggestions.
    pub(crate) async fn command(&self) -> (tokio::process::Command, bool) {
        let mut args = vec![
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--model",
            &self.model.arg,
        ];

        // Omitted for models with no effort levels. The CLI accepts and ignores the
        // flag there, so this is about not recording an effort the session never had.
        if let Some(effort) = self.effort {
            args.extend(["--effort", effort.as_arg()]);
        }

        args.extend(["--permission-mode", self.permission_mode.as_arg()]);

        // Fast mode's SDK opt-in, and the reason it has to ride every spawn rather
        // than being sent once: `flagSettings` is per process, so a resume — or the
        // respawn an effort change makes — starts a child that has not opted in and
        // silently drops back to standard speed. Only when on: absent is what the
        // CLI already means by off, and the flag is a settings layer rather than a
        // switch, so writing one to say "no" is a layer for nothing.
        let flag_settings = self.fast.then(|| control::FlagSettings::fast(true).as_arg());
        if let Some(settings) = &flag_settings {
            args.extend(["--settings", settings]);
        }

        // The literal `stdio` is a special case, not a tool name: the flag otherwise
        // takes an MCP tool, and it is undocumented in `--help`. Without it the CLI
        // never asks — it auto-denies every call needing approval and reports
        // `system`/`permission_denied` — which is what made `manual` and `plan` look
        // broken rather than unasked.
        args.extend(["--permission-prompt-tool", "stdio"]);

        // Orchestration calls raise no consent card. An additive allow rule, not a
        // whitelist — everything else still routes through `can_use_tool` exactly
        // as before. A bot's silent-turn tools ride along: a card for one would ask
        // the user to approve the bot saying nothing.
        let allowed = if self.bot { format!("{ALLOWED_TOOLS},{}", no_reply::TOOL_NAMES) } else { ALLOWED_TOOLS.into() };
        args.extend(["--allowedTools", &allowed]);

        let mcp_config = no_reply::mcp_config();
        if self.bot {
            args.extend(["--mcp-config", &mcp_config]);
            // Says which turn read a message, so the right one answers an ask.
            args.push("--replay-user-messages");
        }

        args.extend(["--disallowedTools", if self.bot { BOT_DISALLOWED_TOOLS } else { DISALLOWED_TOOLS }]);

        // Resolved rather than spawned by bare name: a bundled `.app` launched from
        // Finder inherits launchd's `PATH`, which holds no `claude`.
        let bin = crate::binpath::claude().await;
        let mut command = crate::binpath::command(&bin);
        command.args(args);

        // Off means not asked at all: each suggestion is a model call.
        let suggests = suggestions_wanted(&bin).await;
        if suggests {
            command.arg("--prompt-suggestions");
        }

        // Which app the agent's own `dray` calls reach. Set because dev and release
        // builds listen on different sockets and the CLI's default names the
        // release one — without this a dev session's agent would file its work into
        // the release app's sidebar.
        if let Some(endpoint) = crate::orchestration::child_endpoint() {
            command.env("DRAY_ENDPOINT", endpoint);
        }
        if self.bot {
            command.env(no_reply::TERMINAL_TOOLS_ENV, no_reply::TOOL_NAMES);
            command.env(no_reply::SILENT_TURN_REMINDER_ENV, "0");
        }
        command
            .env("PATH", crate::harness::agent_path(&bin))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        (command, suggests)
    }
}

/// Whether a child spawned now should be asked for prompt suggestions: the
/// switch is on and this `claude` takes the flag.
pub(crate) async fn suggestions_wanted(bin: &std::path::Path) -> bool {
    crate::settings::read().await.prompt_suggestions && crate::binpath::claude_suggests(bin).await
}

/// The sessions whose live child was spawned asking for suggestions.
static SUGGESTING: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Whether `session_id`'s child asks for suggestions while the switch says
/// otherwise, or the other way round. Read by `send_msg`, which replaces it at
/// the next idle send: v2.1.332 acks `set_prompt_suggestions_paused` and keeps
/// asking, so a child spawned asking asks until it is replaced.
pub async fn suggestions_stale(session_id: &str) -> bool {
    let asks = SUGGESTING.lock().unwrap_or_else(|e| e.into_inner()).contains(session_id);
    asks != suggestions_wanted(&crate::binpath::claude().await).await
}

/// What a child was started on, recorded on its [`Session`].
pub(crate) struct Launched {
    pub model: crate::models::ModelId,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
    pub suggests: bool,
}

/// Stdin and stdout off a fresh child, with stderr already being drained.
pub(crate) fn take_pipes(child: &mut tokio::process::Child) -> Result<(ChildStdin, ChildStdout)> {
    let stdin = child.stdin.take().context("failed to take stdin")?;
    let stdout = child.stdout.take().context("failed to take stdout")?;
    let stderr = child.stderr.take().context("failed to take stderr")?;
    tokio::spawn(async move {
        if let Err(error) = read_stderr(ClaudeCode, stderr).await {
            eprintln!("Failed to read Claude stderr: {error}");
        }
    });
    Ok((stdin, stdout))
}

/// Makes a running child `session_id`'s: starts reading its stdout as that
/// session.
pub(crate) async fn attach(
    child: tokio::process::Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    session_id: &str,
    session_cwd: &str,
    launched: Launched,
    app: &Sink,
) -> Result<Session> {
    let stdin = Arc::new(Mutex::new(stdin));
    {
        let mut asking = SUGGESTING.lock().unwrap_or_else(|e| e.into_inner());
        match launched.suggests {
            true => asking.insert(session_id.to_string()),
            false => asking.remove(session_id),
        };
    }

    let status: Arc<Mutex<StatusTracker>> = Arc::new(Mutex::new(StatusTracker::default()));
    let stdout_status = status.clone();

    let pending_permissions = PendingPermissions::default();
    let stdout_pending = pending_permissions.clone();
    let stdout_stdin = stdin.clone();

    // Off the log even for a new conversation: one an agent switch starts
    // (#1414) carries on this session's log, and a new session's has none.
    let seq_start: u64 = next_seq_by_session_id(session_id).await?;

    let seq = Arc::new(AtomicU64::new(seq_start));
    let stdout_seq = seq.clone();

    let queued: QueuedMessages = Arc::new(Mutex::new(Vec::new()));
    let stdout_queued = queued.clone();

    let stdout_session_id = session_id.to_string();
    let stdout_cwd = session_cwd.to_string();

    let app = app.clone();
    tokio::spawn(async move {
        let session_id = stdout_session_id;
        if let Err(error) = read_stdout(
            stdout,
            &session_id,
            &stdout_cwd,
            stdout_seq,
            stdout_status,
            stdout_pending,
            stdout_stdin,
            stdout_queued,
            &app,
        )
        .await
        {
            eprintln!("Failed to read Claude stdout: {error}");
        }
    });

    Ok(Session {
        id: session_id.to_string(),
        child,
        stdin: crate::session::Transport::Lines(stdin),
        harness: ClaudeCode,
        model: launched.model,
        effort: launched.effort,
        permission_mode: launched.permission_mode,
        launch_stance: launched.permission_mode,
        fast: launched.fast,
        seq,
        status,
        pending_permissions,
        queued,
    })
}

/// Reads the child's stdout line by line: parses, maps, emits, and saves each
/// one. Logs and skips a bad line instead of stopping the loop.
async fn read_stdout(
    stdout: ChildStdout,
    session_id: &str,
    session_cwd: &str,
    seq: Arc<AtomicU64>,
    status: Arc<Mutex<StatusTracker>>,
    pending_permissions: PendingPermissions,
    stdin: Arc<Mutex<ChildStdin>>,
    queued: QueuedMessages,
    app: &Sink,
) -> Result<()> {
    let mut lines = AgentLines::new(stdout);
    // One mapper per session: it carries state across lines (the open message
    // id, the seq counter), so it must outlive the loop body. It shares `seq`
    // with the flush, which numbers the prompts it delivers through the same
    // counter — a second counter would put gaps in the ordering key.
    let mut mapper = claude_code::mapper::Mapper::new(seq.clone(), pending_permissions);

    // Everything past the mapper is Dray's, not Claude's, and lives in
    // `session` so a second harness cannot grow its own persistence rules.
    let ingest = crate::session::Ingest {
        session_id,
        harness: ClaudeCode,
        session_cwd,
        status: &status,
        queued: &queued,
        flush_seq: &seq,
        flush_transport: &crate::session::Transport::Lines(stdin.clone()),
    };

    // A read error ends the loop like a closed pipe, never with `?`: either way
    // no more of this turn is coming, and the cleanup below has to run.
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(err) => {
                eprintln!("[claude stdout err] {err}");
                break;
            }
        };
        if line.trim().is_empty() {
            continue;
        }

        let mut filed = false;
        let claude_event = match parser::parse_line(&line) {
            Ok(ev) => ev,
            Err(err) => {
                // The serde message, not the error's own text: that is the
                // context `parse_line` adds, which is the whole line again and
                // says nothing about why — and the log is triaged by grouping
                // on this field.
                let why = err.root_cause().to_string();

                // A control request among them is still a question the CLI is
                // blocked on. Refused by its id alone, the same answer an
                // unmodelled subtype gets below, or the turn hangs.
                if let Some(request_id) = permissions::unparsed_request_id(&line) {
                    let subtype = permissions::request_subtype(&line);
                    record_unsupported_request(ClaudeCode, session_id, &subtype, &why, &line).await;
                    let denial = permissions::refusal(
                        &request_id,
                        &subtype,
                        "This client could not read that request.",
                    );
                    if let Err(err) = crate::session::write_line(&stdin, &denial).await {
                        eprintln!("[claude auto-deny err] {err}");
                    }
                    continue;
                }

                record_failure(ClaudeCode, session_id, "parse", &why, &line).await;

                // A `result` closes the turn whatever else it says. Dropped,
                // the session sat `in_progress` with the CLI idle until Stop.
                if parser::is_unparsed_result(&line) {
                    filed = true;
                    ClaudeCodeEvent::Result(parser::ResultEvent::Unrecognized)
                } else {
                    continue;
                }
            }
        };

        if let ClaudeCodeEvent::ControlRequest {
            request_id,
            request: parser::ControlRequest::McpMessage { message },
        } = &claude_event
        {
            let reply = match no_reply::reaction_asked(message) {
                Some(said) => {
                    let reacted = react(&ingest, &seq, &said, app).await;
                    no_reply::react_response(request_id, message, reacted)
                }
                None => no_reply::response(request_id, message),
            };
            if let Err(err) = crate::session::write_line(&stdin, &reply).await {
                eprintln!("[claude mcp reply err] {err}");
            }
            continue;
        }

        if let ClaudeCodeEvent::User { is_replay: true, parent_tool_use_id: None, message, .. } = &claude_event {
            let text = mapper::user_texts(message);
            crate::bots::talk::read(session_id, &text);
            crate::routines::heard(session_id, &text);
        }

        // A control request the CLI is blocked on, of a subtype this build
        // can't put to the user. Refused from here rather than left alone:
        // silence hangs the turn until the CLI's own deadline, and the read
        // loop is the only place holding both the request and the pipe back.
        if let ClaudeCodeEvent::ControlRequest {
            request_id,
            request: parser::ControlRequest::Unsupported,
        } = &claude_event
        {
            let subtype = permissions::request_subtype(&line);
            record_unsupported_request(ClaudeCode, session_id, &subtype, "unanswerable", &line).await;

            let denial = permissions::refusal(
                request_id,
                &subtype,
                "This client cannot answer that request.",
            );
            if let Err(err) = crate::session::write_line(&stdin, &denial).await {
                eprintln!("[claude auto-deny err] {err}");
            }
            continue;
        }

        // An elicitation with no card — a form with fields, a sign-in link —
        // is declined in its own shape, and filed so we learn who asks. One
        // with a card goes on to the mapper.
        if let ClaudeCodeEvent::ControlRequest {
            request_id,
            request: parser::ControlRequest::Elicitation(elicitation),
        } = &claude_event
        {
            if let Some(why) = permissions::elicitation_unanswerable(elicitation) {
                record_unsupported_request(ClaudeCode, session_id, "elicitation", &why, &line).await;
                let decline = permissions::refusal(request_id, "elicitation", "");
                if let Err(err) = crate::session::write_line(&stdin, &decline).await {
                    eprintln!("[claude elicitation decline err] {err}");
                }
                continue;
            }
        }

        // Parsed, but only by a catch-all — the line is a subtype this build
        // has never seen. Recorded alongside outright failures because it is
        // the same coverage gap; the catch-all only stops it costing the line.
        if let (Some(name), false) = (parser::unmodeled_name(&claude_event, &line), filed) {
            record_failure(ClaudeCode, session_id, "unknown_subtype", &name, &line).await;
        }

        if let ClaudeCodeEvent::PromptSuggestion { suggestion } = &claude_event {
            // A prompt sent while it was on its way already opened the next
            // turn, and this guess was about the one before it.
            if !status.lock().await.turn_in_flight()
                && !suggestion.trim().is_empty()
                && crate::settings::read().await.prompt_suggestions
            {
                crate::session::publish_suggestion(session_id, suggestion.trim(), app);
            }
            continue;
        }

        if is_notice_only_result(&claude_event) && status.lock().await.prompt_waiting() {
            continue;
        }

        if let Some(task) = mapper.unplaced_task(&claude_event) {
            match crate::store::task_call(session_id, task).await {
                Ok(Some(call)) => mapper.place_task(task.to_string(), call),
                Ok(None) => {}
                Err(err) => eprintln!("[claude task lookup err] {err}"),
            }
        }

        let agent_event = match mapper.map(claude_event) {
            // Ours, not the wire's: a claimed spare's lines carry the id it was
            // spawned under, and the mapper only ever sees this one session.
            Ok(Some(mut ev)) => {
                ev.session_id = session_id.to_string();
                ev
            }
            Ok(None) => continue,
            Err(err) => {
                record_failure(ClaudeCode, session_id, "map", &err.to_string(), &line).await;
                continue;
            }
        };

        crate::session::ingest(&ingest, agent_event, app).await;
    }

    // The child is gone and its tasks went with it. The CLI republishes the set
    // on every change but cannot announce its own death, so the last set it
    // published would stand on screen as work still running, with a Stop that
    // answers success and does nothing — and the turn it had open would never
    // close.
    crate::session::settle_dead_child(
        session_id,
        ClaudeCode,
        &seq,
        &status,
        &queued,
        "Claude Code stopped before the turn finished",
        app,
    )
    .await;

    Ok(())
}

/// A model-less task notification turn's `result`, which closes a turn only
/// where no prompt is waiting.
///
/// A resume files a stranded task's notice ahead of the reader's prompt, and
/// that `result` ended the reader's turn early, so `/compact` read as done for
/// the whole compaction (#330, v2.1.282). But a notice queued transcript-only
/// after a subagent already handed back runs the same model-less turn with no
/// prompt behind it, and its `init` opens a turn only this `result` can close.
/// Dropped there too, the session sat `in_progress` until Stop (#1227, v2.1.327).
fn is_notice_only_result(event: &ClaudeCodeEvent) -> bool {
    matches!(event, ClaudeCodeEvent::Result(r) if r.is_notice_only())
}

/// Puts the bot's `react` call on the user's newest message, through the same
/// counter and log as the turn it closes. Answers the emoji used, or why not.
async fn react(ingest: &crate::session::Ingest<'_>, seq: &AtomicU64, said: &str, app: &Sink) -> Result<&'static str, String> {
    let payload = crate::bots::react::reaction(ingest.session_id, ingest.session_cwd, said)
        .await
        .map_err(|e| e.to_string())?;
    let n = seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let event = crate::events::AgentEvent::mint(ingest.session_id.to_string(), ClaudeCode, n, None, None, payload);
    crate::session::ingest(ingest, event, app).await;
    Ok(crate::bots::react::emoji(said).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::{hook_files, hooks_worktree, is_notice_only_result, APPEND_SYSTEM_PROMPT};
    use crate::harness::claude_code::{mapper::Mapper, parser};
    use crate::session::StatusTracker;
    use crate::store::SessionStatus;

    const STRANDED: &str = include_str!("fixtures/stranded_task_resume.jsonl");

    /// Each line through what `read_stdout` does to it — the notice-only skip,
    /// the mapper, the tracker — answering the status after every line.
    fn replay<'a>(tracker: &mut StatusTracker, lines: impl IntoIterator<Item = &'a str>) -> Vec<SessionStatus> {
        let mut mapper = Mapper::default();
        lines
            .into_iter()
            .map(|line| {
                let event = parser::parse_line(line).unwrap();
                if !(is_notice_only_result(&event) && tracker.prompt_waiting()) {
                    if let Ok(Some(event)) = mapper.map(event) {
                        tracker.on_event(&event.payload);
                    }
                }
                tracker.status()
            })
            .collect()
    }

    /// `/compact` sent to a resumed session whose last child left a background
    /// task behind: the stranded notice's model-less turn must not close the
    /// prompt's, or the compaction runs behind a turn that already reads done.
    /// Started on beside the fetch, such a repo's hook could run twice, so it
    /// is found wherever Claude Code reads one from.
    #[tokio::test]
    async fn a_worktree_hook_is_found_in_settings_and_plugins() {
        let dir = std::env::temp_dir().join(format!("dray-hooks-{}", uuid::Uuid::now_v7()));
        let (repo, config, plugin) = (dir.join("repo"), dir.join("config"), dir.join("plugin"));
        for made in [repo.join(".claude"), config.join("plugins"), plugin.join("hooks")] {
            std::fs::create_dir_all(made).unwrap();
        }
        let local = repo.join(".claude/settings.local.json");
        std::fs::write(&local, r#"{"hooks":{"SessionStart":[]}}"#).unwrap();
        assert!(!hooks_worktree(repo.to_str().unwrap()).await);
        std::fs::write(&local, r#"{"hooks":{"WorktreeCreate":[]}}"#).unwrap();
        assert!(hooks_worktree(repo.to_str().unwrap()).await);

        let hooks = plugin.join("hooks/hooks.json");
        std::fs::write(&hooks, "{}").unwrap();
        assert!(!hook_files(&repo, Some(&config)).contains(&hooks));
        let installed = serde_json::json!({ "version": 2, "plugins": { "p@mk": [{ "scope": "user", "installPath": plugin }] } });
        std::fs::write(config.join("plugins/installed_plugins.json"), installed.to_string()).unwrap();
        assert!(hook_files(&repo, Some(&config)).contains(&hooks));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stranded_task_notice_does_not_end_the_prompt_turn() {
        let mut tracker = StatusTracker::default();
        tracker.on_send();
        let lines: Vec<&str> = STRANDED.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(is_notice_only_result(&parser::parse_line(lines[2]).unwrap()));

        let statuses = replay(&mut tracker, lines);

        assert_eq!(statuses[2], SessionStatus::InProgress, "the notice's result closed the prompt's turn");
        assert_eq!(statuses.last(), Some(&SessionStatus::Completed));
    }

    /// A notice-only turn with no prompt behind it, captured live from v2.1.327:
    /// a resume with nothing sent, whose stranded task's notice opens a turn
    /// with `init` and ends it with a model-less `result`. A notice queued
    /// transcript-only after a subagent's handback runs the same turn. Nothing
    /// waits on a prompt here, so that `result` is the only close it gets.
    #[test]
    fn a_notice_only_turn_with_no_prompt_waiting_closes() {
        let mut tracker = StatusTracker::default();
        let statuses = replay(
            &mut tracker,
            include_str!("fixtures/notice_only_turn.jsonl").lines().filter(|l| !l.trim().is_empty()),
        );

        assert_eq!(
            statuses,
            vec![SessionStatus::Idle, SessionStatus::InProgress, SessionStatus::Completed]
        );
        assert!(!tracker.turn_in_flight());
    }

    /// Same undefined word Codex read as a git parent. Claude has not been seen
    /// to get it wrong, which is not the same as the prompt saying what it means.
    #[test]
    fn the_prompt_defines_a_parent_session() {
        // Prose, so match on the words rather than on where a line wraps.
        let prose = APPEND_SYSTEM_PROMPT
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
    fn the_prompt_reads_an_agent_name_as_a_harness() {
        let prose = APPEND_SYSTEM_PROMPT
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        assert!(prose.contains("`dray session new --harness <name>`"));
        assert!(prose.contains("never the vendor's own CLI or app"));
    }

    /// Half an emoji, which the CLI writes where it cut a tool's output inside
    /// one, and a byte that is no UTF-8 at all. Either cost the line, and the
    /// byte ended the reader under a child still working.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_broken_character_costs_no_line_and_no_turn() {
        use std::process::Stdio;
        let id = format!("broken-character-{}", uuid::Uuid::now_v7());
        let (mut agent, stdout) = crate::harness::scripted::Agent::new(&id);
        let sink = agent.sink();
        let mut other = tokio::process::Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::null()).kill_on_drop(true).spawn().unwrap();
        let stdin = std::sync::Arc::new(tokio::sync::Mutex::new(other.stdin.take().unwrap()));
        let reader = tokio::spawn(async move {
            super::read_stdout(stdout, &id, "/", Default::default(), Default::default(), Default::default(), stdin, Default::default(), &sink).await
        });

        let says = |text: &str| {
            let head = r#"{"type":"assistant","message":{"id":"m","model":"m","role":"assistant","content":[{"type":"text","text":""#;
            format!(r#"{head}{text}"}}]}},"session_id":"s","uuid":"u"}}"#)
        };
        agent.say(says(r"cut \ud83d here, whole \ud83d\ude00, typed \\ud83d")).await;
        let (before, after) = says("bad@byte").split_once('@').map(|(b, a)| (b.to_string(), a.to_string())).unwrap();
        agent.say([before.as_bytes(), b"\xff", after.as_bytes()].concat()).await;
        agent.say(says("after")).await;
        agent.say(r#"{"type":"result","subtype":"success","is_error":false,"result":"","session_id":"s"}"#).await;

        let text: Vec<_> = agent.sends("assistant_text", 3).await.iter().map(|e| e["text"].as_str().unwrap().to_string()).collect();
        assert_eq!(text[0], "cut \u{fffd} here, whole \u{1f600}, typed \\ud83d");
        assert_eq!(text[1], "bad\u{fffd}byte");
        assert_eq!(text[2], "after");
        assert_eq!(agent.sends("turn_completed", 1).await[0]["status"], "success");
        agent.exit();
        reader.await.unwrap().unwrap();
    }
}
