//! What these tabs do to spaces and projects (`App.tsx`, `useSessions.ts`).

use rune::Tx;
use serde_json::{Value, json};
use ui_base::dray_core::projects::Project;
use ui_base::store::{LOCAL, Store};
use ui_base::{Action, App, Reply, error_text};

use crate::space::{inherit_spaces, move_by, order_projects, project_key, space_names, split_path};

/// Spaces declared here. Membership is a tag on the project; a space with
/// nothing in it has nowhere else to live.
const DECLARED: &str = "ade.spaces";
const ACTIVE: &str = "ade.space";
const ORDER: &str = "ade.projectOrder";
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
pub fn rename(app: &mut App, from: String, to: String) {
    retag(app, from, Some(to));
}

/// Removes a space and files its projects under none.
pub fn remove(app: &mut App, name: String) {
    retag(app, name, None);
}

/// The tags move first, and what is kept here follows only once they have: a
/// list claiming a rename its projects never took is one nothing could explain.
fn retag(app: &mut App, from: String, to: Option<String>) {
    let (old, new) = (from.clone(), to.clone());
    let moved = move |store: &mut Store, then| store.retag_space(&old, new.as_deref(), then);
    app.chats_then(moved, move |app, went, tx| match went {
        true => follow(app, &from, to, tx),
        false => say_refusal(app, went, tx),
    });
}

/// Everything kept on this device under the old name.
fn follow(app: &mut App, from: &str, to: Option<String>, tx: &mut Tx) {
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
        match to {
            Some(to) => app.prefs.set(ACTIVE, json!(to)),
            None => app.act(Action::LeaveSpace, tx),
        }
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
                    .is_none_or(|server| app.machines.servers.connected(server)))
    });
    let mut paths: Vec<String> = copies.map(|p| p.path.clone()).collect();
    paths.reverse();
    file(app, paths, space);
}

fn file(app: &mut App, mut left: Vec<String>, space: Option<String>) {
    let Some(path) = left.pop() else { return };
    let args = json!({ "path": path, "space": space });
    app.call("set_project_space", args, move |app, reply, tx| {
        land(app, &path, reply, tx);
        file(app, left, space);
    });
}

/// Detaches a project. Its tasks keep their own paths and stay in the sidebar.
pub fn remove_project(app: &mut App, path: &str) {
    app.chats_then(
        |store, then| store.remove_project(path, then),
        |app, went, tx| say_refusal(app, went, tx),
    );
}

/// Why the server would not, where it said.
fn say_refusal(app: &mut App, went: bool, tx: &mut Tx) {
    if !went && let Some(why) = app.store.error.take() {
        app.act(Action::Notice(why), tx);
    }
}

/// Where a bot's tasks in a project start. `None` is the project's own machine.
pub fn set_runs_on(app: &mut App, path: &str, runs_on: Option<&str>) {
    let args = json!({ "path": path, "runsOn": runs_on });
    let of = path.to_string();
    app.call("set_project_runs_on", args, move |app, reply, tx| {
        land(app, &of, reply, tx)
    });
}

/// What the server `path` is on answered: its own projects, and no other's.
fn land(app: &mut App, path: &str, reply: Reply, tx: &mut Tx) {
    match reply {
        Ok(list) => app.land_projects(split_path(path).0.unwrap_or(LOCAL), list),
        Err(e) => app.act(Action::Notice(error_text(&e)), tx),
    }
}

