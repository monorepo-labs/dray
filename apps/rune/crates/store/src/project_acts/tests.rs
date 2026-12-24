use super::*;
use crate::fixture::run;
use crate::index::Server;

fn project(path: &str, picked: &str, space: Option<&str>) -> Value {
    json!({
        "path": path, "name": path, "space": space, "lastSelected": picked,
        "remote": path.contains("dray").then_some("github.com/a/dray"),
    })
}

fn store() -> Store {
    let mut store = Store::default();
    store.land_projects(json!([
        project("/web", "2026-01-02T00:00:00.000Z", Some("Work")),
        project("/dray", "2026-01-03T00:00:00.000Z", None),
    ]));
    store
}

fn branches(current: &str, dirty: u32) -> Value {
    json!({ "current": current, "branches": ["main", "x"], "remoteBranches": [], "defaultBase": null, "dirty": dirty })
}

fn paths(store: &Store) -> Vec<&str> {
    store.projects.iter().map(|p| p.path.as_str()).collect()
}

fn vps(up: bool) -> Server {
    Server {
        id: "vps".into(),
        name: "VPS".into(),
        up,
        on: true,
        ..Server::default()
    }
}

#[test]
fn the_first_list_picks_the_newest_and_a_later_one_leaves_the_pick() {
    let mut store = store();
    assert_eq!(store.project.as_deref(), Some("/dray"));
    store.event(
        "projects_changed",
        &json!([project("/new", "2027-01-01T00:00:00.000Z", None)]),
    );
    assert_eq!(paths(&store), ["/new"]);
    assert_eq!(store.project.as_deref(), Some("/dray"));
}

#[test]
fn picking_a_project_stamps_it_here_and_there() {
    let mut store = store();
    let effects = store.select_project(Some("/web"));
    let (calls, _) = run(&mut store, effects, |_, cmd, _| match cmd {
        "list_branches" => Ok(branches("main", 0)),
        _ => Err("offline".into()),
    });
    assert_eq!(
        calls,
        [
            r#"list_branches {"cwd":"/web"}"#,
            r#"set_last_selected_project {"path":"/web"}"#
        ]
    );
    assert_eq!(store.branches.list.as_ref().unwrap().current.as_deref(), Some("main"));
    assert_eq!(project::last_selected(&store.projects).unwrap().path, "/web");
    store.select_project(None);
    assert_eq!((store.project.clone(), store.branches.list.clone()), (None, None));
}

#[test]
fn a_pick_that_names_no_folder_reads_and_stamps_nothing() {
    let mut store = store();
    assert!(
        store
            .select_project(Some("/home/me/.dray/scratch/2026-12-07-a1b2c3"))
            .is_empty()
    );
    assert_eq!(store.project.as_deref(), Some(path::NO_PROJECT_KEY));
    assert!(
        store
            .select_project(Some(&path::attach_pick("github.com/a/dray", "vps")))
            .is_empty()
    );
    store.new_task();
    assert!(
        store
            .project
            .as_deref()
            .is_some_and(|p| path::attach_remote(p).is_some())
    );
    store.select_project(Some("/bots/b"));
    store.new_task();
    assert_eq!(store.project.as_deref(), Some("/dray"), "a bot's folder is no project");
}

#[test]
fn a_removed_project_hands_the_pick_to_the_newest_left() {
    let mut store = store();
    let effects = store.remove_project("/dray");
    let left = json!([project("/web", "2026-01-02T00:00:00.000Z", None)]);
    run(&mut store, effects, |_, cmd, _| {
        if cmd == "remove_project" {
            Ok(left.clone())
        } else {
            Ok(branches("main", 0))
        }
    });
    assert_eq!(paths(&store), ["/web"]);
    assert_eq!(store.project.as_deref(), Some("/web"));
    let effects = store.remove_project("/web");
    let (_, said) = run(&mut store, effects, |_, _, _| Err("no".into()));
    assert_eq!(said, ["fail: no"]);
    assert_eq!(store.project.as_deref(), Some("/web"));
}

#[test]
fn a_space_is_filed_on_every_machine_that_has_the_project_and_is_up() {
    for (up, want) in [(true, 2), (false, 1)] {
        let mut store = store();
        store.servers = vec![vps(up)];
        store.land_projects_of("vps", json!([project("dray://vps/dray", "", None)]));
        let effects = store.set_project_space("/dray", Some("Play"));
        let (calls, _) = run(&mut store, effects, |server, _, _| {
            Ok(match server {
                "vps" => json!([project("dray://vps/dray", "", Some("Play"))]),
                _ => json!([project("/web", "", Some("Work")), project("/dray", "", Some("Play"))]),
            })
        });
        assert_eq!(calls.len(), want);
        assert!(
            store
                .projects
                .iter()
                .filter(|p| p.path != "/web")
                .all(|p| p.space.as_deref() == Some("Play"))
        );
    }
}

