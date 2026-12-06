//! pi's warm start: the spawn a new thread would make, made early. See
//! [`harness::warm`](crate::harness::warm) for when.
//!
//! pi's resume handle is the session file named at spawn, `<session id>.jsonl`,
//! and pi has no way to move a running session onto another path short of
//! `switch_session`, which rebuilds the whole runtime and reloads every
//! extension. So a spare is spawned on a name of its own, `warm-<alias>.jsonl`,
//! created empty first, and the session's own name is hard-linked to it at the
//! start. Both name one file: pi reads an empty file as a new session, writes
//! its header there at once and only ever appends after, opening by path each
//! time, so every line it writes lands under the session's name too. The
//! spare's name goes when the child exits; a resume spawns on the session's.

use super::{attach, shutdown, Launch, APPEND_SYSTEM_PROMPT};
use crate::harness::warm::Picks;
use crate::harness::Harness::Pi;
use crate::session::Session;
use crate::sink::Sink;
use crate::store;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tokio::process::Child;

pub const WARMS: bool = true;

/// A spawned pi waiting for its session.
pub struct Parked {
    picks: Picks,
    child: Child,
    /// The session file it was spawned on.
    file: PathBuf,
}

impl Parked {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }

    /// Asks the child to leave and removes its file. Never a plain kill: that
    /// leaves pi's auth lock for the next pi to wait out.
    pub fn discard(mut self) {
        tokio::spawn(async move {
            if let Some(stdin) = self.child.stdin.take() {
                shutdown(&mut self.child, &super::rpc::PiClient::new(stdin)).await;
            }
            let _ = tokio::fs::remove_file(&self.file).await;
        });
    }
}

/// The spawn a new thread in `picks.cwd` would make, on a session file of its
/// own and with `DRAY_SESSION_ID` set to `alias`.
pub async fn park(picks: &Picks, alias: &str) -> Result<Parked> {
    let dir = store::get_pi_sessions_dir().await?;
    sweep_once(&dir).await;
    let file = dir.join(format!("{WARM_PREFIX}{alias}.jsonl"));
    // Empty rather than absent: pi writes an absent file whole at the first
    // prompt and with `O_EXCL`, which a link made before then would fail.
    tokio::fs::write(&file, b"").await.with_context(|| format!("could not create {}", file.display()))?;
    let launch = Launch { model: picks.model.as_ref(), effort: picks.effort, permission_mode: picks.permission_mode };
    // What a thread with no parent outside a bot's folder is given, which is
    // the only thread a spare is offered to.
    let system_prompt = crate::bots::system_prompt(APPEND_SYSTEM_PROMPT, alias, &picks.cwd, Pi).await;
    match launch.spawn(&file, &picks.cwd, &system_prompt, alias).await {
        Ok(child) => Ok(Parked { picks: picks.clone(), child, file }),
        Err(e) => {
            let _ = tokio::fs::remove_file(&file).await;
            Err(e)
        }
    }
}

/// Makes `parked` `session_id`'s: links the session's file to the spare's and
/// starts reading it as that session.
///
/// pi's tools still see the placeholder `DRAY_SESSION_ID` for the child's whole
/// life, which the orchestration socket reads as this session.
pub async fn start(parked: Parked, session_id: &str, app: &Sink) -> Result<Session> {
    let session_file = store::pi_session_file(session_id).await?;
    if let Err(e) = tokio::fs::hard_link(&parked.file, &session_file).await {
        parked.discard();
        return Err(e).context("could not link a spare pi's session file");
    }
    let Parked { picks, child, file } = parked;
    let launch = Launch { model: picks.model.as_ref(), effort: picks.effort, permission_mode: picks.permission_mode };
    let session = attach(child, session_id, &picks.cwd, &launch, Some(file.clone()), app).await;
    if session.is_err() {
        // The caller starts a cold pi on the session's file next, which has to
        // find no spare's header there.
        let _ = tokio::fs::remove_file(&session_file).await;
        let _ = tokio::fs::remove_file(&file).await;
    }
    session
}

const WARM_PREFIX: &str = "warm-";

/// Removes spare files a server that died left behind, once per process and
/// before this one parks any: a spare-born session's would otherwise hold its
/// conversation after the session itself is deleted.
async fn sweep_once(dir: &Path) {
    static SWEPT: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    SWEPT
        .get_or_init(|| async {
            let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return };
            while let Ok(Some(entry)) = entries.next_entry().await {
                if entry.file_name().to_string_lossy().starts_with(WARM_PREFIX) {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        })
        .await;
}
