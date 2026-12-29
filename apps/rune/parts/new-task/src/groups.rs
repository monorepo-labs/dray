//! One project over every machine that holds it (`lib/projectGroups.ts`), and
//! the ones the space in force holds (`lib/space.ts`).

use std::collections::HashMap;

use ui_base::App;
use ui_base::dray_core::projects::Project;

use crate::paths::{NO_PROJECT_KEY, attach_remote, is_projectless, server_of};

/// One project as the reader thinks of it: every checkout of one repository.
#[derive(Clone, Debug)]
pub struct Group {
    pub key: String,
    pub name: String,
    pub checkouts: Vec<Project>,
}

/// A repo with no shared remote is a project of one checkout, keyed on its path.
pub fn key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// Each group sits where its first checkout does, so the reader's order holds.
pub fn group(projects: &[Project]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for project in projects {
        let key = key(project);
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => group.checkouts.push(project.clone()),
            None => groups.push(Group {
                key: key.into(),
                name: project.name.clone(),
                checkouts: vec![project.clone()],
            }),
        }
    }
    groups
}

/// The key of whichever project `path` is a checkout of. A path nobody attached
/// is its own.
pub fn key_of(projects: &[Project], path: &str) -> String {
    if is_projectless(path) {
        return NO_PROJECT_KEY.into();
    }
    match projects.iter().find(|p| p.path == path) {
        Some(project) => key(project).into(),
        None => attach_remote(path).unwrap_or(path).into(),
    }
}

/// Every checkout of the project `path` belongs to: none for one nobody attached.
pub fn checkouts_of(projects: &[Project], path: &str) -> Vec<Project> {
    let of = key_of(projects, path);
    projects.iter().filter(|p| key(p) == of).cloned().collect()
}

/// The checkout a new task lands on: the newest pick `reachable`, else the
/// newest anyway, off a cloud machine wherever there is another.
pub fn last_used(
    checkouts: &[Project],
    reachable: impl Fn(&str) -> bool,
    cloud: impl Fn(&str) -> bool,
) -> Option<&Project> {
    // The first of equals, as React's reduce keeps it.
    let newest = |of: &dyn Fn(&str) -> bool| {
        checkouts
            .iter()
            .filter(|p| of(server_of(&p.path)))
            .reduce(|best, p| if p.last_selected > best.last_selected { p } else { best })
    };
    newest(&reachable)
        .or_else(|| newest(&|s| !cloud(s)))
        .or_else(|| newest(&|_| true))
}

/// The checkout after `path` that could send, wrapping. `None` where no other is up.
pub fn next_checkout<'a>(
    checkouts: &'a [Project],
    path: &str,
    reachable: impl Fn(&str) -> bool,
) -> Option<&'a Project> {
    // One past, so a path that is not among them starts at the first.
    let after = checkouts.iter().position(|p| p.path == path).map_or(0, |at| at + 1);
    (0..checkouts.len())
        .map(|step| &checkouts[(after + step) % checkouts.len()])
        .find(|p| p.path != path && reachable(server_of(&p.path)))
}

/// The one machine every checkout sits on, or `None` where they span several.
pub fn sole_server(checkouts: &[Project]) -> Option<&str> {
    let first = server_of(&checkouts.first()?.path);
    checkouts.iter().all(|p| server_of(&p.path) == first).then_some(first)
}

/// The project launch reopens: the last picked.
pub fn last_selected<'a>(projects: impl IntoIterator<Item = &'a Project>) -> Option<&'a Project> {
    projects
        .into_iter()
        .reduce(|best, p| if p.last_selected > best.last_selected { p } else { best })
}

/// Every project as the reader arranged them, one never placed last, each copy
/// filed where the first of its siblings is.
fn arranged(app: &App) -> Vec<Project> {
    let order = names(app, "ade.projectOrder");
    let mut projects = app.store.projects.clone();
    projects.sort_by_key(|p| order.iter().position(|path| *path == p.path).unwrap_or(order.len()));
    let mut spaces: HashMap<String, String> = HashMap::new();
    for project in &projects {
        if let Some(space) = filed(project) {
            spaces.entry(key(project).into()).or_insert_with(|| space.into());
        }
    }
    for project in &mut projects {
        if filed(project).is_none() {
            project.space = spaces.get(key(project)).cloned();
        }
    }
    projects
}

/// The projects of the space being looked at, or every one: all a new task is
/// offered. A space since removed holds nothing back.
pub fn in_space(app: &App) -> Vec<Project> {
    let mut projects = arranged(app);
    let space = app.prefs.str("ade.space").filter(|space| {
        let tagged = projects.iter().any(|p| filed(p) == Some(space));
        tagged || names(app, "ade.spaces").contains(space)
    });
    if let Some(space) = space {
        projects.retain(|p| filed(p) == Some(space));
    }
    projects
}

fn filed(project: &Project) -> Option<&str> {
    project.space.as_deref().filter(|s| !s.is_empty())
}

