//! oh-my-pi, over `omp --mode rpc-ui`.
//!
//! omp is a fork of pi and its RPC is a dialect of pi's, so a session runs on
//! the pi harness's core — [`PiClient`], the mapper, the desk — with
//! [`Dialect::Omp`] picking out what differs: a `ready` line and protocol
//! negotiation, chunked frames, `prompt_result` and a richer `agent_end` for
//! closing a turn, `abort_and_restore_queue` for Stop, HTML forms for the
//! `ask` tool. What is omp's alone lives here: the spawn, the session
//! directory, the stance flags and the two probes.
//!
//! `rpc-ui` rather than `rpc`: plain `rpc` leaves the `ask` tool out
//! altogether, and the reader's question card is the one way an omp asks.
//!
//! omp adopts Dray's session id (`--session-id`), unlike pi, and keeps each
//! session in a directory Dray names (`--session-dir`), so a resume is the same
//! spawn again and a fork is a copied directory.

pub mod accounts;
#[cfg(test)]
mod captures;
pub mod commands;
pub mod form;
pub mod frame;
pub mod models;
pub mod subagents;
pub mod warm;

use crate::events::ApprovalPolicy;
use crate::harness::pi::{self, rpc::Dialect, rpc::PiClient, Picks};
use crate::harness::Harness::Omp;
use crate::keyring::Keyring;
use crate::models::{Effort, Model};
use crate::session::Session;
use crate::sink::Sink;
use crate::store;
use anyhow::{Context, Result};
use serde_json::json;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Child;

/// Appended to omp's own system prompt on every spawn, resume included.
const APPEND_SYSTEM_PROMPT: &str = include_str!("system_prompt.md");

/// omp's read-only built-ins, the whole of what `Plan` means here.
///
/// An allowlist under `--no-tools`, which also drops MCP, LSP, extensions and
/// custom tools: any of those can write, and none is named here. `todo` and
/// `ask` write nothing to the tree and are what a plan is made of. omp's own
/// `/plan` is drawn by its terminal UI alone and does nothing over RPC.
///
/// Only tools every omp has: one it lacks here fails the spawn outright
/// ("Built-in tool unavailable"), as `find` does without a judge model.
const PLAN_TOOLS: [&str; 6] = ["read", "grep", "glob", "todo", "ask", "web_search"];

/// The `--approval-mode` a stance wants.
///
/// omp's gate is its own and fixed for the process, so a stance change
/// respawns (`applies_permission_in_place: false`). `write` asks before
/// anything that changes the tree or runs a command and lets reads through,
/// which is what Auto promises; `always-ask` asks for every tool.
fn approval_mode(mode: ApprovalPolicy) -> &'static str {
    match mode {
        ApprovalPolicy::Plan | ApprovalPolicy::Manual => "always-ask",
        ApprovalPolicy::Auto => "write",
        ApprovalPolicy::DontAsk | ApprovalPolicy::BypassPermissions => "yolo",
    }
}

/// Spawns a session's omp, on its own session directory, and handshakes it.
///
/// A new session and a resume are one spawn: `--session-id` opens the session
/// carrying Dray's id in that directory, or starts one under it.
pub async fn init(
    session_id: &str,
    model: Option<&Model>,
    effort: Option<Effort>,
    permission_mode: ApprovalPolicy,
    cwd: &str,
    session_cwd: &str,
    app: &Sink,
) -> Result<Session> {
    let dir = store::omp_session_dir(session_id).await?;
    let picks = Picks { model, effort, permission_mode };
    let system_prompt = crate::bots::system_prompt(APPEND_SYSTEM_PROMPT, session_id, session_cwd, Omp).await;
    let child = spawn(&picks, &dir, Some(session_id), cwd, &system_prompt, session_id).await?;
    pi::attach_as(Dialect::Omp, child, session_id, session_cwd, picks, None, app).await
}

/// Starts `omp --mode rpc-ui` in `cwd`, keeping its sessions in `dir`, its
/// `dray` calls naming `dray_session_id`. `session_id` is omitted for a spare,
/// which is bound to its session later with `open_session`.
async fn spawn(
    picks: &Picks<'_>,
    dir: &Path,
    session_id: Option<&str>,
    cwd: &str,
    system_prompt: &str,
    dray_session_id: &str,
) -> Result<Child> {
    let mut args: Vec<String> = vec![
        "--mode".into(),
        "rpc-ui".into(),
        "--session-dir".into(),
        dir.to_string_lossy().into_owned(),
        // omp otherwise moves a session started in `~` into a temp directory,
        // and a reader's home is an ordinary place for a no-project task.
        "--allow-home".into(),
    ];

    if let Some(id) = session_id {
        args.push("--session-id".into());
        args.push(id.to_string());
    }

    // One flag carrying both halves: omp resolves `provider/id` exactly, where
    // a bare id is matched fuzzily and two providers can serve one name.
    if let Some(model) = picks.model {
        args.push("--model".into());
        args.push(format!("{}/{}", model.provider, model.arg));
    }

    if let Some(effort) = picks.effort {
        args.push("--thinking".into());
        args.push(effort.as_arg().to_string());
    }

    args.push("--approval-mode".into());
    args.push(approval_mode(picks.permission_mode).into());

    if picks.permission_mode == ApprovalPolicy::Plan {
        args.push("--no-tools".into());
        args.push("--tools".into());
        args.push(PLAN_TOOLS.join(","));
    }

    args.push("--append-system-prompt".into());
    args.push(system_prompt.to_string());

    let bin = crate::binpath::omp().await;
    let mut command = crate::binpath::command(&bin);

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
        .context("couldn't start omp")
}

