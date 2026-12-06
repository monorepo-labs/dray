//! One warm `claude` held ready for the next new thread.
//!
//! A cold spawn costs a new thread's first word the CLI's whole start-up —
//! 0.8s with an empty config, 2.5s with a real user's on an M1. A spare is
//! that spawn made early, in the project the reader is about to start a thread
//! in, so the prompt finds a child already waiting on stdin. One at most,
//! since each costs ~180MB, and stopped once nobody has wanted one for
//! [`IDLE`].
//!
//! Spawned in the project rather than parked with `--await-claim` and moved
//! there by `claim_session`: measured on v2.1.332, the claim costs 130–180ms
//! of the first word, about what the rest of the CLI's work before its first
//! request does. The price is a spare that serves one project, so the composer
//! asks for one where it is pointed (`prewarm_session`).
//!
//! `--session-id` is fixed at spawn, before the session exists, so the session
//! runs under the spare's id and the index records it as
//! [`claude_id`](crate::store::SessionIndexItem::claude_id). `DRAY_SESSION_ID`
//! arrives through `apply_flag_settings`, which reaches the child's own env and
//! so every tool it runs.

use super::control::{ControlLine, ControlRequest, FlagSettings};
use super::{attach, take_pipes, Launch, Launched};
use crate::events::ApprovalPolicy;
use crate::models::{Effort, Model};
use crate::session::Session;
use crate::sink::Sink;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;

/// How long a spare waits unwanted before it is stopped. Wanted means a new
/// thread was started, or the new-thread composer was opened or typed in.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// How long one spare is used at all. It read the reader's settings, plugins
/// and MCP config when it started, so an old one would run on stale ones.
const MAX_AGE: Duration = Duration::from_secs(30 * 60);

/// A spare never exits on its own while it waits, so one that did is a CLI
/// that cannot start here — a broken install, a login gone. No other is tried
/// for this long, so such a machine is not spawning a dying child per thread.
const BACKOFF: Duration = Duration::from_secs(10 * 60);

/// What a spare is spawned on, and so the new threads it can stand in for.
#[derive(Clone, Debug)]
pub struct Picks {
    pub model: Model,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
    /// The project, which is also the folder it runs in.
    pub cwd: String,
}

impl Picks {
    fn same(&self, other: &Picks) -> bool {
        self.model.arg == other.model.arg
            && self.effort == other.effort
            && self.permission_mode == other.permission_mode
            && self.fast == other.fast
            && self.cwd == other.cwd
    }
}

/// A waiting child and what it was started on.
pub struct Spare {
    picks: Picks,
    /// The id the CLI files the conversation under.
    pub id: String,
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    born: Instant,
    wanted: Instant,
}

impl Spare {
    fn usable(&mut self, now: Instant) -> bool {
        matches!(self.child.try_wait(), Ok(None)) && now.duration_since(self.born) < MAX_AGE
    }

    /// Stops the child without waiting on it: nothing has run in it yet.
    pub fn discard(mut self) {
        let _ = self.child.start_kill();
        tokio::spawn(async move {
            let _ = self.child.wait().await;
        });
    }
}

struct Pool {
    spare: Option<Spare>,
    /// Set by a spare that exited on its own, see [`BACKOFF`].
    backoff_until: Option<Instant>,
}

static POOL: Mutex<Pool> = Mutex::const_new(Pool { spare: None, backoff_until: None });

/// The spare, where one is up on these exact picks. Anything else is left for
/// [`want`] to replace, so a send on other picks never stops one being made.
pub async fn take(picks: &Picks) -> Option<Spare> {
    let mut pool = POOL.lock().await;
    let now = Instant::now();
    let ready = pool.spare.as_mut().is_some_and(|spare| spare.picks.same(picks) && spare.usable(now));
    ready.then(|| pool.spare.take()).flatten()
}

/// Has a spare on `picks` ready soon, after `delay`: kept where one is up,
/// else started, replacing one on other picks. The delay keeps a new spare's
/// start-up off the CPU while the thread that just took one starts its turn.
pub fn want(picks: Picks, delay: Duration) {
    start_sweep();
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        if let Err(e) = ensure(picks).await {
            eprintln!("[claude spare] {e:#}");
        }
    });
}

