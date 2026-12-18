//! omp's warm start. See [`harness::warm`](crate::harness::warm) for when.
//!
//! omp can move a running process onto another conversation: `open_session`
//! with a directory and an id binds the session carrying that id there, or
//! starts one under it, as `--session-dir … --session-id …` would at spawn.
//! So a spare runs on a directory of its own, `warm-<alias>`, and is bound at
//! the start; its directory goes when the child exits.

use super::{open_session, spawn, APPEND_SYSTEM_PROMPT};
use crate::harness::pi::{self, rpc::Dialect};
use crate::harness::warm::Picks;
use crate::harness::Harness::Omp;
use crate::session::{Session, Transport};
use crate::sink::Sink;
use crate::store;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tokio::process::Child;

pub const WARMS: bool = true;

/// A spawned omp waiting for its session.
pub struct Parked {
    picks: Picks,
    child: Child,
    /// The session directory it was spawned on.
    dir: PathBuf,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Asks the child to leave by EOF, then removes its directory.
    pub fn discard(mut self) {
        tokio::spawn(async move {
            if let Some(stdin) = self.child.stdin.take() {
                let client = pi::rpc::PiClient::with_dialect(stdin, Dialect::Omp);
                pi::shutdown(&mut self.child, &client).await;
            }
            let _ = tokio::fs::remove_dir_all(&self.dir).await;
        });
    }
}

/// The spawn a new thread in `picks.cwd` would make, on a session directory
/// of its own and with `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let root = store::get_omp_sessions_dir().await?;
    sweep_once(&root).await;
    let dir = root.join(format!("{WARM_PREFIX}{alias}"));
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("could not create {}", dir.display()))?;
    let launch = pi::Picks { model: picks.model.as_ref(), effort: picks.effort, permission_mode: picks.permission_mode };
    let system_prompt = crate::bots::system_prompt(APPEND_SYSTEM_PROMPT, alias, &picks.cwd, Omp).await;
    match spawn(&launch, &dir, None, &picks.cwd, &system_prompt, alias).await {
        Ok(child) => Ok(Parked { picks: picks.clone(), child, dir }),
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            Err(e)
        }
    }
}

/// Makes `parked` `session_id`'s: reads it as that session, then binds it to
/// the session's own directory.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let Parked { picks, child, dir } = parked;
    let session_dir = store::omp_session_dir(session_id).await?;
    let launch = pi::Picks { model: picks.model.as_ref(), effort: picks.effort, permission_mode: picks.permission_mode };
    let mut session =
        pi::attach_as(Dialect::Omp, child, session_id, &picks.cwd, launch, Some(dir), app).await?;
    let Transport::Pi(client) = &session.stdin else {
        unreachable!("an omp session speaks over a pi client");
    };
    let client = client.clone();
    if let Err(error) = open_session(&client, &session_dir, session_id).await {
        pi::shutdown(&mut session.child, &client).await;
        return Err(error).context("a spare omp could not open its session");
    }
    Ok(session)
}

const WARM_PREFIX: &str = "warm-";

/// Removes spare directories a server that died left behind, once per process.
async fn sweep_once(root: &Path) {
    static SWEPT: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    SWEPT
        .get_or_init(|| async {
            let Ok(mut entries) = tokio::fs::read_dir(root).await else { return };
            while let Ok(Some(entry)) = entries.next_entry().await {
                if entry.file_name().to_string_lossy().starts_with(WARM_PREFIX) {
                    let _ = tokio::fs::remove_dir_all(entry.path()).await;
                }
            }
        })
        .await;
}
