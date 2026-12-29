//! Spaces: a tag on a project, and what each one shows (`space.ts`).

use dray_core::projects::Project;

use crate::place;
use crate::project::{filed, key};

/// Where the space that is up is kept.
pub const SPACE_KEY: &str = "ade.space";
/// Where the reader's own list of spaces is kept. A space is made before it
/// holds anything, and one no project names has nowhere else to live.
pub const SPACE_LIST_KEY: &str = "ade.spaces";

/// Every space there is: the `declared` ones as the reader arranged them, then
/// names only a project carries, sorted so attaching one moves nothing.
pub fn names(projects: &[Project], declared: &[String]) -> Vec<String> {
    let mut tagged: Vec<&str> = projects.iter().filter_map(filed).collect();
    tagged.retain(|s| !declared.iter().any(|d| d == s));
    // By letter and not by code point, near enough to `localeCompare`: case
    // breaks a tie, lower first.
    tagged.sort_by(|a, b| {
        let fold = |s: &str| s.to_lowercase();
        fold(a).cmp(&fold(b)).then_with(|| b.cmp(a))
    });
    let mut all: Vec<String> = Vec::new();
    for name in declared.iter().map(String::as_str).chain(tagged) {
        if !all.iter().any(|held| held == name) {
            all.push(name.into());
        }
    }
    all
}

/// `names` with `name` stepped `delta` places. Off either end changes nothing.
pub fn shift(names: &[String], name: &str, delta: isize) -> Vec<String> {
    let mut next = names.to_vec();
    let from = names.iter().position(|n| n == name);
    if let Some(from) = from
        && let Some(to) = from.checked_add_signed(delta).filter(|to| *to < names.len())
    {
        let moved = next.remove(from);
        next.insert(to, moved);
    }
    next
}

/// The space in force: a stored name since removed is every project.
pub fn active<'a>(projects: &[Project], stored: Option<&'a str>, declared: &[String]) -> Option<&'a str> {
    let exists = |s: &&str| {
        let tagged = projects.iter().filter_map(filed).any(|t| t == *s);
        tagged || declared.iter().any(|d| d == s)
    };
    stored.filter(|s| !s.is_empty()).filter(exists)
}

/// The projects a space holds. `None` is every project.
pub fn holds(projects: &[Project], space: Option<&str>) -> Vec<Project> {
    let ours = |p: &&Project| space.is_none() || p.space.as_deref() == space;
    projects.iter().filter(ours).cloned().collect()
}

/// A machine picked without the project goes where the project's checkouts do.
fn is_of(project: &Project, path: &str) -> bool {
    project.path == path || place::attach_remote(path) == Some(key(project))
}

/// Whether a session belongs to what the reader is looking at. One under a
/// project nobody attached shows under no space; one with no project, in all.
pub fn shows(projects: &[Project], space: Option<&str>, project_path: &str) -> bool {
    space.is_none()
        || place::is_scratch(project_path)
        || projects
            .iter()
            .any(|p| is_of(p, project_path) && p.space.as_deref() == space)
}

/// The one space a session is filed in.
pub fn of<'a>(projects: &'a [Project], project_path: &str) -> Option<&'a str> {
    if place::is_scratch(project_path) {
        return None;
    }
    let held = projects.iter().filter(|p| is_of(p, project_path));
    held.into_iter().find_map(filed)
}

