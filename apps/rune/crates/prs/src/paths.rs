//! Which machine a path is on, as `lib/transport.ts` spells it.

/// This Mac's server id.
pub const LOCAL: &str = "local";

const SCHEME: &str = "dray://";

/// A drive or UNC path carries its own root, so the slash after the server id
/// is not part of it.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\") || matches!(b, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

/// `dray://<server>/abs/path` as its server and that machine's own path.
pub fn split_path(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let (server, path) = rest.split_at(slash);
    (server, if windows_root(&path[1..]) { &path[1..] } else { path })
}

/// The machine `path` is on.
pub fn server_of_path(path: &str) -> &str {
    split_path(path).0
}

/// `path` as it is keyed on `server`. One already qualified, or relative, is left alone.
pub fn qualify(path: &str, server: &str) -> String {
    if server == LOCAL || !(path.starts_with('/') || windows_root(path)) {
        return path.into();
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("{SCHEME}{server}{slash}{path}")
}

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
    fn a_path_round_trips_through_its_server() {
        for path in ["/home/ada/app", r"C:\Users\ada", "C:/Users/ada", r"\\box\share"] {
            let keyed = qualify(path, "box");
            assert!(keyed.starts_with("dray://box/"), "{keyed}");
            assert_eq!(split_path(&keyed), ("box", path));
            assert_eq!(qualify(&keyed, "box"), keyed);
            assert_eq!(qualify(path, LOCAL), path);
        }
        assert_eq!(split_path("/home/ada"), (LOCAL, "/home/ada"));
        assert_eq!(split_path("dray://box"), ("box", "/"));
        assert_eq!(qualify("src/lib.rs", "box"), "src/lib.rs");
    }

    #[test]
    fn a_worktree_is_in_its_repo_and_a_neighbour_is_not() {
        assert!(in_repo("/a/app", "/a/app"));
        assert!(in_repo("/a/app/.claude/worktrees/x", "/a/app"));
        assert!(!in_repo("/a/app-two", "/a/app"));
        assert!(!in_repo("/a", "/a/app"));
    }
}
