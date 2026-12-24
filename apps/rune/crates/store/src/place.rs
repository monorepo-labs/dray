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

/// No folder can be named either of these: each starts with a colon after the root.
const ATTACH: &str = "/:attach/";
const NO_PROJECT: &str = "/:no-project";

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

/// The composer's No project pick, on whichever machine.
pub fn is_no_project(path: &str) -> bool {
    split(path).1 == NO_PROJECT
}

/// A pick that names no folder yet, so nothing may be read from it.
pub fn is_stand_in(path: &str) -> bool {
    attach_remote(path).is_some() || is_no_project(path)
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
        assert!(is_stand_in(&qualify(NO_PROJECT, "devbox")));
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
}
