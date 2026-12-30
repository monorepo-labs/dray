use super::*;
use crate::Read;
use crate::fixture::run;
use crate::servers::Remote;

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
    // The first pick's read of its models.
    store.take_effects();
    store
}

fn paths(store: &Store) -> Vec<&str> {
    store.projects.iter().map(|p| p.path.as_str()).collect()
}

/// Knows the machine `vps`, connected or not.
fn vps(store: &mut Store, up: bool) {
    let remote = Remote {
        name: "VPS".into(),
        connected: up,
        ..Remote::default()
    };
    store.servers.remotes.insert("vps".into(), remote);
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
fn another_machine_answering_first_does_not_take_the_pick() {
    let mut store = Store::default();
    let newest = json!([project("dray://vps/api", "2027-01-01T00:00:00.000Z", None)]);
    store.land_read("vps", &Read::Projects, 0, Ok(newest));
    assert_eq!(store.project, None);
    let here = json!([project("/web", "2026-01-02T00:00:00.000Z", None)]);
    store.land_read(LOCAL, &Read::Projects, 0, Ok(here));
    assert_eq!(store.project.as_deref(), Some("/web"));
}

#[test]
fn picking_a_project_stamps_it_here_and_there() {
    let mut store = store();
    store.look(crate::Looking::default(), time::millis("2026-02-01T00:00:00Z"));
    store.select_project(Some("/web"));
    let (calls, said) = run(&mut store, |_, _, _| Err("offline".into()));
    assert_eq!(calls, [r#"set_last_selected_project {"path":"/web"}"#]);
    assert!(said.is_empty());
    assert_eq!(project::last_selected(&store.projects).unwrap().path, "/web");
    store.select_project(None);
    assert_eq!(store.project, None);
}

#[test]
fn a_pick_that_names_no_project_stamps_nothing() {
    let mut store = store();
    store.select_project(Some("/home/me/.dray/scratch/2026-12-07-a1b2c3"));
    assert_eq!(store.project.as_deref(), Some(place::NO_PROJECT_KEY));
    let pick = place::attach_pick("github.com/a/dray", "vps");
    store.select_project(Some(&pick));
    store.new_task();
    assert_eq!(store.project.as_ref(), Some(&pick));
    store.land_bots(json!([{ "id": "b", "name": "Bot", "path": "/bots/b", "created": "" }]));
    store.select_project(Some("/bots/b"));
    let (calls, _) = run(&mut store, |_, _, _| Ok(json!([])));
    assert!(!calls.iter().any(|c| c.contains("set_last_selected_project")));
    store.new_task();
    assert_eq!(store.project.as_deref(), Some("/dray"), "a bot's folder is no project");
}

#[test]
fn a_removed_project_hands_the_pick_to_the_newest_left() {
    let mut store = store();
    store.remove_project("/dray", Box::new(|_, _| {}));
    let left = json!([project("/web", "2026-01-02T00:00:00.000Z", None)]);
    run(&mut store, |_, cmd, _| {
        if cmd == "remove_project" {
            Ok(left.clone())
        } else {
            Ok(Value::Null)
        }
    });
    assert_eq!(paths(&store), ["/web"]);
    assert_eq!(store.project.as_deref(), Some("/web"));
    store.remove_project("/web", Box::new(|_, _| {}));
    let (_, said) = run(&mut store, |_, _, _| Err("no".into()));
    assert_eq!(said, ["error: no"]);
    assert_eq!(store.project.as_deref(), Some("/web"));
}

#[test]
fn a_space_is_filed_on_every_machine_that_has_the_project_and_is_up() {
    for (up, want) in [(true, 2), (false, 1)] {
        let mut store = store();
        vps(&mut store, up);
        store.land_projects_of("vps", json!([project("dray://vps/dray", "", None)]));
        store.set_project_space("/dray", Some("Play"));
        let (calls, _) = run(&mut store, |server, _, _| {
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
    store.move_project("/dray", -1, Store::followed(1));
    assert_eq!(paths(&store), ["/dray", "/web"]);
    let (calls, said) = run(&mut store, |_, _, _| Err("no".into()));
    assert_eq!(calls, [r#"move_project {"delta":-1,"path":"/dray"}"#]);
    assert_eq!(
        said,
        [
            r#"remember ade.projectOrder ["/dray","/web"]"#,
            "error: no",
            "done false"
        ]
    );
}

#[test]
fn a_space_is_renamed_everywhere_or_says_where_it_was_not() {
    let mut store = store();
    vps(&mut store, false);
    store.land_projects_of("vps", json!([project("dray://vps/app", "", Some("Work"))]));
    store.retag_space("Work", Some("Job"), Store::followed(1));
    let (calls, said) = run(&mut store, |_, _, _| unreachable!());
    assert!(calls.is_empty());
    assert_eq!(
        said,
        [
            "error: VPS is disconnected and holds projects or bots in this space. Reconnect it first.",
            "done false"
        ]
    );

    vps(&mut store, true);
    store.retag_space("Work", Some("Job"), Store::followed(1));
    let (calls, said) = run(&mut store, |server, _, _| match server {
        "vps" => Err("full".into()),
        _ => Ok(json!([project("/web", "", Some("Job"))])),
    });
    assert_eq!(calls.len(), 2);
    assert_eq!(said, ["error: Could not update the space on VPS: full", "done false"]);

    store.retag_space("Work", None, Store::followed(1));
    let (_, said) = run(&mut store, |server, _, _| match server {
        "vps" => Ok(json!([project("dray://vps/app", "", None)])),
        _ => Ok(json!([project("/web", "", Some("Job"))])),
    });
    assert_eq!(said, ["done true"]);
}

#[test]
fn a_space_borrowed_by_a_machine_that_is_down_holds_nothing_up() {
    let mut store = Store::default();
    vps(&mut store, false);
    let remote = |path: &str, space| {
        let mut p = project(path, "", space);
        p["remote"] = "github.com/a/dray".into();
        p
    };
    store.land_projects_of(LOCAL, json!([remote("/dray", Some("Work"))]));
    store.land_projects_of("vps", json!([remote("dray://vps/dray", None)]));
    assert_eq!(
        store.projects[1].space.as_deref(),
        Some("Work"),
        "drawn in its sibling's"
    );
    store.retag_space("Work", None, Store::followed(1));
    assert_eq!(store.error, None);
}

fn bot(path: &str, space: Option<&str>) -> Value {
    json!([{
        "id": path, "name": path, "path": path, "created": "2026-01-01T00:00:00.000Z",
        "space": space, "takesSpace": true,
    }])
}

fn filed(store: &Store) -> Vec<Option<&str>> {
    store.bots.iter().map(|b| b.space.as_deref()).collect()
}

#[test]
fn a_bot_is_filed_on_its_own_server_and_moves_with_its_space() {
    let mut store = store();
    vps(&mut store, true);
    store.land_read("vps", &Read::Bots, 0, Ok(bot("dray://vps/bots/ops", None)));
    let ops = store.bots[0].clone();
    store.set_bot_space(&ops, Some("Work"));
    let (calls, _) = run(&mut store, |_, _, _| Ok(Value::Null));
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].contains("vps") && calls[0].contains("set_bot_space"),
        "{calls:?}"
    );
    assert_eq!(filed(&store), [Some("Work")]);

    store.set_bot_space(&ops, None);
    let (_, said) = run(&mut store, |_, _, _| Err("full".into()));
    assert_eq!((said.len(), filed(&store)), (1, vec![Some("Work")]));

    store.retag_space("Work", Some("Job"), Store::followed(1));
    assert!(store.retagging);
    let same = |server: &str, _: &str, _: &Value| match server {
        "vps" => Ok(json!([])),
        _ => Ok(json!([project("/web", "", Some("Job"))])),
    };
    let (_, said) = run(&mut store, same);
    assert_eq!(
        (said, filed(&store)),
        (vec!["done true".to_string()], vec![Some("Job")])
    );
    assert!(!store.retagging);

    // Its machine down, a bot holds the space as a project does.
    vps(&mut store, false);
    store.retag_space("Job", None, Store::followed(2));
    let (calls, said) = run(&mut store, |_, _, _| unreachable!());
    assert!(
        calls.is_empty() && said[0].starts_with("error: VPS is disconnected"),
        "{said:?}"
    );
}
