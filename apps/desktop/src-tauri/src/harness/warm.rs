//! One warm agent held ready for the next new thread, on any harness.
//!
//! A cold spawn costs a new thread's first word the agent's whole start-up —
//! for Claude Code 0.8s with an empty config, 2.5s with a real user's on an
//! M1. A spare is that spawn, and whatever handshake needs no session, made
//! early in the project the reader is writing a thread for, so the prompt
//! finds an agent already waiting. One at most across every harness, since
//! each costs ~200MB, and held only while the reader writes: the New task
//! composer asks on their first keystroke or dictation and drops it a minute
//! after the last (`src/lib/prewarm.ts`). [`IDLE`] is the server's own drop,
//! for a client that went away.
//!
//! Each harness says how in its own `warm.rs`: `park` spawns and handshakes,
//! `start` binds the parked child to a session. A child reads
//! `DRAY_SESSION_ID` at spawn, before the session exists, so a spare is
//! spawned with a placeholder of its own and the orchestration socket reads
//! that placeholder as the session that took it ([`unalias`]).

use crate::events::ApprovalPolicy;
use crate::harness::Harness;
use crate::models::{Effort, Model};
use crate::session::Session;
use crate::sink::Sink;
use anyhow::Result;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::process::Child;
use tokio::sync::Mutex;

use super::{claude_code, codex, fx, grok, omp, opencode, pi};

/// How long a spare waits unasked before it is stopped. A composer still in
/// use asks every 30s, and drops its spare itself a minute after the last
/// keystroke; this catches one that closed or lost its connection first.
const IDLE: Duration = Duration::from_secs(90);

/// How long one spare is used at all. It read the reader's settings, plugins
/// and MCP config when it started, so an old one would run on stale ones.
const MAX_AGE: Duration = Duration::from_secs(30 * 60);

/// A spare never exits on its own while it waits, so one that did is an agent
/// that cannot start here — a broken install, a login gone. No other is tried
/// on that harness for this long, so such a machine is not spawning a dying
/// child per keystroke.
const BACKOFF: Duration = Duration::from_secs(10 * 60);

/// What a spare is spawned on, and so the new threads it can stand in for.
#[derive(Clone, Debug)]
pub struct Picks {
    pub harness: Harness,
    /// `None` where the harness picks for itself, as pi and fx may.
    pub model: Option<Model>,
    pub effort: Option<Effort>,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
    /// The project, which is also the folder the spare runs in.
    pub cwd: String,
    /// For a task taking a one-task machine's checkout in place (#1927)
    /// rather than a thread on the checkout as it is.
    pub in_place: bool,
}

impl Picks {
    fn same(&self, other: &Picks) -> bool {
        self.harness == other.harness
            && self.model.as_ref().map(|m| &m.arg) == other.model.as_ref().map(|m| &m.arg)
            && self.effort == other.effort
            && self.permission_mode == other.permission_mode
            && self.fast == other.fast
            && self.cwd == other.cwd
            && self.in_place == other.in_place
    }
}

/// Whether `harness` can start a thread on a spare at all.
pub fn warms(harness: Harness) -> bool {
    match harness {
        Harness::ClaudeCode => claude_code::warm::WARMS,
        Harness::Codex => codex::warm::WARMS,
        Harness::Fx => fx::warm::WARMS,
        Harness::Grok => grok::warm::WARMS,
        Harness::OpenCode => opencode::warm::WARMS,
        // Not yet: a spare's unprompted conversation would need deleting.
        Harness::Antigravity => false,
        Harness::Pi => pi::warm::WARMS,
        Harness::Omp => omp::warm::WARMS,
        Harness::Acp(_) | Harness::Other(_) => false,
    }
}

/// A parked child, by harness.
enum Parked {
    ClaudeCode(claude_code::warm::Parked),
    Codex(codex::warm::Parked),
    Fx(fx::warm::Parked),
    Grok(grok::warm::Parked),
    OpenCode(opencode::warm::Parked),
    Pi(pi::warm::Parked),
    Omp(omp::warm::Parked),
}

