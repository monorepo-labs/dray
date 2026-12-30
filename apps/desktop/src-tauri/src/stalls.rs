//! "Waiting on you": which of a bot's tasks wait on the reader, judged on the
//! bot's server so every client draws the same card (#1259).
//!
//! The rules are the desktop's `stalledTasks`, moved here whole: a task idle on
//! the reader for [`STALL_MS`], or whose PR has been able to land for as long,
//! is a card row; a PR the task can mend is the bot's alone, nudged at once on
//! a fresh read. Everything the judge reads lives on this server — the index,
//! the live map clients get in `live_state`, and PR marks this server asks `gh`
//! for itself — so no client has to be open for the bot to hear of a stall.
//!
//! A task on another machine is judged here too. That machine answers its own
//! tasks' [`TaskFacts`] on the reports poll it already serves
//! (`parent_reports`), so no new connection is made for it; a poll that fails
//! keeps the last facts, marked offline, and their PR is read by its GitHub
//! repo through this server's `gh`.
//!
//! The card goes out as `bot_stalls_changed`, one bot per event, held in
//! `serve.rs`'s `Live`, which `live_state` and `bot_stalls` answer from.
//! Dismissing a row stays per device.

use crate::{
    bots::Bot,
    github::{PrChecksState, PrMark, PrMarkState},
    sink::Sink,
    store::{self, SessionIndexItem, SessionStatus},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::Duration,
};
use ts_rs::TS;

/// How long a task sits untouched before the reader hears of it. What the
/// task can mend itself waits for none of it.
pub const STALL_MS: i64 = 2 * 60_000;

/// [`STALL_MS`], or `DRAY_DEBUG_STALL_MS` in a debug build, so a test of the
/// nudge path need not sit out two minutes per stall.
fn stall_ms() -> i64 {
    static MS: LazyLock<i64> = LazyLock::new(|| {
        let debug = cfg!(debug_assertions).then(|| std::env::var("DRAY_DEBUG_STALL_MS").ok()?.parse().ok()).flatten();
        debug.unwrap_or(STALL_MS)
    });
    *MS
}

/// How often the judge runs with nothing poking it: rows ripen with time alone.
const TICK: Duration = Duration::from_secs(15);
/// How long a repo's PR marks stand before they are asked for again. A second
/// short of 30, since one read of several repos answers later than one alone.
const MARKS_FRESH: i64 = 29_000;
/// The wait after a read `gh` can never mend (no CLI, no GitHub remote).
const MARKS_GAVE_UP: i64 = 10 * 60_000;
/// The wait after any other failed read: a spent rate limit is not hammered.
const MARKS_RETRY: i64 = 60_000;
/// How long an unsent nudge waits before it is tried again.
const NUDGE_RETRY: i64 = 60_000;
/// Nudges remembered, so a restart never sends one twice.
const NUDGED_CAP: usize = 400;

/// What a card row waits on the reader for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub enum StallKind {
    /// Idle on the reader: a question, or work to look at.
    Waiting,
    /// Its PR can land, and the reader merges it from the card.
    Ready,
}

/// One row of a bot's "Waiting on you" card.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct StallRow {
    /// Names this one stall: dismissed by it, nudged once by it, and new again
    /// only once the task moves. The desktop's own format, so dismissals made
    /// before this moved here still hold.
    pub key: String,
    pub kind: StallKind,
    /// A ready row whose PR GitHub is working out again, as it does for every
    /// open PR after a merge: kept so the card holds still, and not mergeable.
    pub checking: bool,
    /// When it stalled, in unix ms; the card is ordered by it.
    pub since: i64,
    /// What the bot wrote the reader needs to do, since the task last moved.
    #[ts(optional)]
    pub need: Option<String>,
    #[ts(optional)]
    pub pr: Option<PrMark>,
    /// The task as its own server indexes it. A task on another machine
    /// carries that machine's paths.
    pub item: SessionIndexItem,
    /// The machine a task started with `--machine` runs on, by name; none for
    /// a task on this server.
    #[ts(optional)]
    pub machine: Option<String>,
    /// Its machine did not answer the last poll: drawn from what was last
    /// known, with nothing to open, merged through GitHub by `repo`.
    pub offline: bool,
    /// The PR's repo as `gh --repo` takes it, for a client that cannot reach
    /// the task's machine to merge through the bot's server.
    #[ts(optional)]
    pub repo: Option<String>,
}

/// A task asked to mend its PR: which PR, the status it was asked about, and
/// when, in unix ms. What the Tasks row's "Fixing merge conflicts · 3m" reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct FixAsk {
    pub session_id: String,
    pub pr: u64,
    pub status: String,
    pub at: i64,
}

/// One bot's card, as `bot_stalls` answers and `bot_stalls_changed` carries it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct BotStalls {
    pub bot_id: String,
    /// The bot's current chat session.
    pub chat_id: String,
    /// Oldest stall first. Not yet filtered by any device's dismissals.
    pub rows: Vec<StallRow>,
    /// The bot's tasks, set-aside ones left out: the Tasks tab's count.
    pub tasks: u32,
    pub fixes: Vec<FixAsk>,
    /// Every task of the bot's this server judged. One it could not — on a
    /// machine too old to send its facts — is left to the client to judge.
    pub judged: Vec<String>,
    /// Every task of the bot's on a machine that is down, as it last answered.
    /// Absent where there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<LastKnown>>")]
    pub last_known: Vec<LastKnown>,
}

/// A task's flags as its machine, down now, last told the bot's server. For a
/// client that missed them and only while it has no fresh list from that machine
/// itself. Never in `held_session_flags`, whose readers draw a flag over a live
/// row too, taking it for a change on its way there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct LastKnown {
    pub session_id: String,
    pub archived: bool,
    /// This and the two below are absent on a task last heard of as settled,
    /// whose row the bot's server no longer holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub aside: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pinned: Option<bool>,
    /// The row's `modified` then: a client whose own copy is later knows better.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub modified: Option<String>,
}

/// What a task's server knows about it: what the judge reads. A machine
/// answers these for its tasks whose bot is elsewhere.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFacts {
    pub item: SessionIndexItem,
    pub busy: bool,
    pub asking: bool,
    /// A background shell or subagent still running, bar one left only serving.
    pub background: bool,
    #[serde(default)]
    pub pr: Option<PrMark>,
    /// The PR was read after the task last moved, so a fix may be called at once.
    #[serde(default)]
    pub pr_fresh: bool,
    /// Its repo's PRs were asked for at least once, so no PR means none.
    #[serde(default)]
    pub pr_known: bool,
    /// Set on a task the answering server does not hold but collects from a
    /// machine further on: a sub-task its task started there. Its name, and
    /// whether that machine missed its last poll. Reached through the server
    /// that answered, which forwards a nudge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default)]
    pub offline: bool,
}

// ── the PR verdict, `pr.ts`'s `mergeVerdict` and `prStatus` ───────────────────

fn merge_verdict(pr: &PrMark) -> &'static str {
    if pr.state == PrMarkState::Merged {
        return "merged";
    }
    let mergeable = pr.mergeable.as_deref();
    let status = pr.merge_state_status.as_deref();
    if mergeable == Some("CONFLICTING") || status == Some("DIRTY") {
        return "conflict";
    }
    if pr.is_draft {
        return "draft";
    }
    if mergeable == Some("UNKNOWN") || mergeable.is_none() || status.is_none() {
        return "unknown";
    }
    match status {
        Some("BEHIND") => "behind",
        Some("BLOCKED") => "blocked",
        Some("UNSTABLE") => "unstable",
        Some("UNKNOWN") => "unknown",
        _ => "ready",
    }
}

/// `prStatus(pr).key`: checks speak before the merge state, since `BLOCKED`
/// is usually them.
pub fn pr_status(pr: &PrMark) -> &'static str {
    let verdict = merge_verdict(pr);
    if matches!(verdict, "merged" | "closed" | "conflict") {
        return verdict;
    }
    match pr.checks_state {
        PrChecksState::Failing => return "checksFailing",
        PrChecksState::Running => return "checksRunning",
        PrChecksState::Clear => {}
    }
    if verdict == "draft" {
        return verdict;
    }
    match pr.review_decision.as_deref() {
        Some("CHANGES_REQUESTED") => return "changesRequested",
        Some("REVIEW_REQUIRED") => return "needsReview",
        _ => {}
    }
    if verdict == "unstable" { "checksFailing" } else { verdict }
}

/// A PR's status as a stall reads it: a draft's failing checks read as a
/// draft, since it waits on the reader's look with feedback unpushed and its
/// red check is stale by design.
fn stall_status(pr: &PrMark) -> &'static str {
    match pr_status(pr) {
        "checksFailing" if pr.is_draft => "draft",
        key => key,
    }
}

/// What a task can mend itself, as its bot is told it.
fn fixable(status: &str, n: u64) -> Option<String> {
    Some(match status {
        "conflict" => format!("PR #{n} has merge conflicts."),
        "checksFailing" => format!("PR #{n} has failing checks."),
        "behind" => format!("PR #{n} is behind its base branch."),
        "changesRequested" => format!("A review on PR #{n} asked for changes."),
        _ => return None,
    })
}

