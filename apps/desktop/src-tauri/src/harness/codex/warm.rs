//! Codex's warm start: the spawn, handshake and `thread/start` a new thread
//! would make, made early. See [`harness::warm`](crate::harness::warm) for when.
//!
//! The thread opens at park because nothing in it names the session: cwd and
//! settings are the picks, and the developer instructions are the base text
//! for any thread a spare is offered to. A thread that never takes a turn
//! leaves no rollout on disk (measured on 0.174), so a discarded spare leaves
//! nothing behind.
//!
//! `DRAY_SESSION_ID` stays the placeholder in the agent's shells. Only
//! `thread/start`'s `config` can set it per thread
//! (`shell_environment_policy.set`, measured), which would put that call back
//! in the first word; the orchestration socket reads the placeholder as the
//! session instead.

use super::{handshake, spawn, start_thread, Launched, Spawned, TurnSettings, DEVELOPER_INSTRUCTIONS};
use crate::harness::warm::Picks;
use crate::session::Session;
use crate::sink::Sink;
use crate::store;
use anyhow::{Context, Result};
use serde_json::Value;
use tokio::process::Child;

pub const WARMS: bool = true;

/// A child with its thread open, waiting for its session.
pub struct Parked {
    launched: Launched,
    spawned: Spawned,
    settings: TurnSettings,
    thread_id: String,
    /// The server's answer to `thread/start`.
    opened: Value,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.spawned.child
    }

    /// Stops the child without waiting on it: nothing has run in it yet.
    pub fn discard(mut self) {
        let _ = self.spawned.child.start_kill();
        tokio::spawn(async move {
            let _ = self.spawned.child.wait().await;
        });
    }
}

/// Spawns and handshakes a child for a new thread on `picks` and opens the
/// thread, with `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let model = picks.model.as_ref().context("a Codex spare needs a model")?;
    let mut settings = TurnSettings::new(model, picks.effort, picks.permission_mode, picks.fast);
    settings.developer_instructions =
        crate::bots::system_prompt(DEVELOPER_INSTRUCTIONS, alias, &picks.cwd, crate::session::Harness::Codex).await;
    let mut spawned = spawn(&picks.cwd, &picks.cwd, alias, None, 0).await?;
    let opened = async {
        handshake(&spawned.client).await?;
        start_thread(&spawned.client, &settings, &picks.cwd).await
    };
    match opened.await {
        Ok((thread_id, opened)) => {
            let launched = Launched {
                model: model.id.clone(),
                effort: picks.effort,
                permission_mode: picks.permission_mode,
                fast: picks.fast,
            };
            Ok(Parked { launched, spawned, settings, thread_id, opened })
        }
        Err(e) => {
            let _ = spawned.child.kill().await;
            Err(e)
        }
    }
}

/// Makes `parked` `session_id`'s: records its thread on the index and hands
/// the reader the session.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    // Recorded before the first prompt, as a cold start does, so a session
    // whose child dies mid turn still resumes rather than starting over.
    let bound = async {
        store::set_session_thread_id(session_id, &parked.thread_id).await?;
        store::next_seq_by_session_id(session_id).await
    };
    let seq = match bound.await {
        Ok(seq) => seq,
        Err(e) => {
            parked.discard();
            return Err(e);
        }
    };
    let Parked { launched, spawned, settings, thread_id, opened } = parked;
    spawned.resume_seq_at(seq);
    Ok(spawned.into_session(session_id, app, thread_id, &opened, settings, launched))
}
