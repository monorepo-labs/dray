//! Paths that say which machine they are on (`lib/transport.ts`, `lib/attachPick.ts`).
//!
//! A path on another machine is `dray://<server>/abs/path`, so every key built
//! on one is unique across machines. Only a call to that machine unwraps it.

pub use crate::LOCAL;

const SCHEME: &str = "dray://";

/// A Windows drive or UNC path carries its own root, so the slash after the
/// server id is a separator and not the path's own.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

/// The server a path lives on, and the path as that server spells it.
pub fn split(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let own = &rest[slash..];
    let own = own.get(1..).filter(|p| windows_root(p)).unwrap_or(own);
    (&rest[..slash], own)
}

/// The machine `path` is on.
pub fn server_of(path: &str) -> &str {
    split(path).0
}

/// `path` as it is keyed on `server`. A relative or already qualified one is untouched.
pub fn qualify(path: &str, server: &str) -> String {
    if server == LOCAL || !(path.starts_with('/') || windows_root(path)) {
        return path.into();
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("{SCHEME}{server}{slash}{path}")
}

/// No folder can be named these: each has a colon after the root.
const ATTACH: &str = "/:attach/";
/// The one key every machine's projectless tasks group under.
pub const NO_PROJECT_KEY: &str = "/:no-project";
pub const NO_PROJECT_LABEL: &str = "No project";

/// The composer's pick of a machine that does not hold the project yet: a
/// stand-in path there, for the one keyed `remote` (`github.com/owner/name`).
/// The machine clones the repo at send. Only GitHub projects, the one forge
/// whose access a machine can be asked about first.
pub fn attach_pick(remote: &str, server: &str) -> String {
    qualify(&format!("{ATTACH}{remote}"), server)
}

/// The project an attach pick names, or `None` for any other path.
pub fn attach_remote(path: &str) -> Option<&str> {
    split(path).1.strip_prefix(ATTACH)
}

/// The GitHub project an attach pick names, as `owner/name`.
pub fn attach_slug(path: &str) -> Option<&str> {
    github_slug(attach_remote(path)?)
}

/// The composer's No project pick on `server`.
pub fn no_project_pick(server: &str) -> String {
    qualify(NO_PROJECT_KEY, server)
}

/// Whether `path` stands for a task with no project.
pub fn is_no_project(path: &str) -> bool {
    split(path).1 == NO_PROJECT_KEY
}

/// A pick that names no folder yet, so nothing may be read from it.
pub fn is_stand_in(path: &str) -> bool {
    attach_remote(path).is_some() || is_no_project(path)
}

/// The folder a server makes for a task with no project:
/// `…/scratch/2026-01-01-some-words-0a1b2c`.
pub fn is_scratch(path: &str) -> bool {
    dray_proto::is_scratch_path(split(path).1)
}

/// A task's or a pick's path that stands for no project, on any machine.
pub fn is_projectless(path: &str) -> bool {
    is_no_project(path) || is_scratch(path)
}

/// A task's project as a title names it: its folder, or No project.
pub fn project_title(path: &str) -> &str {
    if is_projectless(path) {
        return NO_PROJECT_LABEL;
    }
    let own = split(path).1;
    let name = own.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    if name.is_empty() { own } else { name }
}

/// A path as the settings list draws it: the leading slash separates nothing.
pub fn shown(path: &str) -> &str {
    let own = split(path).1;
    own.strip_prefix('/').unwrap_or(own)
}

/// `owner/name` of a project keyed on GitHub.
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

    const REMOTE: &str = "github.com/a/api";

    #[test]
    fn a_pick_names_the_machine_it_goes_to_and_the_project_it_clones() {
        let pick = attach_pick(REMOTE, "devbox");
        assert_eq!(split(&pick).0, "devbox");
        assert_eq!(attach_remote(&pick), Some(REMOTE));
        assert_eq!(attach_remote("/work/api"), None);
    }

    #[test]
    fn a_pick_is_a_stand_in_like_no_project_and_a_checkout_is_not() {
        assert!(is_stand_in(&attach_pick(REMOTE, "devbox")));
        assert!(is_stand_in(&attach_pick(REMOTE, LOCAL)));
        assert!(is_stand_in(&no_project_pick("devbox")));
        assert!(!is_stand_in(&qualify("/work/api", "devbox")));
    }

    #[test]
    fn a_path_goes_to_its_server_and_back() {
        for (path, own) in [
            ("/work/api", "/work/api"),
            (r"C:\work", r"C:\work"),
            ("C:/work", "C:/work"),
            (r"\\nas\x", r"\\nas\x"),
        ] {
            assert_eq!(split(&qualify(path, "vps")), ("vps", own));
        }
        assert_eq!(qualify("/work/api", LOCAL), "/work/api");
        assert_eq!(qualify("src/a.ts", "vps"), "src/a.ts");
        assert_eq!(qualify("dray://vps/x", "box"), "dray://vps/x");
        assert_eq!(split("dray://vps"), ("vps", "/"));
        assert_eq!(server_of("dray://vps/x"), "vps");
        assert_eq!(split("/work"), (LOCAL, "/work"));
    }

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

    #[test]
    fn a_task_with_no_project_is_titled_so_on_any_machine() {
        assert_eq!(server_of(&no_project_pick("vps1")), "vps1");
        assert!(is_no_project(&no_project_pick(LOCAL)));
        let there = "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3";
        for path in [there, NO_PROJECT_KEY, &no_project_pick("vps1")] {
            assert!(is_projectless(path));
            assert_eq!(project_title(path), "No project");
        }
        assert_eq!(project_title("/home/me/app"), "app");
    }

    #[test]
    fn a_shown_path_drops_the_leading_slash_and_nothing_else() {
        assert_eq!(shown("/Users/y/proj"), "Users/y/proj");
        assert_eq!(shown("C:/proj"), "C:/proj");
        assert_eq!(shown(&qualify("/srv/proj", "box")), "srv/proj");
    }
}
