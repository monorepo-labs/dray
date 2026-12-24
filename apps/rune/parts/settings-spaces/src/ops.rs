//! What these tabs do to spaces and projects (`App.tsx`, `useSessions.ts`).

use rune::Tx;
use serde_json::{Value, json};
use ui_base::dray_core::projects::Project;
use ui_base::store::Store;
use ui_base::{Action, App, Reply, error_text};

use crate::servers;
use crate::space::{inherit_spaces, move_by, order_projects, project_key, space_names, split_path};

/// Spaces declared here. Membership is a tag on the project; a space with
/// nothing in it has nowhere else to live.
const DECLARED: &str = "ade.spaces";
const ACTIVE: &str = "ade.space";
const ORDER: &str = "ade.projectOrder";
const FILTER: &str = "ade.projectFilter";
const SPLITS: &str = "ade.splitGroups";

fn strings(app: &App, key: &str) -> Vec<String> {
    let held = app.prefs.get(key).and_then(Value::as_array);
    held.into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(Into::into))
        .collect()
}

/// Every space, in the order the switcher walks them.
pub fn spaces(app: &App) -> Vec<String> {
    space_names(&app.store.projects, &strings(app, DECLARED))
}

/// Every project as the reader ordered them, filed where any copy of it is.
pub fn projects(app: &App) -> Vec<Project> {
    inherit_spaces(order_projects(&app.store.projects, &strings(app, ORDER)))
}

/// Declares a space.
pub fn create(app: &mut App, name: String) {
    let mut declared = strings(app, DECLARED);
    if !declared.contains(&name) {
        declared.push(name);
        app.prefs.set(DECLARED, declared);
    }
}

/// Steps a space. The whole list goes down, since order is the declared list
/// and a name only a tag carries has no place in it until now.
pub fn move_space(app: &mut App, name: &str, delta: isize) {
    let next = move_by(&spaces(app), name, delta);
    app.prefs.set(DECLARED, next);
}

/// Renames a space wherever it is written down.
pub fn rename(app: &mut App, from: String, to: String, tx: &mut Tx) {
    retag(app, from, Some(to), tx);
}

/// Removes a space and files its projects under none.
pub fn remove(app: &mut App, name: String, tx: &mut Tx) {
    retag(app, name, None, tx);
}

/// The tags move first, and what is kept here follows only once they have: a
/// list claiming a rename its projects never took is one nothing could explain.
fn retag(app: &mut App, from: String, to: Option<String>, tx: &mut Tx) {
    let mut holders = app.store.space_holders(&from).into_iter();
    if let Some(server) = holders.find(|s| servers::cut_off(app, s)) {
        let name = servers::name(app, server);
        let why = format!("{name} is disconnected and holds projects in this space. Reconnect it first.");
        return app.act(Action::Notice(why), tx);
    }
    let args = json!({ "from": from, "to": to });
    app.call("retag_space", args, move |app, reply, tx| match reply {
        Ok(list) => {
            app.store.land_projects(list);
            follow(app, &from, to);
        }
        Err(e) => {
            let why = format!("Could not update the space on {}: {}", servers::here(), error_text(&e));
            app.act(Action::Notice(why), tx);
        }
    });
}

/// Everything kept on this device under the old name.
fn follow(app: &mut App, from: &str, to: Option<String>) {
    let mut declared: Vec<String> = Vec::new();
    for name in strings(app, DECLARED) {
        let name = if name == from { to.clone() } else { Some(name) };
        declared.extend(name.filter(|n| !declared.contains(n)));
    }
    app.prefs.set(DECLARED, declared);
    // Left under the old name they would vanish, and come back under a later
    // space that happened to take it.
    if let Some(mut groups) = app.prefs.get(SPLITS).and_then(Value::as_array).cloned() {
        for group in groups.iter_mut().filter(|g| g["space"] == from) {
            group["space"] = json!(to);
        }
        app.prefs.set(SPLITS, groups);
    }
    let args = json!({ "from": from, "to": to });
    app.call("browser_profile_space_rename", args, |_, _, _| {});
    if app.prefs.str(ACTIVE) == Some(from) {
        if to.is_none() {
            app.prefs.set(FILTER, Value::Null);
        }
        app.prefs.set(ACTIVE, json!(to));
    }
}

