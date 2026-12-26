use std::sync::{Arc, Mutex};

use serde_json::json;
use ui_base::cloud::EnvEdit;
use ui_base::fixture;
use ui_base::servers::LOCAL;
use ui_base::servers::fixture::server_json;

use super::*;
use crate::{SandboxBases, page};

fn base(repo: &str, more: Value) -> Value {
    let mut v = json!({ "repo": repo, "status": "ready", "snapshot": "s" });
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn setup(install: &str, env: &str) -> Value {
    json!({ "branch": "main", "runtime": "", "install": install, "apps": [], "env": [env] })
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

/// Boat's key is on `vps`, which answers with `list`. Every call it hears is kept.
fn on_vps(list: Value) -> (App, Heard) {
    let mut app = App::bare();
    app.use_parts(&[&SandboxBases]);
    fixture::world(&mut app);
    app.answers(&[]);
    let heard = Heard::default();
    let seen = heard.clone();
    app.answer_elsewhere(move |server, cmd, args| {
        seen.lock().unwrap().push((server.into(), cmd.into(), args.clone()));
        match cmd {
            "sandbox_accounts" => Ok(json!([{ "id": "boat", "provider": "boat", "account": { "connected": true } }])),
            "boat_account" if args["provider"].is_null() => Ok(json!({ "connected": true })),
            "boat_bases" => Ok(list.clone()),
            "boat_home" => Err("unknown command: boat_home".into()),
            "boat_base_build" => Err("unknown command: boat_base_build".into()),
            _ => Ok(json!([])),
        }
    });
    let vps = server_json("vps", json!({ "release": "0.26.0" }));
    app.heard_from(LOCAL, "servers_changed", json!([vps]), &mut Tx::default());
    drop(app.cloud.refresh_sandboxes());
    (app, heard)
}

type Heard = Arc<Mutex<Vec<(String, String, Value)>>>;

#[test]
fn an_accounts_calls_go_to_the_server_holding_its_key() {
    let (mut app, heard) = on_vps(json!([base("acme/web", json!({}))]));
    mounted(&mut app, "boat");
    let account = &bases(&mut app).accounts["boat"];
    assert_eq!((account.server.as_str(), account.bases.len()), ("vps", 1));
    assert!(!account.upkeep(), "0.26.0 is from before updates");
    rebuild(&mut app, "boat", "acme/web");
    let too_old = Failure::TooOld { server: "vps".into() };
    assert_eq!(bases(&mut app).accounts["boat"].error, Some(too_old));
    assert!(heard.lock().unwrap().iter().any(|(_, cmd, _)| cmd == "boat_base_build"));
}

#[test]
fn news_of_a_base_counts_only_from_the_server_holding_it() {
    let (mut app, heard) = on_vps(json!([base("acme/web", json!({}))]));
    mounted(&mut app, "boat");
    let reads = |heard: &Heard| {
        heard
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, cmd, _)| cmd == "boat_bases")
            .count()
    };
    let before = reads(&heard);
    app.heard_from(LOCAL, "boat_bases_changed", Value::Null, &mut Tx::default());
    assert_eq!(reads(&heard), before);
    app.heard_from("vps", "boat_bases_changed", Value::Null, &mut Tx::default());
    assert_eq!(reads(&heard), before + 1);
}

