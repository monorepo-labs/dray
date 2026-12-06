//! fx's warm start: the spawn and `initialize` a new thread would make, made
//! early. See [`harness::warm`](crate::harness::warm) for when.
//!
//! The session itself is opened at the start, not parked: `session/new` is
//! where fx mints its session, writes it to `~/.fx/sessions` and takes its
//! `session.lock`, so a spare discarded unused would leave one behind. Its
//! system prompt is also asked for there, with the real id, so it is the one
//! a cold start gives.
//!
//! `DRAY_SESSION_ID` stays the placeholder for the child's life: ACP has no
//! way to move a running agent's environment, and the orchestration socket
//! reads the placeholder as the session.

use super::{attach, disable_fx_titles, initialize, open, spawn, Opening, Spawned};
use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use crate::store::next_seq_by_session_id;
use anyhow::{bail, Result};
use serde_json::Value;
use tokio::process::Child;

pub const WARMS: bool = true;

/// A spawned, handshaken child waiting for its session.
pub struct Parked {
    picks: Picks,
    spawned: Spawned,
    hello: Value,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.spawned.child
    }

    /// Stops the child without waiting on it: nothing has run in it yet.
    pub fn discard(self) {
        stop(self.spawned.child);
    }
}

fn stop(mut child: Child) {
    let _ = child.start_kill();
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
}

/// The spawn a new thread in `picks.cwd` would make, handshaken, with
/// `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    disable_fx_titles().await;
    let model = picks.model.as_ref().map(|m| m.arg.as_str());
    let spawned = spawn(&picks.cwd, model, false, alias).await?;
    match initialize(&spawned.client).await {
        Ok(hello) => Ok(Parked { picks: picks.clone(), spawned, hello }),
        Err(error) => {
            stop(spawned.child);
            Err(error)
        }
    }
}

/// Opens `session_id`'s fx session on `parked`, as a cold start does after
/// its handshake.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let Parked { picks, mut spawned, hello } = parked;
    if !matches!(spawned.child.try_wait(), Ok(None)) {
        stop(spawned.child);
        bail!("the spare fx exited before its session opened");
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
    };
    open(attached, Some(hello), opening, app).await
}