/// Files a project on every machine that has a copy of it, one after another:
/// each answer is its server's whole list, and two would race.
pub fn set_project_space(app: &mut App, path: &str, space: Option<String>) {
    let all = &app.store.projects;
    let Some(picked) = all.iter().find(|p| p.path == path) else {
        return;
    };
    let copies = all.iter().filter(|p| {
        p.path == path
            || (project_key(p) == project_key(picked)
                && split_path(&p.path)
                    .0
                    .is_none_or(|server| servers::connected(app, server)))
    });
    let mut paths: Vec<String> = copies.map(|p| p.path.clone()).collect();
    paths.reverse();
    file(app, paths, space);
}

fn file(app: &mut App, mut left: Vec<String>, space: Option<String>) {
    let Some(path) = left.pop() else { return };
    let args = json!({ "path": path, "space": space });
    app.call("set_project_space", args, move |app, reply, tx| {
        land(app, reply, tx);
        file(app, left, space);
    });
}

/// Detaches a project. Its tasks keep their own paths and stay in the sidebar.
pub fn remove_project(app: &mut App, path: &str) {
    app.call("remove_project", json!({ "path": path }), land);
}

/// Where a bot's tasks in a project start. `None` is the project's own machine.
pub fn set_runs_on(app: &mut App, path: &str, runs_on: Option<&str>) {
    let args = json!({ "path": path, "runsOn": runs_on });
    app.call("set_project_runs_on", args, land);
}

fn land(app: &mut App, reply: Reply, tx: &mut Tx) {
    match reply {
        Ok(list) => app.store.land_projects(list),
        Err(e) => app.act(Action::Notice(error_text(&e)), tx),
    }
}

/// Moves a project, in the order the whole app draws. `writing` is let go once
/// its server has answered.
pub fn move_project(app: &mut App, path: &str, delta: isize, writing: impl Send + 'static) {
    let moved = |store: &mut Store, then| store.move_project(path, delta, then);
    app.chats_then(moved, move |app, went, tx| {
        drop(writing);
        if !went && let Some(why) = app.store.error.take() {
            app.act(Action::Notice(why), tx);
        }
    });
}

