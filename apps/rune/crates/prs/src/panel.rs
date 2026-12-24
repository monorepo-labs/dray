//! One branch's pull requests, and what can be done to them. `usePullRequest.ts`.
//!
//! Handed the time and the answers, as [`crate::marks::Marks`] is. Each place
//! that shows a branch is a view by name, and views on one branch share its answer.

use std::collections::{BTreeMap, HashMap};

use crate::every::Every;
use crate::paths::in_repo;
use crate::pr::is_settling;
use crate::types::*;

/// While something is visibly moving.
const SETTLING_POLL: i64 = 15_000;
/// While one is merely open: a check not registered yet looks like no CI at all,
/// so the faster rate alone never started for a pull request just opened.
const OPEN_POLL: i64 = 60_000;
/// How long an answer counts as fresh, so flipping between tabs reads nothing.
const FRESH: i64 = 30_000;

type Key = (String, String);

/// A write to one pull request. Deleting a branch names none: the server reads
/// it off the pull request, and refuses a fork's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrAction {
    Merge(MergeMethod),
    Reopen,
    Ready,
    DeleteBranch,
}

impl PrAction {
    pub(crate) fn command(self) -> &'static str {
        match self {
            PrAction::Merge(_) => "merge_pr",
            PrAction::Reopen => "reopen_pr",
            PrAction::Ready => "mark_pr_ready",
            PrAction::DeleteBranch => "delete_branch",
        }
    }

    fn same_button(self, other: PrAction) -> bool {
        self.command() == other.command()
    }

    /// What its button says while it runs.
    pub fn busy_label(self) -> &'static str {
        match self {
            PrAction::Merge(_) => "Merging…",
            PrAction::Reopen => "Reopening…",
            PrAction::Ready => "Marking ready…",
            PrAction::DeleteBranch => "Deleting…",
        }
    }
}

/// The write in flight. It holds every button back, and only its own says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrActing {
    pub number: u64,
    pub action: PrAction,
}

impl PrActing {
    /// Whether this is `number`'s button for `action`, whichever way it merges.
    pub fn is(&self, number: u64, action: PrAction) -> bool {
        self.number == number && self.action.same_button(action)
    }
}

/// What a view draws.
#[derive(Clone, Copy, Debug, Default)]
pub struct PanelRead<'a> {
    /// Every one from the branch, open ones first.
    pub prs: &'a [PullRequest],
    /// Why we could not ask. No error and no `prs` means there are none.
    pub error: Option<&'a PrUnavailable>,
    pub loading: bool,
    pub acting: Option<PrActing>,
}

#[derive(Default)]
struct Branch {
    prs: Option<Vec<PullRequest>>,
    fetched_at: Option<i64>,
    /// Only the newest read may write: they overlap on purpose, and an older
    /// answer landing last would undo the newer.
    latest: u64,
    /// The newest read sent. Behind `latest` once a change passed it over.
    issued: u64,
    reading: u32,
}

#[derive(Default)]
struct View {
    key: Option<Key>,
    active: bool,
    prs: Vec<PullRequest>,
    error: Option<PrUnavailable>,
    loading: bool,
    acting: Option<PrActing>,
    /// Apart from `error`, which every read that works clears.
    failed: Option<FailedWrite>,
    poll: Every,
}

/// A write on its way. It carries what it is for, since its view may have been
/// to another branch and back, or be on the next write, by the time it answers.
pub struct Writing {
    pub key: Key,
    action: PrAction,
    /// As it stood when the write went.
    pr: Option<PullRequest>,
}

/// A write that failed, and the pull request as it stood when it went.
struct FailedWrite {
    error: PrUnavailable,
    action: PrAction,
    pr: PullRequest,
}

impl FailedWrite {
    /// Whether it is still worth showing beside `prs`. A read that worked says
    /// nothing about the write, so the error outlives it, until the pull
    /// request has moved some other way or left the list.
    fn stands(&self, prs: &[PullRequest]) -> bool {
        let now = prs.iter().find(|p| p.url == self.pr.url && p.state == self.pr.state);
        now.is_some_and(|now| match self.action {
            PrAction::Ready => now.is_draft,
            PrAction::DeleteBranch => now.head_ref_exists,
            PrAction::Merge(_) | PrAction::Reopen => true,
        })
    }
}

