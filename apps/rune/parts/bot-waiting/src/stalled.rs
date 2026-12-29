//! Which of a bot's tasks wait on the reader, and which on their bot
//! (`lib/stalled.ts`). A server judges its own by the same rules (`stalls.rs`);
//! this is for one too old to, and for a task on a machine that is.

use std::collections::{HashMap, HashSet};

use ui_base::dray_core::stalls::STALL_MS;
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::store::crew::CrewRow;
use ui_base::store::time::millis;
use ui_prs::{PrMark, PrStatus, pr_status};

/// Dismissed stalls, by key. A key names one stall, so the list only grows by
/// what the reader dismisses.
pub const DISMISSED: &str = "ade.dismissedStalls";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Its pull request can land, and the reader merges it from the card.
    Ready,
    /// Something it can mend itself is in the way, which its bot hears of at once.
    Fix,
    /// Idle on the reader.
    Waiting,
}

/// A task as the card draws it, kept past the list it was read from.
#[derive(Clone, Debug)]
pub struct Task {
    pub item: SessionIndexItem,
    pub busy: bool,
    pub asking: bool,
    pub unread: bool,
}

impl Task {
    pub fn of(row: &CrewRow) -> Task {
        Task {
            item: row.item.clone(),
            busy: row.busy,
            asking: row.asking,
            unread: row.unread,
        }
    }

    /// One this app does not hold, of which only the item is known.
    pub fn far(item: SessionIndexItem) -> Task {
        Task {
            item,
            busy: false,
            asking: false,
            unread: false,
        }
    }
}

/// What the bot's server said of a stall it judged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Judged {
    pub need: Option<String>,
}

/// The bot's server, which merges by repo for a task this app cannot reach.
#[derive(Clone, Debug, PartialEq)]
pub struct Via {
    pub server: String,
    pub repo: String,
}

/// A task of a bot's that has stalled.
#[derive(Clone, Debug)]
pub struct Stall {
    pub task: Task,
    pub pr: Option<PrMark>,
    pub kind: Kind,
    /// What is in a [`Kind::Fix`]'s way, as its bot is told it, and the word
    /// `ade.fixAsks` files it under.
    pub problem: Option<(String, &'static str)>,
    /// A ready one GitHub is working out again, as it does for every open pull
    /// request after a merge: kept so the card holds still, and not mergeable.
    pub checking: bool,
    pub since: i64,
    /// Names this one stall, so it is acted on once and comes back only after
    /// the task moves.
    pub key: String,
    pub judged: Option<Judged>,
    /// Why there is nothing to open, where the server said so.
    pub offline: Option<String>,
    pub via: Option<Via>,
}

impl Stall {
    pub fn id(&self) -> &str {
        &self.task.item.session_id
    }
}

/// What a task can mend itself, by where its pull request stands.
fn fixable(status: PrStatus, number: u64) -> Option<(String, &'static str)> {
    Some(match status {
        PrStatus::Conflict => (format!("PR #{number} has merge conflicts."), "conflict"),
        PrStatus::ChecksFailing => (format!("PR #{number} has failing checks."), "checksFailing"),
        PrStatus::Behind => (format!("PR #{number} is behind its base branch."), "behind"),
        PrStatus::ChangesRequested => (
            format!("A review on PR #{number} asked for changes."),
            "changesRequested",
        ),
        _ => return None,
    })
}

/// A pull request's status as a stall reads it. A draft waits on the reader's
/// look, so its red check is stale by design and reads as the draft: called a
/// fix, each poke of the bot's moved the task and nudged it again.
fn stall_status(pr: &PrMark) -> PrStatus {
    match pr_status(pr) {
        PrStatus::ChecksFailing if pr.is_draft => PrStatus::Draft,
        status => status,
    }
}

/// Whether it still has work of its own going: a turn, a background job, a
/// card, or a usage limit's `continue` due.
fn working(row: &CrewRow) -> bool {
    row.busy || row.background || row.asking || row.item.continue_at.as_ref().is_some_and(|at| !at.is_empty())
}

/// The tasks waiting on a child they started rather than on anyone, and every
/// task above those: one under a child still working, or one whose child
/// finished after it last moved, so that report is on its way up. A report that
/// never lands holds its parent for one [`STALL_MS`] at most.
pub fn waiting_on_children<'a>(rows: &[CrewRow<'a>], now: i64) -> HashSet<&'a str> {
    let by_id: HashMap<&str, &'a SessionIndexItem> =
        rows.iter().map(|r| (r.item.session_id.as_str(), r.item)).collect();
    let above = |item: &'a SessionIndexItem| by_id.get(item.parent_session_id.as_deref()?).copied();
    let mut held = HashSet::new();
    for row in rows {
        let Some(parent) = above(row.item) else { continue };
        let child = millis(&row.item.modified);
        let reporting = child > millis(&parent.modified) && now - child < STALL_MS;
        if !working(row) && !reporting {
            continue;
        }
        let mut up = Some(parent);
        while let Some(item) = up.filter(|i| held.insert(i.session_id.as_str())) {
            up = above(item);
        }
    }
    held
}

