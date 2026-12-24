//! One project as the reader thinks of it: every checkout of one repository,
//! whichever machines hold them (`projectGroups.ts`).

use std::collections::HashMap;

use dray_core::projects::Project;

use crate::place::{self, server_of};

/// Where the reader's own project order is kept, since it may mix machines.
pub const ORDER_KEY: &str = "ade.projectOrder";

/// A project with no shared remote is one checkout, keyed on its path.
#[derive(Clone, Debug)]
pub struct Checkouts<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub all: Vec<&'a Project>,
}

pub fn key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// Each project where its first checkout sits, so the reader's order holds.
pub fn group(projects: &[Project]) -> Vec<Checkouts<'_>> {
    let mut groups: Vec<Checkouts> = Vec::new();
    for project in projects {
        let key = key(project);
        match groups.iter_mut().find(|g| g.key == key) {
            Some(group) => group.all.push(project),
            None => groups.push(Checkouts {
                key,
                name: &project.name,
                all: vec![project],
            }),
        }
    }
    groups
}

/// The key of whichever project `path` is a checkout of. A path nobody
/// attached is its own project.
pub fn key_of<'a>(projects: &'a [Project], path: &'a str) -> &'a str {
    if place::is_projectless(path) {
        return place::NO_PROJECT_KEY;
    }
    match projects.iter().find(|p| p.path == path) {
        Some(project) => key(project),
        None => place::attach_remote(path).unwrap_or(path),
    }
}

/// Every checkout of the project `path` belongs to: none for one nobody attached.
pub fn checkouts_of<'a>(projects: &'a [Project], path: &str) -> Vec<&'a Project> {
    let wanted = key_of(projects, path);
    projects.iter().filter(|p| key(p) == wanted).collect()
}

/// The one real path a project's runs and its filter entry go under, so
/// sessions from several checkouts land together.
pub fn lead_path<'a>(projects: &'a [Project], path: &'a str) -> &'a str {
    if place::is_projectless(path) {
        return place::NO_PROJECT_KEY;
    }
    checkouts_of(projects, path).first().map_or(path, |p| &p.path)
}

/// Whether two paths are one project.
pub fn same(projects: &[Project], a: &str, b: &str) -> bool {
    a == b || key_of(projects, a) == key_of(projects, b)
}

/// The checkout a new task lands on: the newest pick on a machine `offered`,
/// else the newest off a `cloud` one, else the newest.
pub fn last_used<'a>(
    checkouts: &[&'a Project],
    offered: impl Fn(&str) -> bool,
    cloud: impl Fn(&str) -> bool,
) -> Option<&'a Project> {
    let newest = |on: &dyn Fn(&str) -> bool| {
        let mut held = checkouts.iter().filter(|p| on(server_of(&p.path)));
        let first = *held.next()?;
        // The first of a tie, as React's reduce keeps it.
        Some(held.fold(
            first,
            |best, p| if p.last_selected > best.last_selected { p } else { best },
        ))
    };
    newest(&offered)
        .or_else(|| newest(&|s| !cloud(s)))
        .or_else(|| newest(&|_| true))
}

/// The checkout after `path` that could send, wrapping. `None` with nowhere else to go.
pub fn next_checkout<'a>(checkouts: &[&'a Project], path: &str, offered: impl Fn(&str) -> bool) -> Option<&'a Project> {
    let from = checkouts.iter().position(|p| p.path == path).map_or(0, |at| at + 1);
    (0..checkouts.len())
        .map(|step| checkouts[(from + step) % checkouts.len()])
        .find(|p| p.path != path && offered(server_of(&p.path)))
}

/// The one machine every checkout sits on, or `None` where they span several.
pub fn sole_server<'a>(checkouts: &[&'a Project]) -> Option<&'a str> {
    let first = server_of(&checkouts.first()?.path);
    checkouts.iter().all(|p| server_of(&p.path) == first).then_some(first)
}

