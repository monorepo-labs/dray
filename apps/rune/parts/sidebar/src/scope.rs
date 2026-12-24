//! What the sidebar is narrowed to: spaces and projects (`lib/space.ts`,
//! `lib/projectGroups.ts`). The store's to hold once it carries them.

use std::collections::{HashMap, HashSet};

use ui_base::App;
use ui_base::dray_core::projects::Project;

const LOCAL: &str = "local";
const SCHEME: &str = "dray://";
/// No folder can be named these, since they start with a colon after the root.
const NO_PROJECT: &str = "/:no-project";
const ATTACH: &str = "/:attach/";

const SPACE: &str = "ade.space";
const SPACES: &str = "ade.spaces";
const ORDER: &str = "ade.projectOrder";
pub const FILTER: &str = "ade.projectFilter";

/// A path's server and the path as that server spells it.
fn split(path: &str) -> (&str, &str) {
    let Some(rest) = path.strip_prefix(SCHEME) else {
        return (LOCAL, path);
    };
    let Some(slash) = rest.find('/') else {
        return (rest, "/");
    };
    let (server, path) = rest.split_at(slash);
    let drive = path.as_bytes().get(2) == Some(&b':') && path.as_bytes()[1].is_ascii_alphabetic();
    (server, if drive { &path[1..] } else { path })
}

pub fn server_of(path: &str) -> &str {
    split(path).0
}

/// `scratch/<YYYY-MM-DD>-…-<6 hex>`, the rule of `dray_proto::is_scratch_path`,
/// which the core does not pass on.
fn is_scratch(path: &str) -> bool {
    let mut parts = split(path).1.trim_end_matches(['/', '\\']).rsplit(['/', '\\']);
    let (Some(name), Some("scratch")) = (parts.next(), parts.next()) else {
        return false;
    };
    let dated = |date: &[u8]| {
        date.iter().enumerate().all(|(i, b)| match i {
            4 | 7 | 10 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
    };
    let hex = |b: &u8| b.is_ascii_digit() || (b'a'..=b'f').contains(b);
    let name = name.as_bytes();
    name.len() >= 17
        && dated(&name[..11])
        && name[name.len() - 6..].iter().all(hex)
        && (name.len() == 17 || name[name.len() - 7] == b'-')
}

/// A path that stands for no project, on any machine.
pub fn is_projectless(path: &str) -> bool {
    split(path).1 == NO_PROJECT || is_scratch(path)
}

/// The project a machine was picked for before it holds a checkout of it.
fn attach_remote(path: &str) -> Option<&str> {
    split(path).1.strip_prefix(ATTACH)
}

fn key_of(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// One project as the reader thinks of it: every checkout of one repository.
pub struct Group<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub checkouts: Vec<&'a Project>,
}

/// Each group sits where its first checkout does, so the reader's order holds.
pub fn group_projects<'a>(projects: impl IntoIterator<Item = &'a Project>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group> = Vec::new();
    for project in projects {
        let key = key_of(project);
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => group.checkouts.push(project),
            None => groups.push(Group {
                key,
                name: &project.name,
                checkouts: vec![project],
            }),
        }
    }
    groups
}

/// The key of whichever project `path` is a checkout of. A path nobody attached
/// is its own project.
fn key_of_path<'a>(projects: &'a [Project], path: &'a str) -> &'a str {
    if is_projectless(path) {
        return NO_PROJECT;
    }
    match projects.iter().find(|p| p.path == path) {
        Some(project) => key_of(project),
        None => attach_remote(path).unwrap_or(path),
    }
}

/// The checkout a new task lands on: the newest pick still reachable, and with
/// none reachable the newest anyway.
fn last_used<'a>(checkouts: &[&'a Project], connected: impl Fn(&str) -> bool) -> Option<&'a Project> {
    // The first of equals, as React's reduce keeps.
    let newest = |list: &mut dyn Iterator<Item = &'a Project>| {
        list.reduce(|best, p| if p.last_selected > best.last_selected { p } else { best })
    };
    let up = |p: &&Project| connected(server_of(&p.path));
    newest(&mut checkouts.iter().copied().filter(up)).or_else(|| newest(&mut checkouts.iter().copied()))
}

