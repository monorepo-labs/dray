//! What deleting a worktree would take (`lib/worktree.ts`). The settle notice
//! and the confirm both read it, so neither can describe the same deletion
//! differently.

use serde::Deserialize;

/// The core's `WorktreeDisposition`, which only writes itself.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Disposition {
    pub exists: bool,
    pub changed_files: u32,
    pub unpushed_commits: u32,
}

/// Names what would go, in the order it would be missed. `None` for a tree
/// holding nothing, which owes no warning.
pub fn worktree_cost(of: &Disposition) -> Option<String> {
    let count = |n: u32, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let parts = [
        count(of.changed_files, "uncommitted file", "uncommitted files"),
        // Not "unpushed": the count is of commits no other ref holds.
        count(
            of.unpushed_commits,
            "commit on no other branch",
            "commits on no other branch",
        ),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" and "))
}

/// The line under "Delete worktree?" on the notice.
pub fn worktree_notice(of: &Disposition) -> String {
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