/// Whether `pr` has moved off what `ask` was about. `unknown` holds: it is
/// GitHub's recompute after a push, not an answer.
fn fix_done(ask: &FixAsk, pr: &PrMark) -> bool {
    let key = stall_status(pr);
    pr.number != ask.pr || (key != ask.status && key != "unknown")
}

/// The branch a task's work lands on, `sessionBranch` with nothing observed:
/// the recorded branch, else the worktree's, as `pr.ts` rebuilds it.
fn task_branch(item: &SessionIndexItem) -> Option<String> {
    crate::store::session_branch(item, None)
        .or_else(|| item.worktree_name.as_deref().filter(|_| !item.worktree_removed).map(crate::git::worktree_branch))
}

/// `pickPrMark`: open beats draft beats merged; ties go to the first.
fn pick_mark<'a>(prs: impl Iterator<Item = &'a PrMark>) -> Option<&'a PrMark> {
    let rank = |pr: &PrMark| match (pr.state, pr.is_draft) {
        (PrMarkState::Open, false) => 0,
        (PrMarkState::Open, true) => 1,
        _ => 2,
    };
    prs.fold(None, |best: Option<&PrMark>, pr| match best {
        Some(b) if rank(b) <= rank(pr) => Some(b),
        _ => Some(pr),
    })
}

fn ms(rfc3339: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(rfc3339).ok().map(|t| t.timestamp_millis())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ── the tree, `crewRows` ──────────────────────────────────────────────────────

/// The session `item` hangs under: its parent while that is live, else the
/// one that adopted it. The client's `treeParent`, not the store's, which
/// keeps a settled parent and would hide its children from the walk.
fn tree_parent<'a>(item: &'a SessionIndexItem, live: &HashSet<&str>) -> Option<&'a str> {
    let parent = item.parent_session_id.as_deref()?;
    if live.contains(parent) { Some(parent) } else { item.adopted_by.as_deref().or(Some(parent)) }
}

/// Every unsettled session under `roots`, at any depth: depth-first, each level
/// newest started first. A cycle in the index costs a short list.
pub(crate) fn crew<'a>(items: &'a [SessionIndexItem], roots: &[&'a str]) -> Vec<&'a SessionIndexItem> {
    let live: HashSet<&str> = items.iter().filter(|i| !i.archived).map(|i| i.session_id.as_str()).collect();
    let mut by_parent: HashMap<&str, Vec<&SessionIndexItem>> = HashMap::new();
    for item in items {
        let Some(parent) = tree_parent(item, &live) else { continue };
        // A routine's run is the bot's own scheduled work, never a task to judge.
        if item.archived || parent == item.session_id || item.routine_run.is_some() {
            continue;
        }
        by_parent.entry(parent).or_default().push(item);
    }
    let mut seen: HashSet<&str> = roots.iter().copied().collect();
    let mut out = Vec::new();
    fn walk<'a>(
        ids: Vec<&str>,
        by_parent: &HashMap<&str, Vec<&'a SessionIndexItem>>,
        seen: &mut HashSet<&'a str>,
        out: &mut Vec<&'a SessionIndexItem>,
    ) {
        let mut kids: Vec<&SessionIndexItem> = ids.iter().flat_map(|id| by_parent.get(id).into_iter().flatten().copied()).collect();
        kids.sort_by_key(|k| std::cmp::Reverse(ms(&k.created).unwrap_or(0)));
        for kid in kids {
            if !seen.insert(&kid.session_id) {
                continue;
            }
            out.push(kid);
            walk(vec![&kid.session_id], by_parent, seen, out);
        }
    }
    walk(roots.to_vec(), &by_parent, &mut seen, &mut out);
    out
}

// ── the judge, `stalledTasks` ─────────────────────────────────────────────────

/// A stall before it is split into card rows and the bot's own nudges.
#[derive(Debug, Clone)]
struct Stall {
    row: StallRow,
    /// Set on a fix: the PR status the bot is told to mend.
    fix: Option<(&'static str, String)>,
}

/// One task as the judge reads it: its facts, and where they came from.
struct Judged<'a> {
    facts: &'a TaskFacts,
    machine: Option<&'a Remote>,
}

/// Whether a task with these facts still has work of its own going: a turn,
/// a background job, a card, or a usage-limit `continue` due.
fn working(facts: &TaskFacts) -> bool {
    facts.busy || facts.background || facts.asking || facts.item.continue_at.is_some()
}

/// The sessions among `tasks` waiting on a child they started rather than on
/// anyone: one under a child still working, or one that finished after its
/// parent last moved and whose report is on its way up (`report_to_parent`
/// lands it as the parent's next turn, which moves the parent). A report that
/// never lands holds its parent for one stall wait at most. Ancestors are held
/// too, since a task waits on its child's child as much as on the child.
fn waiting_on_children(tasks: &[&TaskFacts], now: i64) -> HashSet<String> {
    let by_id: HashMap<&str, &SessionIndexItem> = tasks.iter().map(|f| (f.item.session_id.as_str(), &f.item)).collect();
    let mut held = HashSet::new();
    for f in tasks {
        let child = &f.item;
        let Some(parent) = child.parent_session_id.as_deref().and_then(|p| by_id.get(p)) else { continue };
        let reporting = match (ms(&child.modified), ms(&parent.modified)) {
            (Some(c), Some(p)) => c > p && now - c < stall_ms(),
            _ => false,
        };
        if !(working(f) || reporting) {
            continue;
        }
        let mut up = Some(*parent);
        while let Some(p) = up {
            if !held.insert(p.session_id.clone()) {
                break;
            }
            up = p.parent_session_id.as_deref().and_then(|id| by_id.get(id)).copied();
        }
    }
    held
}

/// Whether `task` waits on a live child of its own on this server, judged the
/// way the stall pass judges it: for [`nudge_bot`](crate::orchestration::nudge_bot),
/// so an app judging stalls itself beside this server never nudges the bot
/// about a task its own tester is still working for.
pub async fn waits_on_child(task: &SessionIndexItem) -> bool {
    let items = store::read_index().await.unwrap_or_default();
    let live = crate::serve::live_flags();
    let state = STATE.lock().await;
    let facts: Vec<TaskFacts> = crew(&items, &[task.session_id.as_str()])
        .into_iter()
        .chain(std::iter::once(task))
        .map(|i| facts_of(i, &live, &state.marks, &state.moved_at))
        .collect();
    drop(state);
    let refs: Vec<&TaskFacts> = facts.iter().collect();
    waiting_on_children(&refs, now_ms()).contains(&task.session_id)
}

/// The tasks among `tasks` that have stalled, oldest first. `ready_since` is
/// the desktop's `readySince`, kept across calls: when each task's PR was seen
/// turning ready, `0` where it was ready when first seen, `-1` while it is not.
fn stalled(tasks: &[Judged], ready_since: &mut HashMap<String, i64>, now: i64) -> Vec<Stall> {
    let mut stalls = Vec::new();
    let on_child = waiting_on_children(&tasks.iter().map(|j| j.facts).collect::<Vec<_>>(), now);
    let by_id: HashMap<&str, &TaskFacts> = tasks.iter().map(|j| (j.facts.item.session_id.as_str(), j.facts)).collect();
    for Judged { facts, machine } in tasks {
        let item = &facts.item;
        let id = &item.session_id;
        // A task's sub-task waits on that task, which holds its report: never
        // on the reader, so it draws no card row and its bot hears of nothing
        // but a fix to a PR of its own. Nudged idle, it woke its task to say
        // nothing.
        let parent = item.parent_session_id.as_deref().and_then(|p| by_id.get(p)).copied();
        let pr = own_pr(facts, parent);
        let status = pr.map(stall_status);
        let pr_key = format!("{id}:{}", pr.map_or("undefined".into(), |p| p.number.to_string()));
        let ready = status.and_then(|s| (s != "unknown").then_some(s == "ready"));
        match ready {
            Some(false) => {
                ready_since.insert(pr_key.clone(), -1);
            }
            Some(true) => match ready_since.get(&pr_key) {
                None => {
                    ready_since.insert(pr_key.clone(), 0);
                }
                Some(-1) => {
                    ready_since.insert(pr_key.clone(), now);
                }
                _ => {}
            },
            None => {}
        }
        // Not judged until its repo has been read: unread, a ready PR looks
        // like a task idle on the reader.
        if !facts.pr_known || working(facts) || item.aside || on_child.contains(id) {
            continue;
        }
        // A merge elsewhere drops every open PR there to unknown for a poll.
        // One last seen ready keeps its row, under the same key.
        let was = ready_since.get(&pr_key).copied();
        let checking = status.is_some() && ready.is_none() && was.is_some_and(|w| w >= 0);
        if (status.is_some() && ready.is_none() && !checking) || matches!(status, Some("checksRunning" | "merged")) {
            continue;
        }
        let touched = ms(&item.modified).unwrap_or(now);
        let offline = machine.is_some_and(|m| m.offline);
        let row = |kind, since, key: String, checking| StallRow {
            key,
            kind,
            checking,
            since,
            need: need_line(item),
            pr: pr.cloned(),
            item: item.clone(),
            machine: machine.map(|m| m.name.clone()),
            offline,
            repo: pr.and_then(|p| crate::github::slug_from_pr_url(&p.url)),
        };
        if let Some(pr) = pr.filter(|_| ready == Some(true) || checking) {
            if parent.is_some() {
                continue;
            }
            let since = was.unwrap_or(0).max(touched);
            if now - since >= stall_ms() {
                let key = format!("{id}:ready:{}:{}", pr.number, item.modified);
                stalls.push(Stall { row: row(StallKind::Ready, since, key, checking), fix: None });
            }
            continue;
        }
        let idle = now - touched >= stall_ms();
        let fix = pr.zip(status).and_then(|(pr, s)| fixable(s, pr.number).map(|problem| (s, problem)));
        if let Some((status, problem)) = fix {
            if idle || facts.pr_fresh {
                let key = format!("{id}:{status}:{}", item.modified);
                stalls.push(Stall { row: row(StallKind::Waiting, touched, key, false), fix: Some((status, problem)) });
            }
        } else if idle && parent.is_none() {
            let key = format!("{id}:waiting:{}", item.modified);
            stalls.push(Stall { row: row(StallKind::Waiting, touched, key, false), fix: None });
        }
    }
    stalls.sort_by_key(|s| s.row.since);
    stalls
}

