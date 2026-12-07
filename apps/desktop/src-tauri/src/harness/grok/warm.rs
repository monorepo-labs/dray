//! grok's warm start: the spawn and `initialize` a new thread would make,
//! made early. See [`harness::warm`](crate::harness::warm) for when.
//!
//! Model, fast tier and effort ride the command line, so they are spent at
//! park. The stance, the rules and Dray's session id ride `session/new`, which
//! is left for the start: it is what files the session in grok's store, and
//! the rules are asked for with the real id, so they are the cold start's.
//!
//! `initialize` is where grok starts the reader's MCP servers, so a discarded
//! spare takes its whole tree down, as a failed cold start does.
//!
//! `DRAY_SESSION_ID` stays the placeholder for the child's life: ACP has no
//! way to move a running agent's environment, and the orchestration socket
//! reads the placeholder as the session.

use super::{attach, initialize, open, spawn, Opening, Spawned};
use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use crate::store::next_seq_by_session_id;
use anyhow::{bail, Result};
use tokio::process::Child;

pub const WARMS: bool = true;

/// A spawned, handshaken child waiting for its session.
pub struct Parked {
    picks: Picks,
    spawned: Spawned,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.spawned.child
    }

    /// Stops the child and the MCP servers it started, without waiting.
    pub fn discard(self) {
        stop(self.spawned.child);
    }
}

fn stop(mut child: Child) {
    tokio::spawn(async move {
        if let Some(root) = child.id() {
            crate::local_servers::kill_descendants(root).await;
        }
        let _ = child.kill().await;
    });
}

/// The spawn a new thread in `picks.cwd` would make, handshaken, with
/// `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let spawned = spawn(&picks.cwd, picks.model.as_ref(), picks.effort, picks.fast, alias).await?;
    match initialize(&spawned.client).await {
        Ok(_) => Ok(Parked { picks: picks.clone(), spawned }),
        Err(error) => {
            stop(spawned.child);
            Err(error)
        }
    }
}

/// Opens `session_id`'s grok session on `parked`, as a cold start does after
/// its handshake.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let Parked { picks, mut spawned } = parked;
    if !matches!(spawned.child.try_wait(), Ok(None)) {
        stop(spawned.child);
        bail!("the spare grok exited before its session opened");
    }
    let seq_start = match next_seq_by_session_id(session_id).await {
        Ok(seq) => seq,
        Err(error) => {
            stop(spawned.child);
            return Err(error);
        }
    };
    let attached = attach(spawned, session_id, &picks.cwd, seq_start, app);
    let opening = Opening {
        session_id,
        model: picks.model.as_ref(),
        effort: picks.effort,
        permission_mode: picks.permission_mode,
        fast: picks.fast,
        session_cwd: &picks.cwd,
        is_new_session: true,
        fork_from: None,
    };
    open(attached, true, opening).await
}
