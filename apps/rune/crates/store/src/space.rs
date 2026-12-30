//! Spaces: a tag on a project or a bot, and what each one shows (`space.ts`).

use std::collections::HashMap;

use dray_core::bots::Bot;
use dray_core::projects::Project;
use dray_core::store::SessionIndexItem;

use crate::bots;
use crate::place;
use crate::project::{filed, key};

/// Where the space that is up is kept.
pub const SPACE_KEY: &str = "ade.space";
/// Where the reader's own list of spaces is kept. A space is made before it
/// holds anything, and one no project names has nowhere else to live.
pub const SPACE_LIST_KEY: &str = "ade.spaces";

/// The names projects and bots are filed under.
fn tags<'a>(projects: &'a [Project], bots: &'a [Bot]) -> impl Iterator<Item = &'a str> {
    projects.iter().filter_map(filed).chain(bots.iter().filter_map(of_bot))
}

/// Every space there is: the `declared` ones as the reader arranged them, then
/// names only a project or a bot carries, sorted so attaching one moves nothing.
pub fn names(projects: &[Project], bots: &[Bot], declared: &[String]) -> Vec<String> {
    let mut tagged: Vec<&str> = tags(projects, bots).collect();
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
pub fn active<'a>(projects: &[Project], bots: &[Bot], stored: Option<&'a str>, declared: &[String]) -> Option<&'a str> {
    let exists = |s: &&str| tags(projects, bots).any(|t| t == *s) || declared.iter().any(|d| d == s);
    stored.filter(|s| !s.is_empty()).filter(exists)
}

/// The projects a space holds. `None` is every project.
pub fn holds(projects: &[Project], space: Option<&str>) -> Vec<Project> {
    let ours = |p: &&Project| space.is_none() || p.space.as_deref() == space;
    projects.iter().filter(ours).cloned().collect()
}

/// The space a bot is filed in.
pub fn of_bot(bot: &Bot) -> Option<&str> {
    bot.space.as_deref().filter(|s| !s.is_empty())
}

/// Whether `space` shows what is filed under `own`: a bot, or a session that
/// goes with one. Filed under none, it shows with every space up at once alone.
pub fn holds_own(own: Option<&str>, space: Option<&str>) -> bool {
    space.is_none() || own == space
}

/// The space of each session that goes where a bot does: the bot's chat and all
/// it started, whatever project they are in. The rest go by project.
pub fn homes<'a>(bots: &'a [Bot], items: &[&'a SessionIndexItem]) -> HashMap<&'a str, Option<&'a str>> {
    if bots.is_empty() {
        return HashMap::new();
    }
    let by_id: HashMap<&str, &SessionIndexItem> = items.iter().map(|i| (i.session_id.as_str(), *i)).collect();
    let find = |id: &str| by_id.get(id).copied();
    let home = |i: &&'a SessionIndexItem| Some((i.session_id.as_str(), of_bot(bots::owner_by(bots, i, find)?)));
    items.iter().filter_map(home).collect()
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

    fn bot(space: Option<&str>) -> Bot {
        let bot = serde_json::json!({ "id": "b", "name": "B", "path": "/bots/b", "created": "", "space": space });
        serde_json::from_value(bot).expect("a bot")
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn tags_and_declared_names_are_one_set_declared_first() {
        assert_eq!(names(&projects(), &[], &[]), ["Personal", "Work"]);
        assert_eq!(
            names(&projects(), &[], &list(&["Work", "Side"])),
            ["Work", "Side", "Personal"]
        );
        let mixed = ["beta", "Alpha", "alpha", "Beta"].map(|s| filed_at(s, Some(s)));
        assert_eq!(names(&mixed, &[], &[]), ["alpha", "Alpha", "beta", "Beta"]);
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
        assert_eq!(active(&projects(), &[], Some("Work"), &[]), Some("Work"));
        assert_eq!(active(&projects(), &[], Some("Gone"), &[]), None);
        assert_eq!(
            active(&projects(), &[], Some("Side"), &list(&["Side"])),
            Some("Side"),
            "empty is a space"
        );
        assert_eq!(active(&projects(), &[], None, &[]), None);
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

    #[test]
    fn a_space_only_a_bot_names_is_one_too() {
        assert_eq!(names(&[], &[bot(Some("Lab"))], &[]), ["Lab"]);
        assert_eq!(active(&[], &[bot(Some("Lab"))], Some("Lab"), &[]), Some("Lab"));
        assert!(names(&[], &[bot(None)], &[]).is_empty());
    }

    #[test]
    fn a_bot_shows_in_its_space_and_one_in_none_under_all_alone() {
        let shows = |own, space| holds_own(of_bot(&bot(own)), space);
        assert!(shows(Some("Work"), Some("Work")) && !shows(Some("Work"), Some("Personal")));
        assert!(!shows(None, Some("Work")) && !shows(Some(""), Some("Work")));
        assert!(shows(Some("Work"), None) && shows(None, None));
    }

    #[test]
    fn a_bots_sessions_go_with_it_whatever_their_project() {
        let item = |id: &str, cwd: &str, parent: Option<&str>| SessionIndexItem {
            cwd: cwd.into(),
            project_path: cwd.into(),
            parent_session_id: parent.map(Into::into),
            ..crate::fixture::session(id, id, "2026-01-01T00:00:00Z")
        };
        let items = [
            item("chat", "/bots/b", None),
            item("task", "/work/api", Some("chat")),
            item("sub", "/me/blog", Some("task")),
            item("own", "/work/api", None),
        ];
        let items: Vec<_> = items.iter().collect();
        let bots = [bot(Some("Personal"))];
        let homes = homes(&bots, &items);
        for id in ["chat", "task", "sub"] {
            assert_eq!(homes.get(id), Some(&Some("Personal")), "{id}");
        }
        assert_eq!(homes.get("own"), None);
        assert_eq!(super::homes(&[bot(None)], &items).get("task"), Some(&None));
        assert!(super::homes(&[], &items).is_empty());
    }
}
