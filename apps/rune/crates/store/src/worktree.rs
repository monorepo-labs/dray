//! What deleting a worktree would take (`lib/worktree.ts`). The settle notice
//! and the confirm both read it, so neither can describe the same deletion
//! differently.

use serde::Deserialize;

/// The core's `WorktreeDisposition`. A server from before ignored files and
/// submodules were counted sends neither, nor `unchecked`. The rest have no
/// default: one renamed must fail to read, or it says the tree is gone and it is
/// deleted without asking.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Disposition {
    pub exists: bool,
    /// Ignored files among them.
    pub changed_files: u32,
    #[serde(default)]
    pub ignored_files: u32,
    /// Those only a submodule holds among them.
    pub unpushed_commits: u32,
    #[serde(default)]
    pub submodule_commits: u32,
    /// Git couldn't say, so the counts are not real.
    #[serde(default)]
    pub unchecked: Option<bool>,
}

impl Disposition {
    /// What a tree whose server never answered is drawn as.
    pub const UNCHECKED: Disposition = Disposition {
        exists: true,
        changed_files: 1,
        ignored_files: 0,
        unpushed_commits: 0,
        submodule_commits: 0,
        unchecked: Some(true),
    };

    /// Whether nobody could say what the tree holds. An older server answered 0
    /// where git failed, so its zeros prove nothing; what it did count is real.
    pub fn is_unchecked(&self) -> bool {
        self.unchecked.unwrap_or_else(|| worktree_cost(self).is_none())
    }

    /// Whether deleting the tree takes anything, or might.
    pub fn holds_work(&self) -> bool {
        self.is_unchecked() || worktree_cost(self).is_some()
    }
}

/// Names what would go, in the order it would be missed. `None` for a tree
/// holding nothing, which owes no warning. Means nothing on an unchecked one.
pub fn worktree_cost(of: &Disposition) -> Option<String> {
    let count = |n: u32, one: &str, rest: &str| {
        let s = if n == 1 { "" } else { "s" };
        (n > 0).then(|| format!("{n} {one}{s}{rest}"))
    };
    let parts = [
        count(
            of.changed_files.saturating_sub(of.ignored_files),
            "uncommitted file",
            "",
        ),
        count(of.ignored_files, "ignored file", ""),
        // Not "unpushed": the count is of commits no other ref holds.
        count(
            of.unpushed_commits.saturating_sub(of.submodule_commits),
            "commit",
            " on no other branch",
        ),
        count(of.submodule_commits, "commit", " only in a submodule"),
    ];
    let mut parts: Vec<_> = parts.into_iter().flatten().collect();
    let last = parts.pop()?;
    Some(match parts.is_empty() {
        true => last,
        false => format!("{} and {last}", parts.join(", ")),
    })
}

/// The line under "Delete worktree?" on the notice.
pub fn worktree_notice(of: &Disposition) -> String {
    if of.is_unchecked() {
        return "Couldn't check for unsaved work. The chat stays either way.".into();
    }
    match worktree_cost(of) {
        Some(cost) => format!("{cost} would go with it. The chat stays either way."),
        None => "Nothing unsaved is in it, and the chat stays either way.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(changed_files: u32, unpushed_commits: u32) -> Disposition {
        Disposition {
            exists: true,
            changed_files,
            unpushed_commits,
            unchecked: Some(false),
            ..Disposition::default()
        }
    }

    fn cost(files: u32, commits: u32) -> Option<String> {
        worktree_cost(&tree(files, commits))
    }

    #[test]
    fn says_nothing_about_a_tree_holding_nothing() {
        assert_eq!(cost(0, 0), None);
    }

    #[test]
    fn counts_each_kind_on_its_own_and_joins_them() {
        assert_eq!(cost(2, 0).as_deref(), Some("2 uncommitted files"));
        assert_eq!(cost(0, 3).as_deref(), Some("3 commits on no other branch"));
        assert_eq!(
            cost(2, 3).as_deref(),
            Some("2 uncommitted files and 3 commits on no other branch")
        );
    }

    #[test]
    fn reads_as_english_at_one_of_each() {
        assert_eq!(
            cost(1, 1).as_deref(),
            Some("1 uncommitted file and 1 commit on no other branch")
        );
    }

    #[test]
    fn names_ignored_files_and_submodule_commits_apart_from_the_rest() {
        let cost = |files, ignored_files, commits, submodule_commits| {
            worktree_cost(&Disposition {
                ignored_files,
                submodule_commits,
                ..tree(files, commits)
            })
        };
        assert_eq!(cost(1, 1, 0, 0).as_deref(), Some("1 ignored file"));
        assert_eq!(cost(0, 0, 2, 2).as_deref(), Some("2 commits only in a submodule"));
        assert_eq!(
            cost(3, 2, 3, 1).as_deref(),
            Some("1 uncommitted file, 2 ignored files, 2 commits on no other branch and 1 commit only in a submodule")
        );
    }

    #[test]
    fn believes_an_older_servers_counts_not_its_zeros() {
        let older = |files, commits| Disposition {
            unchecked: None,
            ..tree(files, commits)
        };
        assert!(worktree_notice(&older(2, 1)).contains("2 uncommitted files and 1 commit on no other branch"));
        assert!(older(0, 0).holds_work());
        assert!(worktree_notice(&older(0, 0)).contains("Couldn't check"));
    }

    #[test]
    fn never_calls_a_tree_git_could_not_read_empty() {
        assert!(!tree(0, 0).holds_work());
        let unread = Disposition {
            unchecked: Some(true),
            ..tree(0, 0)
        };
        assert!(unread.holds_work());
        assert_eq!(
            worktree_notice(&Disposition::UNCHECKED),
            "Couldn't check for unsaved work. The chat stays either way."
        );
    }

    #[test]
    fn promises_the_chat_survives_whether_or_not_anything_is_lost() {
        assert!(worktree_notice(&tree(0, 0)).contains("the chat stays"));
        assert!(worktree_notice(&tree(1, 0)).contains("The chat stays"));
    }

    #[test]
    fn names_what_goes_only_when_something_would() {
        assert!(worktree_notice(&tree(0, 0)).contains("Nothing unsaved"));
        assert!(worktree_notice(&tree(2, 1)).contains("2 uncommitted files and 1 commit on no other branch"));
    }
}