#[test]
fn a_server_back_on_another_release_is_read_again() {
    let (mut app, heard) = on_vps(json!([base("acme/web", json!({}))]));
    mounted(&mut app, "boat");
    let before = heard.lock().unwrap().len();
    moved(&mut app, "boat");
    assert_eq!(heard.lock().unwrap().len(), before, "nothing moved");
    let vps = server_json("vps", json!({ "release": "0.40.0" }));
    app.heard_from(LOCAL, "servers_changed", json!([vps]), &mut Tx::default());
    moved(&mut app, "boat");
    assert!(heard.lock().unwrap().len() > before);
    assert!(bases(&mut app).accounts["boat"].upkeep());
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
    changed(&mut app, LOCAL);
    let text = |app: &mut App| log_mut(app).and_then(|l| l.text.clone());
    assert_eq!(text(&mut app).as_deref(), Some("said"));
    answer(&mut app, json!([base("acme/web", json!({}))]));
    changed(&mut app, LOCAL);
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

#[test]
fn a_link_back_reads_an_open_section_again_and_its_timer_goes_on() {
    let mut app = app(auto());
    app.answers(&[("boat_bases", Value::Null)]);
    bases(&mut app).accounts.get_mut("boat").unwrap().bases.clear();
    follow(&mut app, "boat");
    assert_eq!(bases(&mut app).accounts["boat"].every, None);
    answer(&mut app, auto());
    reconnected(&mut app);
    let account = &bases(&mut app).accounts["boat"];
    assert_eq!((account.bases.len(), account.every), (1, Some(30_000)));
}

fn unread(app: &mut App) {
    answer(app, json!([base("acme/web", json!({ "job": "polish" }))]));
    page::open(app, "boat", "acme/web");
    assert!(bases(app).page.as_ref().unwrap().held());
    answer(app, json!([base("acme/web", json!({ "setup": setup("make", "KEY") }))]));
}

#[test]
fn a_page_whose_first_read_failed_is_filled_before_it_can_be_saved() {
    let mut app = app(json!([]));
    unread(&mut app);
    reconnected(&mut app);
    let page = bases(&mut app).page.as_ref().unwrap();
    assert_eq!(page.install.text, "make");
    assert!(!page.held() && page.error.is_none());
}

#[test]
fn what_was_typed_before_the_first_read_keeps_the_rest_of_the_saved_setup() {
    let mut app = app(json!([]));
    unread(&mut app);
    let page = bases(&mut app).page.as_mut().unwrap();
    page.runtime = TextEdit::new("node 22");
    page.typed(page::Field::Runtime);
    page.add_env(vec![EnvEdit {
        name: "PORT".into(),
        value: Some("80".into()),
        sensitive: false,
    }]);
    changed(&mut app, LOCAL);
    reconnected(&mut app);
    let page = bases(&mut app).page.as_ref().unwrap();
    assert!(!page.held());
    let saved = page.setup();
    assert_eq!(
        (&saved["runtime"], &saved["install"]),
        (&json!("node 22"), &json!("make"))
    );
    assert_eq!(
        saved["env"],
        json!([{ "name": "PORT", "value": "80" }, { "name": "KEY", "value": null }])
    );
}

/// While Boat is being asked `cmd`, the reader goes back and opens the same repo on E2B.
struct Late(&'static str);

impl ui_base::Part for Late {
    fn id(&self) -> &'static str {
        "late"
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<ui_base::Work> {
        let e2b = args["provider"] == "e2b";
        let name = if e2b { "E2B_ONLY" } else { "BOAT_ONLY" };
        if cmd == self.0 && !e2b {
            page::close(app);
            page::open(app, "e2b", "acme/web");
        }
        let reply = match cmd {
            "boat_bases" => json!([base("acme/web", json!({ "setup": setup("make", name) }))]),
            "boat_base_reveal" => json!({ name: "secret" }),
            "boat_base_save_setup" => json!(null),
            _ => return None,
        };
        Some(Box::new(move || Ok(reply)))
    }
}

/// The page left up once Boat's reply to `cmd` lands after E2B's page opened.
fn overtaken(late: &'static [&'static dyn ui_base::Part], act: impl FnOnce(&mut App)) -> App {
    let mut app = App::bare();
    app.use_parts(late);
    page::open(&mut app, "boat", "acme/web");
    act(&mut app);
    let page = bases(&mut app).page.as_ref().expect("E2B's page stays up");
    let names: Vec<_> = page.env.iter().map(|v| v.name.text.as_str()).collect();
    assert_eq!((page.account.as_str(), names), ("e2b", vec!["E2B_ONLY"]));
    app
}

#[test]
fn a_late_setup_never_fills_another_accounts_page_on_the_same_repo() {
    overtaken(&[&Late("boat_bases")], |_| {});
}

#[test]
fn a_late_reveal_shows_nothing_on_another_accounts_page() {
    let mut app = overtaken(&[&Late("boat_base_reveal")], |app| page::reveal(app, "BOAT_ONLY"));
    assert!(bases(&mut app).page.as_ref().unwrap().shown.is_empty());
    page::reveal(&mut app, "E2B_ONLY");
    assert_eq!(bases(&mut app).page.as_ref().unwrap().env[0].value.text, "secret");
}

#[test]
fn a_late_save_never_closes_another_accounts_page() {
    overtaken(&[&Late("boat_base_save_setup")], |app| page::save(app, false));
}

/// Fix pressed on acme/web's one failed app, where `send_msg` answers `sent`.
fn fixed(sent: ui_base::Reply) -> (App, Vec<Value>) {
    let app = json!({ "name": "web", "path": "apps/web", "enabled": true, "build": "make", "test": "" });
    let failed = json!([{ "path": "apps/web", "error": "no cc" }]);
    let mut setup = setup("make", "KEY");
    setup["apps"] = json!([app]);
    let list = json!([base("acme/web", json!({ "setup": setup, "failedApps": failed }))]);
    let mut app = App::bare();
    fixture::world(&mut app);
    app.store.projects[0].remote = Some("github.com/acme/web".into());
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = calls.clone();
    app.answer_with(&["boat_bases", "list_models", "send_msg"], move |cmd, args| match cmd {
        "boat_bases" => Ok(list.clone()),
        "send_msg" => {
            heard.lock().unwrap().push(args.clone());
            sent.clone()
        }
        _ => Ok(json!([])),
    });
    page::open(&mut app, "boat", "acme/web");
    let row = bases(&mut app).page.as_ref().unwrap().apps[0].id;
    page::fix(&mut app, row);
    let calls = calls.lock().unwrap().clone();
    (app, calls)
}

#[test]
fn fix_starts_a_task_in_the_checkout_and_opens_it() {
    let (mut app, calls) = fixed(Ok(Value::Null));
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["cwd"], json!(app.store.projects[0].path));
    assert_eq!(calls[0]["isNewSession"], true);
    assert!(calls[0]["prompt"].as_str().unwrap().contains("no cc"));
    assert_eq!(app.nav.session.as_deref(), calls[0]["sessionId"].as_str());
    assert!(bases(&mut app).page.as_ref().unwrap().fixing.is_none());
}

