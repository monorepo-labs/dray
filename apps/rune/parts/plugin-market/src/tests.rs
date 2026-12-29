use std::sync::{Arc, Mutex};

use rune::{Cx, Env, Runtime, Side, Tx};
use ui_base::kit::At;
use ui_base::servers::fixture::server_json;
use ui_base::{App, Part, Place, Reply, Value, json};
use ui_plugins::{LOCAL, Market};

use crate::PluginMarket;
use crate::state::{self, State};

const CMDS: &[&str] = &[
    "plugin_listings",
    "sandbox_accounts",
    "sandbox_plugins",
    "plugin_add",
    "plugin_remove",
];
const MOVED: &str = "Nimbus was updated. Open it again to install.";

fn listing(name: &str, kind: &str) -> Value {
    json!({ "name": name, "kind": kind, "title": name, "description": "", "author": "ada", "repo": "ada/plugins", "commit": "abc1234def" })
}

fn on(replies: &[(&str, Reply)]) -> App {
    let mut app = App::with_parts(&[&PluginMarket]);
    let replies: Vec<_> = replies.iter().map(|(cmd, r)| (cmd.to_string(), r.clone())).collect();
    app.answer_with(CMDS, move |cmd, _| {
        let said = replies.iter().find(|(known, _)| known == cmd);
        said.map_or(Ok(json!([])), |(_, r)| r.clone())
    });
    state::appear(&mut app);
    app
}

fn market(app: &App) -> &Market {
    ui_plugins::market(app).expect("read")
}

/// The app's list of servers is now `ids`, each answering as this one does.
fn servers(app: &mut App, ids: &[&str]) {
    let list: Vec<_> = ids.iter().map(|id| server_json(id, json!({}))).collect();
    app.heard_from(LOCAL, "servers_changed", json!(list), &mut Tx::default());
}

fn nimbus(app: &App) -> dray_core::byo_boat::market::PluginListing {
    market(app).listing("nimbus").expect("listed").clone()
}

#[test]
fn coming_on_screen_reads_the_marketplace_and_what_is_installed() {
    let app = on(&[
        ("plugin_listings", Ok(json!([listing("nimbus", "sandbox")]))),
        (
            "sandbox_plugins",
            Ok(json!([{ "id": "nimbus", "listed": "abc1234def" }])),
        ),
    ]);
    assert_eq!(
        ui_plugins::copy_on(&app, LOCAL, "nimbus"),
        Some(Some("abc1234def".into()))
    );
    assert!(app.draw(Place::PluginMarket).is_some());
}

#[test]
fn an_install_that_worked_shuts_the_dialog() {
    let mut app = on(&[
        ("plugin_listings", Ok(json!([listing("nimbus", "sandbox")]))),
        ("plugin_add", Ok(json!({ "id": "nimbus" }))),
    ]);
    let listing = nimbus(&app);
    state::ask(&mut app, listing);
    state::install(&mut app);
    assert!(app.part::<State>().unwrap().asking.is_none());
}

#[test]
fn an_install_refused_says_why_and_can_be_shut() {
    let mut app = on(&[
        ("plugin_listings", Ok(json!([listing("nimbus", "sandbox")]))),
        ("plugin_add", Err(MOVED.into())),
    ]);
    let listing = nimbus(&app);
    state::ask(&mut app, listing);
    state::install(&mut app);
    let asking = app.part::<State>().unwrap().asking.clone().expect("still open");
    assert_eq!((asking.busy, asking.error.as_deref()), (false, Some(MOVED)));
    state::close(&mut app);
    assert!(app.part::<State>().unwrap().asking.is_none());
}

#[test]
fn nothing_shuts_the_dialog_while_it_installs() {
    let mut app = on(&[("plugin_listings", Ok(json!([listing("nimbus", "sandbox")])))]);
    let listing = nimbus(&app);
    state::ask(&mut app, listing);
    app.part_mut::<State>().asking.as_mut().unwrap().busy = true;
    state::close(&mut app);
    assert!(app.part::<State>().unwrap().asking.is_some());
}

