//! Folders the composer names before there is one: a machine picked for a
//! project it does not hold yet, and no project at all. Path-shaped, so
//! [`split_path`] reads which machine they are on.

use crate::servers::split_path;

const ATTACH: &str = "/:attach/";
const NO_PROJECT: &str = "/:no-project";

/// The GitHub project an attach pick names, as `owner/name`.
pub fn attach_slug(path: &str) -> Option<&str> {
    github_slug(attach_remote(path)?)
}

/// The project key an attach pick names: `github.com/owner/name`.
pub fn attach_remote(path: &str) -> Option<&str> {
    split_path(path).1.strip_prefix(ATTACH)
}

pub fn is_no_project(path: &str) -> bool {
    split_path(path).1 == NO_PROJECT
}

/// A pick that names no folder yet, so nothing may be read from it.
pub fn is_stand_in(path: &str) -> bool {
    attach_remote(path).is_some() || is_no_project(path)
}

/// The folder a server makes for a task with no project:
/// `…/scratch/2026-01-01-some-words-0a1b2c`.
pub fn is_scratch(path: &str) -> bool {
    let mut parts = split_path(path).1.trim_end_matches(['/', '\\']).rsplit(['/', '\\']);
    let (Some(name), Some("scratch")) = (parts.next(), parts.next()) else {
        return false;
    };
    let Some((date, rest)) = name.split_at_checked(10) else {
        return false;
    };
    let shape = |c: char| if c.is_ascii_digit() { '0' } else { c };
    let hex = |s: &str| s.len() == 6 && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    date.chars().map(shape).eq("0000-00-00".chars())
        && rest.starts_with('-')
        && rest.rsplit('-').next().is_some_and(hex)
}

pub fn github_slug(remote: &str) -> Option<&str> {
    let remote = remote
        .strip_prefix("www.")
        .or(remote.strip_prefix("ssh."))
        .unwrap_or(remote);
    let slug = remote.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_names_its_project_and_no_folder() {
        assert_eq!(attach_slug("dray://box/:attach/github.com/a/b"), Some("a/b"));
        assert_eq!(attach_slug("/:attach/gitlab.com/a/b"), None);
        assert!(is_stand_in("/:attach/gitlab.com/a/b") && is_stand_in("dray://box/:no-project"));
        assert!(!is_stand_in("/repo"));
        assert_eq!(github_slug("github.com/a/b/c"), None);
    }

    #[test]
    fn a_scratch_folder_is_told_by_its_name() {
        assert!(is_scratch("/home/a/.dray/scratch/2026-01-02-fix-it-0a1b2c"));
        assert!(is_scratch("dray://box/x/scratch/2026-01-02-0a1b2c/"));
        assert!(!is_scratch("/x/scratch/2026-01-02-fix-it"));
        assert!(!is_scratch("/x/notes/2026-01-02-0a1b2c"));
    }
}