#[test]
fn fix_stays_off_until_the_server_answers() {
    let (mut app, _) = fixed(ui_base::snapshot::WAITING);
    let page = bases(&mut app).page.as_ref().unwrap();
    assert_eq!(page.fixing.as_deref(), Some("apps/web"));
}

#[test]
fn a_fix_that_would_not_start_says_why_on_the_page() {
    let (mut app, _) = fixed(Err("Attach a project first.".into()));
    let page = bases(&mut app).page.as_ref().unwrap();
    assert!(page.fixing.is_none());
    assert_eq!(page.error, Some(Failure::Said("Error: Attach a project first.".into())));
}

#[test]
fn typing_in_a_hidden_value_ends_with_its_page() {
    use rune::{Key, KeyEvent, Mods, Runtime};

    let mut app = app(json!([base("acme/web", json!({ "setup": setup("make", "KEY") }))]));
    page::open(&mut app, "boat", "acme/web");
    app.stage((800.0, 1200.0), |app| {
        rune::col().size(800.0, 1200.0).children(crate::setup::draw(app))
    });
    let mut rt = ui_base::offscreen(app);
    rt.frame(0.1);
    let page = bases(&mut rt.state).page.as_ref().expect("the page is open");
    let id = page.env.iter().find(|v| v.saved).expect("a saved value").id;
    let dropped = |rt: &mut Runtime<App>| {
        let a = KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        };
        let mut dropped = false;
        rt.update(|app, tx| dropped = ui_vault::ends_with_field(app, &a, tx));
        dropped
    };
    rt.click(&format!("bases/env/{id}/value/text"));
    rt.frame(0.1);
    rt.frame(0.1);
    assert!(!dropped(&mut rt), "typed in the field");
    rt.update(|app, _| bases(app).page = None);
    rt.frame(0.1);
    rt.frame(0.1);
    assert!(dropped(&mut rt), "and not after it");
}

#[test]
fn a_log_and_a_pasted_env_are_in_the_boxes_that_scroll() {
    let mut app = app(json!([base("acme/web", json!({}))]));
    page::open(&mut app, "boat", "acme/web");
    app.stage((800.0, 600.0), |app| {
        rune::col().size(800.0, 600.0).children(crate::setup::draw(app))
    });
    let mut rt = ui_base::offscreen(app);
    let inside = |rt: &rune::Runtime<App>, scroller: &str, is: &dyn Fn(&rune::ElementInfo) -> bool| {
        let all = rt.elements();
        let of = all.iter().find(|e| e.key.as_deref() == Some(scroller)).expect("drawn");
        let found = all.iter().find(|e| is(e)).expect("drawn");
        found.path.starts_with(&format!("{}/", of.path))
    };
    rt.update(|app, _| {
        bases(app).page.as_mut().unwrap().pasting = Some(rune::TextEdit::new("KEY=made-up"));
    });
    rt.frame(0.1);
    rt.frame(0.1);
    let field = |e: &rune::ElementInfo| e.key.as_deref() == Some("bases/env-text");
    assert!(inside(&rt, "bases/env-box", &field));
    rt.update(|app, _| {
        app.answers(&[("boat_base_log", json!("one\ntwo"))]);
        let page = bases(app).page.as_mut().unwrap();
        page.pasting = None;
        read_log(app, "boat", "acme/web", "install", "Install log".into());
    });
    rt.frame(0.1);
    rt.frame(0.1);
    let lines = |e: &rune::ElementInfo| e.text.as_deref() == Some("one\ntwo");
    assert!(inside(&rt, "bases/log", &lines));
}