#[test]
fn a_remove_refused_puts_the_row_back_with_the_reason() {
    let refused = "Remove its key first.";
    let mut app = on(&[
        ("plugin_listings", Ok(json!([listing("nimbus", "sandbox")]))),
        ("plugin_remove", Err(refused.into())),
    ]);
    state::set_removing(&mut app, "nimbus", true);
    state::remove(&mut app, "nimbus");
    let row = state::row(&app, "nimbus");
    assert_eq!((row.busy, row.removing), (false, false));
    assert_eq!(row.error.as_deref(), Some(refused));
}

#[test]
fn a_pick_whose_server_went_falls_back_to_this_one() {
    let mut app = on(&[("plugin_listings", Ok(json!([])))]);
    servers(&mut app, &["vps"]);
    state::pick(&mut app, "vps");
    assert_eq!(state::server(&app), "vps");
    servers(&mut app, &[]);
    assert_eq!(state::server(&app), LOCAL);
}

#[test]
fn a_servers_plugins_are_its_own() {
    let mut app = App::with_parts(&[&PluginMarket]);
    app.answer_with(CMDS, |cmd, _| {
        Ok(match cmd {
            "plugin_listings" => json!([listing("nimbus", "sandbox")]),
            _ => json!([]),
        })
    });
    let sent = Arc::new(Mutex::new(Vec::new()));
    let seen = sent.clone();
    app.answer_elsewhere(move |server, cmd, _| {
        Ok(match cmd {
            "plugin_listings" => json!([listing("nimbus", "sandbox")]),
            "sandbox_plugins" => json!([{ "id": "nimbus", "listed": null }]),
            "sandbox_accounts" => json!([{ "id": "nimbus", "provider": "nimbus", "account": {} }]),
            "plugin_remove" => {
                seen.lock().unwrap().push(server.to_string());
                Value::Null
            }
            _ => json!([]),
        })
    });
    servers(&mut app, &["vps"]);
    state::appear(&mut app);
    assert_eq!(ui_plugins::copy_on(&app, "vps", "nimbus"), Some(None));
    assert_eq!(ui_plugins::copy_on(&app, LOCAL, "nimbus"), None);
    assert!(ui_plugins::connected_on(&app, "vps", "nimbus"));
    assert!(!ui_plugins::connected_on(&app, LOCAL, "nimbus"));
    state::pick(&mut app, "vps");
    state::remove(&mut app, "nimbus");
    assert_eq!(*sent.lock().unwrap(), ["vps"]);
}

#[test]
fn leaving_forgets_all_but_the_listings() {
    let mut app = on(&[("plugin_listings", Ok(json!([listing("nimbus", "sandbox")])))]);
    servers(&mut app, &["vps"]);
    state::pick(&mut app, "vps");
    state::set_removing(&mut app, "nimbus", true);
    state::leave(&mut app);
    assert!(!state::shown(&app));
    assert_eq!(state::server(&app), LOCAL);
    assert!(!state::row(&app, "nimbus").removing);
    assert!(market(&app).listings.is_some());
}

#[test]
fn a_pick_made_while_another_is_away_outlives_its_return() {
    let mut app = on(&[("plugin_listings", Ok(json!([])))]);
    let both = ["vps", "mini"];
    servers(&mut app, &both);
    state::pick(&mut app, "vps");
    servers(&mut app, &both[1..]);
    state::pick(&mut app, LOCAL);
    servers(&mut app, &both);
    assert_eq!(state::server(&app), LOCAL);
}

#[test]
fn the_server_menu_goes_with_its_trigger() {
    let mut app = on(&[("plugin_listings", Ok(json!([])))]);
    let at = || At::Key(state::PICK.into(), Side::Bottom);
    servers(&mut app, &["vps"]);
    app.open_menu(state::PICK, at());
    servers(&mut app, &[]);
    assert!(app.menu(state::PICK).is_none());
    app.open_menu(state::PICK, at());
    state::leave(&mut app);
    assert!(app.menu(state::PICK).is_none());
}