#[test]
fn a_move_is_drawn_and_kept_at_once_and_told_to_its_server() {
    let mut store = store();
    let effects = store.move_project("/dray", -1);
    assert_eq!(paths(&store), ["/dray", "/web"]);
    let (calls, said) = run(&mut store, effects, |_, _, _| Err("no".into()));
    assert_eq!(calls, [r#"move_project {"delta":-1,"path":"/dray"}"#]);
    assert_eq!(said, [r#"keep ade.projectOrder ["/dray","/web"]"#, "fail: no"]);
}

#[test]
fn a_space_is_renamed_everywhere_or_says_where_it_was_not() {
    let mut store = store();
    store.servers = vec![vps(false)];
    store.land_projects_of("vps", json!([project("dray://vps/app", "", Some("Work"))]));
    let effects = store.retag_space("Work", Some("Job"));
    let (calls, said) = run(&mut store, effects, |_, _, _| unreachable!());
    assert!(calls.is_empty());
    assert_eq!(
        said,
        [
            "fail: VPS is disconnected and holds projects in this space. Reconnect it first.",
            "done false"
        ]
    );

    store.servers[0].up = true;
    let effects = store.retag_space("Work", Some("Job"));
    let (calls, said) = run(&mut store, effects, |server, _, _| match server {
        "vps" => Err("full".into()),
        _ => Ok(json!([project("/web", "", Some("Job"))])),
    });
    assert_eq!(calls.len(), 2);
    assert_eq!(said, ["fail: Could not update the space on VPS: full", "done false"]);

    let effects = store.retag_space("Work", None);
    let (_, said) = run(&mut store, effects, |server, _, _| match server {
        "vps" => Ok(json!([project("dray://vps/app", "", None)])),
        _ => Ok(json!([project("/web", "", Some("Job"))])),
    });
    assert_eq!(said, ["done true"]);
}

#[test]
fn a_clean_tree_switches_and_a_dirty_one_waits_for_the_readers_word() {
    let mut store = store();
    store.branches.list = Some(serde_json::from_value(branches("main", 0)).unwrap());
    assert!(store.select_branch("main").is_empty());
    let effects = store.select_branch("x");
    let (calls, _) = run(&mut store, effects, |_, cmd, _| {
        Ok(branches(if cmd == "list_branches" { "main" } else { "x" }, 0))
    });
    assert_eq!(
        calls[1],
        r#"checkout_branch {"branch":"x","cwd":"/dray","stash":false}"#
    );
    assert_eq!(store.branches.list.as_ref().unwrap().current.as_deref(), Some("x"));

    let effects = store.select_branch("main");
    let (calls, _) = run(&mut store, effects, |_, _, _| Ok(branches("x", 3)));
    assert_eq!(calls.len(), 1);
    assert_eq!(store.branches.pending.as_deref(), Some("main"));
    let effects = store.checkout("main", true);
    let (_, said) = run(&mut store, effects, |_, _, _| Err("a.rs would be overwritten".into()));
    assert_eq!(said, ["fail: a.rs would be overwritten"]);
    assert_eq!(store.branches.pending, None);
}

#[test]
fn branches_read_for_a_project_since_left_are_dropped() {
    let mut store = store();
    let effects = store.read_branches();
    store.select_project(Some("/web"));
    run(&mut store, effects, |_, _, _| Ok(branches("old", 0)));
    assert_eq!(store.branches.list, None);
}

#[test]
fn the_last_projects_branches_stay_until_the_next_ones_land() {
    let mut store = store();
    let effects = store.select_project(Some("/web"));
    run(&mut store, effects, |_, _, _| Ok(branches("main", 0)));
    assert!(
        store
            .select_project(Some("/web"))
            .iter()
            .all(|e| !matches!(e, Effect::Ask(a) if a.cmd == "list_branches"))
    );
    let effects = store.select_project(Some("/dray"));
    assert_eq!(store.branches.list.as_ref().unwrap().current.as_deref(), Some("main"));
    let (_, said) = run(&mut store, effects, |_, cmd, _| match cmd {
        "list_branches" => Err("no".into()),
        _ => Ok(Value::Null),
    });
    assert_eq!(
        (said, store.branches.list.clone()),
        (vec!["fail: no".to_string()], None)
    );
}

#[test]
fn a_space_borrowed_by_a_machine_that_is_down_holds_nothing_up() {
    let mut store = Store {
        servers: vec![vps(false)],
        ..Store::default()
    };
    let remote = |path: &str, space| {
        let mut p = project(path, "", space);
        p["remote"] = "github.com/a/dray".into();
        p
    };
    store.merge_projects(LOCAL, json!([remote("/dray", Some("Work"))]));
    store.merge_projects("vps", json!([remote("dray://vps/dray", None)]));
    assert_eq!(
        store.projects[1].space.as_deref(),
        Some("Work"),
        "drawn in its sibling's"
    );
    let effects = store.retag_space("Work", None);
    assert!(effects.iter().all(|e| matches!(e, Effect::Ask(_))));
}