impl Parked {
    fn child(&mut self) -> &mut Child {
        match self {
            Parked::ClaudeCode(p) => p.child(),
            Parked::Codex(p) => p.child(),
            Parked::Fx(p) => p.child(),
            Parked::Grok(p) => p.child(),
            Parked::OpenCode(p) => p.child(),
            Parked::Pi(p) => p.child(),
            Parked::Omp(p) => p.child(),
        }
    }

    fn discard(self) {
        match self {
            Parked::ClaudeCode(p) => p.discard(),
            Parked::Codex(p) => p.discard(),
            Parked::Fx(p) => p.discard(),
            Parked::Grok(p) => p.discard(),
            Parked::OpenCode(p) => p.discard(),
            Parked::Pi(p) => p.discard(),
            Parked::Omp(p) => p.discard(),
        }
    }
}

/// The branch an in-place spare's checkout was moved onto before it spawned,
/// and where it was. Made first because Claude Code reads the branch and
/// recent commits into its context as it starts, so a spare spawned on the
/// old branch would tell its task the wrong one.
#[derive(Clone, Debug)]
pub struct Branched {
    pub branch: String,
    pub back: String,
}

/// A parked child and what it was started on.
pub struct Spare {
    picks: Picks,
    parked: Parked,
    /// Set for an in-place spare: the session takes this branch with it.
    pub branched: Option<Branched>,
    /// The `DRAY_SESSION_ID` it was spawned with.
    alias: String,
    born: Instant,
    wanted: Instant,
}

impl Spare {
    fn usable(&mut self, now: Instant) -> bool {
        matches!(self.parked.child().try_wait(), Ok(None)) && now.duration_since(self.born) < MAX_AGE
    }

    /// The id Claude Code files the conversation under, which differs from
    /// the session's own on a spare. `None` on every other harness, which
    /// records its own conversation id as it starts.
    pub fn claude_id(&self) -> Option<String> {
        match &self.parked {
            Parked::ClaudeCode(p) => Some(p.id.clone()),
            _ => None,
        }
    }

    /// Stops the child without waiting on it: nothing has run in it yet. An
    /// in-place spare's branch goes with it.
    pub fn discard(self) {
        self.parked.discard();
        if let Some(branched) = self.branched {
            unbranch(self.picks.cwd, branched);
        }
    }

    /// Makes the spare `session_id`'s, and the agent's `dray` calls with it.
    pub async fn start(self, session_id: &str, app: &Sink) -> Result<Session> {
        ALIASES.lock().unwrap().insert(self.alias.clone(), session_id.to_string());
        match self.parked {
            Parked::ClaudeCode(p) => claude_code::warm::start(p, session_id, app).await,
            Parked::Codex(p) => codex::warm::start(p, session_id, app).await,
            Parked::Fx(p) => fx::warm::start(p, session_id, app).await,
            Parked::Grok(p) => grok::warm::start(p, session_id, app).await,
            Parked::OpenCode(p) => opencode::warm::start(p, session_id, app).await,
            Parked::Pi(p) => pi::warm::start(p, session_id, app).await,
            Parked::Omp(p) => omp::warm::start(p, session_id, app).await,
        }
    }
}

struct Pool {
    spare: Option<Spare>,
    /// The park under way, by ticket. Parked outside the lock, since a
    /// handshake can take seconds and a send must never wait on one; a park a
    /// newer want or a drop overtook is thrown away when it lands.
    parking: Option<(u64, Picks)>,
    tickets: u64,
    /// Per harness, set by a spare that failed or exited on its own, see
    /// [`BACKOFF`].
    backoff: HashMap<Harness, Instant>,
}

static POOL: std::sync::LazyLock<Mutex<Pool>> =
    std::sync::LazyLock::new(|| Mutex::new(Pool { spare: None, parking: None, tickets: 0, backoff: HashMap::new() }));

/// Each spare's placeholder `DRAY_SESSION_ID`, to the session that took it.
/// In memory alone: a child does not outlive this process, and a resume
/// spawns with the real id.
static ALIASES: std::sync::LazyLock<std::sync::Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(Default::default);

/// `line` with every spare placeholder an agent's `dray` call carries read as
/// the session it stands for. Placeholders are fresh UUIDs, so plain text
/// replacement cannot touch anything else.
pub fn unalias(line: &str) -> String {
    let aliases = ALIASES.lock().unwrap();
    aliases
        .iter()
        .filter(|(alias, _)| line.contains(alias.as_str()))
        .fold(line.to_string(), |line, (alias, id)| line.replace(alias.as_str(), id))
}