/// Whether a session may be announced. An unknown project is refused while a
/// space is up: a notice names the session out loud, and not knowing where it
/// is filed is never knowing it is filed here.
pub fn allows(projects: &[Project], space: Option<&str>, project_path: Option<&str>) -> bool {
    space.is_none() || project_path.is_some_and(|p| !p.is_empty() && shows(projects, space, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::project;
    use crate::place::attach_pick;

    fn filed_at(path: &str, space: Option<&str>) -> Project {
        Project {
            space: space.map(Into::into),
            ..project(path)
        }
    }

    fn projects() -> Vec<Project> {
        vec![
            filed_at("/work/api", Some("Work")),
            filed_at("/work/web", Some("Work")),
            filed_at("/me/blog", Some("Personal")),
            filed_at("/me/scratch", None),
        ]
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn tags_and_declared_names_are_one_set_declared_first() {
        assert_eq!(names(&projects(), &[]), ["Personal", "Work"]);
        assert_eq!(
            names(&projects(), &list(&["Work", "Side"])),
            ["Work", "Side", "Personal"]
        );
        let mixed = ["beta", "Alpha", "alpha", "Beta"].map(|s| filed_at(s, Some(s)));
        assert_eq!(names(&mixed, &[]), ["alpha", "Alpha", "beta", "Beta"]);
    }

    #[test]
    fn a_space_steps_one_place_and_never_off_either_end() {
        let names = list(&["Work", "Side", "Personal"]);
        assert_eq!(shift(&names, "Side", -1), ["Side", "Work", "Personal"]);
        assert_eq!(shift(&names, "Side", 1), ["Work", "Personal", "Side"]);
        assert_eq!(shift(&names, "Work", -1), names);
        assert_eq!(shift(&names, "Personal", 1), names);
        assert_eq!(shift(&names, "Gone", 1), names);
    }

    #[test]
    fn a_stored_space_that_is_gone_is_every_project() {
        assert_eq!(active(&projects(), Some("Work"), &[]), Some("Work"));
        assert_eq!(active(&projects(), Some("Gone"), &[]), None);
        assert_eq!(
            active(&projects(), Some("Side"), &list(&["Side"])),
            Some("Side"),
            "empty is a space"
        );
        assert_eq!(active(&projects(), None, &[]), None);
    }

    #[test]
    fn a_space_holds_its_own_projects_and_none_holds_all() {
        let held = holds(&projects(), Some("Work"));
        assert_eq!(
            held.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(),
            ["/work/api", "/work/web"]
        );
        assert_eq!(holds(&projects(), None).len(), 4);
        assert!(holds(&projects(), Some("Side")).is_empty());
    }

    #[test]
    fn a_session_filed_elsewhere_or_nowhere_is_hidden() {
        let p = projects();
        assert!(shows(&p, Some("Work"), "/work/api"));
        assert!(!shows(&p, Some("Work"), "/me/blog"));
        assert!(!shows(&p, Some("Work"), "/me/scratch"));
        assert!(shows(&p, None, "/elsewhere"));
    }

    #[test]
    fn a_scratch_task_shows_in_every_space() {
        let scratch = "/home/me/.dray/scratch/2026-12-07-plan-the-launch-a1b2c3";
        assert!(shows(&[], Some("work"), scratch));
        assert!(!shows(&[], Some("work"), "/home/me/app"));
    }

    #[test]
    fn a_session_is_filed_in_one_space() {
        let p = projects();
        assert_eq!(of(&p, "/work/api"), Some("Work"));
        assert_eq!(of(&p, "/me/blog"), Some("Personal"));
        assert_eq!(of(&p, "/me/scratch"), None);
        assert_eq!(of(&p, "/elsewhere"), None);
    }

    #[test]
    fn a_session_nobody_can_place_is_not_announced_under_a_space() {
        let p = projects();
        assert!(!allows(&p, Some("Work"), None));
        assert!(!allows(&p, Some("Work"), Some("/me/blog")));
        assert!(allows(&p, Some("Work"), Some("/work/api")));
        assert!(allows(&p, None, None));
    }

    #[test]
    fn an_attach_pick_is_filed_with_its_project() {
        let p = [Project {
            remote: Some("github.com/a/api".into()),
            ..filed_at("/work/api", Some("Work"))
        }];
        let pick = attach_pick("github.com/a/api", "devbox");
        assert!(shows(&p, Some("Work"), &pick));
        assert!(!shows(&p, Some("Home"), &pick));
        assert!(!shows(&p, Some("Work"), &attach_pick("github.com/a/other", "devbox")));
        assert_eq!(of(&p, &pick), Some("Work"));
    }
}