/// The bot's tasks that have stalled, oldest first.
///
/// `ready_since` is the caller's to keep and is updated here: when each task's
/// pull request was seen turning ready, 0 where it was ready when first seen,
/// -1 while it is not. By task and number, since a branch can carry a second
/// pull request that was never ready. One found ready counts from the task's
/// last activity: another [`STALL_MS`] of watching would hide one that has sat
/// for a day.
///
/// `mark_fresh` says whether a task's pull request was read after the task last
/// moved. Only then is a fix called at once: an older read would nudge the bot
/// about checks the task had just fixed.
pub fn stalled_tasks<'p>(
    rows: &[CrewRow],
    pr_of: impl Fn(&CrewRow) -> Option<&'p PrMark>,
    ready_since: &mut HashMap<String, i64>,
    now: i64,
    mark_fresh: impl Fn(&CrewRow) -> bool,
) -> Vec<Stall> {
    let mut stalls = Vec::new();
    let on_child = waiting_on_children(rows, now);
    // A task's subtask waits on that task, which holds its report: never on the
    // reader, and its bot hears of nothing but a fix to a pull request of its own.
    let ids: HashSet<&str> = rows.iter().map(|r| r.item.session_id.as_str()).collect();
    let sub_task = |row: &CrewRow| row.item.parent_session_id.as_deref().is_some_and(|p| ids.contains(p));
    for row in rows {
        let item = row.item;
        let id = item.session_id.as_str();
        let pr = pr_of(row);
        let status = pr.map(stall_status);
        // Ready by the word the Tasks tab says, so failing checks on a clean
        // merge state never read as mergeable. `None` while GitHub works it out.
        let ready = status.map(|s| (s != PrStatus::Unknown).then_some(s == PrStatus::Ready));
        let pr_key = pr.map(|pr| format!("{id}:{}", pr.number)).unwrap_or_default();
        match ready {
            Some(Some(false)) => drop(ready_since.insert(pr_key.clone(), -1)),
            Some(Some(true)) => {
                let since = ready_since.entry(pr_key.clone()).or_insert(0);
                if *since == -1 {
                    *since = now;
                }
            }
            _ => {}
        }
        if working(row) || item.aside || on_child.contains(id) {
            continue;
        }
        // A merge elsewhere drops every open one there to unknown for a poll. One
        // last seen ready keeps its row, under the same key, so the card neither
        // empties nor raises a notice again.
        let was = ready_since.get(&pr_key).copied();
        let unknown = ready == Some(None);
        let checking = unknown && was.is_some_and(|was| was >= 0);
        if (unknown && !checking) || matches!(status, Some(PrStatus::ChecksRunning | PrStatus::Merged)) {
            continue;
        }

        let touched = match millis(&item.modified) {
            0 => now,
            at => at,
        };
        let stall = |kind, since, word: &str| Stall {
            task: Task::of(row),
            pr: pr.cloned(),
            kind,
            problem: None,
            checking: false,
            since,
            key: format!("{id}:{word}:{}", item.modified),
            judged: None,
            offline: None,
            via: None,
        };
        if let Some(pr) = pr.filter(|_| checking || ready == Some(Some(true))) {
            let since = was.unwrap_or(0).max(touched);
            if !sub_task(row) && now - since >= STALL_MS {
                stalls.push(Stall {
                    checking,
                    ..stall(Kind::Ready, since, &format!("ready:{}", pr.number))
                });
            }
            continue;
        }
        let idle = now - touched >= STALL_MS;
        if let Some((problem, word)) = pr.zip(status).and_then(|(pr, status)| fixable(status, pr.number)) {
            if idle || mark_fresh(row) {
                stalls.push(Stall {
                    problem: Some((problem, word)),
                    ..stall(Kind::Fix, touched, word)
                });
            }
        } else if idle && !sub_task(row) {
            stalls.push(stall(Kind::Waiting, touched, "waiting"));
        }
    }
    stalls.sort_by_key(|s| s.since);
    stalls
}

/// Whether a stall belongs in the bot's card: a pull request ready to merge, or
/// a task idle on the reader once its line says what for. A waiting one with no
/// line was one nobody could act on, so until one is written it is the bot's
/// alone, as a fix is.
pub fn on_card(stall: &Stall) -> bool {
    match stall.kind {
        Kind::Ready => true,
        Kind::Fix => false,
        Kind::Waiting => written_need(stall).is_some(),
    }
}

/// The rows the bot's card draws: what is on it and not dismissed. The card and
/// its notice both count from here, or the notice names rows nobody sees.
pub fn card_rows<'s>(stalls: &'s [Stall], dismissed: &[&str]) -> Vec<&'s Stall> {
    let shown = |s: &&Stall| on_card(s) && !dismissed.contains(&s.key.as_str());
    stalls.iter().filter(shown).collect()
}

/// What a row needs from the reader, as its bot wrote it since the task last
/// moved. Nothing while the bot is still on it, and for most ready pull
/// requests nothing at all.
pub fn need_line(stall: &Stall) -> Option<&str> {
    written_need(stall).filter(|_| stall.kind != Kind::Fix)
}

fn written_need(stall: &Stall) -> Option<&str> {
    let need = match &stall.judged {
        Some(judged) => judged.need.as_deref(),
        None => {
            let item = &stall.task.item;
            let since = |at: &str| millis(at) >= millis(&item.modified);
            item.need.as_ref().filter(|n| since(&n.at)).map(|n| n.text.as_str())
        }
    };
    need.filter(|text| !text.is_empty())
}

/// "45m", "2h", "3d": the time since `at`, as an inbox row says it.
pub fn compact_age(at: &str, now: i64) -> String {
    let at = match millis(at) {
        0 => now,
        at => at,
    };
    let minutes = (now - at).div_euclid(60_000).max(1);
    match minutes {
        ..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// How many of `stalls` are not in `seen` yet, which takes them in.
pub fn fresh_stalls(seen: &mut HashSet<String>, stalls: &[&Stall]) -> usize {
    stalls.iter().filter(|s| seen.insert(s.key.clone())).count()
}

#[cfg(test)]
#[path = "stalled_tests.rs"]
mod tests;