/// A `prs_for_branch` call to make. Its answer goes to [`Panels::land`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub seq: u64,
    pub cwd: String,
    pub branch: String,
}

/// A branch some read answered for, for the marks to compare with.
pub(crate) struct Read {
    pub cwd: String,
    pub branch: String,
    pub prs: Vec<PullRequest>,
}

pub(crate) struct Panels {
    branches: HashMap<Key, Branch>,
    views: BTreeMap<&'static str, View>,
    focused: bool,
    asks: Vec<Ask>,
    reads: Vec<Read>,
}

impl Default for Panels {
    fn default() -> Self {
        Panels {
            branches: HashMap::new(),
            views: BTreeMap::new(),
            focused: true,
            asks: Vec::new(),
            reads: Vec::new(),
        }
    }
}

impl Panels {
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    pub fn take_reads(&mut self) -> Vec<Read> {
        std::mem::take(&mut self.reads)
    }

    pub fn read(&self, view: &str) -> PanelRead<'_> {
        self.views.get(view).map_or(PanelRead::default(), |v| PanelRead {
            prs: &v.prs,
            error: v
                .failed
                .as_ref()
                .filter(|failed| failed.stands(&v.prs))
                .map_or(v.error.as_ref(), |failed| Some(&failed.error)),
            loading: v.loading,
            acting: v.acting,
        })
    }

    /// Points a view at a branch. It is read once whatever `active` is, since the
    /// tab row needs the answer before its tab is opened; only an active one polls.
    pub fn show(&mut self, view: &'static str, cwd: &str, branch: Option<&str>, active: bool, now: i64) {
        let key = branch
            .filter(|b| !b.is_empty())
            .map(|b| (cwd.to_string(), b.to_string()));
        let v = self.views.entry(view).or_default();
        let moved = v.key != key;
        let woke = active && !v.active;
        v.active = active;
        if moved {
            let held = key.as_ref().and_then(|k| self.branches.get(k)?.prs.clone());
            v.prs = held.unwrap_or_default();
            // A write still out belongs to the branch being left.
            (v.key, v.error, v.loading, v.acting) = (key, None, false, None);
            v.failed = None;
        }
        if moved || (woke && self.focused) {
            self.load(view, false, now);
        }
        self.retime(now);
    }

    /// The window came to the front, or left it.
    pub fn focus(&mut self, on: bool, now: i64) {
        if self.focused == on {
            return;
        }
        self.focused = on;
        if on {
            for view in self.views_where(|v| v.active) {
                self.load(view, false, now);
            }
        }
        self.retime(now);
    }

    /// The reader's own Refresh, which also puts a failed write's error away.
    pub fn refresh(&mut self, view: &'static str, now: i64) {
        if let Some(v) = self.views.get_mut(view) {
            v.failed = None;
        }
        self.reread(view, now);
    }

    /// The app's own, on a turn's end or a push. Nobody asked for it, so a
    /// failed write's error stays.
    pub fn reread(&mut self, view: &'static str, now: i64) {
        self.load(view, true, now);
        self.retime(now);
    }

    /// The marks saw a branch's pull request change. Every checkout of it stops
    /// being fresh, keeping its rows, and those on screen are read at once.
    pub fn branch_changed(&mut self, repo: &str, branch: &str, now: i64) {
        for ((cwd, name), held) in &mut self.branches {
            if name != branch || !in_repo(cwd, repo) {
                continue;
            }
            held.fetched_at = None;
            // One already out was asked before the change, so it is passed over too.
            if held.reading > 0 {
                held.latest += 1;
            }
        }
        let on_it = |v: &View| v.key.as_ref().is_some_and(|(cwd, b)| b == branch && in_repo(cwd, repo));
        for view in self.views_where(on_it) {
            self.load(view, true, now);
        }
        self.retime(now);
    }

    /// Starts a write, or answers `None` while another is out.
    pub fn act(&mut self, view: &str, number: u64, action: PrAction) -> Option<Writing> {
        let v = self.views.get_mut(view)?;
        if v.acting.is_some() {
            return None;
        }
        let key = v.key.clone()?;
        let pr = v.prs.iter().find(|p| p.number == number).cloned();
        (v.acting, v.failed) = (Some(PrActing { number, action }), None);
        Some(Writing { key, action, pr })
    }

    /// A write's answer. The rows are read back, not guessed.
    pub fn acted(&mut self, view: &'static str, write: Writing, error: Option<PrUnavailable>, now: i64) {
        let Writing { key, action, pr } = write;
        let Some(v) = self.views.get_mut(view).filter(|v| v.key.as_ref() == Some(&key)) else {
            return;
        };
        v.acting = None;
        match error {
            None => v.error = None,
            Some(error) => {
                v.failed = pr.map(|pr| FailedWrite { error, action, pr });
            }
        }
        self.load(view, true, now);
        self.retime(now);
    }

    fn load(&mut self, view: &'static str, force: bool, now: i64) {
        let Some(key) = self.views.get(view).and_then(|v| v.key.clone()) else {
            return;
        };
        let held = self.branches.entry(key.clone()).or_default();
        let fresh = held.fetched_at.is_some_and(|at| now - at < FRESH);
        if let Some(prs) = held.prs.as_ref().filter(|_| fresh && !force) {
            let v = self.views.get_mut(view).expect("read above");
            v.prs.clone_from(prs);
            (v.error, v.loading) = (None, false);
            return;
        }
        // One out that may still write answers for this too.
        if !force && held.reading > 0 && held.issued == held.latest {
            return;
        }
        held.reading += 1;
        held.latest += 1;
        held.issued = held.latest;
        self.asks.push(Ask {
            seq: held.latest,
            cwd: key.0,
            branch: key.1,
        });
        self.views.get_mut(view).expect("read above").loading = true;
    }

    /// One read's answer.
    pub fn land(&mut self, ask: &Ask, answer: Result<Vec<PullRequest>, PrUnavailable>, now: i64) {
        let key = (ask.cwd.clone(), ask.branch.clone());
        let held = self.branches.entry(key.clone()).or_default();
        held.reading = held.reading.saturating_sub(1);
        if held.latest != ask.seq {
            return;
        }
        match answer {
            Ok(prs) => {
                (held.prs, held.fetched_at) = (Some(prs.clone()), Some(now));
                self.on_branch(&key, |v| {
                    v.prs.clone_from(&prs);
                    (v.error, v.loading) = (None, false);
                });
                let (cwd, branch) = key;
                self.reads.push(Read { cwd, branch, prs });
            }
            // The rows stay: a refresh that failed is not the pull request going away.
            Err(error) => self.on_branch(&key, |v| (v.error, v.loading) = (Some(error.clone()), false)),
        }
        self.retime(now);
    }

    /// The next time [`Panels::tick`] has something to do.
    pub fn due(&self) -> Option<i64> {
        self.views.values().filter_map(|v| v.poll.due()).min()
    }

    pub fn tick(&mut self, now: i64) {
        let fired: Vec<_> = self
            .views
            .iter_mut()
            .filter_map(|(id, v)| v.poll.fired(now).then_some(*id))
            .collect();
        for view in fired {
            self.load(view, true, now);
        }
        self.retime(now);
    }

    fn retime(&mut self, now: i64) {
        for v in self.views.values_mut() {
            let polls = v.active && self.focused && v.prs.iter().any(|pr| pr.state == "OPEN");
            let key = v.key.as_ref().filter(|_| polls);
            let gap = match v.prs.iter().any(is_settling) {
                true => SETTLING_POLL,
                false => OPEN_POLL,
            };
            v.poll
                .set(key.map_or(String::new(), |(cwd, b)| format!("{cwd}\n{b}")), gap, now);
        }
    }

    fn on_branch(&mut self, key: &Key, change: impl Fn(&mut View)) {
        self.views
            .values_mut()
            .filter(|v| v.key.as_ref() == Some(key))
            .for_each(change);
    }

    fn views_where(&self, wanted: impl Fn(&View) -> bool) -> Vec<&'static str> {
        self.views
            .iter()
            .filter(|(_, v)| wanted(v))
            .map(|(id, _)| *id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(state: &str, checks: &[CheckState]) -> PullRequest {
        let check = |state: &CheckState| PrCheck {
            name: "ci".into(),
            state: *state,
            url: None,
            workflow: None,
            avatar: None,
        };
        PullRequest {
            number: 7,
            title: "t".into(),
            url: "https://github.com/acme/app/pull/7".into(),
            state: state.into(),
            is_draft: false,
            author: "ada".into(),
            base_ref_name: "main".into(),
            head_ref_name: "feature".into(),
            head_ref_exists: true,
            is_cross_repository: false,
            mergeable: "MERGEABLE".into(),
            merge_state_status: "CLEAN".into(),
            review_decision: None,
            checks: checks.iter().map(check).collect(),
            comments: Vec::new(),
            additions: 0,
            deletions: 0,
            changed_files: 0,
            updated_at: String::new(),
            squash_on_merge: None,
        }
    }

    const CWD: &str = "/a/app";

    fn one(p: &mut Panels) -> Ask {
        let mut asks = p.take_asks();
        assert_eq!(asks.len(), 1, "{asks:?}");
        asks.remove(0)
    }

    /// A view on `feature`, read once at 0.
    fn open(active: bool, checks: &[CheckState]) -> Panels {
        let mut p = Panels::default();
        p.show("session", CWD, Some("feature"), active, 0);
        let ask = one(&mut p);
        p.land(&ask, Ok(vec![pr("OPEN", checks)]), 0);
        p.take_reads();
        p
    }

    #[test]
    fn a_branch_is_read_once_and_flipping_back_paints_what_was_held() {
        let mut p = open(false, &[]);
        assert_eq!(p.read("session").prs.len(), 1);
        p.show("session", CWD, Some("other"), false, 1);
        assert!(p.read("session").prs.is_empty() && p.read("session").loading);
        one(&mut p);
        p.show("session", CWD, Some("feature"), false, 2);
        assert_eq!(p.read("session").prs.len(), 1);
        assert!(p.take_asks().is_empty(), "still fresh");
        p.show("session", CWD, Some("other"), false, 3);
        p.show("session", CWD, Some("feature"), false, FRESH);
        assert_eq!(one(&mut p).branch, "feature");
    }

    #[test]
    fn no_branch_asks_nothing() {
        let mut p = Panels::default();
        p.show("session", CWD, None, true, 0);
        p.refresh("session", 0);
        assert!(p.take_asks().is_empty() && p.due().is_none());
    }

    #[test]
    fn polls_faster_while_something_settles_and_only_while_looked_at() {
        assert_eq!(open(true, &[CheckState::Pending]).due(), Some(SETTLING_POLL));
        assert_eq!(open(true, &[]).due(), Some(OPEN_POLL));
        assert_eq!(open(false, &[]).due(), None);

        let mut p = open(true, &[]);
        p.focus(false, 10);
        assert_eq!(p.due(), None);
        p.focus(true, 20);
        assert!(p.take_asks().is_empty(), "fresh on return");
        p.tick(20 + OPEN_POLL);
        let ask = one(&mut p);
        p.land(&ask, Ok(vec![pr("MERGED", &[])]), 20 + OPEN_POLL);
        assert_eq!(p.due(), None, "a merged one is never polled");
        p.focus(false, 100_000);
        p.focus(true, 200_000);
        one(&mut p);
    }

    #[test]
    fn only_the_newest_answer_is_kept() {
        let mut p = open(true, &[]);
        p.refresh("session", 1);
        p.refresh("session", 2);
        let asks = p.take_asks();
        p.land(&asks[1], Ok(vec![pr("MERGED", &[])]), 3);
        p.land(&asks[0], Ok(vec![pr("OPEN", &[])]), 4);
        assert_eq!(p.read("session").prs[0].state, "MERGED");
        assert!(!p.read("session").loading);
    }

    #[test]
    fn a_change_seen_by_the_marks_passes_over_a_read_already_out() {
        let mut p = open(false, &[]);
        p.show("session", "/a/app/.claude/worktrees/x", Some("feature"), false, 1);
        let before = one(&mut p);
        p.branch_changed(CWD, "feature", 2);
        let after = one(&mut p);
        p.land(&before, Ok(vec![pr("OPEN", &[])]), 3);
        assert!(p.read("session").prs.is_empty(), "asked before the change");
        p.land(&after, Ok(vec![pr("MERGED", &[])]), 4);
        assert_eq!(p.read("session").prs[0].state, "MERGED");
        p.branch_changed(CWD, "other", 5);
        p.branch_changed("/a/app-two", "feature", 5);
        assert!(p.take_asks().is_empty());
        // The root's copy only lost its stamp, so it is read on the next look.
        p.show("session", CWD, Some("feature"), false, 6);
        assert_eq!(p.read("session").prs.len(), 1);
        one(&mut p);
    }

    #[test]
    fn a_failed_refresh_keeps_the_rows_and_a_good_one_clears_the_error() {
        let mut p = open(true, &[]);
        p.refresh("session", 1);
        let ask = one(&mut p);
        p.land(&ask, Err(PrUnavailable::NoCli), 2);
        let read = p.read("session");
        assert_eq!((read.prs.len(), read.error), (1, Some(&PrUnavailable::NoCli)));
        p.refresh("session", 3);
        let ask = one(&mut p);
        p.land(&ask, Ok(Vec::new()), 4);
        assert!(p.read("session").error.is_none() && p.read("session").prs.is_empty());
        assert_eq!(p.take_reads().len(), 1);
    }

    #[test]
    fn one_write_at_a_time_and_only_its_own_button_says_so() {
        let mut p = open(true, &[]);
        let merge = PrAction::Merge(MergeMethod::Squash);
        let key = p.act("session", 7, merge).unwrap();
        assert!(p.act("session", 7, PrAction::Reopen).is_none());
        let acting = p.read("session").acting.unwrap();
        assert!(acting.is(7, PrAction::Merge(MergeMethod::Rebase)));
        assert!(!acting.is(8, merge) && !acting.is(7, PrAction::Ready));

        p.acted("session", key, Some(PrUnavailable::Other("no".into())), 1);
        let read = p.read("session");
        assert!(read.acting.is_none() && read.error.is_some() && read.loading);
        let ask = one(&mut p);
        p.land(&ask, Ok(vec![pr("OPEN", &[])]), 2);
        assert!(
            p.read("session").error.is_some(),
            "a read that worked says nothing about it"
        );
        p.reread("session", 3);
        assert!(p.read("session").error.is_some(), "nor does one nobody asked for");
        p.refresh("session", 4);
        assert!(p.read("session").error.is_none());
    }

    #[test]
    fn a_failed_write_is_said_until_what_was_asked_has_happened_some_other_way() {
        let merge = PrAction::Merge(MergeMethod::Squash);
        let failed = |action, pr: &PullRequest| FailedWrite {
            error: PrUnavailable::NoCli,
            action,
            pr: pr.clone(),
        };
        let open = pr("OPEN", &[]);
        let draft = PullRequest {
            is_draft: true,
            ..open.clone()
        };
        let headless = PullRequest {
            head_ref_exists: false,
            ..open.clone()
        };
        let one = std::slice::from_ref;
        assert!(failed(merge, &open).stands(one(&open)));
        assert!(failed(PrAction::DeleteBranch, &open).stands(one(&open)));
        assert!(failed(PrAction::Ready, &draft).stands(one(&draft)));
        assert!(!failed(merge, &open).stands(&[pr("MERGED", &[])]));
        assert!(!failed(PrAction::Ready, &draft).stands(one(&open)));
        assert!(!failed(PrAction::DeleteBranch, &open).stands(&[headless]));
        assert!(!failed(merge, &open).stands(&[]));
    }

    #[test]
    fn a_write_that_lands_after_a_switch_touches_nothing_on_screen() {
        let mut p = open(true, &[]);
        let key = p.act("session", 7, PrAction::Ready).unwrap();
        p.show("session", CWD, Some("other"), true, 1);
        assert!(p.read("session").acting.is_none());
        one(&mut p);
        p.acted("session", key, Some(PrUnavailable::NoCli), 2);
        assert!(p.read("session").error.is_none() && p.take_asks().is_empty());
    }

    #[test]
    fn a_write_refused_after_going_away_and_back_is_said_as_its_own() {
        let mut p = open(true, &[]);
        let merge = p.act("session", 7, PrAction::Merge(MergeMethod::Squash)).unwrap();
        p.show("session", CWD, Some("other"), true, 1);
        p.show("session", CWD, Some("feature"), true, 1);
        p.act("session", 7, PrAction::DeleteBranch).unwrap();
        p.acted("session", merge, Some(PrUnavailable::NoCli), 2);
        let failed = p.views["session"].failed.as_ref().unwrap();
        assert!(matches!(failed.action, PrAction::Merge(_)));
        assert_eq!(p.read("session").error, Some(&PrUnavailable::NoCli));
    }
}