/// Moves a project, in the order the whole app draws. `writing` is let go once
/// its server has answered.
pub fn move_project(app: &mut App, path: &str, delta: isize, writing: impl Send + 'static) {
    let moved = |store: &mut Store, then| store.move_project(path, delta, then);
    app.chats_then(moved, move |app, went, tx| {
        drop(writing);
        say_refusal(app, went, tx);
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
    use std::collections::HashMap;
    use ui_base::fixture::{self, DRAY, SITE};
    use ui_base::servers::fixture::server_json;

    fn world(answers: &[(&str, Value)]) -> App {
        let mut app = App::with_parts(&[&SettingsSpaces]);
        fixture::world(&mut app);
        let cmds: Vec<&str> = answers.iter().map(|(cmd, _)| *cmd).collect();
        let all: HashMap<_, _> = answers.iter().map(|(cmd, v)| (cmd.to_string(), v.clone())).collect();
        app.answer_everywhere(&cmds, move |cmd, _| Ok(all[cmd].clone()));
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
        app.prefs.set("ade.projectFilter", DRAY);
        app.prefs.set(
            SPLITS,
            json!([{ "id": "a", "space": "Work" }, { "id": "b", "space": null }]),
        );
        rename(&mut app, "Work".into(), "Job".into());
        assert_eq!(spaces(&app), ["Job", "Side"]);
        assert_eq!(app.prefs.str(ACTIVE), Some("Job"));
        assert_eq!(app.prefs.str("ade.projectFilter"), Some(DRAY));
        let groups = app.prefs.get(SPLITS).unwrap();
        assert_eq!(
            (&groups[0]["space"], &groups[1]["space"]),
            (&json!("Job"), &Value::Null)
        );
    }

    #[test]
    fn a_rename_is_asked_of_every_machine_up_and_keeps_each_ones_projects() {
        let mut app = world(&[("retag_space", list(&[(DRAY, Some("Job"))]))]);
        let off = server_json("off", json!({ "status": "disconnected" }));
        let machines = json!([server_json("mini", json!({})), off]);
        app.server_event("servers_changed", machines, &mut Tx::default());
        for at in ["mini", "off"] {
            let path = format!("dray://{at}/dray");
            app.store.land_projects_of(at, list(&[(&path, Some("Side"))]));
        }
        rename(&mut app, "Work".into(), "Job".into());
        let paths: Vec<_> = app.store.projects.iter().map(|p| p.path.as_str()).collect();
        assert!(paths.contains(&"dray://off/dray"), "{paths:?}");
        assert!(!paths.contains(&"dray://mini/dray"), "its own answer holds: {paths:?}");
    }

    #[test]
    fn a_rename_onto_another_space_is_one_space() {
        let mut app = world(&[("retag_space", list(&[]))]);
        app.prefs.set(DECLARED, names(&["Work", "Side"]));
        rename(&mut app, "Work".into(), "Side".into());
        assert_eq!(spaces(&app), ["Side"]);
    }

    #[test]
    fn removing_the_space_in_force_leaves_it() {
        let mut app = App::with_parts(&[&SettingsSpaces, &Said]);
        fixture::world(&mut app);
        app.answers(&[("retag_space", list(&[(DRAY, None)]))]);
        app.prefs.set(DECLARED, names(&["Side", "Work"]));
        app.prefs.set(ACTIVE, "Work");
        remove(&mut app, "Side".into());
        assert!(!app.part_mut::<Notes>().0.contains(&"left".into()), "another stays put");
        remove(&mut app, "Work".into());
        assert!(spaces(&app).is_empty());
        assert_eq!(app.part_mut::<Notes>().0, ["left"]);
    }

    #[test]
    fn a_removed_project_hands_the_pick_on_without_stamping_it() {
        let mut app = world(&[("remove_project", list(&[(SITE, None)]))]);
        app.store.project = Some(DRAY.into());
        // `set_last_selected_project` has no answer here, so asking would say so.
        remove_project(&mut app, DRAY);
        assert_eq!(app.store.project.as_deref(), Some(SITE));
        assert_eq!(app.store.error, None);
    }

    /// Nothing answers `retag_space` here, so it fails.
    #[test]
    fn a_refused_retag_leaves_the_record_alone() {
        let mut app = world(&[]);
        app.prefs.set(DECLARED, names(&["Work"]));
        remove(&mut app, "Work".into());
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
            let note = match action {
                Action::Notice(note) => note.clone(),
                Action::LeaveSpace => "left".into(),
                _ => return false,
            };
            app.part_mut::<Notes>().0.push(note);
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
        crate::servers::event("servers_changed", &down, &mut app);
        app.store.land_projects(json!([project("/dray", Some("Work"))]));
        app.store
            .land_projects_of("box", json!([project("dray://box/dray", None)]));
        app.prefs.set(DECLARED, names(&["Work"]));
        rename(&mut app, "Work".into(), "Job".into());
        assert_eq!(spaces(&app), ["Job"]);
    }
}