/// The project picked most recently, which is what launch reopens.
pub fn last_selected(projects: &[Project]) -> Option<&Project> {
    let mut all = projects.iter();
    let first = all.next()?;
    Some(all.fold(
        first,
        |best, p| if p.last_selected > best.last_selected { p } else { best },
    ))
}

/// Projects as the reader dragged them, each in its space: a checkout nobody
/// filed takes its first filed sibling's. One the order never names keeps its
/// place after the rest.
pub fn arrange(projects: &[Project], order: &[String]) -> Vec<Project> {
    let rank: HashMap<&str, usize> = order.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
    let mut placed = projects.to_vec();
    placed.sort_by_key(|p| rank.get(p.path.as_str()).copied().unwrap_or(order.len()));

    let mut spaces: HashMap<String, String> = HashMap::new();
    for project in &placed {
        if let Some(space) = filed(project) {
            spaces.entry(key(project).into()).or_insert_with(|| space.into());
        }
    }
    for project in &mut placed {
        if filed(project).is_none() {
            project.space = spaces.get(key(project)).cloned();
        }
    }
    placed
}

/// The project's space. An empty tag is none.
pub fn filed(project: &Project) -> Option<&str> {
    project.space.as_deref().filter(|s| !s.is_empty())
}

/// Where a move of `path` by `delta` in the drawn order leaves things: the
/// order to keep, and the step to ask its own server for. That server's list
/// may be arranged differently, so the step is measured against it, to follow
/// the neighbour `path` now follows here.
pub fn step(arranged: &[Project], raw: &[Project], path: &str, delta: isize) -> (Vec<String>, isize) {
    let drawn: Vec<String> = arranged.iter().map(|p| p.path.clone()).collect();
    let after = crate::space::shift(&drawn, path, delta);
    let server = server_of(path);
    let ours = |p: &&str| server_of(p) == server;
    let placed: Vec<&str> = after.iter().map(String::as_str).filter(ours).collect();
    let current: Vec<&str> = raw.iter().map(|p| p.path.as_str()).filter(ours).collect();
    let (Some(at), Some(was)) = (
        placed.iter().position(|p| *p == path),
        current.iter().position(|p| *p == path),
    ) else {
        return (after, 0);
    };
    let before = at.checked_sub(1).map(|i| placed[i]);
    let rest = current.iter().filter(|p| **p != path);
    let lands = before.map_or(0, |b| rest.clone().position(|p| *p == b).map_or(0, |i| i + 1));
    (after, lands as isize - was as isize)
}

