//! Commits, their lists and the Diff view's own tabs (`lib/commit.ts`).

use std::rc::Rc;

use crate::data::Commit;

/// Git's empty tree, which every repository has: a root commit's other side.
pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// What a commit's own diff is taken against.
pub fn commit_base(commit: &Commit) -> &str {
    commit.parent.as_deref().unwrap_or(EMPTY_TREE)
}

/// Folds a fresh first page into the list on screen. An unchanged tip keeps the
/// pages the reader has loaded; a moved one starts again.
pub fn reconcile_log(prev: &Rc<Vec<Commit>>, first: Vec<Commit>) -> Rc<Vec<Commit>> {
    match (prev.first(), first.first()) {
        (Some(held), Some(tip)) if held.sha == tip.sha => prev.clone(),
        _ => Rc::new(first),
    }
}

/// The Diff view's tabs, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SubTab {
    #[default]
    Uncommitted,
    Branch,
    History,
}

impl SubTab {
    pub const ALL: [SubTab; 3] = [SubTab::Uncommitted, SubTab::Branch, SubTab::History];

    pub fn label(self) -> &'static str {
        match self {
            SubTab::Uncommitted => "Uncommitted",
            SubTab::Branch => "Branch",
            SubTab::History => "History",
        }
    }

    /// The tab `by` away. It stops at the ends: a wrap is the long way round a row of three.
    pub fn step(self, by: isize) -> SubTab {
        *Self::ALL.get((self as usize).wrapping_add_signed(by)).unwrap_or(&self)
    }
}

/// Where the row lands before the reader has picked: the branch's own commits
/// once the working tree has answered that it is clean.
pub fn default_sub_tab(has_uncommitted: bool, settled: bool, has_branch_commits: bool) -> SubTab {
    if !has_uncommitted && settled && has_branch_commits {
        SubTab::Branch
    } else {
        SubTab::Uncommitted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, parent: Option<&str>) -> Commit {
        Commit {
            sha: sha.into(),
            parent: parent.map(Into::into),
            ..Commit::default()
        }
    }

    fn list(shas: &[&str]) -> Vec<Commit> {
        shas.iter().map(|sha| commit(sha, Some("bbb"))).collect()
    }

    #[test]
    fn diffs_a_root_commit_against_the_empty_tree() {
        assert_eq!(commit_base(&commit("aaa", None)), EMPTY_TREE);
        assert_eq!(commit_base(&commit("aaa", Some("bbb"))), "bbb");
    }

    #[test]
    fn keeps_the_list_when_the_tip_has_not_moved() {
        let prev = Rc::new(list(&["c3", "c2", "c1"]));
        assert!(Rc::ptr_eq(&reconcile_log(&prev, list(&["c3", "c2"])), &prev));
    }

    #[test]
    fn starts_again_when_the_tip_moved() {
        let prev = Rc::new(list(&["c2"]));
        assert_eq!(*reconcile_log(&prev, list(&["c3", "c2"])), list(&["c3", "c2"]));
    }

    #[test]
    fn takes_the_first_page_it_is_given() {
        assert_eq!(*reconcile_log(&Rc::default(), list(&["c1"])), list(&["c1"]));
    }

    #[test]
    fn opens_on_work_still_being_written() {
        assert_eq!(default_sub_tab(true, true, true), SubTab::Uncommitted);
    }

    #[test]
    fn opens_on_the_branch_when_the_tree_is_clean_and_the_branch_has_commits() {
        assert_eq!(default_sub_tab(false, true, true), SubTab::Branch);
    }

    #[test]
    fn waits_for_the_working_tree_before_leaving_uncommitted() {
        assert_eq!(default_sub_tab(false, false, true), SubTab::Uncommitted);
    }

    #[test]
    fn stays_put_when_the_branch_has_nothing_of_its_own_either() {
        assert_eq!(default_sub_tab(false, true, false), SubTab::Uncommitted);
    }

    #[test]
    fn steps_stop_at_both_ends() {
        assert_eq!(SubTab::Uncommitted.step(-1), SubTab::Uncommitted);
        assert_eq!(SubTab::Uncommitted.step(1), SubTab::Branch);
        assert_eq!(SubTab::History.step(1), SubTab::History);
    }
}
