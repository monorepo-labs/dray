//! Whether this machine is idle, and since when, for Dray Cloud's control
//! plane to pause it by (#1800). Report only: nothing here pauses anything.
//!
//! Dray decides this itself because a provider's own idle detection judged
//! machines idle mid-turn and froze them. So "idle" here is the strict
//! reading: nothing running now, of five kinds —
//!
//! - **turn**: a model call open in any session, or a send under way;
//! - **task**: a background task or subagent outstanding, dev servers included;
//! - **terminal**: a login shell on `/dev/pts` with a command in its
//!   foreground (Linux; an idle prompt is not activity, typing at it is);
//! - **browser**: a `dray browser` verb running, or a recording;
//! - **typing**: a client said its reader typed into a chat here within
//!   [`TYPING_LEASE`];
//! - **login**: an agent's own sign-in running here, for at most [`LOGIN_HOLD`];
//! - **update**: this server installing a new release of itself or of an agent.
//!
//! A client that woke the machine to look at it says so once (`note_woken`),
//! which moves the last time and nothing else, so the control plane's usual
//! idle pause takes it back however long the reader keeps looking. A brief
//! wake, Settings › Agents', also asks for [`BRIEF_WAKE`] instead, for as long
//! as it stays the newest activity.
//!
//! Each kind also leaves a wall-clock time it was last seen, and the newest
//! of those is what idle time counts from. Wall clock, not `Instant`: a
//! machine paused for a day must count that day.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use serde::Serialize;

/// A typing note holds the machine busy this long. Clients renew it every
/// 15s while the reader types, so a pause to think is not idle.
pub const TYPING_LEASE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Agent,
    Terminal,
    Browser,
    Typing,
    Woken,
}

/// When each kind was last seen, and when this process started: a machine
/// nobody has touched since boot is idle from then.
struct Seen {
    started: SystemTime,
    agent: Option<SystemTime>,
    terminal: Option<SystemTime>,
    browser: Option<SystemTime>,
    typing: Option<SystemTime>,
    woken: Option<SystemTime>,
    /// The last wake asked for [`BRIEF_WAKE`].
    brief: bool,
    /// Each session's latest typing note.
    typing_in: HashMap<String, SystemTime>,
}

static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(|| {
    Mutex::new(Seen {
        started: SystemTime::now(),
        agent: None,
        terminal: None,
        browser: None,
        typing: None,
        woken: None,
        brief: false,
        typing_in: HashMap::new(),
    })
});

fn seen() -> std::sync::MutexGuard<'static, Seen> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

impl Seen {
    fn slot(&mut self, kind: Kind) -> &mut Option<SystemTime> {
        match kind {
            Kind::Agent => &mut self.agent,
            Kind::Terminal => &mut self.terminal,
            Kind::Browser => &mut self.browser,
            Kind::Typing => &mut self.typing,
            Kind::Woken => &mut self.woken,
        }
    }

    /// Never moves a time back, since a terminal's time is read off a file.
    fn touch_at(&mut self, kind: Kind, at: SystemTime) {
        let slot = self.slot(kind);
        if slot.is_none_or(|was| at > was) {
            *slot = Some(at);
        }
    }
}

/// Notes activity of `kind` now. Cheap: called on every agent event.
pub fn touch(kind: Kind) {
    seen().touch_at(kind, SystemTime::now());
}

/// `note_typing {sessionId}`: a client's reader is typing into this chat.
pub fn note_typing(session_id: String) {
    let now = SystemTime::now();
    let mut seen = seen();
    seen.touch_at(Kind::Typing, now);
    seen.typing_in.insert(session_id, now);
}

/// How long a brief wake keeps the machine up with nothing else happening
/// (Yogesh: "Make it 5"), against the control plane's usual ten minutes.
pub const BRIEF_WAKE: Duration = Duration::from_secs(5 * 60);