/// `held` with `server`'s share replaced by `fresh`. This machine's stays first
/// and the rest keep the server list's order, which `place` gives, never the
/// order they answered in.
pub fn merge<T: Clone>(
    held: &[T],
    server: &str,
    fresh: Vec<T>,
    path: impl Fn(&T) -> &str,
    place: impl Fn(&str) -> Option<usize>,
) -> Vec<T> {
    let rank = |id: &str| (id != place::LOCAL).then(|| place(id).unwrap_or(usize::MAX));
    let mut next: Vec<T> = held.iter().filter(|t| server_of(path(t)) != server).cloned().collect();
    let own = rank(server);
    let at = next
        .iter()
        .position(|t| rank(server_of(path(t))) > own)
        .unwrap_or(next.len());
    next.splice(at..at, fresh);
    next
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fixture::project;
    use crate::place::{LOCAL, NO_PROJECT_KEY, attach_pick, qualify};

    const REMOTE: &str = "github.com/a/dray";

    pub(crate) fn checkout(path: &str, remote: Option<&str>) -> Project {
        Project {
            remote: remote.map(Into::into),
            last_selected: "2026-08-01T00:00:00.000Z".into(),
            ..project(path)
        }
    }

    fn here() -> Project {
        checkout("/code/dray", Some(REMOTE))
    }

    fn there() -> Project {
        checkout(&qualify("/srv/dray", "box"), Some(REMOTE))
    }

    fn at(project: Option<&Project>) -> Option<&str> {
        project.map(|p| p.path.as_str())
    }

    fn paths<'a>(projects: &[&'a Project]) -> Vec<&'a str> {
        projects.iter().map(|p| p.path.as_str()).collect()
    }

    fn keys(projects: &[Project]) -> Vec<&str> {
        group(projects).iter().map(|g| g.key).collect()
    }

    #[test]
    fn one_remote_across_machines_is_one_project_where_its_first_checkout_sits() {
        let all = [here(), checkout("/code/web", Some("github.com/a/web")), there()];
        assert_eq!(keys(&all), [REMOTE, "github.com/a/web"]);
        assert_eq!(paths(&group(&all)[0].all), [&all[0].path, &all[2].path]);
    }

    #[test]
    fn a_repo_with_no_remote_is_one_project_per_path() {
        let all = [checkout("/code/a", None), checkout(&qualify("/code/a", "box"), None)];
        assert_eq!(keys(&all), [all[0].path.as_str(), all[1].path.as_str()]);
    }

    #[test]
    fn two_clones_on_one_machine_are_one_project() {
        assert_eq!(group(&[here(), checkout("/exp/dray", Some(REMOTE))]).len(), 1);
    }

    #[test]
    fn a_path_nobody_attached_is_its_own_project() {
        let all = [here(), there()];
        assert_eq!(key_of(&all, &all[1].path), REMOTE);
        assert_eq!(key_of(&all, "/gone"), "/gone");
        assert_eq!(lead_path(&all, &all[1].path), "/code/dray");
        assert_eq!(lead_path(&all, "/gone"), "/gone");
    }

    #[test]
    fn every_machines_scratch_tasks_are_one_heading() {
        assert_eq!(
            key_of(&[], "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3"),
            NO_PROJECT_KEY
        );
        assert_eq!(
            lead_path(&[], "dray://vps1/root/.dray/scratch/2026-12-07-a1b2c3"),
            NO_PROJECT_KEY
        );
    }

    #[test]
    fn a_new_task_lands_on_the_newest_pick_still_reachable() {
        let (here, there) = (here(), there());
        let newer = Project {
            last_selected: "2026-09-01T00:00:00.000Z".into(),
            ..there
        };
        let all = [&here, &newer];
        let no = |_: &str| false;
        assert_eq!(at(last_used(&all, |_| true, no)), Some(newer.path.as_str()));
        assert_eq!(at(last_used(&all, |s| s == LOCAL, no)), Some(here.path.as_str()));
        assert_eq!(
            at(last_used(&all, no, no)),
            Some(newer.path.as_str()),
            "nothing is reachable"
        );
        assert_eq!(
            at(last_used(&all, no, |s| s == "box")),
            Some(here.path.as_str()),
            "off Cloud where it can be"
        );
        assert_eq!(at(last_used(&all, no, |_| true)), Some(newer.path.as_str()));
        assert_eq!(at(last_used(&[], |_| true, no)), None);
    }

    #[test]
    fn the_next_checkout_wraps_and_skips_a_machine_that_dropped() {
        let third = checkout(&qualify("/srv/dray", "rack"), Some(REMOTE));
        let (here, there) = (here(), there());
        let all = [&here, &there, &third];
        assert_eq!(at(next_checkout(&all, &here.path, |_| true)), Some(there.path.as_str()));
        assert_eq!(at(next_checkout(&all, &third.path, |_| true)), Some(here.path.as_str()));
        assert_eq!(
            at(next_checkout(&all, &here.path, |s| s != "box")),
            Some(third.path.as_str())
        );
        assert_eq!(at(next_checkout(&[&here], &here.path, |_| true)), None);
        assert_eq!(at(next_checkout(&[&here, &there], &here.path, |s| s == LOCAL)), None);
    }

    #[test]
    fn a_sole_server_is_named_and_several_are_not() {
        let (here, there) = (here(), there());
        assert_eq!(sole_server(&[&there]), Some("box"));
        assert_eq!(sole_server(&[&here, &there]), None);
    }

    #[test]
    fn a_later_copy_takes_its_siblings_space_and_keeps_its_own() {
        let filed = Project {
            space: Some("Work".into()),
            ..here()
        };
        let own = Project {
            space: Some("Play".into()),
            ..checkout("/exp/dray", Some(REMOTE))
        };
        let spaces: Vec<_> = arrange(&[filed, there(), own], &[])
            .into_iter()
            .map(|p| p.space)
            .collect();
        assert_eq!(spaces, [Some("Work".into()), Some("Work".into()), Some("Play".into())]);
        assert_eq!(arrange(&[here()], &[])[0].space, None);
    }

    #[test]
    fn an_attach_pick_belongs_to_its_project() {
        let all = [here(), there()];
        let pick = attach_pick(REMOTE, "devbox");
        assert_eq!(key_of(&all, &pick), REMOTE);
        assert_eq!(paths(&checkouts_of(&all, &pick)), [&all[0].path, &all[1].path]);
    }

    #[test]
    fn the_readers_order_leads_and_an_unnamed_project_goes_last() {
        let paths = [
            "/work/api",
            "/work/web",
            "/me/blog",
            "/me/scratch",
            "dray://vps/root/app",
        ];
        let merged = paths.map(|p| checkout(p, None));
        let arranged = |order: &[&str]| {
            let order: Vec<String> = order.iter().map(|p| p.to_string()).collect();
            let all = arrange(&merged, &order);
            all.into_iter().map(|p| p.path).collect::<Vec<_>>()
        };
        assert_eq!(arranged(&[]), paths);
        let dragged = [paths[4], paths[0], paths[1], paths[2], paths[3]];
        assert_eq!(arranged(&dragged), dragged);
        assert_eq!(
            arranged(&[paths[4], "/work/api"]),
            [paths[4], "/work/api", "/work/web", "/me/blog", "/me/scratch"]
        );
    }

    #[test]
    fn a_move_steps_its_own_server_to_follow_the_same_neighbour() {
        let at = |paths: &[&str]| paths.iter().map(|p| checkout(p, None)).collect::<Vec<_>>();
        let raw = at(&["/a", "/b", "/c", "dray://box/x"]);
        let drawn = at(&["/a", "dray://box/x", "/b", "/c"]);
        // Past a project of another machine: here it moves, there nothing does.
        let (order, step_by) = step(&drawn, &raw, "/b", -1);
        assert_eq!(order, ["/a", "/b", "dray://box/x", "/c"]);
        assert_eq!(step_by, 0);
        assert_eq!(step(&drawn, &raw, "/c", -1).1, -1);
        assert_eq!(
            step(&drawn, &raw, "/a", -1),
            (drawn.iter().map(|p| p.path.clone()).collect(), 0)
        );
        // Another client arranged the server's own list the other way about.
        let other = at(&["/c", "/b", "/a"]);
        assert_eq!(step(&at(&["/a", "/b", "/c"]), &other, "/c", -1).1, 2);
    }

    #[test]
    fn one_servers_answer_replaces_its_share_in_place() {
        let (mac, box_) = ("dray://mac/mac", "dray://box/box");
        let place = |id: &str| ["mac", "box"].iter().position(|s| *s == id);
        let merged =
            |held: &[&'static str], server, fresh: &[&'static str]| merge(held, server, fresh.to_vec(), |p| p, place);
        let answers = [(LOCAL, "/here"), ("mac", mac), ("box", box_)];
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]] {
            let all = order.iter().fold(Vec::new(), |held, i| {
                let (server, path) = answers[*i];
                merged(&held, server, &[path])
            });
            assert_eq!(all, ["/here", mac, box_], "whichever server answers last");
        }
        let held = ["/here", mac, box_];
        let two = "dray://mac/mac-two";
        assert_eq!(merged(&held, "mac", &[two, mac]), ["/here", two, mac, box_]);
        assert_eq!(merged(&held, "mac", &[]), ["/here", box_]);
        let odd = "dray://odd/odd";
        assert_eq!(
            merged(&["/here", odd], "box", &[box_]),
            ["/here", box_, odd],
            "one not listed is last"
        );
    }
}