/// The spare, where one is up on these exact picks. Anything else is left for
/// [`want`] to replace, so a send on other picks never stops one being made.
pub async fn take(picks: &Picks) -> Option<Spare> {
    let mut pool = POOL.lock().await;
    let now = Instant::now();
    let ready = pool.spare.as_mut().is_some_and(|spare| spare.picks.same(picks) && spare.usable(now));
    ready.then(|| pool.spare.take()).flatten()
}

/// [`take`] for a task about to take the checkout at `cwd` in place, called
/// under the lock that judges it free. Any other spare holding that checkout
/// on a branch of its own is stopped, and a park still making one is
/// overtaken, so the task never branches from under a spare: theirs is
/// deleted once the task has moved the checkout on.
pub async fn take_in_place(picks: Option<&Picks>, cwd: &str) -> Option<Spare> {
    let mut pool = POOL.lock().await;
    let now = Instant::now();
    let ready = pool.spare.as_mut().is_some_and(|spare| {
        picks.is_some_and(|p| p.in_place && spare.picks.same(p)) && spare.branched.is_some() && spare.usable(now)
    });
    if ready {
        return pool.spare.take();
    }
    if pool.spare.as_ref().is_some_and(|s| s.picks.in_place && s.picks.cwd == cwd) {
        retire(&mut pool, now);
    }
    if pool.parking.as_ref().is_some_and(|(_, p)| p.in_place && p.cwd == cwd) {
        pool.parking = None;
    }
    None
}

/// Has a spare on `picks` ready soon: kept where one is up, else started,
/// replacing one on other picks.
pub fn want(picks: Picks) {
    if !warms(picks.harness) {
        return;
    }
    start_sweep();
    tokio::spawn(async move {
        if let Err(e) = ensure(picks).await {
            eprintln!("[warm] {e:#}");
        }
    });
}

/// Stops the spare waiting in `cwd`, if one is: the reader stopped writing
/// the thread it was for.
pub async fn drop_in(cwd: &str) {
    let mut pool = POOL.lock().await;
    if pool.spare.as_ref().is_some_and(|s| s.picks.cwd == cwd) {
        retire(&mut pool, Instant::now());
    }
    if pool.parking.as_ref().is_some_and(|(_, p)| p.cwd == cwd) {
        pool.parking = None;
    }
}

/// Stops a spare of an agent just updated: it runs the version replaced.
pub async fn drop_agent(harness: Harness) {
    let mut pool = POOL.lock().await;
    if pool.spare.as_ref().is_some_and(|s| s.picks.harness == harness) {
        retire(&mut pool, Instant::now());
    }
    if pool.parking.as_ref().is_some_and(|(_, p)| p.harness == harness) {
        pool.parking = None;
    }
}

