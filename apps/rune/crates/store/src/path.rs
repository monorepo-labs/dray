//! Which machine a path is on, and the paths that stand for no folder
//! (`splitPath` in `transport.ts`, `scratch.ts`, `attachPick.ts`).

/// The machine the app runs on, as every list names it.
pub const LOCAL: &str = "local";

const SCHEME: &str = "dray://";
/// No folder can be named these, since a colon follows the root.
const ATTACH: &str = "/:attach/";
/// The one key every machine's projectless tasks group under.
pub const NO_PROJECT_KEY: &str = "/:no-project";
pub const NO_PROJECT_LABEL: &str = "No project";

/// A drive or UNC path carries its own root, so the slash before it separates.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\'))
}

/// The machine `path` is on, and the path as that machine spells it.
pub fn split(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let (server, own) = rest.split_at(slash);
    (server, if windows_root(&own[1..]) { &own[1..] } else { own })
}

pub fn server_of(path: &str) -> &str {
    split(path).0
}

/// `path` as the app keys it on `server`. A relative one comes back untouched.
pub fn qualify(path: &str, server: &str) -> String {
    let rooted = path.starts_with('/');
    if server == LOCAL || !(rooted || windows_root(path)) {
        return path.into();
    }
    format!("{SCHEME}{server}{}{path}", if rooted { "" } else { "/" })
}

/// The pick for a project `server` does not hold yet, by its remote's key.
pub fn attach_pick(remote: &str, server: &str) -> String {
    qualify(&format!("{ATTACH}{remote}"), server)
}

/// The project an attach pick names, or `None` for any other path.
pub fn attach_remote(path: &str) -> Option<&str> {
    split(path).1.strip_prefix(ATTACH)
}

/// The composer's No project pick on `server`.
pub fn no_project_pick(server: &str) -> String {
    qualify(NO_PROJECT_KEY, server)
}

pub fn is_no_project_pick(path: &str) -> bool {
    split(path).1 == NO_PROJECT_KEY
}

/// Whether a task runs in a scratch folder, so belongs to no project.
pub fn is_scratch(path: &str) -> bool {
    dray_proto::is_scratch_path(split(path).1)
}

/// A task's or a pick's path that stands for no project, on any machine.
pub fn is_projectless(path: &str) -> bool {
    is_no_project_pick(path) || is_scratch(path)
}

/// A pick that names no folder yet, so nothing may be read from it.
pub fn is_stand_in(path: &str) -> bool {
    attach_remote(path).is_some() || is_no_project_pick(path)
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

#[cfg(test)]
mod tests {
    use super::*;

    const SCRATCH: &str = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
    const THERE: &str = "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3";

    #[test]
    fn a_qualified_path_splits_back_into_what_its_machine_wrote() {
        for path in ["/srv/app", r"C:\app", r"\\share\app", "C:/app"] {
            let q = qualify(path, "box");
            assert_eq!(split(&q), ("box", path));
        }
        assert_eq!(split("/srv/app"), (LOCAL, "/srv/app"));
        assert_eq!(split("dray://box"), ("box", "/"));
        assert_eq!(qualify("/srv/app", LOCAL), "/srv/app");
        assert_eq!(qualify("src/app", "box"), "src/app");
        assert_eq!(qualify("dray://a/x", "box"), "dray://a/x");
    }

    #[test]
    fn only_a_scratch_folder_reads_as_one() {
        for path in [
            SCRATCH,
            THERE,
            r"C:\Users\me\.dray\scratch\2026-12-07-notes-a1b2c3",
            "/home/me/.dray/scratch/2026-12-07-a1b2c3/",
        ] {
            assert!(is_scratch(path), "{path}");
        }
        for path in [
            "/home/me/.dray/scratch",
            "/home/me/code/scratch/notes",
            "/home/me/code/2026-12-07-notes-a1b2c3",
            "/home/me/.dray/scratch/2026-12-07-notes-a1b2cz",
            "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3/sub",
        ] {
            assert!(!is_scratch(path), "{path}");
        }
    }

    #[test]
    fn a_no_project_pick_keeps_its_machine() {
        assert_eq!(server_of(&no_project_pick("vps1")), "vps1");
        assert!(is_no_project_pick(&no_project_pick("vps1")));
        assert!(is_no_project_pick(&no_project_pick(LOCAL)));
        assert!(!is_no_project_pick("/home/me/app"));
        assert_eq!(project_title(THERE), "No project");
        assert_eq!(project_title("/home/me/app"), "app");
    }

    #[test]
    fn an_attach_pick_names_its_machine_and_its_project() {
        let pick = attach_pick("github.com/a/dray", "devbox");
        assert_eq!(server_of(&pick), "devbox");
        assert_eq!(attach_remote(&pick), Some("github.com/a/dray"));
        assert_eq!(attach_remote("/code/dray"), None);
        assert!(is_stand_in(&pick));
        assert!(is_stand_in(&no_project_pick("devbox")));
        assert!(!is_stand_in("/code/dray"));
    }

    #[test]
    fn a_shown_path_drops_the_leading_slash_and_nothing_else() {
        assert_eq!(shown("/Users/y/proj"), "Users/y/proj");
        assert_eq!(shown("C:/proj"), "C:/proj");
        assert_eq!(shown(&qualify("/srv/proj", "box")), "srv/proj");
    }
}
