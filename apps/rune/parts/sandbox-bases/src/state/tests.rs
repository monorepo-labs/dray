use serde_json::json;
use ui_base::fixture;

use super::*;
use crate::{SandboxBases, page};

fn base(repo: &str, more: Value) -> Value {
    let mut v = json!({ "repo": repo, "status": "ready", "snapshot": "s" });
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn app(list: Value) -> App {
    let mut app = App::bare();
    app.use_parts(&[&SandboxBases]);
    fixture::world(&mut app);
    answer(&mut app, list);
    mounted(&mut app, "boat");
    app
}

fn answer(app: &mut App, list: Value) {
    app.answers(&[
        ("boat_bases", list),
        ("boat_base_log", json!("said")),
        ("boat_base_save_setup", json!(null)),
        ("boat_base_build", json!({})),
        ("boat_base_reveal", json!({ "KEY": "v" })),
    ]);
}

fn auto() -> Value {
    json!([base(
        "acme/web",
        json!({ "auto": { "every": "daily", "day": 0, "minute": 0 } })
    )])
}

// serverUpdate.test.ts, invokeNewer
#[test]
fn an_unknown_command_is_a_server_too_old_and_the_rest_its_own_words() {
    assert_eq!(fail(&json!("unknown command: boat_connect")), Fail::TooOld);
    let refused = json!("Boat refused the key");
    assert_eq!(fail(&refused), Fail::Said("Boat refused the key".into()));
}

#[test]
fn a_timer_from_before_the_section_left_is_not_the_one_after() {
    let mut app = app(auto());
    let first = bases(&mut app).accounts["boat"].turn;
    assert_eq!(bases(&mut app).accounts["boat"].every, Some(30_000));
    unmounted(&mut app, "boat");
    mounted(&mut app, "boat");
    assert_ne!(bases(&mut app).accounts["boat"].turn, first);
}

#[test]
fn a_log_goes_with_the_build_it_was_opened_from() {
    let failed = json!([base("acme/web", json!({ "status": "failed" }))]);
    let mut app = app(failed);
    watch(&mut app, "boat", "acme/web");
    read_log(&mut app, "boat", "acme/web", "install", "Install log".into());
    changed(&mut app);
    let text = |app: &mut App| log_mut(app).and_then(|l| l.text.clone());
    assert_eq!(text(&mut app).as_deref(), Some("said"));
    answer(&mut app, json!([base("acme/web", json!({}))]));
    changed(&mut app);
    assert!(log_mut(&mut app).is_none());
}

#[test]
fn a_base_this_build_cannot_read_leaves_the_rest_and_never_opens_blank() {
    let mut app = app(json!([
        base("acme/new", json!({ "job": "polish" })),
        base("acme/web", json!({}))
    ]));
    let repos: Vec<_> = bases(&mut app).accounts["boat"]
        .bases
        .iter()
        .map(|b| b.repo.clone())
        .collect();
    assert_eq!(repos, ["acme/web"]);
    page::open(&mut app, "boat", "acme/new");
    let page = bases(&mut app).page.as_ref().unwrap();
    assert!(page.held() && page.error.is_some());
}

#[test]
fn building_closes_the_page_and_shows_the_build() {
    let mut app = app(auto());
    page::open(&mut app, "boat", "acme/web");
    page::save(&mut app, true);
    assert!(bases(&mut app).page.is_none());
    assert_eq!(bases(&mut app).watching, Some(("boat".into(), "acme/web".into())));
}
