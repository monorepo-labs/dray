//! The projects as every list reads them (`orderProjects` in `lib/space.ts`,
//! `inheritSpaces` in `lib/projectGroups.ts`).

use std::collections::HashMap;

use dray_core::projects::Project;

/// What makes two checkouts one project: the repo, or the path where it has none.
pub fn key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// Puts `projects` in the reader's own `order`, the paths it doesn't name after
/// the ones it does, and files each clone nobody filed with its siblings.
pub fn arrange(projects: &mut [Project], order: &[String]) {
    projects.sort_by_key(|p| order.iter().position(|path| *path == p.path).unwrap_or(order.len()));
    let mut spaces: HashMap<String, String> = HashMap::new();
    for project in projects.iter() {
        if let Some(space) = project.space.as_ref().filter(|s| !s.is_empty()) {
            spaces.entry(key(project).into()).or_insert_with(|| space.clone());
        }
    }
    for project in projects
        .iter_mut()
        .filter(|p| p.space.as_ref().is_none_or(String::is_empty))
    {
        project.space = spaces.get(key(project)).cloned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::project;

    fn checkout(path: &str, remote: Option<&str>, space: Option<&str>) -> Project {
        let mut p = project(path);
        (p.remote, p.space) = (remote.map(Into::into), space.map(Into::into));
        p
    }

    fn arranged(mut projects: Vec<Project>, order: &[&str]) -> Vec<(String, Option<String>)> {
        arrange(&mut projects, &order.iter().map(|o| o.to_string()).collect::<Vec<_>>());
        projects.into_iter().map(|p| (p.path, p.space)).collect()
    }

    fn paths(projects: Vec<Project>, order: &[&str]) -> Vec<String> {
        arranged(projects, order).into_iter().map(|(path, _)| path).collect()
    }

    /// `orderProjects` in `space.test.ts`.
    #[test]
    fn a_path_the_order_does_not_name_keeps_its_place_after_the_rest() {
        let all = || ["/a", "/b", "dray://s/c", "/d"].map(project).to_vec();
        assert_eq!(paths(all(), &[]), ["/a", "/b", "dray://s/c", "/d"]);
        assert_eq!(paths(all(), &["dray://s/c", "/b"]), ["dray://s/c", "/b", "/a", "/d"]);
        assert_eq!(paths(all(), &["/gone", "/d"]), ["/d", "/a", "/b", "dray://s/c"]);
    }

    /// `inheritSpaces` in `projectGroups.test.ts`.
    #[test]
    fn a_clone_nobody_filed_takes_its_siblings_space_and_its_own_wins() {
        let repo = Some("github.com/a/dray");
        let all = vec![
            checkout("dray://box/dray", repo, None),
            checkout("/dray", repo, Some("Work")),
            checkout("dray://vps/dray", repo, Some("Home")),
            checkout("/notes", None, None),
        ];
        let spaces: Vec<_> = arranged(all, &[]).into_iter().map(|(_, space)| space).collect();
        assert_eq!(
            spaces,
            [Some("Work".into()), Some("Work".into()), Some("Home".into()), None]
        );
    }
}