/// Binds a running omp to `session_id`'s conversation in `dir`, as a cold
/// spawn with `--session-id` would have.
async fn open_session(client: &PiClient, dir: &Path, session_id: &str) -> Result<()> {
    let answer = client
        .request_within(
            "open_session",
            json!({"sessionDir": dir.to_string_lossy(), "sessionId": session_id}),
            pi::rpc::HANDSHAKE_TIMEOUT,
        )
        .await?;
    // An extension can veto a session change, which omp answers as success.
    if answer["cancelled"] == true {
        anyhow::bail!("omp refused to open the session");
    }
    Ok(())
}

/// Spawns a throwaway omp for a picker to ask one question of, in `cwd` where
/// the answer depends on the directory. Negotiates protocol 2 first: the model
/// list alone runs past v1's 1 MiB line once a gateway's hundreds of models
/// are in it, and v1 cuts an oversized answer down to an error.
pub(super) async fn spawn_probe(cwd: Option<&str>, what: &str) -> Result<(Child, PiClient)> {
    spawn_throwaway(cwd, what, true).await
}

/// [`spawn_probe`], but free to ask for the keyring's password: signing out is
/// the reader's own act, and omp may need the keyring for it.
pub(super) async fn spawn_to_sign_out() -> Result<(Child, PiClient)> {
    spawn_throwaway(None, "sign-ins", false).await
}

async fn spawn_throwaway(cwd: Option<&str>, what: &str, quiet: bool) -> Result<(Child, PiClient)> {
    let bin = crate::binpath::omp().await;
    let mut command = crate::binpath::command(&bin);
    // `--no-session` keeps every probe out of the reader's own session list.
    command
        .args(["--mode", "rpc", "--no-session", "--allow-home"])
        .env("PATH", crate::harness::agent_path(&bin))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let locked = quiet && crate::keyring::keep_quiet(&mut command).await == Keyring::Locked;
    let mut child = command
        .spawn()
        .with_context(|| format!("couldn't start omp to ask for its {what}"))?;

    let stdin = child.stdin.take().context("failed to take stdin")?;
    let stdout = child.stdout.take().context("failed to take stdout")?;
    let stderr = child.stderr.take().context("failed to take stderr")?;
    let client = PiClient::with_dialect(stdin, Dialect::Omp);

    tokio::spawn({
        let client = client.clone();
        async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut chunks = frame::Chunks::default();
            while let Ok(Some(line)) = lines.next_line().await {
                if let frame::Framed::Line(line) = chunks.feed(&line) {
                    client.accept(&line).await;
                }
            }
            // omp that exits before answering would otherwise hold the
            // handshake for its whole timeout.
            client.fail_pending();
        }
    });
    // Drained to the end, so omp never writes into a closed pipe.
    let said = tokio::spawn(async move {
        let mut stderr = BufReader::new(stderr);
        let mut head = Vec::new();
        let _ = (&mut stderr).take(8 * 1024).read_to_end(&mut head).await;
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&head).into_owned()
    });

    let negotiated = client
        .request_within("negotiate_protocol", json!({"protocolVersion": 2}), pi::rpc::HANDSHAKE_TIMEOUT)
        .await;
    if let Err(error) = negotiated {
        pi::shutdown(&mut child, &client).await;
        let said = tokio::time::timeout(std::time::Duration::from_secs(1), said)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        if said.contains(NO_MODEL) {
            return Err(NoModel { locked }.into());
        }
        return Err(error).with_context(|| format!("omp did not answer when asked for its {what}"));
    }
    Ok((child, client))
}

/// What omp prints on exiting at start with no provider signed in, rpc mode
/// included: no flag starts it without a model.
const NO_MODEL: &str = "No default model selected";

/// A probe refused because omp has no provider to run on, which for the
/// accounts row is simply signed out, unless a locked keyring holds the key
/// to its sign-ins.
#[derive(Debug)]
pub struct NoModel {
    pub locked: bool,
}

impl std::fmt::Display for NoModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.locked {
            "The keyring is locked, so omp's sign-ins can't be read"
        } else {
            "omp has no provider signed in: run `omp login`"
        })
    }
}

impl std::error::Error for NoModel {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_withholds_every_tool_that_writes() {
        for tool in ["write", "edit", "bash", "eval", "ast_edit", "task", "debug"] {
            assert!(!PLAN_TOOLS.contains(&tool), "{tool} writes");
        }
    }

    #[test]
    fn every_stance_maps_to_a_mode_omp_accepts() {
        let modes = ["always-ask", "always-ask-cached", "write", "yolo"];
        for stance in [
            ApprovalPolicy::Plan,
            ApprovalPolicy::Manual,
            ApprovalPolicy::Auto,
            ApprovalPolicy::DontAsk,
            ApprovalPolicy::BypassPermissions,
        ] {
            assert!(modes.contains(&approval_mode(stance)));
        }
    }
}
