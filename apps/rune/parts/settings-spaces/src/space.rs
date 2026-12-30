//! Spaces as names and tags (`lib/space.ts`), and the paths a project carries.

use ui_base::dray_core::bots::Bot;
use ui_base::dray_core::projects::Project;

/// Every space there is, in the order the switcher walks them. The reader's own
/// list leads as written; a name only a project's or a bot's tag carries was
/// filed on another machine and follows, sorted.
pub fn space_names(projects: &[Project], bots: &[Bot], declared: &[String]) -> Vec<String> {
    let mut tagged: Vec<&String> = projects
        .iter()
        .filter_map(|p| p.space.as_ref())
        .chain(bots.iter().filter_map(|b| b.space.as_ref()))
        .filter(|s| !s.is_empty() && !declared.contains(s))
        .collect();
    tagged.sort_by_cached_key(|s| collated(s));
    let mut names: Vec<String> = Vec::new();
    for name in declared.iter().chain(tagged) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// Where a name sorts as `localeCompare` has it: signs, digits, then letters
/// whatever their case, a capital after its small letter where all else ties.
fn collated(name: &str) -> (Vec<(usize, char)>, Vec<bool>) {
    const BEFORE_LETTERS: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";
    let place = |c: char| BEFORE_LETTERS.find(c).unwrap_or(BEFORE_LETTERS.len());
    let letters = name.chars().flat_map(char::to_lowercase);
    (
        letters.map(|c| (place(c), c)).collect(),
        name.chars().map(char::is_uppercase).collect(),
    )
}

/// The list with one name stepped `delta` places. Off either end changes nothing.
pub fn move_by(names: &[String], name: &str, delta: isize) -> Vec<String> {
    let mut next = names.to_vec();
    let Some(from) = names.iter().position(|n| n == name) else {
        return next;
    };
    if let Some(to) = from.checked_add_signed(delta).filter(|to| *to < names.len()) {
        let name = next.remove(from);
        next.insert(to, name);
    }
    next
}

/// Projects as the reader dragged them. One the order never named goes last.
pub fn order_projects(projects: &[Project], order: &[String]) -> Vec<Project> {
    let mut next = projects.to_vec();
    next.sort_by_key(|p| order.iter().position(|o| *o == p.path).unwrap_or(order.len()));
    next
}

/// What makes two checkouts one project: the repository, or the path alone.
pub fn project_key(project: &Project) -> &str {
    project.remote.as_deref().unwrap_or(&project.path)
}

/// A space is filed per checkout, so a copy attached after the filing takes the
/// first tag among its siblings. Its own wins.
pub fn inherit_spaces(projects: Vec<Project>) -> Vec<Project> {
    let filed = |key: &str| {
        let sibling = projects.iter().find(|p| p.space.is_some() && project_key(p) == key);
        sibling.and_then(|p| p.space.clone())
    };
    let spaces: Vec<_> = projects
        .iter()
        .map(|p| p.space.clone().or_else(|| filed(project_key(p))))
        .collect();
    let tagged = projects.into_iter().zip(spaces);
    tagged.map(|(p, space)| Project { space, ..p }).collect()
}

/// The server a path is on, `None` for this one, and the path there.
/// `dray://box/srv/proj` is `/srv/proj` on `box`.
pub fn split_path(path: &str) -> (Option<&str>, &str) {
    let Some(rest) = path.strip_prefix("dray://") else {
        return (None, path);
    };
    let at = rest.find('/').unwrap_or(rest.len());
    let (server, path) = rest.split_at(at);
    // A drive's path keeps its slash on the wire and sheds it here.
    let drive = path.as_bytes().get(2) == Some(&b':');
    (Some(server), if drive { &path[1..] } else { path })
}

/// A path as the list draws it, without the slash every one of them starts with.
pub fn display_path(path: &str) -> &str {
    let path = split_path(path).1;
    path.strip_prefix('/').unwrap_or(path)
}

/// `owner/name` for a repository on GitHub.
pub fn github_slug(remote: Option<&str>) -> Option<&str> {
    let host = remote?;
    let host = host.strip_prefix("www.").or(host.strip_prefix("ssh.")).unwrap_or(host);
    let slug = host.strip_prefix("github.com/")?;
    let (owner, name) = slug.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/')).then_some(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &str, space: Option<&str>) -> Project {
        Project {
            space: space.map(Into::into),
            ..ui_base::store::fixture::project(path)
        }
    }

    fn projects() -> Vec<Project> {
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

    fn paths(list: &[Project]) -> Vec<String> {
        list.iter().map(|p| p.path.clone()).collect()
    }

    #[test]
    fn lists_tags_and_declared_names_as_one_set_declared_first() {
        assert_eq!(space_names(&projects(), &[], &[]), names(&["Personal", "Work"]));
        assert_eq!(
            space_names(&projects(), &[], &names(&["Work", "Side"])),
            names(&["Work", "Side", "Personal"])
        );
    }

    #[test]
    fn sorts_undeclared_names_as_a_reader_would() {
        let sorted = ["_misc", "2nd", "apple", "Apple", "banana", "Zed"];
        let tagged: Vec<_> = sorted.iter().rev().map(|s| project(s, Some(s))).collect();
        assert_eq!(space_names(&tagged, &[], &[]), names(&sorted));
    }

    #[test]
    fn steps_a_space_one_place_and_refuses_to_fall_off_either_end() {
        let all = names(&["Work", "Side", "Personal"]);
        assert_eq!(move_by(&all, "Side", -1), names(&["Side", "Work", "Personal"]));
        assert_eq!(move_by(&all, "Side", 1), names(&["Work", "Personal", "Side"]));
        assert_eq!(move_by(&all, "Work", -1), all);
        assert_eq!(move_by(&all, "Personal", 1), all);
        assert_eq!(move_by(&all, "Gone", 1), all);
    }

    #[test]
    fn drops_the_leading_slash_and_nothing_else() {
        assert_eq!(display_path("/Users/y/proj"), "Users/y/proj");
        assert_eq!(display_path("C:/proj"), "C:/proj");
        assert_eq!(display_path("dray://box/srv/proj"), "srv/proj");
        assert_eq!(display_path("dray://box/C:/proj"), "C:/proj");
    }

    #[test]
    fn keeps_the_merged_order_when_nothing_is_stored() {
        assert_eq!(paths(&order_projects(&projects(), &[])), paths(&projects()));
    }

    #[test]
    fn a_remote_project_sits_where_it_was_dropped_and_an_unnamed_one_last() {
        let mut merged = projects();
        merged.push(project("dray://vps/root/app", None));
        let order = names(&["dray://vps/root/app", "/work/api"]);
        assert_eq!(
            paths(&order_projects(&merged, &order)),
            names(&[
                "dray://vps/root/app",
                "/work/api",
                "/work/web",
                "/me/blog",
                "/me/scratch"
            ])
        );
    }

    #[test]
    fn a_later_copy_takes_its_siblings_space_and_leaves_its_own_alone() {
        let copy = |path, space| Project {
            remote: Some("github.com/a/dray".into()),
            ..project(path, space)
        };
        let all = inherit_spaces(vec![
            copy("/dray", Some("Work")),
            copy("dray://box/dray", None),
            copy("/exp/dray", Some("Play")),
            project("/other", None),
        ]);
        let spaces: Vec<_> = all.iter().map(|p| p.space.as_deref()).collect();
        assert_eq!(spaces, [Some("Work"), Some("Work"), Some("Play"), None]);
    }

    #[test]
    fn names_a_repository_on_github_alone() {
        assert_eq!(github_slug(Some("github.com/a/b")), Some("a/b"));
        assert_eq!(github_slug(Some("ssh.github.com/a/b")), Some("a/b"));
        assert_eq!(github_slug(Some("gitlab.com/a/b")), None);
        assert_eq!(github_slug(Some("github.com/a/b/c")), None);
        assert_eq!(github_slug(None), None);
    }
}