#[test]
fn an_answer_to_an_earlier_visit_is_dropped() {
    let mut app = on(&[("plugin_listings", Ok(json!([listing("nimbus", "sandbox")])))]);
    let done = state::run(&mut app, "nimbus");
    state::leave(&mut app);
    state::appear(&mut app);
    done(&mut app, Err("late".into()), &mut Tx::default());
    assert!(state::row(&app, "nimbus").error.is_none());
}

#[test]
fn a_change_names_what_react_names() {
    let mut app = on(&[]);
    let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let heard = calls.clone();
    app.answer_with(CMDS, move |cmd, args| {
        heard.lock().unwrap().push((cmd.into(), args.clone()));
        Ok(match cmd {
            "plugin_listings" => json!([listing("nimbus", "sandbox")]),
            _ => json!([]),
        })
    });
    ui_plugins::load(&mut app, LOCAL, true);
    let nimbus = nimbus(&app);
    state::update(&mut app, &nimbus);
    state::remove(&mut app, "nimbus");
    let calls = calls.lock().unwrap();
    let args = |cmd: &str| calls.iter().find(|(c, _)| c == cmd).map(|(_, args)| args.clone());
    assert_eq!(args("plugin_listings"), Some(json!({ "fresh": true })));
    assert_eq!(args("plugin_add"), Some(json!({ "source": "nimbus@abc1234def" })));
    assert_eq!(args("plugin_remove"), Some(json!({ "id": "nimbus" })));
}

/// The keys on screen, once the section has read what it draws.
fn keys(app: App) -> Vec<String> {
    let view = |app: &App, _: &mut Cx<App>| rune::col().children(app.draw(Place::PluginMarket));
    let mut rt = Runtime::new(app, view, (640.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

#[test]
fn each_row_offers_what_its_plugin_can_take() {
    let names = ["new", "current", "behind", "folder"];
    let mut listings: Vec<_> = names.map(|name| listing(name, "sandbox")).into();
    listings.push(listing("tracker", "issues"));
    let shown = keys(on(&[
        ("plugin_listings", Ok(listings.into())),
        (
            "sandbox_accounts",
            Ok(json!([{ "id": "current", "provider": "current", "account": {} }])),
        ),
        (
            "sandbox_plugins",
            Ok(json!([
                { "id": "current", "listed": "abc1234def" },
                { "id": "behind", "listed": "0000000" },
                { "id": "folder", "listed": null },
            ])),
        ),
    ]));
    let offers = |name: &str| {
        ["install", "connect", "update", "remove", "installed"]
            .into_iter()
            .filter(|what| shown.iter().any(|k| k.ends_with(&format!("row/{name}/{what}"))))
            .collect::<Vec<_>>()
    };
    assert_eq!(offers("new"), ["install"]);
    assert_eq!(offers("current"), ["remove", "installed"]);
    assert_eq!(offers("behind"), ["connect", "update", "remove", "installed"]);
    assert_eq!(offers("folder"), ["connect", "remove", "installed"]);
    assert!(offers("tracker").is_empty());
}

#[test]
fn no_sandboxes_draw_no_section() {
    let shown = keys(on(&[("plugin_listings", Ok(json!([listing("tracker", "issues")])))]));
    assert!(!shown.iter().any(|k| k.ends_with("list-yours")), "{shown:?}");
}

#[test]
fn plugins_changed_reads_again_only_on_screen() {
    let mut app = on(&[("plugin_listings", Ok(json!([])))]);
    let installed = |app: &App| ui_plugins::copy_on(app, LOCAL, "nimbus").is_some();
    app.answers(&[
        ("sandbox_accounts", json!([])),
        ("sandbox_plugins", json!([{ "id": "nimbus", "listed": null }])),
    ]);
    state::leave(&mut app);
    PluginMarket.event("plugins_changed", &Value::Null, &mut app, &mut Tx::default());
    assert!(!installed(&app));
    app.part_mut::<State>().shown = true;
    PluginMarket.event("plugins_changed", &Value::Null, &mut app, &mut Tx::default());
    assert!(installed(&app));
}