/// The one machine every checkout sits on, or `None` where they span several.
fn sole_server<'a>(checkouts: &[&'a Project]) -> Option<&'a str> {
    let first = server_of(&checkouts.first()?.path);
    checkouts.iter().all(|p| server_of(&p.path) == first).then_some(first)
}

/// A space is filed per checkout, so a copy attached after the filing takes the
/// first tag among its siblings. Its own wins.
fn inherit_spaces(projects: &mut [Project]) {
    let mut spaces: HashMap<String, String> = HashMap::new();
    for project in projects.iter() {
        if let Some(space) = project.space.as_ref().filter(|s| !s.is_empty()) {
            spaces.entry(key_of(project).into()).or_insert_with(|| space.clone());
        }
    }
    for project in projects.iter_mut() {
        if project.space.as_deref().unwrap_or_default().is_empty() {
            project.space = spaces.get(key_of(project)).cloned();
        }
    }
}

/// Every space there is: the reader's own list as they arranged it, then the
/// names only a project's tag carries, sorted.
fn space_names(projects: &[Project], declared: &[String]) -> Vec<String> {
    let mut tagged: Vec<_> = projects
        .iter()
        .filter_map(|p| p.space.clone())
        .filter(|s| !s.is_empty() && !declared.contains(s))
        .collect();
    tagged.sort_by_key(|s| (s.to_lowercase(), s.clone()));
    let mut seen = HashSet::new();
    let all = declared.iter().cloned().chain(tagged);
    all.filter(|s| seen.insert(s.clone())).collect()
}

/// Projects in the order the reader dragged them into, one never placed last.
fn order_projects(projects: &mut [Project], order: &[String]) {
    projects.sort_by_key(|p| order.iter().position(|path| *path == p.path).unwrap_or(order.len()));
}

fn in_space<'a>(projects: &'a [Project], space: Option<&str>) -> Vec<&'a Project> {
    let holds = |p: &&Project| space.is_none() || p.space.as_deref() == space;
    projects.iter().filter(holds).collect()
}

/// Whether a session belongs to the space being looked at. A task with no
/// project shows in every one; a project nobody attached, in none.
fn session_in_space(projects: &[Project], space: Option<&str>, path: &str) -> bool {
    let its = |p: &Project| p.path == path || attach_remote(path) == Some(key_of(p));
    space.is_none() || is_scratch(path) || projects.iter().any(|p| its(p) && p.space.as_deref() == space)
}

/// What the sidebar shows now, read once off the store and the reader's picks.
pub struct Scope {
    projects: Vec<Project>,
    pub spaces: Vec<String>,
    /// The space in force. A stored name since removed reads as every project.
    pub space: Option<String>,
    /// The stored filter, a project that has gone included.
    pub filter: Option<String>,
}

/// One stop of the filter: All Projects, which has no path, or a project by its
/// first checkout's.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: Option<String>,
    pub name: String,
}

impl Scope {
    pub fn of(app: &App) -> Scope {
        let list = |key: &str| -> Vec<String> {
            let held = app.prefs.get(key).and_then(|v| v.as_array());
            let names = held.into_iter().flatten().filter_map(|v| v.as_str());
            names.map(str::to_string).collect()
        };
        let mut projects = app.store.projects.clone();
        order_projects(&mut projects, &list(ORDER));
        inherit_spaces(&mut projects);
        let spaces = space_names(&projects, &list(SPACES));
        let space = app
            .prefs
            .str(SPACE)
            .filter(|s| spaces.iter().any(|n| n == s))
            .map(Into::into);
        let filter = app.prefs.str(FILTER).map(Into::into);
        Scope {
            projects,
            spaces,
            space,
            filter,
        }
    }