/// The profile a space's tasks open pages in. `None` follows Settings › Browser.
pub fn set_profile(app: &mut App, space: &str, profile: Option<&str>) {
    let args = json!({ "space": space, "profile": profile });
    app.call("browser_profile_space", args, |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("browser_profile_space: {}", error_text(&e));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsSpaces;
    use ui_base::fixture::{self, DRAY, SITE};

    fn world(answers: &[(&str, Value)]) -> App {
        let mut app = App::with_parts(&[&SettingsSpaces]);
        fixture::world(&mut app);
        app.answers(answers);
        app
    }

    fn list(rows: &[(&str, Option<&str>)]) -> Value {
        let rows = rows
            .iter()
            .map(|(path, space)| json!({ "path": path, "name": path, "space": space, "lastSelected": "" }));
        Value::Array(rows.collect())
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_made_space_is_declared_once() {
        let mut app = world(&[]);
        create(&mut app, "Work".into());
        create(&mut app, "Work".into());
        assert_eq!(spaces(&app), ["Work"]);
    }

    #[test]
    fn a_rename_moves_everything_kept_under_the_old_name() {
        let mut app = world(&[("retag_space", list(&[(DRAY, Some("Job"))]))]);
        app.prefs.set(DECLARED, names(&["Work", "Side"]));
        app.prefs.set(ACTIVE, "Work");
        app.prefs.set(FILTER, DRAY);
        app.prefs.set(
            SPLITS,
            json!([{ "id": "a", "space": "Work" }, { "id": "b", "space": null }]),
        );
        rename(&mut app, "Work".into(), "Job".into(), &mut Tx::default());
        assert_eq!(spaces(&app), ["Job", "Side"]);
        assert_eq!(app.prefs.str(ACTIVE), Some("Job"));
        assert_eq!(app.prefs.str(FILTER), Some(DRAY));
        let groups = app.prefs.get(SPLITS).unwrap();
        assert_eq!(
            (&groups[0]["space"], &groups[1]["space"]),
            (&json!("Job"), &Value::Null)
        );
    }

    #[test]
    fn a_rename_onto_another_space_is_one_space() {
        let mut app = world(&[("retag_space", list(&[]))]);
        app.prefs.set(DECLARED, names(&["Work", "Side"]));
        rename(&mut app, "Work".into(), "Side".into(), &mut Tx::default());
        assert_eq!(spaces(&app), ["Side"]);
    }

    #[test]
    fn removing_the_space_in_force_shows_every_project() {
        let mut app = world(&[("retag_space", list(&[(DRAY, None)]))]);
        app.prefs.set(DECLARED, names(&["Work"]));
        app.prefs.set(ACTIVE, "Work");
        app.prefs.set(FILTER, DRAY);
        remove(&mut app, "Work".into(), &mut Tx::default());
        assert!(spaces(&app).is_empty());
        assert_eq!((app.prefs.str(ACTIVE), app.prefs.str(FILTER)), (None, None));
    }

    /// Nothing answers `retag_space` here, so it fails.
    #[test]
    fn a_refused_retag_leaves_the_record_alone() {
        let mut app = world(&[]);
        app.prefs.set(DECLARED, names(&["Work"]));
        remove(&mut app, "Work".into(), &mut Tx::default());
        assert_eq!(spaces(&app), ["Work"]);
    }

    #[test]
    fn a_move_is_drawn_at_once_and_asked_of_the_server() {
        let mut app = world(&[("move_project", list(&[(SITE, None), (DRAY, None)]))]);
        move_project(&mut app, DRAY, 1, ());
        let drawn: Vec<_> = projects(&app).into_iter().map(|p| p.path).collect();
        assert_eq!(drawn, [SITE, DRAY]);
        assert_eq!(app.store.projects[0].path, SITE);
    }

    struct Said;

    #[derive(Default)]
    struct Notes(Vec<String>);

    impl ui_base::Part for Said {
        fn id(&self) -> &'static str {
            "said"
        }

        fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
            let Action::Notice(note) = action else { return false };
            app.part_mut::<Notes>().0.push(note.clone());
            true
        }
    }

    #[test]
    fn a_move_the_server_refuses_is_said() {
        let mut app = App::with_parts(&[&SettingsSpaces, &Said]);
        fixture::world(&mut app);
        app.answer_with(&["move_project"], |_, _| Err(json!("no room")));
        let mut rt = ui_base::offscreen(app);
        move_project(&mut rt.state, DRAY, 1, ());
        rt.frame(0.1);
        assert_eq!(rt.state.part_mut::<Notes>().0, ["no room"]);
    }

    #[test]
    fn a_space_borrowed_by_a_machine_that_is_down_holds_nothing_up() {
        let project = |path: &str, space: Option<&str>| json!({ "path": path, "name": "dray", "space": space, "lastSelected": "", "remote": "github.com/a/dray" });
        let mut app = world(&[("retag_space", json!([project("/dray", Some("Job"))]))]);
        let down = json!([{ "id": "box", "name": "Box", "status": "offline" }]);
        servers::event("servers_changed", &down, &mut app);
        app.store.land_projects(json!([project("/dray", Some("Work"))]));
        app.store
            .land_projects_of("box", json!([project("dray://box/dray", None)]));
        app.prefs.set(DECLARED, names(&["Work"]));
        rename(&mut app, "Work".into(), "Job".into(), &mut Tx::default());
        assert_eq!(spaces(&app), ["Job"]);
    }
}
