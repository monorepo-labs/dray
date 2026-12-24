//! Which project a path belongs to, across machines, spaces and scratch
//! folders, and what the sidebar's filter lets through (`lib/projectGroups.ts`,
//! `lib/scratch.ts`, `lib/space.ts`, as far as the list reads them).

use ui_base::App;
use ui_base::dray_core::projects::Project;
use ui_base::store::projects::key;

/// A machine's own paths are kept as `dray://<server>/<path>`; This Mac's bare.
const SCHEME: &str = "dray://";
/// The machine the app runs on.
pub const LOCAL: &str = "local";
/// What every task with no project groups under. No folder can be named this.
pub const NO_PROJECT: &str = "/:no-project";
/// A machine picked for a project it does not hold yet: the project's key follows.
const ATTACH: &str = "/:attach/";

/// The server a path lives on, and the path as that server spells it.
fn split(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let (server, path) = rest.split_at(slash);
    let own = &path[1..];
    (server, if windows_root(own) { own } else { path })
}

/// A Windows drive or UNC path carries its own root, so the slash before it is
/// only a separator.
fn windows_root(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with(r"\\")
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\'))
}

pub fn server_of(path: &str) -> &str {
    split(path).0
}

/// Whether a task runs in a scratch folder, so belongs to no project:
/// `scratch/<YYYY-MM-DD>-…-<6 hex>`.
pub fn is_scratch(path: &str) -> bool {
    let path = split(path).1;
    let path = path.strip_suffix(['/', '\\']).unwrap_or(path);
    let mut parts = path.rsplit(['/', '\\']);
    let (Some(name), Some("scratch"), Some(_)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let mut words = name.splitn(4, '-');
    let dated = [4, 2, 2].iter().all(|n| words.next().is_some_and(|w| digits(w, *n)));
    let last = words
        .next()
        .and_then(|rest| rest.rsplit('-').next())
        .unwrap_or_default();
    dated && last.len() == 6 && last.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn projectless(path: &str) -> bool {
    split(path).1 == NO_PROJECT || is_scratch(path)
}

fn attach_remote(path: &str) -> Option<&str> {
    split(path).1.strip_prefix(ATTACH)
}

/// The key of whichever project `path` is a checkout of. One nobody attached is its own.
pub fn key_of<'a>(projects: &[&'a Project], path: &'a str) -> &'a str {
    if projectless(path) {
        return NO_PROJECT;
    }
    match projects.iter().find(|p| p.path == path) {
        Some(project) => key(project),
        None => attach_remote(path).unwrap_or(path),
    }
}

/// Every checkout of the project `path` belongs to; none for a path nobody attached.
pub fn checkouts<'a>(projects: &[&'a Project], path: &str) -> Vec<&'a Project> {
    let of = key_of(projects, path);
    projects.iter().copied().filter(|p| key(p) == of).collect()
}

/// The one path a project's runs and filter entry go under, so tasks from
/// several checkouts land together. Still a real path, for a heading's click.
pub fn lead_path<'a>(projects: &[&'a Project], path: &'a str) -> &'a str {
    if projectless(path) {
        return NO_PROJECT;
    }
    checkouts(projects, path).first().map_or(path, |p| p.path.as_str())
}

/// The one machine every checkout sits on, or `None` where they span several.
pub fn sole_server<'a>(checkouts: &[&'a Project]) -> Option<&'a str> {
    let first = server_of(&checkouts.first()?.path);
    checkouts.iter().all(|p| server_of(&p.path) == first).then_some(first)
}

/// Whether a task is part of what the reader is looking at. One in a scratch
/// folder has no space to be filed under, so every space shows it.
pub fn in_space(projects: &[&Project], space: Option<&str>, path: &str) -> bool {
    space.is_none()
        || is_scratch(path)
        || projects
            .iter()
            .any(|p| (p.path == path || Some(key(p)) == attach_remote(path)) && p.space.as_deref() == space)
}

/// What the list is narrowed to: a space, and a project inside it. The filter's
/// own controls write these keys; an unknown space reads as every project.
pub struct Scope<'a> {
    all: Vec<&'a Project>,
    /// The projects of the space, which is all there is to a heading or the filter.
    pub projects: Vec<&'a Project>,
    pub space: Option<&'a str>,
    pub project: Option<&'a str>,
}

pub fn scope(app: &App) -> Scope<'_> {
    let all: Vec<&Project> = app.store.projects.iter().collect();
    let declared = |name: &str| {
        let list = app.prefs.get("ade.spaces").and_then(|l| l.as_array());
        list.is_some_and(|l| l.iter().any(|s| s.as_str() == Some(name)))
    };
    let tagged = |name: &str| all.iter().any(|p| p.space.as_deref() == Some(name));
    let named = |s: &&str| !s.is_empty() && (tagged(s) || declared(s));
    let space = app.prefs.str("ade.space").filter(named);
    let held = |p: &&Project| space.is_none() || p.space.as_deref() == space;
    Scope {
        projects: all.iter().copied().filter(held).collect(),
        space,
        project: app.prefs.str("ade.projectFilter"),
        all,
    }
}

impl Scope<'_> {
    pub fn holds(&self, path: &str) -> bool {
        let same = |a: &str, b: &str| a == b || key_of(&self.all, a) == key_of(&self.all, b);
        self.in_space(path) && self.project.is_none_or(|p| same(path, p))
    }

    pub fn in_space(&self, path: &str) -> bool {
        in_space(&self.all, self.space, path)
    }
}

