//! What deleting a worktree costs, in words (`lib/worktree.ts`). Shared by the
//! notice and the dialog, so the two routes to one deletion read alike.

use dray_core::git::WorktreeDisposition;

/// What would be lost, in the order it would be missed. `None` for a tree
/// holding nothing, which owes no warning.
pub fn cost(tree: &WorktreeDisposition) -> Option<String> {
    let count = |n: u32, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
    let parts = [
        count(tree.changed_files, "uncommitted file", "uncommitted files"),
        // Not "unpushed": a branch merged here counts as costing nothing too.
        count(
            tree.unpushed_commits,
            "commit on no other branch",
            "commits on no other branch",
        ),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" and "))
}

/// The line under "Delete worktree?" on the notice. It says every time that the
/// chat stays, which is what the reader fears losing.
pub fn notice(tree: &WorktreeDisposition) -> String {
    match cost(tree) {
        Some(cost) => format!("{cost} would go with it. The chat stays either way."),
        None => "Nothing unsaved is in it, and the chat stays either way.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(changed_files: u32, unpushed_commits: u32) -> WorktreeDisposition {
        WorktreeDisposition {
            exists: true,
            changed_files,
            unpushed_commits,
            ..WorktreeDisposition::default()
        }
    }

    #[test]
    fn says_nothing_about_a_tree_holding_nothing() {
        assert_eq!(cost(&tree(0, 0)), None);
    }

    #[test]
    fn counts_each_kind_on_its_own_and_joins_them() {
        assert_eq!(cost(&tree(2, 0)).as_deref(), Some("2 uncommitted files"));
        assert_eq!(cost(&tree(0, 3)).as_deref(), Some("3 commits on no other branch"));
        assert_eq!(
            cost(&tree(2, 3)).as_deref(),
            Some("2 uncommitted files and 3 commits on no other branch")
        );
    }

    #[test]
    fn reads_as_english_at_one_of_each() {
        assert_eq!(
            cost(&tree(1, 1)).as_deref(),
            Some("1 uncommitted file and 1 commit on no other branch")
        );
    }

    #[test]
    fn promises_the_chat_survives_whether_or_not_anything_is_lost() {
        assert!(notice(&tree(0, 0)).contains("the chat stays"));
        assert!(notice(&tree(1, 0)).contains("The chat stays"));
    }

    #[test]
    fn names_what_goes_only_when_something_would() {
        assert!(notice(&tree(0, 0)).contains("Nothing unsaved"));
        assert!(notice(&tree(2, 1)).contains("2 uncommitted files and 1 commit on no other branch"));
    }
}