/// The PR a task answers for: none for a sub-task on its parent's branch, whose
/// PR is the parent's. Matched by the PR itself, as the client's `ownPr` does.
fn own_pr<'a>(task: &'a TaskFacts, parent: Option<&TaskFacts>) -> Option<&'a PrMark> {
    let pr = task.pr.as_ref()?;
    let shared = parent.and_then(|p| p.pr.as_ref()).is_some_and(|p| p.url == pr.url && p.number == pr.number);
    (!shared).then_some(pr)
}

/// Whether a stall is the reader's to see: a PR ready to merge, or a task idle
/// on the reader once its line says what for. A waiting row with no line was
/// one nobody could act on, and often no wait on the reader at all; until the
/// triage or the bot writes one, the stall is the bot's alone, as a fix is.
fn on_card(stall: &Stall) -> bool {
    stall.fix.is_none() && (stall.row.kind == StallKind::Ready || stall.row.need.is_some())
}

/// What the bot wrote the reader needs, written since the task last moved.
pub fn need_line(item: &SessionIndexItem) -> Option<String> {
    let need = item.need.as_ref()?;
    (ms(&need.at)? >= ms(&item.modified)?).then(|| need.text.clone())
}

// ── nudges ────────────────────────────────────────────────────────────────────

/// What one nudge says, for knowing it was sent: a task, as it stood, told one
/// thing. Every caller of `nudge_bot` derives the same mark, so a stall the app
/// nudged is never nudged again by this server, nor the other way round.
pub fn nudge_mark(task: &SessionIndexItem, problem: Option<&str>, ready: Option<u32>) -> String {
    let said = match (problem, ready) {
        (Some(problem), _) => format!("fix:{problem}"),
        (None, Some(n)) => format!("ready:{n}"),
        (None, None) => "waiting".into(),
    };
    format!("{}:{}:{said}", task.session_id, task.modified)
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    #[serde(default)]
    nudged: Vec<String>,
    #[serde(default)]
    fixes: Vec<FixAsk>,
    /// Nudges being sent now, so a second sender of the same one waits it out.
    #[serde(skip)]
    sending: HashSet<String>,
}

static KEPT: tokio::sync::Mutex<Option<Kept>> = tokio::sync::Mutex::const_new(None);

async fn kept_path() -> anyhow::Result<std::path::PathBuf> {
    Ok(store::get_home_app_dir().await?.join("stalls.json"))
}

async fn with_kept<R>(edit: impl FnOnce(&mut Kept) -> (R, bool)) -> R {
    let mut guard = KEPT.lock().await;
    if guard.is_none() {
        let read = match kept_path().await {
            Ok(path) => store::read_json(&path).await.unwrap_or_default(),
            Err(_) => Kept::default(),
        };
        *guard = Some(read);
    }
    let kept = guard.as_mut().expect("just filled");
    let (out, changed) = edit(kept);
    if changed {
        if let Ok(path) = kept_path().await {
            let text = serde_json::to_string_pretty(&*kept).unwrap_or_default();
            if let Err(e) = store::write_atomic(&path, text).await {
                eprintln!("[stalls err] {e:#}");
            }
        }
    }
    out
}

/// Whether a nudge with this mark went out already.
pub async fn nudged(mark: &str) -> bool {
    with_kept(|k| (k.nudged.iter().any(|m| m == mark), false)).await
}

/// Takes the nudge with this mark for sending: false where it went out
/// already or another sender has it, so the app and this server never both
/// deliver one. A taker ends with [`note_nudged`] or [`release_nudge`].
pub async fn claim_nudge(mark: &str) -> bool {
    with_kept(|k| (!k.nudged.iter().any(|m| m == mark) && k.sending.insert(mark.to_string()), false)).await
}

/// Gives a claimed nudge back after a failed send, for the next try.
pub async fn release_nudge(mark: &str) {
    with_kept(|k| (k.sending.remove(mark), false)).await;
}

/// Notes that a nudge with this mark went out.
pub async fn note_nudged(mark: String) {
    with_kept(|k| {
        k.sending.remove(&mark);
        if k.nudged.contains(&mark) {
            return ((), false);
        }
        k.nudged.push(mark);
        let over = k.nudged.len().saturating_sub(NUDGED_CAP);
        k.nudged.drain(..over);
        ((), true)
    })
    .await
}

/// Notes a task asked to mend `status` on PR `pr`. A standing ask for the same
/// problem keeps its time, so a second nudge never hides how long it has run.
async fn note_fix(session_id: &str, pr: u64, status: &str) {
    with_kept(|k| {
        if k.fixes.iter().any(|f| f.session_id == session_id && f.pr == pr && f.status == status) {
            return ((), false);
        }
        k.fixes.retain(|f| f.session_id != session_id);
        k.fixes.push(FixAsk { session_id: session_id.into(), pr, status: status.into(), at: now_ms() });
        ((), true)
    })
    .await
}

/// Drops each ask whose task's PR has moved off what it was asked about.
async fn prune_fixes(prs: &HashMap<&str, &PrMark>) -> Vec<FixAsk> {
    with_kept(|k| {
        let before = k.fixes.len();
        k.fixes.retain(|f| prs.get(f.session_id.as_str()).is_none_or(|pr| !fix_done(f, pr)));
        (k.fixes.clone(), k.fixes.len() != before)
    })
    .await
}

// ── what the judge holds between passes ───────────────────────────────────────

/// One repo's PR marks as last read here.
#[derive(Default)]
struct Marks {
    prs: Vec<PrMark>,
    /// When the read the answer came from was issued, unix ms.
    read_at: i64,
    /// When the last read was tried, answered or not.
    tried_at: i64,
    /// When the next read is due.
    due: i64,
    known: bool,
}

/// A task on another machine, as its machine last answered.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Remote {
    /// The machine's id in `servers.json`.
    id: String,
    name: String,
    offline: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteFacts {
    machine: Option<Remote>,
    facts: Vec<TaskFacts>,
    /// Each task's newest report, by task: its last message, for the stall
    /// triage. Dropped once the task is seen busy, since the turn running
    /// then will say something newer.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    said: HashMap<String, String>,
}

#[derive(Default)]
struct State {
    marks: HashMap<String, Marks>,
    /// When this server saw each task's `modified` change, on its own clock.
    moved_at: HashMap<String, (String, i64)>,
    ready_since: HashMap<String, i64>,
    /// By machine id: what it last answered for its tasks whose bot is here.
    remote: HashMap<String, RemoteFacts>,
    remote_loaded: bool,
    /// Machines that failed their last poll, those with settled tasks alone
    /// included, which `remote` holds nothing of.
    down: HashSet<String>,
    /// When each unsent nudge was last tried.
    tried: HashMap<String, i64>,
    cards: HashMap<String, BotStalls>,
    /// Each bot task's PR as last judged, by task: what tells a merge made
    /// outside Dray, which nothing else reports.
    pr_seen: HashMap<String, (u64, PrMarkState)>,
}

/// Tasks whose PR this pass reads merged where an earlier one read it open,
/// with `seen` moved on to what each reads now. A PR first seen merged says
/// nothing: after a restart that would retell every merge the bot knew of.
fn newly_merged(seen: &mut HashMap<String, (u64, PrMarkState)>, prs: &HashMap<&str, &PrMark>) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for (id, pr) in prs {
        let was = seen.insert(id.to_string(), (pr.number, pr.state));
        if pr.state == PrMarkState::Merged && was == Some((pr.number, PrMarkState::Open)) {
            out.push((id.to_string(), pr.number));
        }
    }
    out
}

static STATE: LazyLock<tokio::sync::Mutex<State>> = LazyLock::new(Default::default);

/// Wakes the judge early, debounced, when something a row reads moved.
static POKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Called for every event the server publishes. Only what can put a row on the
/// card or take it off wakes the judge.
pub fn poke(event: &str, payload: &Value) {
    let wakes = match event {
        "session_status" | "session_changed" | "session_created" | "session_serving" | "held_flags_changed" => true,
        "agent_event" => matches!(
            payload["payload"]["type"].as_str(),
            Some("permission_requested" | "questions_asked" | "permission_decided" | "background_tasks_changed")
        ),
        _ => false,
    };
    if wakes {
        POKE.notify_one();
    }
}

async fn remote_path() -> anyhow::Result<std::path::PathBuf> {
    Ok(store::get_home_app_dir().await?.join("stall-remote.json"))
}