/// `note_woken {brief}`: a client just woke this machine to look at it, so
/// idle counts from now rather than from before the pause. `brief` asks the
/// control plane to pause it after [`BRIEF_WAKE`] idle.
pub fn note_woken(brief: bool) {
    let mut seen = seen();
    seen.touch_at(Kind::Woken, SystemTime::now());
    seen.brief = brief;
}

/// One thing running now.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Busy {
    /// `session_id` is `None` for a send not yet in the session map.
    /// `waiting` is a turn blocked on the reader's answer to a card.
    Turn { session_id: Option<String>, waiting: bool },
    Task { session_id: String, task_id: String, task_type: String },
    /// `tty` is `pts/N`, `command` the foreground job's name.
    Terminal { tty: String, command: String },
    Browser { session_id: String, recording: bool },
    Typing { session_id: String },
    /// An agent's sign-in, which a pause would kill under the reader.
    Login,
    /// `dray update` running for this server's own auto-update.
    Update,
}

/// A sign-in left open holds the machine no longer than this: an app that quit
/// mid-sign-in never cancels it.
pub const LOGIN_HOLD: Duration = Duration::from_secs(15 * 60);

static UPDATING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Held while this server installs an update of itself or of an agent, so
/// nothing pauses the machine or restarts the server halfway through one.
pub struct Updating(());

impl Updating {
    pub fn start() -> Self {
        UPDATING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Updating(())
    }
}

