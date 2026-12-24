//! Which repos the rows' pull request marks are read for, and when they are
//! read again (`App.tsx`, around `usePrMarks`).

use std::collections::HashSet;

use ui_base::App;
use ui_base::dray_core::store::SessionIndexItem;
use ui_prs::Watch;

use crate::scope::Scope;
use crate::{State, state};

/// Whose repos are read: the live list's as the space and the filter leave it,
/// and every spawned task's wherever the reader is, since its pull request
/// turning ready is said in the chat that started it. The history costs no
/// reads: what is already held still draws there.
fn wanted(app: &App) -> Watch {
    let scope = Scope::of(app);
    let live = app.store.sessions.iter().filter(|i| !i.archived);
    let spawned = |i: &&SessionIndexItem| i.parent_session_id.as_ref().is_some_and(|p| *p != i.session_id);
    let background = distinct(live.clone().filter(spawned).map(|i| i.project_path.as_str()));
    let shown = live.map(|i| i.project_path.as_str());
    let shown = shown.filter(|p| !state(app).settled && scope.shows(p));
    Watch {
        paths: distinct(shown.chain(background.iter().map(String::as_str))),
        background,
        listed: Vec::new(),
    }
}

fn distinct<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    paths.filter(|p| seen.insert(*p)).map(Into::into).collect()
}

/// Reads the marks of what is now on screen. Call it whenever the list, the
/// view, the space or the project filter has moved.
pub fn follow(app: &mut App) {
    let watch = wanted(app);
    if state(app).watching.as_ref() != Some(&watch) {
        app.part_mut::<State>().watching = Some(watch.clone());
        ui_prs::watch_as(app, "sidebar", watch);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::Sidebar;
    use ui_base::rune::Tx;
    use ui_base::store::fixture::{project, session};
    use ui_base::{Part, json};

    /// The app, and the repos it has read since last asked.
    fn app() -> (App, impl Fn() -> Vec<String>) {
        let mut app = App::bare();
        Sidebar.init(&mut app);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let answers = [
            "pr_marks",
            "get_session_by_id",
            "mark_session_read",
            "set_session_flags",
            "set_last_selected_project",
            "list_projects",
        ];
        app.answer_with(&answers, move |cmd, args| {
            if cmd == "pr_marks" {
                log.lock().unwrap().push(args["cwd"].as_str().unwrap().to_string());
            }
            Ok(match cmd {
                "set_session_flags" => json!({ "sessionId": args["sessionId"] }),
                "pr_marks" | "list_projects" => json!([]),
                _ => json!(null),
            })
        });
        let at = |id: &str, path: &str, parent: Option<&str>| {
            let mut item = session(id, id, "2026-01-01T00:00:00Z");
            item.project_path = path.into();
            item.parent_session_id = parent.map(Into::into);
            item
        };
        let mut work = project("/work");
        work.space = Some("Work".into());
        app.store.projects = vec![work, project("/me")];
        app.store.sessions = vec![
            at("a", "/work", None),
            at("b", "/me", None),
            at("kid", "/bot", Some("chat")),
        ];
        let take = move || {
            let mut out = std::mem::take(&mut *asked.lock().unwrap());
            out.sort();
            out
        };
        (app, take)
    }

    #[test]
    fn the_repos_on_screen_are_read_and_every_spawned_tasks() {
        let (mut app, _) = app();
        app.prefs.set("ade.space", json!("Work"));
        assert_eq!(wanted(&app).paths, ["/work", "/bot"]);
        assert_eq!(wanted(&app).background, ["/bot"]);
        app.part_mut::<State>().settled = true;
        assert_eq!(wanted(&app).paths, ["/bot"]);
    }

    #[test]
    fn coming_back_from_the_settled_list_reads_the_live_ones_again() {
        let (mut app, read) = app();
        app.part_mut::<State>().settled = true;
        follow(&mut app);
        assert_eq!(read(), ["/bot"]);
        crate::settle(&mut app, "a", false, &mut Tx::default());
        assert_eq!(read(), ["/me", "/work"]);
    }

    #[test]
    fn a_step_of_the_filter_reads_what_it_brings_up() {
        let (mut app, read) = app();
        app.prefs.set("ade.projectFilter", json!("/work"));
        follow(&mut app);
        assert_eq!(read(), ["/bot", "/work"]);
        crate::filter::change(&mut app, None);
        assert_eq!(read(), ["/me"]);
    }

    #[test]
    fn a_repo_is_read_as_it_comes_on_screen_and_not_for_every_event() {
        let (mut app, read) = app();
        follow(&mut app);
        assert_eq!(read(), ["/bot", "/me", "/work"]);
        follow(&mut app);
        assert!(read().is_empty());
    }
}
