//! Which machine a path is on, and which repo.

pub use ui_base::store::place::{LOCAL, qualify, server_of as server_of_path, split as split_path};

/// Whether a session's `cwd` is in a repo: its root, or a worktree under it.
/// Marks are keyed by the one and the panel by the other.
pub(crate) fn in_repo(cwd: &str, repo: &str) -> bool {
    cwd.strip_prefix(repo)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_is_in_its_repo_and_a_neighbour_is_not() {
        assert!(in_repo("/a/app", "/a/app"));
        assert!(in_repo("/a/app/.claude/worktrees/x", "/a/app"));
        assert!(!in_repo("/a/app-two", "/a/app"));
        assert!(!in_repo("/a", "/a/app"));
    }
}