/// A heading's word: the project's name, its folder's, or No project.
pub fn name<'a>(projects: &[&'a Project], path: &'a str) -> &'a str {
    if path == NO_PROJECT {
        return "No project";
    }
    match projects.iter().find(|p| p.path == path) {
        Some(project) => &project.name,
        None => path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::project;

    const HERE: &str = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
    const THERE: &str = "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3";
    const REMOTE: &str = "github.com/a/dray";

    fn checkout(path: &str, remote: Option<&str>) -> Project {
        let mut p = project(path);
        p.remote = remote.map(Into::into);
        p
    }

    /// `scratch.test.ts`.
    #[test]
    fn only_a_scratch_folder_reads_as_one() {
        assert!(is_scratch(HERE));
        assert!(is_scratch(THERE));
        assert!(is_scratch(&format!("{HERE}/")));
        assert!(is_scratch(r"C:\Users\me\.dray\scratch\2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch("/home/me/.dray/scratch"));
        assert!(!is_scratch("/home/me/code/scratch/notes"));
        assert!(!is_scratch("/home/me/code/2026-12-07-notes-a1b2c3"));
        assert!(!is_scratch("/home/me/.dray/scratch/2026-12-07-notes-a1b2cz"));
        assert!(!is_scratch(&format!("{HERE}/sub")));
    }

    #[test]
    fn every_machines_scratch_tasks_go_under_one_heading() {
        assert_eq!(key_of(&[], HERE), NO_PROJECT);
        assert_eq!(lead_path(&[], THERE), NO_PROJECT);
        assert_eq!(name(&[], lead_path(&[], THERE)), "No project");
        assert_eq!(name(&[], "/home/me/app"), "app");
    }

    #[test]
    fn a_scratch_task_is_in_every_space() {
        assert!(in_space(&[], Some("work"), HERE));
        assert!(!in_space(&[], Some("work"), "/home/me/app"));
    }

    /// `projectGroups.test.ts`, where the list reads it.
    #[test]
    fn one_remote_is_one_project_across_machines() {
        let all = [
            checkout("/code/dray", Some(REMOTE)),
            checkout("/code/web", Some("github.com/a/web")),
            checkout("dray://box/srv/dray", Some(REMOTE)),
        ];
        let all: Vec<&Project> = all.iter().collect();
        assert_eq!(key_of(&all, "dray://box/srv/dray"), REMOTE);
        assert_eq!(key_of(&all, "/gone"), "/gone");
        assert_eq!(lead_path(&all, "dray://box/srv/dray"), "/code/dray");
        // One picked but not cloned there yet still counts as its project.
        let pick = format!("dray://devbox{ATTACH}{REMOTE}");
        assert_eq!(server_of(&pick), "devbox");
        assert_eq!(key_of(&all, &pick), REMOTE);
        assert_eq!(checkouts(&all, &pick).len(), 2);
        let both = checkouts(&all, "/code/dray");
        assert_eq!(both.len(), 2);
        assert_eq!(sole_server(&both), None);
        assert_eq!(sole_server(&both[1..]), Some("box"));
        let scope = Scope {
            projects: all.clone(),
            all,
            space: None,
            project: Some("/code/dray"),
        };
        assert!(scope.holds("dray://box/srv/dray"));
        assert!(!scope.holds("/code/web"));
    }

    #[test]
    fn no_shared_remote_groups_per_path() {
        let all = [checkout("/code/a", None), checkout("dray://box/code/a", None)];
        let all: Vec<&Project> = all.iter().collect();
        assert_eq!(checkouts(&all, "/code/a").len(), 1);
    }

    fn filed(path: &str, space: &str) -> Project {
        let mut p = project(path);
        p.space = Some(space.into());
        p
    }

    /// `space.test.ts`, where the list reads it.
    #[test]
    fn a_space_that_is_gone_shows_every_project_and_an_empty_one_none() {
        let mut app = App::bare();
        app.store.projects = vec![filed("/work/api", "Work"), filed("/me/blog", "Personal")];
        let mut held = |space: &str| {
            app.prefs.set("ade.space", ui_base::json!(space));
            scope(&app).projects.len()
        };
        assert_eq!(held("Work"), 1);
        assert_eq!(held("Gone"), 2);
        assert_eq!(held("Side"), 2);
        app.prefs.set("ade.spaces", ui_base::json!(["Side"]));
        assert_eq!(scope(&app).space, Some("Side"));
        assert!(scope(&app).projects.is_empty());
    }

    #[test]
    fn a_project_picked_for_a_machine_is_in_its_projects_space() {
        let mut api = filed("/work/api", "Work");
        api.remote = Some(REMOTE.into());
        let pick = |remote: &str| format!("dray://devbox{ATTACH}{remote}");
        assert!(in_space(&[&api], Some("Work"), &pick(REMOTE)));
        assert!(!in_space(&[&api], Some("Home"), &pick(REMOTE)));
        assert!(!in_space(&[&api], Some("Work"), &pick("github.com/a/other")));
    }

    #[test]
    fn a_path_names_its_machine() {
        assert_eq!(server_of("/code/a"), LOCAL);
        assert_eq!(split("dray://box/srv/a"), ("box", "/srv/a"));
        assert_eq!(split(r"dray://win/C:\code"), ("win", r"C:\code"));
        assert_eq!(split("dray://box"), ("box", "/"));
    }
}