    fn here(&self) -> Vec<&Project> {
        in_space(&self.projects, self.space.as_deref())
    }

    pub fn same_project(&self, a: &str, b: &str) -> bool {
        key_of_path(&self.projects, a) == key_of_path(&self.projects, b)
    }

    pub fn in_space(&self, path: &str) -> bool {
        session_in_space(&self.projects, self.space.as_deref(), path)
    }

    /// Whether the list draws a session of this project.
    pub fn shows(&self, path: &str) -> bool {
        self.in_space(path) && self.filter.as_deref().is_none_or(|f| self.same_project(path, f))
    }

    /// The space holds `path` as a project of its own.
    pub fn holds(&self, path: &str) -> bool {
        self.here().iter().any(|p| p.path == path)
    }

    /// All first, then the space's projects in the reader's order.
    pub fn entries(&self) -> Vec<Entry> {
        let label = |g: &Group| match sole_server(&g.checkouts) {
            Some(server) if server != LOCAL => format!("{}-{server}", g.name),
            _ => g.name.to_string(),
        };
        let all = Entry {
            path: None,
            name: "All Projects".into(),
        };
        let groups = group_projects(self.here());
        let projects = groups.iter().map(|g| Entry {
            path: Some(g.checkouts[0].path.clone()),
            name: label(g),
        });
        std::iter::once(all).chain(projects).collect()
    }

    /// Where the filter sits among `entries`; one naming a project that has
    /// gone reads as All.
    pub fn at(&self, entries: &[Entry]) -> usize {
        let Some(filter) = &self.filter else { return 0 };
        let is = |e: &Entry| e.path.as_ref().is_some_and(|p| self.same_project(p, filter));
        entries.iter().position(is).unwrap_or(0)
    }

    /// The checkout of `path`'s project a new task starts in.
    pub fn last_used(&self, path: &str, connected: impl Fn(&str) -> bool) -> Option<String> {
        let here = self.here();
        let checkouts: Vec<_> = here.into_iter().filter(|p| self.same_project(&p.path, path)).collect();
        last_used(&checkouts, connected).map(|p| p.path.clone())
    }

    /// The project last worked in, wherever it is filed.
    pub fn current(&self) -> Option<&str> {
        let newest = self
            .projects
            .iter()
            .rev() // the first of equals, where `max_by` keeps the last
            .max_by(|a, b| a.last_selected.cmp(&b.last_selected));
        newest.map(|p| p.path.as_str())
    }

    pub fn first(&self) -> Option<&str> {
        self.here().first().map(|p| p.path.as_str())
    }
}