impl Drop for Updating {
    fn drop(&mut self) {
        UPDATING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Whether an [`Updating`] is held.
pub fn updating() -> bool {
    UPDATING.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// When each kind was last seen, as RFC 3339.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LastSeen {
    pub agent: Option<String>,
    pub terminal: Option<String>,
    pub browser: Option<String>,
    pub typing: Option<String>,
    pub woken: Option<String>,
}

/// `machine_idle`'s answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleReport {
    /// Nothing in `busy`.
    pub idle: bool,
    /// Seconds since `lastActivityAt`; 0 while anything is busy.
    pub idle_seconds: u64,
    /// The newest activity of any kind, or this server's start where none.
    pub last_activity_at: String,
    pub busy: Vec<Busy>,
    pub last: LastSeen,
    /// Seconds of idle the control plane may pause this machine after, where
    /// shorter than its own: a brief wake that is still the newest activity.
    /// The plane takes the shorter, so this can never keep a machine up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_after: Option<u64>,
}

fn rfc3339(at: SystemTime) -> String {
    chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Builds the report from what runs now. `busy` is everything but typing,
/// which comes off `seen`'s leases; terminal times read now are folded into
/// `seen` first, so a shell that logged out still counts its last keystroke.
fn compose(seen: &mut Seen, mut busy: Vec<Busy>, terminal_at: Option<SystemTime>, now: SystemTime) -> IdleReport {
    if let Some(at) = terminal_at {
        seen.touch_at(Kind::Terminal, at.min(now));
    }
    seen.typing_in.retain(|_, at| now.duration_since(*at).is_ok_and(|d| d < TYPING_LEASE) || *at > now);
    let mut typing: Vec<&String> = seen.typing_in.keys().collect();
    typing.sort();
    busy.extend(typing.into_iter().map(|s| Busy::Typing { session_id: s.clone() }));
    // Running work is activity as of now, so it carries the last time with it.
    // A sign-in is the reader at this machine's agent, counted as the agent's.
    if busy.iter().any(|b| matches!(b, Busy::Turn { .. } | Busy::Task { .. } | Busy::Login)) {
        seen.touch_at(Kind::Agent, now);
    }
    if busy.iter().any(|b| matches!(b, Busy::Terminal { .. })) {
        seen.touch_at(Kind::Terminal, now);
    }
    if busy.iter().any(|b| matches!(b, Busy::Browser { .. })) {
        seen.touch_at(Kind::Browser, now);
    }
    let last = [seen.agent, seen.terminal, seen.browser, seen.typing, seen.woken].into_iter().flatten().max();
    let last = last.map_or(seen.started, |at| at.max(seen.started));
    let idle = busy.is_empty();
    // Anything after the wake, a sign-in or a turn, is the reader using the
    // machine, and the usual pause applies from it.
    let brief = idle && seen.brief && seen.woken == Some(last);
    IdleReport {
        idle,
        idle_seconds: if idle { now.duration_since(last).map_or(0, |d| d.as_secs()) } else { 0 },
        last_activity_at: rfc3339(last),
        busy,
        last: LastSeen {
            agent: seen.agent.map(rfc3339),
            terminal: seen.terminal.map(rfc3339),
            browser: seen.browser.map(rfc3339),
            typing: seen.typing.map(rfc3339),
            woken: seen.woken.map(rfc3339),
        },
        pause_after: brief.then_some(BRIEF_WAKE.as_secs()),
    }
}

/// Turns and tasks off the session manager.
async fn agent_busy() -> Vec<Busy> {
    let mut busy = Vec::new();
    if crate::session::sends_under_way() {
        busy.push(Busy::Turn { session_id: None, waiting: false });
    }
    #[cfg(any(feature = "serve", feature = "desktop"))]
    let asking = crate::serve::live_flags().asking;
    #[cfg(not(any(feature = "serve", feature = "desktop")))]
    let asking = std::collections::HashSet::<String>::new();
    let mut sessions = crate::session::manager().activity().await;
    sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    for s in sessions {
        if s.turn || s.unknown {
            let waiting = s.turn && asking.contains(&s.session_id);
            busy.push(Busy::Turn { session_id: Some(s.session_id.clone()), waiting });
        }
        for (task_id, task_type) in s.tasks {
            busy.push(Busy::Task { session_id: s.session_id.clone(), task_id, task_type });
        }
    }
    busy
}

fn browser_busy() -> Vec<Busy> {
    #[cfg(any(feature = "serve", feature = "desktop"))]
    {
        let mut sessions = crate::headless::automation::in_use();
        sessions.sort();
        sessions.into_iter().map(|(session_id, recording)| Busy::Browser { session_id, recording }).collect()
    }
    #[cfg(not(any(feature = "serve", feature = "desktop")))]
    Vec::new()
}

/// A sign-in started at `started` still holds the machine at `now`. A clock
/// stepped back reads as just started.
fn login_holds(started: Option<SystemTime>, now: SystemTime) -> bool {
    started.is_some_and(|at| now.duration_since(at).map_or(true, |d| d < LOGIN_HOLD))
}

/// Whether the reader has an agent's sign-in open here, which a restart would
/// end with the code already on their screen.
pub fn signing_in() -> bool {
    #[cfg(any(feature = "serve", feature = "desktop"))]
    return login_holds(crate::agent_login::running_since(), SystemTime::now());
    #[cfg(not(any(feature = "serve", feature = "desktop")))]
    false
}

/// A sign-in under way and an update installing.
fn work_busy() -> Vec<Busy> {
    let mut busy = Vec::new();
    if signing_in() {
        busy.push(Busy::Login);
    }
    if updating() {
        busy.push(Busy::Update);
    }
    busy
}

/// What `machine_idle` answers: whether anything runs here, and how long
/// since anything did.
pub async fn report() -> IdleReport {
    let mut busy = agent_busy().await;
    let (terminals, terminal_at) = tokio::task::spawn_blocking(terminal::scan).await.unwrap_or_default();
    busy.extend(terminals);
    busy.extend(browser_busy());
    busy.extend(work_busy());
    compose(&mut seen(), busy, terminal_at, SystemTime::now())
}

/// Login shells on this machine's ptys, read off `/proc`.
mod terminal {
    use super::Busy;
    use std::time::SystemTime;

    /// The fields of `/proc/<pid>/stat` read here.
    #[derive(Debug, Clone)]
    pub struct Proc {
        pub pid: i32,
        pub ppid: i32,
        pub pgrp: i32,
        pub session: i32,
        pub tty_nr: i32,
        pub tpgid: i32,
        pub comm: String,
    }

    /// `pts/N` for a tty number on a Unix98 pty (majors 136 to 143), else `None`.
    pub fn pts_name(tty_nr: i32) -> Option<String> {
        let major = (tty_nr >> 8) & 0xfff;
        let minor = (tty_nr & 0xff) | ((tty_nr >> 12) & 0xfff00);
        (136..=143).contains(&major).then(|| format!("pts/{}", (major - 136) * 256 + minor))
    }

    /// Each pty's login shell, and the command in its foreground where it is
    /// not the shell itself. A pty this server's own descendants opened is
    /// left out: an agent's command is already a turn or a task.
    pub fn shells(procs: &[Proc], own: i32) -> Vec<(String, Option<String>)> {
        let parent: std::collections::HashMap<i32, i32> = procs.iter().map(|p| (p.pid, p.ppid)).collect();
        let ours = |mut pid: i32| {
            // Bounded, since a reading taken mid-fork can hold a loop.
            for _ in 0..64 {
                if pid == own {
                    return true;
                }
                match parent.get(&pid) {
                    Some(&up) if up > 0 => pid = up,
                    _ => return false,
                }
            }
            false
        };
        let mut out: Vec<(String, Option<String>)> = procs
            .iter()
            .filter(|p| p.pid == p.session && !ours(p.pid))
            .filter_map(|p| {
                let tty = pts_name(p.tty_nr)?;
                let job = (p.tpgid > 0 && p.tpgid != p.pgrp).then(|| {
                    procs
                        .iter()
                        .find(|q| q.pid == p.tpgid)
                        .map_or_else(|| "?".to_string(), |q| q.comm.clone())
                });
                Some((tty, job))
            })
            .collect();
        out.sort();
        out
    }

    /// One `/proc/<pid>/stat` line. `comm` sits in parentheses and may hold
    /// spaces or parentheses itself, so fields are counted from its last `)`.
    pub fn parse_stat(line: &str) -> Option<Proc> {
        let open = line.find('(')?;
        let close = line.rfind(')')?;
        let pid = line[..open].trim().parse().ok()?;
        let comm = line[open + 1..close].to_string();
        let rest: Vec<&str> = line[close + 1..].split_whitespace().collect();
        let field = |i: usize| rest.get(i)?.parse::<i32>().ok();
        Some(Proc {
            pid,
            ppid: field(1)?,
            pgrp: field(2)?,
            session: field(3)?,
            tty_nr: field(4)?,
            tpgid: field(5)?,
            comm,
        })
    }

    /// The ptys in use with a command running, and the newest input or
    /// output on any of them.
    #[cfg(target_os = "linux")]
    pub fn scan() -> (Vec<Busy>, Option<SystemTime>) {
        scan_from(std::process::id() as i32)
    }

    /// [`scan`], leaving out the ptys under `own` rather than this process's.
    #[cfg(target_os = "linux")]
    pub fn scan_from(own: i32) -> (Vec<Busy>, Option<SystemTime>) {
        let Ok(dir) = std::fs::read_dir("/proc") else { return (Vec::new(), None) };
        let procs: Vec<Proc> = dir
            .flatten()
            .filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())))
            .filter_map(|e| std::fs::read_to_string(e.path().join("stat")).ok())
            .filter_map(|line| parse_stat(&line))
            .collect();
        let shells = shells(&procs, own);
        // A tty's atime moves on input and its mtime on output, which is what
        // `w` reads its idle column off.
        let at = shells
            .iter()
            .filter_map(|(tty, _)| std::fs::metadata(format!("/dev/{tty}")).ok())
            .flat_map(|m| [m.accessed().ok(), m.modified().ok()])
            .flatten()
            .max();
        let busy = shells
            .into_iter()
            .filter_map(|(tty, job)| Some(Busy::Terminal { tty, command: job? }))
            .collect();
        (busy, at)
    }

    /// No `/proc`. A cloud machine is Linux; elsewhere terminals go unread.
    #[cfg(not(target_os = "linux"))]
    pub fn scan() -> (Vec<Busy>, Option<SystemTime>) {
        (Vec::new(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::terminal::{parse_stat, pts_name, shells, Proc};
    use super::*;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs)
    }

    fn fresh() -> Seen {
        Seen { started: at(0), agent: None, terminal: None, browser: None, typing: None, woken: None, brief: false, typing_in: HashMap::new() }
    }

    #[test]
    fn untouched_is_idle_since_start() {
        let report = compose(&mut fresh(), Vec::new(), None, at(90));
        assert!(report.idle);
        assert_eq!(report.idle_seconds, 90);
        assert_eq!(report.last_activity_at, rfc3339(at(0)));
        assert_eq!(report.last, LastSeen::default());
    }

    #[test]
    fn a_running_turn_is_busy_and_carries_the_time() {
        let mut seen = fresh();
        let turn = Busy::Turn { session_id: Some("s1".into()), waiting: false };
        let report = compose(&mut seen, vec![turn.clone()], None, at(50));
        assert!(!report.idle);
        assert_eq!(report.idle_seconds, 0);
        assert_eq!(report.busy, vec![turn]);
        // Once it ends, idle counts from the last reading that saw it.
        let report = compose(&mut seen, Vec::new(), None, at(80));
        assert!(report.idle);
        assert_eq!(report.idle_seconds, 30);
        assert_eq!(report.last.agent, Some(rfc3339(at(50))));
    }

    #[test]
    fn agent_events_move_the_last_time() {
        let mut seen = fresh();
        seen.touch_at(Kind::Agent, at(70));
        seen.touch_at(Kind::Agent, at(60));
        let report = compose(&mut seen, Vec::new(), None, at(100));
        assert_eq!(report.idle_seconds, 30, "never moved back");
    }

    #[test]
    fn a_background_task_or_subagent_is_busy() {
        for task_type in ["local_bash", "local_agent"] {
            let task = Busy::Task { session_id: "s1".into(), task_id: "t1".into(), task_type: task_type.into() };
            let report = compose(&mut fresh(), vec![task.clone()], None, at(10));
            assert!(!report.idle, "{task_type}");
            assert_eq!(report.busy, vec![task]);
            assert_eq!(report.last.agent, Some(rfc3339(at(10))));
        }
    }

    #[test]
    fn a_browser_in_use_is_busy() {
        let mut seen = fresh();
        let browser = Busy::Browser { session_id: "s1".into(), recording: true };
        assert!(!compose(&mut seen, vec![browser], None, at(10)).idle);
        let report = compose(&mut seen, Vec::new(), None, at(25));
        assert_eq!((report.idle, report.idle_seconds), (true, 15));
        assert_eq!(report.last.browser, Some(rfc3339(at(10))));
    }

    #[test]
    fn a_sign_in_holds_the_machine_for_a_while_only() {
        assert!(!login_holds(None, at(100)));
        assert!(login_holds(Some(at(100)), at(100) + LOGIN_HOLD - Duration::from_secs(1)));
        assert!(!login_holds(Some(at(100)), at(100) + LOGIN_HOLD));
        let mut seen = fresh();
        let report = compose(&mut seen, vec![Busy::Login], None, at(200));
        assert!(!report.idle);
        assert_eq!(seen.agent, Some(at(200)), "a sign-in is the agent's activity");
        let report = compose(&mut seen, Vec::new(), None, at(260));
        assert_eq!(report.idle_seconds, 60, "idle counts from the sign-in");
    }

    #[test]
    fn a_wake_moves_the_last_time_and_holds_nothing() {
        let mut seen = fresh();
        seen.touch_at(Kind::Agent, at(10));
        seen.touch_at(Kind::Woken, at(5000));
        let report = compose(&mut seen, Vec::new(), None, at(5060));
        assert!(report.idle);
        assert_eq!(report.idle_seconds, 60, "idle counts from the wake, not from before the pause");
        assert_eq!(report.last.woken.as_deref(), Some(rfc3339(at(5000)).as_str()));
    }

    #[test]
    fn a_brief_wake_asks_for_a_short_pause_until_something_else_happens() {
        let mut seen = fresh();
        seen.touch_at(Kind::Woken, at(5000));
        let report = compose(&mut seen, Vec::new(), None, at(5060));
        assert_eq!(report.pause_after, None, "an ordinary wake keeps the plane's own pause");
        seen.brief = true;
        let report = compose(&mut seen, Vec::new(), None, at(5060));
        assert_eq!(report.pause_after, Some(BRIEF_WAKE.as_secs()));
        assert_eq!(compose(&mut seen, vec![Busy::Login], None, at(5070)).pause_after, None, "busy is busy");
        let report = compose(&mut seen, Vec::new(), None, at(5100));
        assert_eq!(report.pause_after, None, "a sign-in after the wake takes the usual pause");
        assert_eq!(report.idle_seconds, 30);
    }

    #[test]
    fn login_and_update_say_their_kind() {
        assert_eq!(serde_json::to_value(Busy::Login).unwrap(), serde_json::json!({ "kind": "login" }));
        assert_eq!(serde_json::to_value(Busy::Update).unwrap(), serde_json::json!({ "kind": "update" }));
        let held = Updating::start();
        assert!(work_busy().contains(&Busy::Update));
        drop(held);
        assert!(!work_busy().contains(&Busy::Update));
    }

    #[test]
    fn typing_holds_for_its_lease() {
        let mut seen = fresh();
        seen.typing_in.insert("s1".into(), at(100));
        seen.touch_at(Kind::Typing, at(100));
        let report = compose(&mut seen, Vec::new(), None, at(110));
        assert_eq!(report.busy, vec![Busy::Typing { session_id: "s1".into() }]);
        let lapsed = at(100) + TYPING_LEASE;
        let report = compose(&mut seen, Vec::new(), None, lapsed);
        assert!(report.idle);
        assert_eq!(report.idle_seconds, TYPING_LEASE.as_secs());
        assert!(seen.typing_in.is_empty(), "a lapsed note is dropped");
    }

    #[test]
    fn terminal_input_counts_even_after_logout() {
        let mut seen = fresh();
        compose(&mut seen, Vec::new(), Some(at(40)), at(45));
        // The pty is gone by the next reading; its time stays.
        let report = compose(&mut seen, Vec::new(), None, at(100));
        assert_eq!(report.idle_seconds, 60);
        assert_eq!(report.last.terminal, Some(rfc3339(at(40))));
    }

    #[test]
    fn a_terminal_time_ahead_of_now_is_now() {
        let report = compose(&mut fresh(), Vec::new(), Some(at(500)), at(100));
        assert_eq!(report.idle_seconds, 0);
    }

    #[test]
    fn the_report_reads_as_the_wire_spells_it() {
        let busy = vec![
            Busy::Turn { session_id: Some("s1".into()), waiting: true },
            Busy::Task { session_id: "s1".into(), task_id: "b1".into(), task_type: "local_bash".into() },
            Busy::Terminal { tty: "pts/0".into(), command: "vim".into() },
        ];
        let json = serde_json::to_value(compose(&mut fresh(), busy, None, at(5))).unwrap();
        assert_eq!(json["idle"], false);
        assert_eq!(json["idleSeconds"], 0);
        assert_eq!(json["busy"][0], serde_json::json!({ "kind": "turn", "sessionId": "s1", "waiting": true }));
        assert_eq!(
            json["busy"][1],
            serde_json::json!({ "kind": "task", "sessionId": "s1", "taskId": "b1", "taskType": "local_bash" })
        );
        assert_eq!(json["busy"][2], serde_json::json!({ "kind": "terminal", "tty": "pts/0", "command": "vim" }));
        assert!(json["lastActivityAt"].is_string());
        assert!(json["last"]["agent"].is_string());
    }

    fn proc(pid: i32, ppid: i32, pgrp: i32, session: i32, tty_nr: i32, tpgid: i32, comm: &str) -> Proc {
        Proc { pid, ppid, pgrp, session, tty_nr, tpgid, comm: comm.into() }
    }

    const PTS0: i32 = 136 << 8;
    const PTS3: i32 = (136 << 8) | 3;

    #[test]
    fn reads_pts_numbers() {
        assert_eq!(pts_name(PTS0).as_deref(), Some("pts/0"));
        assert_eq!(pts_name((137 << 8) | 4).as_deref(), Some("pts/260"));
        assert_eq!(pts_name(0), None, "no tty");
        assert_eq!(pts_name(4 << 8 | 1), None, "tty1, a console");
    }

    #[test]
    fn a_shell_at_its_prompt_is_not_busy_and_one_running_a_command_is() {
        let procs = [
            proc(1, 0, 1, 1, 0, -1, "systemd"),
            proc(100, 1, 100, 100, 0, -1, "sshd"),
            // An idle prompt: the shell is its own foreground.
            proc(200, 100, 200, 200, PTS0, 200, "bash"),
            // A build running in the foreground of another login.
            proc(300, 100, 300, 300, PTS3, 310, "bash"),
            proc(310, 300, 310, 300, PTS3, 310, "cargo"),
        ];
        assert_eq!(
            shells(&procs, 999),
            vec![("pts/0".into(), None), ("pts/3".into(), Some("cargo".into()))]
        );
    }

    #[test]
    fn a_pty_the_servers_own_agents_opened_is_left_out() {
        let procs = [
            proc(50, 1, 50, 50, 0, -1, "dray-serve"),
            proc(60, 50, 60, 60, 0, -1, "codex"),
            proc(70, 60, 70, 70, PTS0, 80, "bash"),
            proc(80, 70, 80, 70, PTS0, 80, "npm"),
        ];
        assert!(shells(&procs, 50).is_empty());
    }

    #[test]
    fn parses_a_stat_line_whose_name_holds_parens() {
        let p = parse_stat("4242 (tmux: (client)) S 4200 4242 4200 34816 4242 4194304 0 0").unwrap();
        assert_eq!((p.pid, p.ppid, p.pgrp, p.session, p.tty_nr, p.tpgid), (4242, 4200, 4242, 4200, 34816, 4242));
        assert_eq!(p.comm, "tmux: (client)");
        assert!(parse_stat("garbage").is_none());
    }

    /// A real pty: `script` opens one and runs an interactive shell on it,
    /// whose job control puts `sleep` in the foreground as a login's would.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_real_pty_running_a_command_is_busy() {
        if std::process::Command::new("script").arg("--version").output().is_err() {
            eprintln!("no `script` here; skipped");
            return;
        }
        // Another pty on the machine running `sleep` (a Dray terminal, a
        // reader's shell) is not this test's, so its own shell says which is.
        let sleeping = |busy: &[Busy]| -> Vec<String> {
            busy.iter()
                .filter_map(|b| match b {
                    Busy::Terminal { tty, command } if command == "sleep" => Some(tty.clone()),
                    _ => None,
                })
                .collect()
        };
        let says = std::env::temp_dir().join(format!("dray-idle-tty-{}", uuid::Uuid::new_v4()));
        let mut child = std::process::Command::new("script")
            .args(["-qc", "bash --norc -i -c 'tty > \"$SAYS\"; sleep 30; true'", "/dev/null"])
            .env("SAYS", &says)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut found = None;
        for _ in 0..50 {
            let own = std::fs::read_to_string(&says).unwrap_or_default();
            let own = own.trim().trim_start_matches("/dev/").to_string();
            // Nothing is ours, so the test's own pty counts.
            let (busy, at) = terminal::scan_from(-1);
            if sleeping(&busy).contains(&own) {
                found = Some((own, at));
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let (ours, _) = terminal::scan();
        // Closing the pty hangs up the shell, which takes its job with it.
        child.kill().ok();
        child.wait().ok();
        std::fs::remove_file(&says).ok();
        let (tty, at) = found.expect("the sleep was never seen in a pty's foreground");
        assert!(at.is_some(), "a pty in use has a time");
        assert!(!sleeping(&ours).contains(&tty), "under this process, so it is left out");
    }
}
