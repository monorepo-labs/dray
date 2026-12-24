//! Whether a machine's own `gh` reaches a repo, asked before the composer sends
//! a task there that would clone it. `repoAccess.ts`.

use std::collections::HashMap;

use crate::paths::split_path;
use crate::types::RepoAccess;

/// Signing in on that machine moves the answer and nothing says so, so it is
/// asked again after this.
const FRESH: i64 = 30_000;

/// No folder can be named this, since it starts with a colon after the root.
const PICK: &str = "/:attach/";

/// The `owner/name` an attach pick clones: a machine picked for a project it
/// does not hold yet. `None` for any other path, or a repo not on GitHub.
pub fn attach_slug(path: &str) -> Option<&str> {
    github_slug(split_path(path).1.strip_prefix(PICK)?)
}

/// The `owner/name` a project's remote names on GitHub, the one host a machine
/// can be asked about before cloning.
pub fn github_slug(remote: &str) -> Option<&str> {
    let bare = remote
        .strip_prefix("www.")
        .or_else(|| remote.strip_prefix("ssh."))
        .unwrap_or(remote);
    let slug = bare.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

/// Whether an answer means a send there cannot clone.
pub fn blocks_clone(access: Option<&RepoAccess>) -> bool {
    matches!(
        access,
        Some(RepoAccess::NoCli | RepoAccess::NotAuthenticated | RepoAccess::NoAccess)
    )
}

type Key = (String, String);

#[derive(Default)]
struct Entry {
    at: i64,
    value: Option<RepoAccess>,
    asking: bool,
}

#[derive(Default)]
pub(crate) struct Repos {
    entries: HashMap<Key, Entry>,
    /// The clone a new task's send is waiting on, drawn under the composer.
    pub cloning: Option<String>,
}

fn key(server: &str, slug: &str) -> Key {
    (server.into(), slug.to_lowercase())
}

/// What asking came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Fresh(RepoAccess),
    /// A read is out already, and its answer serves.
    Coming,
    /// The caller makes the call and [`Repos::land`]s it.
    Call,
}

impl Repos {
    pub fn ask(&mut self, server: &str, slug: &str, force: bool, now: i64) -> Asked {
        let entry = self.entries.entry(key(server, slug)).or_default();
        if entry.asking {
            return Asked::Coming;
        }
        if let Some(value) = entry.value.as_ref().filter(|_| !force && now - entry.at < FRESH) {
            return Asked::Fresh(value.clone());
        }
        // An answer already on screen stays there while the next one is read.
        entry.asking = true;
        Asked::Call
    }

    pub fn land(&mut self, server: &str, slug: &str, value: RepoAccess, now: i64) {
        let entry = Entry {
            at: now,
            value: Some(value),
            asking: false,
        };
        self.entries.insert(key(server, slug), entry);
    }

    pub fn peek(&self, server: &str, slug: &str) -> Option<&RepoAccess> {
        self.entries.get(&key(server, slug))?.value.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_owner_and_repo_off_a_github_remote_alone() {
        assert_eq!(github_slug("github.com/acme/app"), Some("acme/app"));
        assert_eq!(github_slug("www.github.com/acme/app"), Some("acme/app"));
        assert_eq!(github_slug("ssh.github.com/acme/app"), Some("acme/app"));
        for other in [
            "gitlab.com/acme/app",
            "github.com/acme",
            "github.com/acme/app/x",
            "notgithub.com/acme/app",
            "",
        ] {
            assert_eq!(github_slug(other), None, "{other}");
        }
    }

    #[test]
    fn an_attach_pick_names_its_repo_on_any_machine() {
        assert_eq!(attach_slug("/:attach/github.com/acme/app"), Some("acme/app"));
        assert_eq!(attach_slug("dray://box/:attach/github.com/acme/app"), Some("acme/app"));
        assert_eq!(attach_slug("/:attach/gitlab.com/acme/app"), None);
        assert_eq!(attach_slug("/home/ada/app"), None);
    }

    #[test]
    fn asks_once_and_again_once_the_answer_is_old_or_doubted() {
        let mut repos = Repos::default();
        assert_eq!(repos.ask("box", "Acme/App", false, 0), Asked::Call);
        assert_eq!(repos.ask("box", "acme/app", true, 0), Asked::Coming);
        repos.land("box", "acme/app", RepoAccess::NoAccess, 0);
        assert_eq!(
            repos.ask("box", "acme/app", false, FRESH - 1),
            Asked::Fresh(RepoAccess::NoAccess)
        );
        assert_eq!(repos.ask("box", "acme/app", true, 1), Asked::Call);
        assert_eq!(repos.peek("box", "ACME/app"), Some(&RepoAccess::NoAccess));
        assert_eq!(repos.peek("other", "acme/app"), None);
    }

    #[test]
    fn only_a_plain_no_blocks_a_clone() {
        let unknown = RepoAccess::Unknown { detail: "?".into() };
        for (access, blocks) in [
            (None, false),
            (Some(RepoAccess::Ok), false),
            (Some(unknown), false),
            (Some(RepoAccess::NoCli), true),
            (Some(RepoAccess::NotAuthenticated), true),
            (Some(RepoAccess::NoAccess), true),
        ] {
            assert_eq!(blocks_clone(access.as_ref()), blocks);
        }
    }
}