/// Read on first use, so a restart while a machine is down still draws its rows.
async fn load_remote(state: &mut State) {
    if state.remote_loaded {
        return;
    }
    state.remote_loaded = true;
    if let Ok(path) = remote_path().await {
        state.remote = store::read_json(&path).await.unwrap_or_default();
    }
}

async fn save_remote(state: &State) {
    let Ok(path) = remote_path().await else { return };
    let text = serde_json::to_string(&state.remote).unwrap_or_default();
    if let Err(e) = store::write_atomic(&path, text).await {
        eprintln!("[stalls err] {e:#}");
    }
}

/// A machine answered the reports poll: `facts` is what it said of the tasks
/// asked about, `None` from a machine too old to say.
pub async fn remote_answered(id: &str, name: &str, facts: Option<Vec<Value>>) {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    let was_down = state.down.remove(id);
    let Some(facts) = facts else {
        if state.remote.remove(id).is_some() {
            save_remote(&state).await;
        }
        if was_down {
            POKE.notify_one();
        }
        return;
    };
    // One fact that fails to read costs that task, never the machine's answer.
    let facts: Vec<TaskFacts> = facts.into_iter().filter_map(|f| serde_json::from_value(f).ok()).collect();
    let machine = Remote { id: id.into(), name: name.into(), offline: false };
    let mut said = state.remote.remove(id).map(|r| r.said).unwrap_or_default();
    said.retain(|task, _| facts.iter().any(|f| &f.item.session_id == task && !f.busy));
    state.remote.insert(id.into(), RemoteFacts { machine: Some(machine), facts, said });
    save_remote(&state).await;
    drop(state);
    POKE.notify_one();
}

/// Reports a machine's poll brought, `(task, text)` in turn order: the newest
/// becomes each task's last message for the triage. A stall nudge rides the
/// same outbox and is Dray's, not the task's, so it is passed over.
pub async fn note_said(id: &str, reports: impl IntoIterator<Item = (String, String)>) {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    let Some(remote) = state.remote.get_mut(id) else { return };
    let mut changed = false;
    for (task, text) in reports {
        // A task busy again is already past what this report says.
        let idle = remote.facts.iter().any(|f| f.item.session_id == task && !f.busy);
        if idle && !crate::remote_reports::is_stall_nudge(&text) {
            remote.said.insert(task, text);
            changed = true;
        }
    }
    if changed {
        save_remote(&state).await;
    }
}

/// A task on another machine's last message, as its newest report said it.
async fn said_of(task: &str) -> Option<String> {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    state.remote.values().find_map(|r| r.said.get(task).cloned())
}

/// A task on another machine as that machine last described it.
pub async fn last_known(id: &str) -> Option<SessionIndexItem> {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    state.remote.values().flat_map(|r| &r.facts).find(|f| f.item.session_id == id).map(|f| f.item.clone())
}

/// The tasks machine `id` last said were mid-turn.
pub async fn last_working(id: &str) -> Vec<SessionIndexItem> {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    let facts = state.remote.get(id).map(|r| r.facts.as_slice()).unwrap_or_default();
    facts
        .iter()
        .filter(|f| f.machine.is_none() && !f.item.archived && f.item.status == SessionStatus::InProgress)
        .map(|f| f.item.clone())
        .collect()
}

/// Bot tasks on other machines whose PR is `number` in the repo `cwd` names
/// as a `github:` key, as their machines last described them: merged through
/// that key, they are in no index here to match by branch.
pub async fn remote_with_pr(cwd: &str, number: u64) -> Vec<SessionIndexItem> {
    let Some(slug) = crate::github::key_slug(cwd) else { return Vec::new() };
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    state
        .remote
        .values()
        .flat_map(|r| &r.facts)
        .filter(|f| f.pr.as_ref().is_some_and(|p| names_pr(p, &slug, number)))
        .map(|f| f.item.clone())
        .collect()
}

/// Whether `mark` is PR `number` in the repo `slug` names, a `gitlab:` key
/// included: two forges number their PRs apart, so the number alone is not it.
fn names_pr(mark: &PrMark, slug: &str, number: u64) -> bool {
    mark.number == number && crate::github::slug_from_pr_url(&mark.url).as_deref() == Some(slug)
}

/// A machine failed the reports poll, or is turned off: its tasks stay, from
/// what it last said, marked offline.
pub async fn remote_down(id: &str) {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    let mut moved = state.down.insert(id.to_string());
    if let Some(machine) = state.remote.get_mut(id).and_then(|r| r.machine.as_mut()).filter(|m| !m.offline) {
        machine.offline = true;
        save_remote(&state).await;
        moved = true;
    }
    if !moved {
        return;
    }
    drop(state);
    POKE.notify_one();
}

/// A settle this server sent to a task's machine landed. Its last facts say
/// live until the next poll answers, and a machine that drops first keeps
/// them for as long as it is down, so the card reads the task settled now.
pub async fn remote_settled(task: &str) {
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    let mut changed = false;
    for f in state.remote.values_mut().flat_map(|r| &mut r.facts).filter(|f| f.item.session_id == task) {
        changed |= !f.item.archived;
        f.item.archived = true;
    }
    if !changed {
        return;
    }
    save_remote(&state).await;
    drop(state);
    POKE.notify_one();
}

/// Forgets a machine's tasks once nothing here tracks any task on it.
async fn drop_untracked(state: &mut State) {
    let tracked = crate::remote_reports::tracked_machines().await;
    let before = state.remote.len();
    state.remote.retain(|id, _| tracked.contains(id));
    if state.remote.len() != before {
        save_remote(state).await;
    }
}

/// A settled task on another machine, as `remote-tasks.json` keeps it.
pub struct SettledTask {
    pub machine: String,
    pub task: String,
    pub parent: String,
}

/// [`BotStalls::last_known`] for the bot whose chat and tasks are `ids`. A
/// settled task is in no machine's facts, so those come from `settled`.
fn last_known_of(
    remote: &HashMap<String, RemoteFacts>,
    down: &HashSet<String>,
    settled: &[SettledTask],
    ids: &HashSet<&str>,
) -> Vec<LastKnown> {
    let offline = |id: &str, r: &RemoteFacts| down.contains(id) || r.machine.as_ref().is_some_and(|m| m.offline);
    let ours = |i: &SessionIndexItem| {
        ids.contains(i.session_id.as_str()) || (i.archived && i.parent_session_id.as_deref().is_some_and(|p| ids.contains(p)))
    };
    let mut out: Vec<LastKnown> = remote
        .iter()
        .flat_map(|(id, r)| {
            let all = offline(id, r);
            r.facts.iter().filter(move |f| all || f.offline)
        })
        .filter(|f| ours(&f.item))
        .map(|f| LastKnown {
            session_id: f.item.session_id.clone(),
            archived: f.item.archived,
            aside: Some(f.item.aside),
            pinned: Some(f.item.pinned),
            modified: Some(f.item.modified.clone()),
        })
        .collect();
    let known: HashSet<String> = out.iter().map(|k| k.session_id.clone()).collect();
    out.extend(
        settled
            .iter()
            .filter(|t| !known.contains(&t.task) && ids.contains(t.parent.as_str()))
            .filter(|t| down.contains(&t.machine) || remote.get(&t.machine).is_some_and(|r| offline(&t.machine, r)))
            .map(|t| LastKnown { session_id: t.task.clone(), archived: true, aside: None, pinned: None, modified: None }),
    );
    // One order whatever the map's, or an unmoved card reads as changed.
    out.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    out.dedup_by(|a, b| a.session_id == b.session_id);
    out
}

// ── facts ─────────────────────────────────────────────────────────────────────

/// The live flags of every session here, off the map clients get on connect.
fn facts_of(item: &SessionIndexItem, live: &crate::serve::LiveFlags, marks: &HashMap<String, Marks>, moved_at: &HashMap<String, (String, i64)>) -> TaskFacts {
    let id = item.session_id.as_str();
    let asking = live.asking.contains(id);
    let busy = !asking && item.status == SessionStatus::InProgress;
    let tasked = !asking && !busy && live.tasks.contains(id);
    let background = tasked && !live.serving.contains(id);
    let repo = marks.get(&item.project_path);
    let branch = task_branch(item);
    let pr = repo
        .and_then(|m| pick_mark(m.prs.iter().filter(|p| Some(&p.head_ref_name) == branch.as_ref())))
        .cloned();
    let moved = moved_at.get(id).map_or(i64::MAX, |(_, at)| *at);
    TaskFacts {
        item: item.clone(),
        busy,
        asking,
        background,
        pr,
        pr_fresh: repo.is_some_and(|m| m.known && m.read_at > moved),
        pr_known: repo.is_some_and(|m| m.known),
        machine: None,
        offline: false,
    }
}

/// The sessions here whose stalls matter: every bot's tasks, and the tasks
/// here whose bot is on another machine, with what they started.
struct Here {
    items: Vec<SessionIndexItem>,
    bots: Vec<(Bot, Vec<String>)>,
    owed: Vec<String>,
}

async fn here() -> Here {
    let items = store::read_index().await.unwrap_or_default();
    let bots = crate::bots::bots_here().await;
    let bots = bots
        .into_iter()
        .map(|bot| {
            let path = bot.path.trim_end_matches('/');
            let mut chat: Vec<&SessionIndexItem> =
                items.iter().filter(|i| !i.archived && i.cwd.trim_end_matches('/') == path).collect();
            chat.sort_by_key(|i| ms(&i.created).unwrap_or(0));
            let chat = chat.into_iter().map(|i| i.session_id.clone()).collect();
            (bot, chat)
        })
        .collect();
    let owed = crate::remote_reports::owed_tasks().await;
    Here { items, bots, owed }
}

