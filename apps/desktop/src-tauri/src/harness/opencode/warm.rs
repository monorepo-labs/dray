//! OpenCode's warm start. See [`harness::warm`](crate::harness::warm).
//!
//! A spare is spawned, initialized and given its OpenCode session, on the
//! reader's model, effort and stance: measured on 1.19.6, the spawn and
//! `initialize` take ~1.1s and `session/new` another ~1s, which is also when
//! OpenCode starts the reader's MCP and language servers. The session waits
//! unprompted, so a spare dropped unused deletes it, or every abandoned
//! composer would leave an empty "New session" in OpenCode's own list.
//!
//! Its rules file and `DRAY_SESSION_ID` are the placeholder's, fixed at spawn.
//! The text is the same either way: a spare is only offered to a thread with
//! no parent outside a bot's folder, which gets the base rules alone.

use super::{kill_tree, open_session, rules_path, spawn, start_reader, write_rules, Open, Opened, Spawned};
use crate::harness::codex::rpc::{Incoming, RpcClient};
use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use crate::store;
use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub const WARMS: bool = true;

/// A spawned child with its OpenCode session open, waiting for a Dray one.
pub struct Parked {
    picks: Picks,
    alias: String,
    child: Child,
    client: RpcClient,
    opened: Opened,
    /// Reads stdout until the start, which takes the lines back.
    pump: JoinHandle<Lines<BufReader<ChildStdout>>>,
    stop: oneshot::Sender<()>,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Stops the child and its servers, and deletes the session it opened.
    pub fn discard(self) {
        let Parked { mut child, opened, alias, picks, .. } = self;
        tokio::spawn(async move {
            kill_tree(&mut child).await;
            forget(&opened.id, &alias, &picks.cwd).await;
        });
    }
}

/// Spawns and handshakes a child for a new thread on `picks`, its OpenCode
/// session opened, with `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let rules = write_rules(alias, &picks.cwd).await?;
    let Spawned { mut child, client, stdout } = spawn(&picks.cwd, &picks.cwd, &rules, picks.permission_mode, alias).await?;
    let (stop, stopped) = oneshot::channel();
    let pump = tokio::spawn(pump(BufReader::new(stdout).lines(), client.clone(), picks.cwd.clone(), stopped));
    let opened = open_session(
        &client,
        None,
        &picks.cwd,
        Open::New,
        picks.model.as_ref(),
        picks.effort,
        picks.permission_mode,
    )
    .await;
    match opened {
        Ok(opened) => Ok(Parked { picks: picks.clone(), alias: alias.to_string(), child, client, opened, pump, stop }),
        Err(error) => {
            kill_tree(&mut child).await;
            let _ = tokio::fs::remove_file(rules_path(alias).await?).await;
            Err(error)
        }
    }
}

/// Binds `parked` to `session_id`: records its OpenCode session on the index
/// and hands its stdout to the session's read loop.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let Parked { picks, alias, mut child, client, opened, pump, stop } = parked;
    let _ = stop.send(());
    let bound = async {
        let lines = pump.await.context("the spare's reader panicked")?;
        store::set_session_thread_id(session_id, &opened.id).await?;
        anyhow::Ok(lines)
    };
    let lines = match bound.await {
        Ok(lines) => lines,
        Err(error) => {
            kill_tree(&mut child).await;
            forget(&opened.id, &alias, &picks.cwd).await;
            return Err(error);
        }
    };
    let reader = start_reader(lines, &client, session_id, &picks.cwd, 0, app);
    Ok(reader.hand_over(child, client, opened, picks.model.as_ref(), picks.permission_mode))
}

/// Routes the handshake's answers until the start, which takes the lines back
/// for the session's own read loop. What else arrives before a prompt is
/// dropped, as a cold start's read loop drops it, bar the command list.
async fn pump(
    mut lines: Lines<BufReader<ChildStdout>>,
    client: RpcClient,
    cwd: String,
    mut stop: oneshot::Receiver<()>,
) -> Lines<BufReader<ChildStdout>> {
    loop {
        let line = tokio::select! {
            biased;
            _ = &mut stop => return lines,
            line = lines.next_line() => line,
        };
        let Ok(Some(line)) = line else {
            return lines;
        };
        match client.accept(&line).await {
            Incoming::Notification { method, params } => {
                if let Ok(note) = super::parser::parse_notification(&method, params) {
                    if let super::parser::OpenCodeUpdate::AvailableCommandsUpdate { available_commands } = note.update {
                        super::commands::remember(&cwd, available_commands);
                    }
                }
            }
            // Nothing asks before a prompt; refused rather than left to block.
            Incoming::Request { id, .. } => {
                let _ = client.respond_err(id, -32603, "no session yet");
            }
            _ => {}
        }
    }
}

/// Deletes an OpenCode session nothing was sent in, and its rules file.
async fn forget(id: &str, alias: &str, cwd: &str) {
    if let Ok(path) = rules_path(alias).await {
        let _ = tokio::fs::remove_file(path).await;
    }
    super::service::touch();
    let bin = crate::binpath::opencode().await;
    let deleted = tokio::process::Command::new(&bin)
        .args(["session", "delete", id])
        .current_dir(cwd)
        .env("PATH", crate::harness::agent_path(&bin))
        // Null, as for every OpenCode command: an open stdin can hold it.
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(std::time::Duration::from_secs(15), deleted).await {
        Ok(Ok(out)) if out.status.success() => {}
        Ok(Ok(out)) => eprintln!("[opencode warm] couldn't delete {id}: {}", String::from_utf8_lossy(&out.stderr).trim()),
        Ok(Err(err)) => eprintln!("[opencode warm] couldn't delete {id}: {err}"),
        Err(_) => eprintln!("[opencode warm] couldn't delete {id}: timed out"),
    }
}
