//! This harness's warm start. See [`harness::warm`](crate::harness::warm).

use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use anyhow::{bail, Result};
use tokio::process::Child;

pub const WARMS: bool = false;

/// A spawned child waiting for its session.
pub struct Parked {
    child: Child,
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

/// Spawns and handshakes a child for a new thread on `picks`, with
/// `DRAY_SESSION_ID` set to `alias`.
pub async fn park(_picks: &Picks, _alias: &str) -> Result<Parked> {
    bail!("no warm start for this agent yet")
}

/// Binds `parked` to `session_id`: what `init` does after its spawn.
pub async fn start(_parked: Parked, _session_id: &str, _app: &Sink) -> Result<Session> {
    bail!("no warm start for this agent yet")
}