/// Every task here whose stalls matter: each bot's, and each owed tree.
fn ours_of(here: &Here) -> Vec<&SessionIndexItem> {
    let mut ours: Vec<&SessionIndexItem> = Vec::new();
    for (_, chat) in &here.bots {
        let roots: Vec<&str> = chat.iter().map(String::as_str).collect();
        ours.extend(crew(&here.items, &roots));
    }
    ours.extend(owed_tree(&here.items, &here.owed));
    ours
}

/// The tasks under `owed` and the owed tasks themselves, unsettled.
fn owed_tree<'a>(items: &'a [SessionIndexItem], owed: &'a [String]) -> Vec<&'a SessionIndexItem> {
    let roots: Vec<&str> = owed.iter().map(String::as_str).collect();
    let mut out: Vec<&SessionIndexItem> =
        items.iter().filter(|i| !i.archived && owed.contains(&i.session_id)).collect();
    out.extend(crew(items, &roots));
    out
}

/// The serve command `parent_reports`' extra answer: what this server knows of
/// `children`, tasks here whose bot runs on the asking machine, and of
/// everything they started.
pub async fn facts_for(children: &[String]) -> Vec<TaskFacts> {
    let items = store::read_index().await.unwrap_or_default();
    let live = crate::serve::live_flags();
    let state = STATE.lock().await;
    let mut out: Vec<TaskFacts> = owed_tree(&items, children)
        .into_iter()
        .map(|item| facts_of(item, &live, &state.marks, &state.moved_at))
        .collect();
    // What those tasks started on machines further on, which this server
    // collects and the asking one cannot reach: passed along, named.
    let mut ids: HashSet<String> = out.iter().map(|f| f.item.session_id.clone()).collect();
    loop {
        let more: Vec<TaskFacts> = state
            .remote
            .values()
            .filter_map(|r| r.machine.as_ref().map(|m| (m, &r.facts)))
            .flat_map(|(m, facts)| facts.iter().map(move |f| (m, f)))
            .filter(|(_, f)| {
                !ids.contains(&f.item.session_id)
                    && f.item.parent_session_id.as_ref().is_some_and(|p| ids.contains(p))
            })
            .map(|(m, f)| TaskFacts {
                machine: Some(f.machine.clone().unwrap_or_else(|| m.name.clone())),
                offline: m.offline || f.offline,
                ..f.clone()
            })
            .collect();
        if more.is_empty() {
            break;
        }
        ids.extend(more.iter().map(|f| f.item.session_id.clone()));
        out.extend(more);
    }
    out
}

// ── the loop ──────────────────────────────────────────────────────────────────

