//! A path and the server it is on, in one string.
//!
//! A remote path, in the app, is `dray://<server>/abs/path`, so every key built
//! on a cwd or a project path is unique across servers with nothing else
//! changed. [`crate::Wire`] is the only thing that unwraps one.

/// This Mac's server. Any other id is one from `servers.json`.
pub const LOCAL: &str = "local";

pub(crate) const SCHEME: &str = "dray://";

/// A Windows drive or UNC path carries its own root, so the slash after the
/// server id is a separator and not the path's leading slash. Without this a
/// remote Windows server's `C:\…` reads as relative and keys as a local path.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

/// The server a path lives on, and the path as that server spells it.
pub fn split_path(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let bare = &rest[slash + 1..];
    let path = if windows_root(bare) { bare } else { &rest[slash..] };
    (&rest[..slash], path)
}

/// The server a path lives on.
pub fn server_of_path(path: &str) -> &str {
    split_path(path).0
}

/// What a reader sees: the path as its own machine spells it.
pub fn display_path(path: &str) -> &str {
    split_path(path).1
}

/// `path` as the app keys it on `server`. Relative and already-qualified paths
/// come back untouched.
pub fn qualify(path: &str, server: &str) -> String {
    if server == LOCAL || !(path.starts_with('/') || windows_root(path)) {
        return path.into();
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("{SCHEME}{server}{slash}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_a_remote_path_and_leaves_a_local_one_alone() {
        assert_eq!(qualify("/root/app", "vps1"), "dray://vps1/root/app");
        assert_eq!(split_path("dray://vps1/root/app"), ("vps1", "/root/app"));
        assert_eq!(display_path("dray://vps1/root/app"), "/root/app");
        assert_eq!(qualify("/Users/me/app", LOCAL), "/Users/me/app");
        assert_eq!(qualify("src/a.ts", "vps1"), "src/a.ts");
        assert_eq!(qualify("dray://vps1/root/app", "vps2"), "dray://vps1/root/app");
    }

    #[test]
    fn a_windows_path_keeps_its_own_root() {
        for path in [r"C:\Users\me", "d:/work", r"\\nas\share"] {
            let qualified = qualify(path, "pc");
            assert_eq!(qualified, format!("dray://pc/{path}"));
            assert_eq!(split_path(&qualified), ("pc", path));
        }
    }

    #[test]
    fn a_server_with_no_path_is_its_root() {
        assert_eq!(split_path("dray://vps1"), ("vps1", "/"));
        assert_eq!(server_of_path("/a"), LOCAL);
    }
}