/// Stores the space in force; `None` is every one.
pub fn store_space(app: &mut App, space: Option<&str>) {
    app.prefs.set(SPACE, space);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::store::fixture::project as made;

    fn project(path: &str, space: Option<&str>) -> Project {
        Project {
            name: path.into(),
            space: space.map(Into::into),
            last_selected: "2026-08-01T00:00:00Z".into(),
            ..made(path)
        }
    }

    fn filed() -> Vec<Project> {
        vec![
            project("/work/api", Some("Work")),
            project("/work/web", Some("Work")),
            project("/me/blog", Some("Personal")),
            project("/me/scratch", None),
        ]
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn paths<'a>(list: impl IntoIterator<Item = &'a Project>) -> Vec<&'a str> {
        list.into_iter().map(|p| p.path.as_str()).collect()
    }

    fn scoped(projects: Vec<Project>, space: Option<&str>, declared: &[&str]) -> Scope {
        let mut app = App::bare();
        app.store.projects = projects;
        app.prefs.set(SPACES, names(declared));
        store_space(&mut app, space);
        Scope::of(&app)
    }

    #[test]
    fn lists_tags_and_declared_names_as_one_set_declared_order_first() {
        assert_eq!(space_names(&filed(), &[]), ["Personal", "Work"]);
        assert_eq!(
            space_names(&filed(), &names(&["Work", "Side"])),
            ["Work", "Side", "Personal"]
        );
    }

    #[test]
    fn falls_back_to_every_project_when_the_stored_space_no_longer_exists() {
        assert_eq!(scoped(filed(), Some("Work"), &[]).space.as_deref(), Some("Work"));
        assert_eq!(scoped(filed(), Some("Gone"), &[]).space, None);
        // An empty space is still a space.
        assert_eq!(scoped(filed(), Some("Side"), &["Side"]).space.as_deref(), Some("Side"));
    }

    #[test]
    fn holds_only_its_own_projects_and_all_of_them_with_no_space() {
        let projects = filed();
        assert_eq!(paths(in_space(&projects, Some("Work"))), ["/work/api", "/work/web"]);
        assert_eq!(in_space(&projects, None).len(), 4);
        assert!(in_space(&projects, Some("Side")).is_empty());
    }

    #[test]
    fn hides_a_session_whose_project_is_filed_elsewhere_or_nowhere() {
        let projects = filed();
        assert!(session_in_space(&projects, Some("Work"), "/work/api"));
        assert!(!session_in_space(&projects, Some("Work"), "/me/blog"));
        assert!(!session_in_space(&projects, Some("Work"), "/me/scratch"));
        assert!(session_in_space(&projects, None, "/elsewhere"));
    }

    #[test]
    fn a_task_with_no_project_shows_in_every_space() {
        let scratch = "/home/ada/.dray/scratch/2026-12-07-notes-a1b2c3";
        assert!(session_in_space(&filed(), Some("Work"), scratch));
        assert!(is_scratch("dray://box/home/ada/.dray/scratch/2026-12-07-a1b2c3/"));
        for path in [
            "/me/scratch",
            "/code/scratch/notes",
            "/code/2026-12-07-notes-a1b2c3",
            "/d/scratch/2026-12-07-notes-a1b2cz",
        ] {
            assert!(!is_scratch(path), "{path}");
        }
    }

    #[test]
    fn files_an_attach_pick_under_its_projects_space() {
        let api = Project {
            remote: Some("github.com/a/api".into()),
            ..project("/work/api", Some("Work"))
        };
        let projects = [api];
        let pick = "dray://devbox/:attach/github.com/a/api";
        assert!(session_in_space(&projects, Some("Work"), pick));
        assert!(!session_in_space(&projects, Some("Home"), pick));
        let other = "dray://devbox/:attach/github.com/a/other";
        assert!(!session_in_space(&projects, Some("Work"), other));
    }

    #[test]
    fn orders_projects_as_dragged_and_one_never_placed_last() {
        let vps = "dray://vps/root/app";
        let merged = || [filed(), vec![project(vps, None)]].concat();
        let ordered = |order: &[&str]| {
            let mut list = merged();
            order_projects(&mut list, &names(order));
            paths(&list).into_iter().map(str::to_string).collect::<Vec<_>>()
        };
        assert_eq!(ordered(&[]), paths(&merged()));
        let first = [vps, "/work/api", "/work/web", "/me/blog", "/me/scratch"];
        assert_eq!(ordered(&first), first);
        assert_eq!(ordered(&[vps, "/work/api"]), first);
    }

    const REMOTE: &str = "github.com/a/dray";

    fn checkout(path: &str, remote: Option<&str>) -> Project {
        Project {
            remote: remote.map(Into::into),
            name: path.rsplit('/').next().unwrap().into(),
            ..project(path, None)
        }
    }

    #[test]
    fn merges_one_remote_across_machines_in_the_place_of_its_first_checkout() {
        let list = [
            checkout("/code/dray", Some(REMOTE)),
            checkout("/code/web", Some("github.com/a/web")),
            checkout("dray://box/srv/dray", Some(REMOTE)),
            checkout("/exp/dray", Some(REMOTE)),
        ];
        let groups = group_projects(&list);
        let keys: Vec<_> = groups.iter().map(|g| g.key).collect();
        assert_eq!(keys, [REMOTE, "github.com/a/web"]);
        assert_eq!(
            paths(groups[0].checkouts.iter().copied()),
            ["/code/dray", "dray://box/srv/dray", "/exp/dray"]
        );
    }

    #[test]
    fn keeps_a_repo_with_no_remote_per_path() {
        let list = [checkout("/code/a", None), checkout("dray://box/code/a", None)];
        let keys: Vec<_> = group_projects(&list).iter().map(|g| g.key).collect();
        assert_eq!(keys, ["/code/a", "dray://box/code/a"]);
    }

    #[test]
    fn reads_a_path_nobody_attached_as_its_own_project() {
        let list = [
            checkout("/code/dray", Some(REMOTE)),
            checkout("dray://box/srv/dray", Some(REMOTE)),
        ];
        assert_eq!(key_of_path(&list, "dray://box/srv/dray"), REMOTE);
        assert_eq!(key_of_path(&list, "/gone"), "/gone");
        assert_eq!(key_of_path(&list, "dray://devbox/:attach/github.com/a/dray"), REMOTE);
        assert_eq!(key_of_path(&list, "dray://devbox/:no-project"), NO_PROJECT);
    }

    #[test]
    fn last_used_takes_the_newest_reachable_pick_and_still_answers_with_none() {
        let here = checkout("/code/dray", Some(REMOTE));
        let newer = Project {
            last_selected: "2026-09-01T00:00:00Z".into(),
            ..checkout("dray://box/srv/dray", Some(REMOTE))
        };
        let both = [&here, &newer];
        let pick = |up: fn(&str) -> bool| last_used(&both, up).unwrap().path.as_str();
        assert_eq!(pick(|_| true), newer.path);
        assert_eq!(pick(|s| s == LOCAL), here.path);
        assert_eq!(pick(|_| false), newer.path);
    }

    #[test]
    fn sole_server_names_one_machine_and_refuses_several() {
        let (here, there) = (checkout("/code/dray", None), checkout("dray://box/srv/dray", None));
        assert_eq!(sole_server(&[&there]), Some("box"));
        assert_eq!(sole_server(&[&here, &there]), None);
    }

    #[test]
    fn a_later_copy_takes_its_siblings_space_and_its_own_wins() {
        let mut list = [
            Project {
                space: Some("Work".into()),
                ..checkout("/code/dray", Some(REMOTE))
            },
            checkout("dray://box/srv/dray", Some(REMOTE)),
            Project {
                space: Some("Play".into()),
                ..checkout("/exp/dray", Some(REMOTE))
            },
            checkout("/alone", None),
        ];
        inherit_spaces(&mut list);
        let spaces: Vec<_> = list.iter().map(|p| p.space.as_deref()).collect();
        assert_eq!(spaces, [Some("Work"), Some("Work"), Some("Play"), None]);
    }

    #[test]
    fn a_filter_naming_a_project_that_has_gone_reads_as_all() {
        let mut scope = scoped(filed(), Some("Work"), &[]);
        let entries = scope.entries();
        let labels: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(labels, ["All Projects", "/work/api", "/work/web"]);
        scope.filter = Some("/work/web".into());
        assert_eq!(scope.at(&entries), 2);
        scope.filter = Some("/gone".into());
        assert_eq!(scope.at(&entries), 0);
    }

    #[test]
    fn every_scratch_folder_is_the_one_no_project() {
        let scope = scoped(filed(), None, &[]);
        let (a, b) = (
            "/home/ada/.dray/scratch/2026-12-07-a1b2c3",
            "/home/ada/.dray/scratch/2026-12-08-d4e5f6",
        );
        assert!(scope.same_project(a, b));
        assert!(!scope.same_project(a, "/me/blog"));
        assert!(scoped(filed(), Some("Work"), &[]).in_space(a), "in every space");
    }
}