/// Runs for the life of the server.
pub async fn run(sink: Sink) {
    loop {
        tokio::select! {
            _ = tokio::time::sleep(TICK) => {}
            _ = POKE.notified() => {
                // A send writes the index, flips status and opens a turn in
                // quick succession; one pass covers them all.
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
        pass(&sink).await;
    }
}

/// One pass: read what is due, judge every bot here, nudge, publish.
async fn pass(sink: &Sink) {
    let here = here().await;
    let live = crate::serve::live_flags();
    let now = now_ms();
    let mut state = STATE.lock().await;
    load_remote(&mut state).await;
    drop_untracked(&mut state).await;

    let ours = ours_of(&here);

    // Only repos where a task could stall are read: a busy task waits on work.
    // Every task's repo keeps what it last read, so a pause is not a forgetting.
    let mut kept: HashSet<String> = ours.iter().map(|i| i.project_path.clone()).collect();
    let mut repos: HashSet<String> = HashSet::new();
    for item in &ours {
        let f = facts_of(item, &live, &state.marks, &state.moved_at);
        if !(f.busy || f.background || f.asking || item.aside || item.continue_at.is_some()) {
            repos.insert(item.project_path.clone());
        }
    }
    // A machine that is down has its tasks' PRs read by their GitHub repo.
    // A task further on may be down while the machine that passed it along is not.
    for remote in state.remote.values() {
        let down = remote.machine.as_ref().is_some_and(|m| m.offline);
        for f in remote.facts.iter().filter(|f| down || f.offline) {
            if let Some(slug) = f.pr.as_ref().and_then(|p| crate::github::slug_from_pr_url(&p.url)) {
                repos.insert(crate::github::slug_key(&slug));
            }
        }
        for f in &remote.facts {
            if let Some(slug) = f.pr.as_ref().and_then(|p| crate::github::slug_from_pr_url(&p.url)) {
                kept.insert(crate::github::slug_key(&slug));
            }
        }
    }
    state.marks.retain(|repo, _| kept.contains(repo));
    let due: Vec<String> =
        repos.into_iter().filter(|r| state.marks.get(r).is_none_or(|m| now >= m.due)).collect();
    drop(state);
    let reads = due.into_iter().map(|repo| async move {
        let issued = now_ms();
        let answer = tokio::time::timeout(Duration::from_secs(20), crate::github::pr_marks(repo.clone(), None)).await;
        (repo, issued, answer)
    });
    let answers = futures_util::future::join_all(reads).await;
    // Judged on what holds once GitHub has answered, not before: a task may
    // have moved or gone back to work while the reads ran.
    let here = self::here().await;
    let live = crate::serve::live_flags();
    let now = now_ms();
    let ours = ours_of(&here);
    // Set aside, or merged and settled, from a client while the task's machine
    // was down: that machine's facts still say live, and a deleted sandbox's
    // always will, so the card and its nudges read the held flag over them.
    let held: HashMap<String, crate::held_flags::Held> =
        crate::held_flags::shown().await.into_iter().map(|h| (h.session_id.clone(), h)).collect();
    let settled = crate::remote_reports::settled_tasks().await;
    let mut state = STATE.lock().await;
    for item in &ours {
        let moved = state.moved_at.get(&item.session_id).is_none_or(|(m, _)| m != &item.modified);
        if moved {
            state.moved_at.insert(item.session_id.clone(), (item.modified.clone(), now));
        }
    }
    let ids: HashSet<&str> = ours.iter().map(|i| i.session_id.as_str()).collect();
    state.moved_at.retain(|id, _| ids.contains(id.as_str()));
    for (repo, issued, answer) in answers {
        let marks = state.marks.entry(repo).or_default();
        marks.tried_at = issued;
        match answer {
            Ok(Ok(prs)) => {
                marks.prs = prs;
                marks.read_at = issued;
                marks.due = issued + MARKS_FRESH;
                marks.known = true;
            }
            // A failed read changes nothing, so the last good answer stands.
            // Only one no retry can mend answers "no PR" outright; any other
            // leaves an unread repo unread, its tasks unjudged until one lands.
            Ok(Err(e)) => {
                let gave_up = matches!(
                    e,
                    crate::github::PrUnavailable::NoCli | crate::github::PrUnavailable::NoGlab | crate::github::PrUnavailable::NoRemote
                );
                marks.due = issued + if gave_up { MARKS_GAVE_UP } else { MARKS_RETRY };
                marks.known |= gave_up;
            }
            Err(_) => marks.due = issued + MARKS_RETRY,
        }
    }

    let local: Vec<TaskFacts> = ours.iter().map(|i| facts_of(i, &live, &state.marks, &state.moved_at)).collect();
    let mut remote: Vec<(Remote, TaskFacts)> = Vec::new();
    for r in state.remote.values() {
        let Some(machine) = &r.machine else { continue };
        for f in &r.facts {
            let mut f = f.clone();
            if let Some(h) = held.get(&f.item.session_id) {
                h.overlay(&mut f.item);
            }
            if machine.offline || f.offline {
                // Liveness is as last known; the PR is read afresh by its repo.
                let slug = f.pr.as_ref().and_then(|p| crate::github::slug_from_pr_url(&p.url));
                if let (Some(slug), Some(old)) = (slug, f.pr.clone()) {
                    if let Some(m) = state.marks.get(&crate::github::slug_key(&slug)).filter(|m| m.read_at > 0) {
                        f.pr = pick_mark(m.prs.iter().filter(|p| p.head_ref_name == old.head_ref_name)).cloned().or(Some(old));
                    }
                }
                f.pr_fresh = false;
            }
            // A task further on keeps its own name and state, and is reached
            // through the machine that passed it along.
            let route = match &f.machine {
                Some(name) => Remote { id: machine.id.clone(), name: name.clone(), offline: machine.offline || f.offline },
                None => machine.clone(),
            };
            remote.push((route, f));
        }
    }

    // Every task anywhere, for walking a bot's tree across machines.
    let mut items = here.items.clone();
    let known: HashSet<String> = items.iter().map(|i| i.session_id.clone()).collect();
    items.extend(remote.iter().filter(|(_, f)| !known.contains(&f.item.session_id)).map(|(_, f)| f.item.clone()));
    let by_id: HashMap<&str, Judged> = local
        .iter()
        .map(|f| (f.item.session_id.as_str(), Judged { facts: f, machine: None }))
        .chain(remote.iter().map(|(m, f)| (f.item.session_id.as_str(), Judged { facts: f, machine: Some(m) })))
        .collect();

    let mut cards = Vec::new();
    let mut due_nudges = Vec::new();
    let mut prs: HashMap<&str, &PrMark> = HashMap::new();
    for (bot, chat) in &here.bots {
        let Some(chat_id) = chat.last() else { continue };
        let roots: Vec<&str> = chat.iter().map(String::as_str).collect();
        let tasks: Vec<&SessionIndexItem> = crew(&items, &roots);
        let judged: Vec<Judged> = tasks
            .iter()
            .filter_map(|i| by_id.get(i.session_id.as_str()))
            .map(|j| Judged { facts: j.facts, machine: j.machine })
            .collect();
        // The bot hears of a shared PR's merge once, from the task that owns it.
        let facts_of_task: HashMap<&str, &TaskFacts> =
            judged.iter().map(|j| (j.facts.item.session_id.as_str(), j.facts)).collect();
        for j in &judged {
            let parent = j.facts.item.parent_session_id.as_deref().and_then(|p| facts_of_task.get(p)).copied();
            if let Some(pr) = own_pr(j.facts, parent) {
                prs.insert(&j.facts.item.session_id, pr);
            }
        }
        let stalls = stalled(&judged, &mut state.ready_since, now);
        for s in &stalls {
            // A ready stall is nudged even under a need, which a waiting stall
            // wrote and `nudge_bot` clears; only GitHub can say whether a
            // checking PR is still ready; a task whose machine is down cannot act.
            let worth = s.row.kind == StallKind::Ready || s.row.need.is_none();
            if worth && !s.row.checking && !s.row.offline {
                let machine = judged.iter().find(|j| j.facts.item.session_id == s.row.item.session_id).and_then(|j| j.machine.cloned());
                due_nudges.push((s.clone(), machine));
            }
        }
        let rows: Vec<StallRow> = stalls.into_iter().filter(on_card).map(|s| s.row).collect();
        let count = tasks.iter().filter(|t| !t.aside).count() as u32;
        let judged = judged.iter().map(|j| j.facts.item.session_id.clone()).collect();
        let ids: HashSet<&str> = roots.iter().copied().chain(tasks.iter().map(|t| t.session_id.as_str())).collect();
        let last_known = last_known_of(&state.remote, &state.down, &settled, &ids);
        cards.push(BotStalls { bot_id: bot.id.clone(), chat_id: chat_id.clone(), rows, tasks: count, fixes: Vec::new(), judged, last_known });
    }
    let live_keys: HashSet<String> = state.ready_since.keys().filter(|k| by_id.contains_key(k.split(':').next().unwrap_or_default())).cloned().collect();
    state.ready_since.retain(|k, _| live_keys.contains(k));
    let merged: Vec<(SessionIndexItem, u64, String)> = newly_merged(&mut state.pr_seen, &prs)
        .into_iter()
        .filter_map(|(id, n)| {
            let url = prs.get(id.as_str())?.url.clone();
            by_id.get(id.as_str()).map(|j| (j.facts.item.clone(), n, url))
        })
        .collect();
    state.pr_seen.retain(|id, _| by_id.contains_key(id.as_str()));
    let fixes = prune_fixes(&prs).await;
    drop(prs);

    for card in &mut cards {
        card.fixes = fixes.iter().filter(|f| by_id.contains_key(f.session_id.as_str())).cloned().collect();
    }
    let gone: Vec<String> =
        state.cards.keys().filter(|id| !cards.iter().any(|c| &c.bot_id == *id)).cloned().collect();
    let mut changed = Vec::new();
    for id in gone {
        if let Some(mut card) = state.cards.remove(&id) {
            card.rows.clear();
            card.fixes.clear();
            card.tasks = 0;
            card.last_known.clear();
            changed.push(card);
        }
    }
    for card in cards {
        let same = state.cards.get(&card.bot_id).is_some_and(|c| serde_json::to_value(c).ok() == serde_json::to_value(&card).ok());
        if !same {
            state.cards.insert(card.bot_id.clone(), card.clone());
            changed.push(card);
        }
    }
    let tried_before = state.tried.clone();
    drop(state);
    for card in changed {
        if let Err(e) = sink.emit("bot_stalls_changed", &card) {
            eprintln!("[stalls emit err] {e}");
        }
    }
    for (item, number, url) in merged {
        if !crate::bots::note_seen_merge(&item, number, &url, sink).await {
            // Read as still open, so the next pass sees the merge again.
            STATE.lock().await.pr_seen.insert(item.session_id.clone(), (number, PrMarkState::Open));
        }
    }
    // Off the loop, since a nudge may wait on the triage's model call; one
    // round at a time, and a pass meanwhile leaves its stalls to the next.
    if !due_nudges.is_empty() && !NUDGING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        let sink = sink.clone();
        tokio::spawn(async move {
            nudge(due_nudges, tried_before, now, &sink).await;
            NUDGING.store(false, std::sync::atomic::Ordering::Release);
        });
    }
}

/// A round of nudges is running.
static NUDGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The PR a task here was last read with, as the judge pairs them.
pub async fn pr_of(item: &SessionIndexItem) -> Option<PrMark> {
    let state = STATE.lock().await;
    let branch = task_branch(item);
    let marks = state.marks.get(&item.project_path)?;
    pick_mark(marks.prs.iter().filter(|p| Some(&p.head_ref_name) == branch.as_ref())).cloned()
}

/// Hands each due stall to its bot once, as a hidden message from the task.
async fn nudge(due: Vec<(Stall, Option<Remote>)>, tried: HashMap<String, i64>, now: i64, sink: &Sink) {
    for (stall, machine) in due {
        let item = &stall.row.item;
        let problem = stall.fix.as_ref().map(|(_, p)| p.clone());
        let ready = (stall.row.kind == StallKind::Ready).then(|| stall.row.pr.as_ref().map(|p| p.number as u32)).flatten();
        let mark = nudge_mark(item, problem.as_deref(), ready);
        if nudged(&mark).await || tried.get(&mark).is_some_and(|at| now - at < NUDGE_RETRY) {
            continue;
        }
        STATE.lock().await.tried.insert(mark.clone(), now);
        let sent = match &machine {
            None => crate::orchestration::nudge_bot(
                item.session_id.clone(),
                problem.clone(),
                ready,
                Some(item.modified.clone()),
                sink.clone(),
            )
                .await
                .map(Some)
                .map_err(|e| format!("{e:?}")),
            // Triaged here, where the bot is: its machine knows no bot, and
            // this server holds the task's last report and PR already.
            Some(machine) => {
                let last = if problem.is_none() { said_of(&item.session_id).await } else { None };
                // One cut off waits on its bot, so there is nothing to triage.
                let spared = match last.filter(|l| !crate::session::is_cut_off(l)) {
                    Some(last) => crate::orchestration::spared_remote(item, &last, stall.row.pr.as_ref(), ready, sink).await,
                    None => false,
                };
                if spared { Ok(Some(true)) } else { nudge_remote(machine, item, problem.as_deref(), ready).await }
            }
        };
        match sent {
            // Nobody will read it yet: tried again after `NUDGE_RETRY`.
            Ok(Some(false)) => continue,
            Ok(sent) => {
                STATE.lock().await.tried.remove(&mark);
                note_nudged(mark).await;
                if let (Some(true), Some((status, _)), Some(pr)) = (sent, &stall.fix, &stall.row.pr) {
                    note_fix(&item.session_id, pr.number, status).await;
                }
            }
            Err(e) => eprintln!("[stalls nudge err] {}: {e}", item.session_id),
        }
    }
    // Tries of stalls long gone are forgotten.
    STATE.lock().await.tried.retain(|_, at| now - *at < 10 * NUDGE_RETRY);
}

/// A task on another machine is nudged by its own server, which keeps the
/// nudge with its reports for the poll to bring here.
async fn nudge_remote(machine: &Remote, task: &SessionIndexItem, problem: Option<&str>, ready: Option<u32>) -> Result<Option<bool>, String> {
    let saved = crate::machines::load().await.into_iter().find(|m| m.id == machine.id).ok_or("machine removed")?;
    let args = serde_json::json!({
        "sessionId": task.session_id, "problem": problem, "ready": ready, "judged": task.modified,
    });
    let answer = tokio::time::timeout(crate::machines::SWEEP, crate::machines::call(&saved, "nudge_bot", args))
        .await
        .map_err(|_| format!("{} did not answer in time", machine.name))??;
    Ok(answer.as_bool())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, modified: &str) -> SessionIndexItem {
        serde_json::from_value(serde_json::json!({
            "sessionId": id, "harness": "claude_code", "cwd": "/r", "projectPath": "/r",
            "branch": "b", "worktreeName": null, "title": id, "status": "idle",
            "parentSessionId": "chat", "created": modified, "modified": modified,
            "archived": false, "pinned": false,
        }))
        .unwrap()
    }

    fn mark(number: u64, mergeable: &str, status: &str, checks: PrChecksState) -> PrMark {
        serde_json::from_value(serde_json::json!({
            "number": number, "url": format!("https://github.com/o/r/pull/{number}"), "headRefName": "b",
            "isDraft": false, "state": "OPEN", "checksState": checks,
            "mergeable": mergeable, "mergeStateStatus": status, "reviewDecision": null,
        }))
        .unwrap()
    }

    fn facts(item: SessionIndexItem, pr: Option<PrMark>) -> TaskFacts {
        TaskFacts {
            item,
            busy: false,
            asking: false,
            background: false,
            pr,
            pr_fresh: false,
            pr_known: true,
            machine: None,
            offline: false,
        }
    }

    const T0: &str = "2026-01-01T00:00:00Z";

    fn at(min: i64) -> i64 {
        ms(T0).unwrap() + min * 60_000
    }

    fn judge(tasks: &[TaskFacts], since: &mut HashMap<String, i64>, now: i64) -> Vec<Stall> {
        let judged: Vec<Judged> = tasks.iter().map(|f| Judged { facts: f, machine: None }).collect();
        stalled(&judged, since, now)
    }

    fn machine_of_tasks(offline: bool, tasks: Vec<TaskFacts>) -> RemoteFacts {
        let machine = Remote { id: "box".into(), name: "Box".into(), offline };
        RemoteFacts { machine: Some(machine), facts: tasks, said: HashMap::new() }
    }

    fn flags(id: &str, aside: bool, pinned: bool, modified: &str) -> LastKnown {
        let (aside, pinned, modified) = (Some(aside), Some(pinned), Some(modified.into()));
        LastKnown { session_id: id.into(), archived: false, aside, pinned, modified }
    }

    #[test]
    fn a_down_machines_tasks_carry_their_last_flags() {
        let mut aside = item("a", T0);
        aside.aside = true;
        let mut pinned = item("p", T0);
        pinned.pinned = true;
        let mut other = item("other", T0);
        other.parent_session_id = Some("another bot's".into());
        let tasks = || [&aside, &pinned, &other].map(|i| facts(i.clone(), None)).to_vec();
        let settled = [
            SettledTask { machine: "box".into(), task: "s".into(), parent: "chat".into() },
            SettledTask { machine: "box".into(), task: "theirs".into(), parent: "another bot's".into() },
            SettledTask { machine: "up".into(), task: "elsewhere".into(), parent: "chat".into() },
        ];
        let ids = HashSet::from(["chat", "a", "p"]);
        let gone = LastKnown { session_id: "s".into(), archived: true, aside: None, pinned: None, modified: None };

        let remote = HashMap::from([("box".to_string(), machine_of_tasks(true, tasks()))]);
        let known = last_known_of(&remote, &HashSet::new(), &settled, &ids);
        assert_eq!(known, [flags("a", true, false, T0), flags("p", false, true, T0), gone.clone()]);

        // Every task there settled: the server keeps no facts of it at all.
        let down = HashSet::from(["box".to_string()]);
        assert_eq!(last_known_of(&HashMap::new(), &down, &settled, &ids), [gone]);
    }

    #[test]
    fn a_machine_back_up_speaks_for_itself() {
        let mut back = item("a", "2026-01-01T01:00:00Z");
        back.aside = false;
        let remote = HashMap::from([("box".to_string(), machine_of_tasks(false, vec![facts(back.clone(), None)]))]);
        let settled = [SettledTask { machine: "box".into(), task: "s".into(), parent: "chat".into() }];
        let ids = HashSet::from(["chat", "a"]);
        assert!(last_known_of(&remote, &HashSet::new(), &settled, &ids).is_empty());
        // Down again, it is the later word that is passed on.
        let remote = HashMap::from([("box".to_string(), machine_of_tasks(true, vec![facts(back, None)]))]);
        assert_eq!(last_known_of(&remote, &HashSet::new(), &[], &ids), [flags("a", false, false, "2026-01-01T01:00:00Z")]);
    }

    #[test]
    fn a_settle_sent_from_here_is_known_before_the_next_poll() {
        let mut done = item("a", T0);
        done.archived = true;
        let remote = HashMap::from([("box".to_string(), machine_of_tasks(true, vec![facts(done, None)]))]);
        let known = last_known_of(&remote, &HashSet::new(), &[], &HashSet::from(["chat"]));
        assert_eq!(known.iter().map(|k| (k.session_id.as_str(), k.archived)).collect::<Vec<_>>(), [("a", true)]);
    }

    #[test]
    fn a_card_with_nothing_down_says_nothing_of_it() {
        let card = BotStalls {
            bot_id: "b".into(), chat_id: "chat".into(), rows: Vec::new(), tasks: 0,
            fixes: Vec::new(), judged: Vec::new(), last_known: Vec::new(),
        };
        let wire = serde_json::to_value(&card).unwrap();
        assert!(wire.get("lastKnown").is_none());
        assert!(serde_json::from_value::<BotStalls>(wire).unwrap().last_known.is_empty());
    }

    #[test]
    fn idle_task_waits_after_two_minutes() {
        let t = [facts(item("a", T0), None)];
        assert!(judge(&t, &mut HashMap::new(), at(1)).is_empty());
        let s = judge(&t, &mut HashMap::new(), at(2));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].row.kind, StallKind::Waiting);
        assert_eq!(s[0].row.key, format!("a:waiting:{T0}"));
    }

    /// A held settle takes a task off the bot's crew, a held aside off its
    /// card, though the down machine's own facts still say live.
    #[test]
    fn held_flags_take_a_down_machines_task_off_the_card() {
        let hold = |id: &str, aside: Option<bool>, archived: Option<bool>| crate::held_flags::Held {
            machine: "m".into(),
            session_id: id.into(),
            aside,
            pinned: None,
            archived,
            remove_worktree: false,
            head: None,
            at: T0.into(),
            bot: None,
            via: None,
        };
        let mut settled = item("a", T0);
        hold("a", None, Some(true)).overlay(&mut settled);
        let mut aside = item("b", T0);
        aside.pinned = true;
        crate::held_flags::Held { pinned: Some(false), ..hold("b", Some(true), None) }.overlay(&mut aside);
        assert!(aside.aside && !aside.pinned && !aside.archived);
        let chat = item("chat", T0);
        let items = [chat, settled, aside.clone(), item("c", T0)];
        let ids: Vec<&str> = crew(&items, &["chat"]).iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids, ["b", "c"]);
        let t = [facts(aside, None), facts(item("c", T0), None)];
        let rows: Vec<String> = judge(&t, &mut HashMap::new(), at(10)).into_iter().map(|s| s.row.item.session_id).collect();
        assert_eq!(rows, ["c"]);
    }

    /// Brought back while down: its clock restarts from the held time.
    #[test]
    fn a_held_bring_back_restarts_the_clock() {
        let mut task = item("a", T0);
        task.aside = true;
        let back = crate::held_flags::Held {
            machine: "m".into(),
            session_id: "a".into(),
            aside: Some(false),
            pinned: None,
            archived: None,
            remove_worktree: false,
            head: None,
            at: "2026-01-01T00:05:00Z".into(),
            bot: None,
            via: None,
        };
        back.overlay(&mut task);
        assert!(!task.aside);
        assert_eq!(task.modified, "2026-01-01T00:05:00Z");
        let t = [facts(task, None)];
        assert!(judge(&t, &mut HashMap::new(), at(6)).is_empty());
        assert_eq!(judge(&t, &mut HashMap::new(), at(7)).len(), 1);
    }

    #[test]
    fn usage_limited_aside_busy_and_unread_marks_are_left_out() {
        let mut limited = item("a", T0);
        limited.continue_at = Some(T0.into());
        let mut aside = item("b", T0);
        aside.aside = true;
        let mut busy = facts(item("c", T0), None);
        busy.busy = true;
        let mut unread = facts(item("d", T0), None);
        unread.pr_known = false;
        let t = [facts(limited, None), facts(aside, None), busy, unread];
        assert!(judge(&t, &mut HashMap::new(), at(10)).is_empty());
    }

    #[test]
    fn ready_pr_is_a_ready_row_and_stays_checking_through_unknown() {
        let mut since = HashMap::new();
        let ready = [facts(item("a", T0), Some(mark(7, "MERGEABLE", "CLEAN", PrChecksState::Clear)))];
        let s = judge(&ready, &mut since, at(3));
        assert_eq!((s[0].row.kind, s[0].row.checking), (StallKind::Ready, false));
        let unknown = [facts(item("a", T0), Some(mark(7, "UNKNOWN", "UNKNOWN", PrChecksState::Clear)))];
        let s = judge(&unknown, &mut since, at(4));
        assert_eq!((s[0].row.kind, s[0].row.checking), (StallKind::Ready, true));
        assert_eq!(s[0].row.key, format!("a:ready:7:{T0}"));
        // Never seen ready: an unknown PR waits it out.
        assert!(judge(&unknown, &mut HashMap::new(), at(4)).is_empty());
    }

    #[test]
    fn ready_counts_from_when_it_turned_ready() {
        let mut since = HashMap::new();
        let blocked = [facts(item("a", T0), Some(mark(7, "MERGEABLE", "BLOCKED", PrChecksState::Clear)))];
        judge(&blocked, &mut since, at(5));
        let ready = [facts(item("a", T0), Some(mark(7, "MERGEABLE", "CLEAN", PrChecksState::Clear)))];
        assert!(judge(&ready, &mut since, at(6)).is_empty());
        let s = judge(&ready, &mut since, at(8));
        assert_eq!(s[0].row.since, at(6));
    }

    #[test]
    fn a_fix_is_the_bots_and_called_at_once_only_on_a_fresh_read() {
        let mut f = facts(item("a", T0), Some(mark(7, "CONFLICTING", "DIRTY", PrChecksState::Clear)));
        assert!(judge(std::slice::from_ref(&f), &mut HashMap::new(), at(1)).is_empty());
        f.pr_fresh = true;
        let s = judge(&[f], &mut HashMap::new(), at(1));
        assert_eq!(s[0].fix.as_ref().unwrap().0, "conflict");
        assert_eq!(s[0].row.key, format!("a:conflict:{T0}"));
    }

    #[test]
    fn a_drafts_failing_checks_wait_on_the_reader() {
        let mut pr = mark(7, "MERGEABLE", "BLOCKED", PrChecksState::Failing);
        pr.is_draft = true;
        let s = judge(&[facts(item("a", T0), Some(pr))], &mut HashMap::new(), at(3));
        assert!(s[0].fix.is_none());
        assert_eq!(s[0].row.kind, StallKind::Waiting);
    }

    /// A merge made on GitHub reaches no merge path in Dray, so the bot hears
    /// of it from the judge seeing the PR go from open to merged, once.
    #[test]
    fn a_pr_seen_open_then_merged_is_told_once() {
        let open = mark(7, "MERGEABLE", "CLEAN", PrChecksState::Clear);
        let mut merged = open.clone();
        merged.state = PrMarkState::Merged;
        let mut seen = HashMap::new();
        // First seen merged, as after a restart: nothing to tell.
        assert!(newly_merged(&mut seen, &HashMap::from([("a", &merged)])).is_empty());
        assert!(newly_merged(&mut seen, &HashMap::from([("b", &open)])).is_empty());
        assert_eq!(newly_merged(&mut seen, &HashMap::from([("b", &merged)])), [("b".to_string(), 7)]);
        assert!(newly_merged(&mut seen, &HashMap::from([("b", &merged)])).is_empty());
    }

    #[test]
    fn running_checks_and_merged_prs_are_left_out() {
        let running = mark(7, "MERGEABLE", "BLOCKED", PrChecksState::Running);
        let mut merged = mark(8, "MERGEABLE", "CLEAN", PrChecksState::Clear);
        merged.state = PrMarkState::Merged;
        let t = [facts(item("a", T0), Some(running)), facts(item("b", T0), Some(merged))];
        assert!(judge(&t, &mut HashMap::new(), at(10)).is_empty());
    }

    #[test]
    fn need_counts_only_once_written_since_the_task_moved() {
        let mut i = item("a", T0);
        i.need = Some(store::TaskNeed { text: "Try it".into(), at: "2025-12-31T23:59:00Z".into() });
        assert_eq!(need_line(&i), None);
        i.need = Some(store::TaskNeed { text: "Try it".into(), at: "2026-01-01T00:01:00Z".into() });
        assert_eq!(need_line(&i).as_deref(), Some("Try it"));
    }

    /// A task that handed its testing to a hidden tester and went idle waits
    /// on the tester, not the reader (the case behind this rule).
    #[test]
    fn a_task_waiting_on_its_own_child_is_not_stalled() {
        let child = |id: &str, parent: &str, modified: &str| {
            let mut i = item(id, modified);
            i.parent_session_id = Some(parent.into());
            facts(i, None)
        };
        let ids = |s: Vec<Stall>| s.into_iter().map(|s| s.row.item.session_id).collect::<Vec<_>>();
        let iso = |min: i64| chrono::DateTime::from_timestamp_millis(at(min)).unwrap().to_rfc3339();
        let task = || facts(item("task", T0), None);

        let mut tester = child("tester", "task", T0);
        tester.busy = true;
        assert!(judge(&[task(), tester.clone()], &mut HashMap::new(), at(30)).is_empty());
        tester.busy = false;
        tester.background = true;
        assert!(judge(&[task(), tester], &mut HashMap::new(), at(30)).is_empty());

        // Two levels down: the task waits on its child's child.
        let mut deep = child("tester", "sub", T0);
        deep.busy = true;
        assert!(judge(&[task(), child("sub", "task", T0), deep], &mut HashMap::new(), at(30)).is_empty());

        // Finished after the task last moved: its report is on its way up.
        let done = child("tester", "task", &iso(20));
        assert!(judge(&[task(), done.clone()], &mut HashMap::new(), at(21)).is_empty());
        // One that never lands holds the task one stall wait at most.
        assert_eq!(ids(judge(&[task(), done.clone()], &mut HashMap::new(), at(22))), ["task"]);
        // Landed: the task moved since and is judged as any idle task. The
        // tester, idle past its report, waits on the task and is never stalled.
        let moved = facts(item("task", &iso(21)), None);
        assert_eq!(ids(judge(&[moved, done], &mut HashMap::new(), at(23))), ["task"]);
    }

    /// A sub-task waits on its task, so it draws no card row and nudges
    /// nobody, ready PR or not; a fix to a PR of its own still goes to the bot.
    #[test]
    fn a_sub_task_idle_past_its_report_waits_on_its_task() {
        let sub = |id: &str, pr: Option<PrMark>| {
            let mut i = item(id, T0);
            i.parent_session_id = Some("task".into());
            facts(i, pr)
        };
        let t = [
            facts(item("task", "2026-01-01T00:01:00Z"), None),
            sub("idle", None),
            sub("conflict", Some(mark(8, "CONFLICTING", "DIRTY", PrChecksState::Clear))),
            sub("ready", Some(mark(9, "MERGEABLE", "CLEAN", PrChecksState::Clear))),
        ];
        let stalls = judge(&t, &mut HashMap::new(), at(10));
        let ids: Vec<&str> = stalls.iter().map(|s| s.row.item.session_id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"task") && ids.contains(&"conflict"));
        assert!(stalls.iter().all(|s| s.row.item.session_id == "task" || !on_card(s)));
    }

    /// A sub-task on its task's branch shares the task's PR: the task's row
    /// alone, and no fix nudge twice over.
    #[test]
    fn a_sub_task_on_its_tasks_branch_shares_its_pr() {
        let conflict = mark(8, "CONFLICTING", "DIRTY", PrChecksState::Clear);
        let mut sub = item("tester", T0);
        sub.parent_session_id = Some("task".into());
        let t = [facts(item("task", T0), Some(conflict.clone())), facts(sub, Some(conflict))];
        let stalls = judge(&t, &mut HashMap::new(), at(10));
        let ids: Vec<&str> = stalls.iter().map(|s| s.row.item.session_id.as_str()).collect();
        assert_eq!(ids, ["task"]);
    }

    #[test]
    fn a_waiting_row_reaches_the_card_only_with_a_line() {
        let mut asked = item("a", T0);
        asked.need = Some(store::TaskNeed { text: "Pick one".into(), at: "2026-01-01T00:01:00Z".into() });
        let ready = mark(7, "MERGEABLE", "CLEAN", PrChecksState::Clear);
        let t = [
            facts(asked, None),
            facts(item("b", T0), None),
            facts(item("r", T0), Some(ready)),
            facts(item("c", T0), Some(mark(8, "CONFLICTING", "DIRTY", PrChecksState::Clear))),
        ];
        let stalls = judge(&t, &mut HashMap::new(), at(10));
        assert_eq!(stalls.len(), 4);
        let shown: Vec<&str> = stalls.iter().filter(|s| on_card(s)).map(|s| s.row.item.session_id.as_str()).collect();
        assert_eq!(shown.len(), 2);
        assert!(shown.contains(&"a") && shown.contains(&"r"));
    }

    #[test]
    fn crew_walks_through_a_settled_parent_by_adoption() {
        let mut task = item("task", T0);
        task.archived = true;
        let mut sub = item("sub", T0);
        sub.parent_session_id = Some("task".into());
        sub.adopted_by = Some("chat".into());
        let other = item("other", T0);
        let items = [task, sub, other];
        let ids: Vec<&str> = crew(&items, &["chat"]).iter().map(|i| i.session_id.as_str()).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"sub") && ids.contains(&"other"));
    }

    #[test]
    fn nudge_marks_match_however_the_nudge_is_sent() {
        let i = item("a", T0);
        assert_eq!(nudge_mark(&i, None, Some(7)), format!("a:{T0}:ready:7"));
        assert_eq!(nudge_mark(&i, None, None), format!("a:{T0}:waiting"));
        assert_ne!(nudge_mark(&i, Some("x"), None), nudge_mark(&i, Some("y"), None));
    }

    #[test]
    fn a_merged_pr_is_matched_by_repo_and_number_on_either_forge() {
        let at = |url: &str, number| PrMark { url: url.into(), ..mark(number, "MERGEABLE", "CLEAN", PrChecksState::Clear) };
        let key = "gitlab:gitlab.example.com/acme/platform/app";
        let slug = crate::github::key_slug(key).unwrap();
        let mr = at("https://gitlab.example.com/acme/platform/app/-/merge_requests/7", 7);
        assert!(names_pr(&mr, &slug, 7));
        assert!(!names_pr(&mr, &slug, 8));
        assert!(!names_pr(&at("https://gitlab.example.com/acme/other/-/merge_requests/7", 7), &slug, 7));
        assert!(!names_pr(&at("https://github.com/acme/app/pull/7", 7), &slug, 7));
        let gh = crate::github::key_slug("github:acme/app").unwrap();
        assert!(names_pr(&at("https://github.com/acme/app/pull/7", 7), &gh, 7));
        assert!(!names_pr(&mr, &gh, 7));
    }
}
