//! Claude Code's warm start: the spawn a new thread would make, made early.
//! See [`harness::warm`](crate::harness::warm) for when.
//!
//! Spawned in the project rather than parked with `--await-claim` and moved
//! there by `claim_session`: measured on v2.1.332, the claim costs 130–180ms
//! of the first word, about what the rest of the CLI's work before its first
//! request does.
//!
//! `--session-id` is fixed at spawn, before the session exists, so the session
//! runs under the spare's id and the index records it as
//! [`claude_id`](crate::store::SessionIndexItem::claude_id). `DRAY_SESSION_ID`
//! is set for real at the start through `apply_flag_settings`, which reaches
//! the child's own env and so every tool it runs.

use super::control::{ControlLine, ControlRequest, FlagSettings};
use super::{attach, take_pipes, Launch, Launched};
use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, ChildStdout};

pub const WARMS: bool = true;

/// A waiting child and what it was started on.
pub struct Parked {
    picks: Picks,
    /// The id the CLI files the conversation under.
    pub id: String,
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    suggests: bool,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Stops the child without waiting on it: nothing has run in it yet.
    pub fn discard(mut self) {
        let _ = self.child.start_kill();
        tokio::spawn(async move {
            let _ = self.child.wait().await;
        });
    }
}

/// The spawn a new thread in `picks.cwd` would make, under an id of its own.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let model = picks.model.as_ref().context("a Claude Code spare needs a model")?;
    let launch = Launch { model, effort: picks.effort, permission_mode: picks.permission_mode, fast: picks.fast, bot: false };
    let (mut command, suggests) = launch.command().await;
    let id = uuid::Uuid::new_v4().to_string();
    // What a thread with no parent outside a bot's folder is given, which is
    // the only thread a spare is offered to.
    let system_prompt = super::system_prompt(&id, &picks.cwd).await;
    let mut child = command
        .args(["--append-system-prompt", &system_prompt, "--session-id", &id])
        .current_dir(&picks.cwd)
        .env("DRAY_SESSION_ID", alias)
        .spawn()
        .context("couldn't start a spare claude")?;
    let (stdin, stdout) = take_pipes(&mut child)?;
    Ok(Parked { picks: picks.clone(), id, child, stdin, stdout, suggests })
}

/// Makes `parked` `session_id`'s and starts reading it as that session. Its
/// `DRAY_SESSION_ID` goes ahead of the prompt on the same pipe, which the CLI
/// reads in order, so no tool the first turn runs sees the placeholder.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let Parked { picks, child, mut stdin, stdout, suggests, .. } = parked;
    let env = BTreeMap::from([("DRAY_SESSION_ID".to_string(), session_id.to_string())]);
    let settings = FlagSettings { fast_mode: picks.fast, env: Some(env) };
    let mut line = serde_json::to_string(&ControlLine::new(ControlRequest::ApplyFlagSettings { settings }))?;
    line.push('\n');
    stdin.write_all(line.as_bytes()).await?;
    stdin.flush().await?;
    let model = picks.model.as_ref().context("a Claude Code spare needs a model")?;
    let launched =
        Launched { model: model.id.clone(), effort: picks.effort, permission_mode: picks.permission_mode, fast: picks.fast, suggests };
    attach(child, stdin, stdout, session_id, &picks.cwd, launched, app).await
}
