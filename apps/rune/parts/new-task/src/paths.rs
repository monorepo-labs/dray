//! Paths as the app keys them (`lib/transport.ts`), and the picks that name no
//! folder yet: no project, and a machine that has to clone it first
//! (`lib/scratch.ts`, `lib/attachPick.ts`).

pub const LOCAL: &str = "local";
const SCHEME: &str = "dray://";
/// No folder can be named either, since each starts with a colon after the root.
const NONE: &str = "/:no-project";
const ATTACH: &str = "/:attach/";

/// The one key every machine's projectless tasks group under.
pub const NO_PROJECT_KEY: &str = NONE;
pub const NO_PROJECT_LABEL: &str = "No project";

/// A Windows drive or UNC path carries its own root, so the slash after the
/// server id is a separator and not the path's own.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with("\\\\")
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
    let (server, own) = rest.split_at(slash);
    (server, if windows_root(&own[1..]) { &own[1..] } else { own })
}

pub fn server_of(path: &str) -> &str {
    split(path).0
}

/// What a reader sees: the path as its own machine spells it.
pub fn display(path: &str) -> &str {
    split(path).1
}

/// `path` as the app keys it on `server`.
pub fn qualify(path: &str, server: &str) -> String {
    if server == LOCAL || !(path.starts_with('/') || windows_root(path)) {
        return path.into();
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("{SCHEME}{server}{slash}{path}")
}

/// Reads `/` alone, as `lib/format.ts` does, so a Windows path stays whole.
pub fn basename(path: &str) -> &str {
    let name = path.trim_end_matches('/').rsplit('/').next();
    name.filter(|n| !n.is_empty()).unwrap_or(path)
}

/// The No project pick on `server`.
pub fn no_project(server: &str) -> String {
    qualify(NONE, server)
}

pub fn is_no_project(path: &str) -> bool {
    display(path) == NONE
}

/// Whether a task runs in a scratch folder: `scratch/<YYYY-MM-DD>-…-<6 hex>`,
/// dray-proto's `is_scratch_path`.
pub fn is_scratch(path: &str) -> bool {
    let path = display(path);
    let path = path.strip_suffix(['/', '\\']).unwrap_or(path);
    let mut parts = path.rsplit(['/', '\\']);
    let (Some(name), Some("scratch"), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let shape = |s: &str, like: &str| {
        s.len() == like.len()
            && s.bytes()
                .zip(like.bytes())
                .all(|(c, l)| if l == b'0' { c.is_ascii_digit() } else { c == l })
    };
    let (Some(date), Some(rest)) = (name.get(..11), name.get(11..)) else {
        return false;
    };
    let hex = rest.rsplit('-').next().unwrap_or(rest);
    let lower = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    shape(date, "0000-00-00-") && hex.len() == 6 && hex.bytes().all(lower)
}

/// A task's or a pick's path that stands for no project, on any machine.
pub fn is_projectless(path: &str) -> bool {
    is_no_project(path) || is_scratch(path)
}

/// The pick for the project keyed `remote` on a machine without a checkout of it.
pub fn attach_pick(remote: &str, server: &str) -> String {
    qualify(&format!("{ATTACH}{remote}"), server)
}

/// The project key an attach pick names.
pub fn attach_remote(path: &str) -> Option<&str> {
    display(path).strip_prefix(ATTACH)
}

/// A pick that names no folder yet, so nothing may be read from it.
pub fn is_stand_in(path: &str) -> bool {
    attach_remote(path).is_some() || is_no_project(path)
}

/// `owner/name` of a GitHub remote.
pub fn github_slug(remote: Option<&str>) -> Option<&str> {
    let host = remote?;
    let host = ["www.", "ssh."]
        .iter()
        .find_map(|p| host.strip_prefix(p))
        .unwrap_or(host);
    let slug = host.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
    const THERE: &str = "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3";

    #[test]
    fn reads_only_a_scratch_folder_as_one() {
        assert!(is_scratch(HERE));
        assert!(is_scratch(THERE));
        assert!(is_scratch(&format!("{HERE}/")));
        assert!(is_scratch("C:\\Users\\me\\.dray\\scratch\\2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch("/home/me/.dray/scratch"));
        assert!(!is_scratch("/home/me/code/scratch/notes"));
        assert!(!is_scratch("/home/me/code/2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch("/home/me/.dray/scratch/2026-12-07-notes-a1b2cz"));
        assert!(!is_scratch(&format!("{HERE}/sub")));
    }

    #[test]
    fn keeps_the_picked_machine_on_the_pick() {
        assert_eq!(server_of(&no_project("vps1")), "vps1");
        assert!(is_no_project(&no_project("vps1")));
        assert!(is_no_project(&no_project(LOCAL)));
        assert!(!is_no_project("/home/me/app"));
    }

    #[test]
    fn a_path_is_keyed_on_its_server_and_shown_as_its_own() {
        assert_eq!(split("/code/dray"), (LOCAL, "/code/dray"));
        assert_eq!(split("dray://box/srv/dray"), ("box", "/srv/dray"));
        assert_eq!(split("dray://box"), ("box", "/"));
        assert_eq!(qualify("/srv/dray", "box"), "dray://box/srv/dray");
        assert_eq!(qualify("/srv/dray", LOCAL), "/srv/dray");
        assert_eq!(qualify("src/app.ts", "box"), "src/app.ts");
        let windows = qualify("C:\\code\\dray", "pc");
        assert_eq!(windows, "dray://pc/C:\\code\\dray");
        assert_eq!(split(&windows), ("pc", "C:\\code\\dray"));
        assert_eq!(split("dray://pc/\\\\nas\\code"), ("pc", "\\\\nas\\code"));
    }

    #[test]
    fn names_a_folder_and_a_github_repo() {
        assert_eq!(basename("/code/dray/"), "dray");
        assert_eq!(basename("C:\\code\\dray"), "C:\\code\\dray");
        assert_eq!(basename("/"), "/");
        assert_eq!(github_slug(Some("github.com/a/dray")), Some("a/dray"));
        assert_eq!(github_slug(Some("ssh.github.com/a/dray")), Some("a/dray"));
        assert_eq!(github_slug(Some("gitlab.com/a/dray")), None);
        assert_eq!(github_slug(Some("github.com/a/b/c")), None);
        assert_eq!(github_slug(None), None);
    }
}
