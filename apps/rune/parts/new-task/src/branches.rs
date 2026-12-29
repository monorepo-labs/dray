//! What the worktree branch picker lists (`lib/worktreeBranches.ts`).

use ui_base::dray_core::git::BranchList;

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    /// The default branch by its own name, or `None` where the repo has no
    /// remote default or the query rules it out.
    pub default: Option<String>,
    pub local: Vec<String>,
    /// On a remote with no local copy.
    pub remote: Vec<String>,
}

/// The branches a new task's worktree can start on, the default one pulled out
/// to sit first. A query keeps the names holding it, those starting with it first.
pub fn options(list: &BranchList, query: &str) -> Options {
    let own = |base: &str| base.split_once('/').map_or(base, |(_, name)| name).to_string();
    let default = list.default_base.as_deref().map(own);
    let query = query.trim().to_lowercase();
    let keep = |b: &str| b.to_lowercase().contains(&query);
    let rank = |names: &[String]| {
        let kept = names.iter().filter(|b| Some(*b) != default.as_ref() && keep(b));
        let mut kept: Vec<String> = kept.cloned().collect();
        kept.sort_by_key(|b| !b.to_lowercase().starts_with(&query));
        kept
    };
    Options {
        local: rank(&list.branches),
        remote: rank(&list.remote_branches),
        default: default.filter(|d| keep(d)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }
    fn list() -> BranchList {
        BranchList {
            current: Some("main".into()),
            branches: names(&["main", "worktree-calm-owl", "feature/login"]),
            remote_branches: names(&["main", "release/2.0", "fix-login"]),
            default_base: Some("origin/main".into()),
            dirty: 0,
        }
    }

    #[test]
    fn pulls_the_default_branch_out_to_sit_first() {
        let all = options(&list(), "");
        assert_eq!(all.default.as_deref(), Some("main"));
        assert_eq!(all.local, ["worktree-calm-owl", "feature/login"]);
        assert_eq!(all.remote, ["release/2.0", "fix-login"]);
    }

    #[test]
    fn keeps_names_holding_the_query_those_starting_with_it_first() {
        let found = options(&list(), "LOGIN");
        assert_eq!(found.default, None);
        assert_eq!(found.local, ["feature/login"]);
        assert_eq!(found.remote, ["fix-login"]);
        let two = BranchList {
            branches: names(&["my-fix", "fix-a"]),
            ..list()
        };
        assert_eq!(options(&two, "fix").local, ["fix-a", "my-fix"]);
    }

    #[test]
    fn reads_an_older_servers_list_which_has_no_remote_branches() {
        let old = BranchList {
            remote_branches: Vec::new(),
            ..list()
        };
        assert!(options(&old, "").remote.is_empty());
    }

    #[test]
    fn has_no_default_branch_without_a_remote_one() {
        let alone = BranchList {
            default_base: None,
            remote_branches: Vec::new(),
            ..list()
        };
        let all = options(&alone, "");
        assert_eq!(all.default, None);
        assert_eq!(all.local, ["main", "worktree-calm-owl", "feature/login"]);
    }
}