async fn ensure(picks: Picks) -> Result<()> {
    let mut pool = POOL.lock().await;
    let now = Instant::now();
    if let Some(spare) = pool.spare.as_mut() {
        if spare.picks.same(&picks) && spare.usable(now) {
            spare.wanted = now;
            return Ok(());
        }
    }
    retire(&mut pool, now);
    if pool.backoff_until.is_some_and(|until| now < until) {
        return Ok(());
    }
    pool.spare = Some(spawn(picks).await?);
    Ok(())
}

/// Stops the spare there is, backing off where it had exited on its own.
fn retire(pool: &mut Pool, now: Instant) {
    if let Some(mut old) = pool.spare.take() {
        if matches!(old.child.try_wait(), Ok(Some(_))) {
            pool.backoff_until = Some(now + BACKOFF);
        }
        old.discard();
    }
}

/// The spawn a new thread in `picks.cwd` would make, under an id of its own.
async fn spawn(picks: Picks) -> Result<Spare> {
    let launch = Launch {
        model: &picks.model,
        effort: picks.effort,
        permission_mode: picks.permission_mode,
        fast: picks.fast,
        bot: false,
    };
    let mut command = launch.command().await;
    let id = uuid::Uuid::new_v4().to_string();
    // What a thread with no parent outside a bot's folder is given, which is
    // the only thread a spare is offered to.
    let system_prompt = super::system_prompt(&id, &picks.cwd).await;
    let mut child = command
        .args(["--append-system-prompt", &system_prompt, "--session-id", &id])
        .current_dir(&picks.cwd)
        // Set at the start instead. One inherited from whoever started this
        // process would name the wrong session until then.
        .env_remove("DRAY_SESSION_ID")
        .spawn()
        .context("couldn't start a spare claude")?;
    let (stdin, stdout) = take_pipes(&mut child)?;
    let now = Instant::now();
    Ok(Spare { picks, id, child, stdin, stdout, born: now, wanted: now })
}

/// Makes `spare` `session_id`'s and starts reading it as that session. Its
/// `DRAY_SESSION_ID` goes ahead of the prompt on the same pipe, which the CLI
/// reads in order, so no tool the first turn runs can miss it.
pub async fn start(spare: Spare, session_id: &str, app: &Sink) -> Result<Session> {
    let Spare { picks, child, mut stdin, stdout, .. } = spare;
    let env = BTreeMap::from([("DRAY_SESSION_ID".to_string(), session_id.to_string())]);
    let settings = FlagSettings { fast_mode: picks.fast, env: Some(env) };
    let mut line = serde_json::to_string(&ControlLine::new(ControlRequest::ApplyFlagSettings { settings }))?;
    line.push('\n');
    stdin.write_all(line.as_bytes()).await?;
    stdin.flush().await?;
    let launched = Launched {
        model: picks.model.id.clone(),
        effort: picks.effort,
        permission_mode: picks.permission_mode,
        fast: picks.fast,
    };
    attach(child, stdin, stdout, session_id, &picks.cwd, launched, app).await
}

/// Stops an unwanted, dead or stale spare. Started with the first want.
fn start_sweep() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async {
            let mut tick = tokio::time::interval(Duration::from_secs(30));
            loop {
                tick.tick().await;
                let mut pool = POOL.lock().await;
                let now = Instant::now();
                let stale = pool
                    .spare
                    .as_mut()
                    .is_some_and(|s| !s.usable(now) || now.duration_since(s.wanted) >= IDLE);
                if stale {
                    retire(&mut pool, now);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(cwd: &str, model: &str) -> Picks {
        let model = serde_json::from_value(serde_json::json!({"id": model, "label": model, "efforts": [], "arg": model}));
        Picks {
            model: model.unwrap(),
            effort: None,
            permission_mode: ApprovalPolicy::Auto,
            fast: false,
            cwd: cwd.into(),
        }
    }

    /// A spare was spawned in one project on one model, and runs nowhere else.
    #[test]
    fn a_spare_stands_in_only_for_its_own_picks() {
        let spare = picks("/p", "haiku");
        assert!(spare.same(&picks("/p", "haiku")));
        assert!(!spare.same(&picks("/q", "haiku")), "another project");
        assert!(!spare.same(&picks("/p", "opus")), "another model");
        assert!(!spare.same(&Picks { fast: true, ..picks("/p", "haiku") }), "fast");
        assert!(!spare.same(&Picks { permission_mode: ApprovalPolicy::Plan, ..picks("/p", "haiku") }), "stance");
    }
}