fn names<'a>(app: &'a App, key: &str) -> Vec<&'a str> {
    let list = app.prefs.get(key).and_then(|v| v.as_array());
    list.into_iter().flatten().filter_map(|v| v.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{LOCAL, attach_pick, is_stand_in, no_project, qualify};
    use ui_base::store::fixture;

    const REMOTE: &str = "github.com/a/dray";

    fn checkout(path: &str, remote: Option<&str>) -> Project {
        let mut p = fixture::project(path);
        p.remote = remote.map(Into::into);
        p.last_selected = "2026-08-01T00:00:00.000Z".into();
        p
    }
    fn here() -> Project {
        checkout("/code/dray", Some(REMOTE))
    }
    fn there() -> Project {
        checkout(&qualify("/srv/dray", "box"), Some(REMOTE))
    }
    fn paths(list: &[Project]) -> Vec<&str> {
        list.iter().map(|p| p.path.as_str()).collect()
    }
    fn never(_: &str) -> bool {
        false
    }

    #[test]
    fn merges_one_remote_across_machines_in_the_place_of_its_first_checkout() {
        let groups = group(&[here(), checkout("/code/web", Some("github.com/a/web")), there()]);
        let keys: Vec<_> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, [REMOTE, "github.com/a/web"]);
        assert_eq!(paths(&groups[0].checkouts), ["/code/dray", "dray://box/srv/dray"]);
    }

    #[test]
    fn keeps_a_repo_with_no_remote_per_path() {
        let two = [checkout("/code/a", None), checkout("dray://box/code/a", None)];
        let keys: Vec<_> = group(&two).into_iter().map(|g| g.key).collect();
        assert_eq!(keys, ["/code/a", "dray://box/code/a"]);
    }

    #[test]
    fn merges_two_clones_on_one_machine() {
        assert_eq!(group(&[here(), checkout("/exp/dray", Some(REMOTE))]).len(), 1);
    }

    #[test]
    fn reads_a_path_nobody_attached_as_its_own_project() {
        let all = [here(), there()];
        assert_eq!(key_of(&all, &there().path), REMOTE);
        assert_eq!(key_of(&all, "/gone"), "/gone");
    }

    #[test]
    fn groups_every_machines_scratch_tasks_under_one_heading() {
        let scratch = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
        assert_eq!(key_of(&[], scratch), NO_PROJECT_KEY);
        assert_eq!(key_of(&[], &qualify(scratch, "vps1")), NO_PROJECT_KEY);
    }

    #[test]
    fn a_new_task_lands_on_the_newest_pick_that_is_up() {
        let mut newer = there();
        newer.last_selected = "2026-09-01T00:00:00.000Z".into();
        let all = [here(), newer];
        let land = |up: &dyn Fn(&str) -> bool| last_used(&all, up, never).map(|p| p.path.clone());
        assert_eq!(land(&|_| true), Some(all[1].path.clone()));
        assert_eq!(land(&|s| s == LOCAL), Some(all[0].path.clone()));
        assert_eq!(land(&|_| false), Some(all[1].path.clone()));
        let off_cloud = last_used(&all, never, |s| s == "box").map(|p| p.path.as_str());
        assert_eq!(off_cloud, Some("/code/dray"));
    }

    #[test]
    fn steps_to_the_next_machine_that_is_up_and_wraps() {
        let third = checkout("dray://rack/srv/dray", Some(REMOTE));
        let all = [here(), there(), third.clone()];
        let step = |from: &str, up: &dyn Fn(&str) -> bool| next_checkout(&all, from, up).map(|p| p.path.clone());
        assert_eq!(step(&here().path, &|_| true), Some(there().path));
        assert_eq!(step(&third.path, &|_| true), Some(here().path));
        assert_eq!(step(&here().path, &|s| s != "box"), Some(third.path));
        assert!(next_checkout(&all[..1], &here().path, |_| true).is_none());
        assert!(next_checkout(&all[..2], &here().path, |s| s == LOCAL).is_none());
    }

    #[test]
    fn names_one_machine_and_refuses_several() {
        assert_eq!(sole_server(&[there()]), Some("box"));
        assert_eq!(sole_server(&[here(), there()]), None);
    }

    #[test]
    fn an_attach_pick_names_its_machine_and_belongs_to_its_project() {
        let pick = attach_pick(REMOTE, "devbox");
        let all = [here(), there()];
        assert_eq!(server_of(&pick), "devbox");
        assert_eq!(attach_remote(&pick), Some(REMOTE));
        assert_eq!(attach_remote("/code/dray"), None);
        assert_eq!(key_of(&all, &pick), REMOTE);
        assert_eq!(checkouts_of(&all, &pick).len(), 2);
        assert!(is_stand_in(&pick));
        assert!(is_stand_in(&no_project("devbox")));
        assert!(!is_stand_in("/code/dray"));
    }

    #[test]
    fn a_space_holds_its_own_projects_as_arranged_and_the_copies_of_them() {
        let mut app = App::bare();
        let tagged = |path: &str, remote, space: &str| Project {
            space: Some(space.into()),
            ..checkout(path, remote)
        };
        app.store.projects = vec![
            tagged("/work/api", None, "Work"),
            tagged("/code/dray", Some(REMOTE), "Work"),
            tagged("/me/blog", None, "Home"),
            there(),
        ];
        let held = |app: &App| in_space(app).iter().map(|p| p.path.clone()).collect::<Vec<_>>();
        assert_eq!(held(&app).len(), 4);
        app.prefs.set("ade.space", "Work");
        assert_eq!(held(&app), ["/work/api", "/code/dray", "dray://box/srv/dray"]);
        app.prefs.set(
            "ade.projectOrder",
            ui_base::json!(["dray://box/srv/dray", "/code/dray"]),
        );
        assert_eq!(held(&app), ["dray://box/srv/dray", "/code/dray", "/work/api"]);
        app.prefs.set("ade.space", "Gone");
        assert_eq!(held(&app).len(), 4);
        // An empty space is still a space.
        app.prefs.set("ade.spaces", ui_base::json!(["Gone"]));
        assert!(held(&app).is_empty());
    }
}