async fn ensure(picks: Picks) -> Result<()> {
    let ticket = {
        let mut pool = POOL.lock().await;
        let now = Instant::now();
        if let Some(spare) = pool.spare.as_mut() {
            if spare.picks.same(&picks) && spare.usable(now) {
                spare.wanted = now;
                return Ok(());
            }
        }
        if pool.parking.as_ref().is_some_and(|(_, p)| p.same(&picks)) {
            return Ok(());
        }
        retire(&mut pool, now);
        if pool.backoff.get(&picks.harness).is_some_and(|until| now < *until) {
            return Ok(());
        }
        pool.tickets += 1;
        pool.parking = Some((pool.tickets, picks.clone()));
        pool.tickets
    };

    // Branched outside the pool's lock, as the spawn is: a fetch can take
    // seconds. A checkout a task already holds gets no spare at all, since the
    // next task there gets a worktree, which no spare can stand in for.
    let branched = match picks.in_place {
        true => match crate::session::branch_for_spare(&picks.cwd).await {
            Some(branched) => Some(branched),
            None => {
                let mut pool = POOL.lock().await;
                if pool.parking.as_ref().is_some_and(|(t, _)| *t == ticket) {
                    pool.parking = None;
                }
                return Ok(());
            }
        },
        false => None,
    };

    let alias = uuid::Uuid::new_v4().to_string();
    let parked = match picks.harness {
        Harness::ClaudeCode => claude_code::warm::park(&picks, &alias).await.map(Parked::ClaudeCode),
        Harness::Codex => codex::warm::park(&picks, &alias).await.map(Parked::Codex),
        Harness::Fx => fx::warm::park(&picks, &alias).await.map(Parked::Fx),
        Harness::Grok => grok::warm::park(&picks, &alias).await.map(Parked::Grok),
        Harness::OpenCode => opencode::warm::park(&picks, &alias).await.map(Parked::OpenCode),
        Harness::Pi => pi::warm::park(&picks, &alias).await.map(Parked::Pi),
        Harness::Omp => omp::warm::park(&picks, &alias).await.map(Parked::Omp),
        Harness::Antigravity | Harness::Acp(_) | Harness::Other(_) => Err(anyhow::anyhow!("no warm start for this agent")),
    };

    let mut pool = POOL.lock().await;
    let now = Instant::now();
    let current = pool.parking.as_ref().is_some_and(|(t, _)| *t == ticket);
    if current {
        pool.parking = None;
    }
    let parked = match parked {
        Ok(parked) => parked,
        Err(e) => {
            pool.backoff.insert(picks.harness, now + BACKOFF);
            if let Some(branched) = branched {
                unbranch(picks.cwd, branched);
            }
            return Err(e);
        }
    };
    let spare = Spare { picks, parked, branched, alias, born: now, wanted: now };
    if !current {
        spare.discard();
        return Ok(());
    }
    retire(&mut pool, now);
    pool.spare = Some(spare);
    Ok(())
}

/// Puts an unused in-place spare's checkout back, later and off the caller's
/// locks, since it waits on the lock a task branching in place holds.
fn unbranch(cwd: String, branched: Branched) {
    tokio::spawn(async move { crate::session::unbranch_spare(&cwd, &branched).await });
}

/// Stops the spare there is, backing its harness off where it had exited on
/// its own.
fn retire(pool: &mut Pool, now: Instant) {
    if let Some(mut old) = pool.spare.take() {
        if matches!(old.parked.child().try_wait(), Ok(Some(_))) {
            pool.backoff.insert(old.picks.harness, now + BACKOFF);
        }
        old.discard();
    }
}

/// Stops an unwanted, dead or stale spare. Started with the first want.
fn start_sweep() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        tokio::spawn(async {
            let mut tick = tokio::time::interval(Duration::from_secs(15));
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
            harness: Harness::ClaudeCode,
            model: Some(model.unwrap()),
            effort: None,
            permission_mode: ApprovalPolicy::Auto,
            fast: false,
            cwd: cwd.into(),
            in_place: false,
        }
    }

    /// A spare was spawned in one project on one agent and model, and runs
    /// nowhere else.
    #[test]
    fn a_spare_stands_in_only_for_its_own_picks() {
        let spare = picks("/p", "haiku");
        assert!(spare.same(&picks("/p", "haiku")));
        assert!(!spare.same(&picks("/q", "haiku")), "another project");
        assert!(!spare.same(&picks("/p", "opus")), "another model");
        assert!(!spare.same(&Picks { harness: Harness::Codex, ..picks("/p", "haiku") }), "another agent");
        assert!(!spare.same(&Picks { fast: true, ..picks("/p", "haiku") }), "fast");
        assert!(!spare.same(&Picks { permission_mode: ApprovalPolicy::Plan, ..picks("/p", "haiku") }), "stance");
        assert!(!spare.same(&Picks { in_place: true, ..picks("/p", "haiku") }), "a task in place");
    }

    /// An agent's `dray` call naming its spare's placeholder reaches the
    /// session that took the spare.
    #[test]
    fn a_placeholder_reads_as_the_session_that_took_it() {
        let alias = uuid::Uuid::new_v4().to_string();
        ALIASES.lock().unwrap().insert(alias.clone(), "real-session".into());
        let line = format!(r#"{{"v":30,"type":"send_message","from_session_id":"{alias}"}}"#);
        assert_eq!(unalias(&line), r#"{"v":30,"type":"send_message","from_session_id":"real-session"}"#);
        assert_eq!(unalias(r#"{"v":30}"#), r#"{"v":30}"#);
    }
}
