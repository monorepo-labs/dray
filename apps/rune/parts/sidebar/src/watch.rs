//! Which repos the rows' pull request marks are read for, and when they are
//! read again (`App.tsx`, around `usePrMarks`).

use std::collections::HashSet;

use ui_base::dray_core::store::SessionStatus;
use ui_base::{App, Value};
use ui_prs::Watch;

use crate::projects::scope;
use crate::{State, current, state};

/// Whose repos are read: the live list's as the space and the filter leave it,
/// and every spawned task's wherever the reader is, since its pull request
/// turning ready is said in the chat that started it. The history costs no
/// reads: what is already held still draws there.
fn wanted(app: &App) -> Watch {
    let scope = scope(app);
    let live = app.store.sessions.iter().filter(|i| !i.archived);
    let spawned = |i: &&_| {
        let i: &ui_base::dray_core::store::SessionIndexItem = i;
        i.parent_session_id.as_ref().is_some_and(|p| *p != i.session_id)
    };
    let background = distinct(live.clone().filter(spawned).map(|i| i.project_path.as_str()));
    let shown = live.map(|i| i.project_path.as_str());
    let shown = shown.filter(|p| !state(app).settled && scope.holds(p));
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
        ui_prs::watch(app, watch);
    }
}

/// Reads them again as the open task's turn ends, and at once where an agent
/// says mid-turn that it changed a pull request.
pub fn heard(app: &mut App, name: &str, payload: &Value) {
    let event = &payload["payload"];
    if name == "agent_event" && event["type"] == "repo_changed" && event["pullRequest"] == true {
        let id = payload["sessionId"].as_str().unwrap_or_default();
        match app.store.session(id).map(|i| i.project_path.clone()) {
            Some(repo) => ui_prs::refresh_repo(app, &repo),
            None => ui_prs::refresh_after_write(app),
        }
    }
    let open = current(app).map(String::from);
    let busy = open
        .as_ref()
        .is_some_and(|id| app.store.status_of(id) == SessionStatus::InProgress);
    let was = std::mem::replace(&mut app.part_mut::<State>().turn, (open.clone(), busy));
    // The same task's, or stepping off a running one would read as its end.
    if was == (open, true) && !busy {
        ui_prs::refresh(app);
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
        app.answer_with(&["pr_marks"], move |_, args| {
            log.lock().unwrap().push(args["cwd"].as_str().unwrap().to_string());
            Ok(json!([]))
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
    fn a_repo_is_read_as_it_comes_on_screen_and_not_for_every_event() {
        let (mut app, read) = app();
        follow(&mut app);
        assert_eq!(read(), ["/bot", "/me", "/work"]);
        follow(&mut app);
        assert!(read().is_empty());
    }

    #[test]
    fn the_end_of_the_open_turn_reads_again_and_stepping_off_one_does_not() {
        let (mut app, read) = app();
        follow(&mut app);
        read();
        let say = |app: &mut App, id: &str, status: &str| {
            let event = json!({ "sessionId": id, "status": status, "modified": null });
            app.store.event("session_status", &event);
            Sidebar.event("session_status", &event, app, &mut Tx::default());
        };
        app.nav.page = ui_base::Page::Task;
        app.nav.session = Some("a".into());
        say(&mut app, "a", "in_progress");
        app.nav.session = Some("b".into());
        say(&mut app, "b", "idle");
        assert!(read().is_empty());
        app.nav.session = Some("a".into());
        say(&mut app, "a", "in_progress");
        say(&mut app, "a", "completed");
        assert_eq!(read(), ["/bot", "/me", "/work"]);
    }

    #[test]
    fn an_agents_own_pull_request_reads_its_repo_alone() {
        let (mut app, read) = app();
        follow(&mut app);
        read();
        let mut say = |pull: bool| {
            let event = json!({ "sessionId": "b", "payload": { "type": "repo_changed", "pullRequest": pull } });
            Sidebar.event("agent_event", &event, &mut app, &mut Tx::default());
        };
        say(false);
        assert!(read().is_empty());
        say(true);
        assert_eq!(read(), ["/me"]);
    }
}
