//! What each button asks the server for. React has no test of this dialog, so
//! these pin what its code does.

use std::sync::{Arc, Mutex};

use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::{Action, App, Page, Part, fixture};

use crate::form::{self, change, shown_server, submit, verb};
use crate::server::{CLOUD, Failure, Server};
use crate::{Bots, State, cloud::CloudBots};

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// The app with a world in it, answering each command in `answers`, a string
/// that starts with `!` being a refusal, and noting what was asked.
fn app(answers: &[(&'static str, Value)]) -> (App, Calls) {
    let mut app = App::with_parts(&[&Bots]);
    fixture::world(&mut app);
    let calls = Calls::default();
    answer(&mut app, &calls, answers);
    (app, calls)
}

fn answer(app: &mut App, calls: &Calls, answers: &[(&'static str, Value)]) {
    let mut answers = answers.to_vec();
    // A list that will not come empties the store's, so one unsaid stays as it is.
    answers.push(("list_bots", json!(app.store.bots)));
    let cmds: Vec<&str> = answers.iter().map(|(cmd, _)| *cmd).collect();
    let calls = calls.clone();
    app.answer_with(&cmds, move |cmd, args| {
        calls.lock().unwrap().push((cmd.into(), args.clone()));
        let reply = &answers.iter().find(|(c, _)| *c == cmd).unwrap().1;
        match reply.as_str().and_then(|r| r.strip_prefix('!')) {
            Some(why) => Err(json!(why)),
            None => Ok(reply.clone()),
        }
    });
}

fn asked(calls: &Calls, cmd: &str) -> Vec<Value> {
    let calls = calls.lock().unwrap();
    calls.iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
}

fn order(calls: &Calls) -> Vec<String> {
    let quiet = ["list_bots", "bot_previews", "get_session_by_id", "list_models"];
    let calls = calls.lock().unwrap();
    let named = calls.iter().map(|(c, _)| c.clone());
    named.filter(|c| !quiet.contains(&c.as_str())).collect()
}

fn new_bot(app: &mut App, name: &str) {
    app.act(Action::Go(Page::NewBot), &mut Tx::default());
    change(app, |f| f.name = TextEdit::new(name));
}

fn press(app: &mut App) {
    submit(app, &mut Tx::default());
}

fn made() -> Value {
    json!({ "id": "b2", "name": "Ada", "path": "/home/ada/.dray/bots/ada", "created": "2026-01-01T12:00:00Z" })
}

fn chat() -> Value {
    ui_base::store::fixture::session_json(
        "chat-2",
        "Ada",
        "2026-01-01T12:00:00Z",
        json!({ "cwd": "/home/ada/.dray/bots/ada", "projectPath": "/home/ada/.dray/bots/ada" }),
    )
}

fn cloud(plan: Value) -> Value {
    json!({ "payments": true, "priceCents": 1200, "plan": plan })
}

fn models(id: &str) -> Value {
    json!([{ "id": id, "label": id, "arg": id, "efforts": ["low", "high"], "defaultEffort": null, "supportsFast": true }])
}

fn remote(status: &str) -> Server {
    Server {
        id: "s1".into(),
        name: "Studio".into(),
        on: true,
        status: status.into(),
        ..Server::default()
    }
}

fn cloud_machine() -> Server {
    Server {
        id: "cm".into(),
        name: "Bots".into(),
        on: true,
        status: "connected".into(),
        cloud: true,
        cloud_bot: true,
    }
}

fn error(app: &App) -> Option<String> {
    form::form(app)?.error.as_ref().map(|e| e.line(app))
}

#[test]
fn new_bot_opens_over_the_new_task_page_on_auto() {
    let (mut app, _) = app(&[]);
    app.nav.page = Page::Task;
    app.prefs.set(
        "ade.composerPrefs",
        json!({ "harness": "claude_code", "permissionMode": "plan" }),
    );
    new_bot(&mut app, "");
    let form = form::form(&app).expect("open");
    assert_eq!(app.nav.page, Page::NewTask);
    assert_eq!(form.stance, ApprovalPolicy::Auto);
    assert_eq!(verb(&app, form), "Create");
    assert!(!form.ready(), "a blank name makes nothing");
}

#[test]
fn a_blank_name_asks_for_nothing() {
    let (mut app, calls) = app(&[("create_bot", made())]);
    new_bot(&mut app, "   ");
    press(&mut app);
    assert!(asked(&calls, "create_bot").is_empty());
}

#[test]
fn create_makes_the_bot_then_starts_its_chat_and_opens_it() {
    let (mut app, calls) = app(&[
        ("create_bot", made()),
        ("list_bots", json!([made()])),
        ("start_bot", chat()),
        ("list_models", models("haiku")),
    ]);
    app.prefs.set(
        "ade.composerPrefs",
        json!({ "harness": "claude_code", "modelByHarness": { "claude_code": "haiku" }, "effortByModel": { "haiku": "low" }, "fast": true }),
    );
    new_bot(&mut app, " Ada ");
    press(&mut app);
    let avatar = json!({ "shape": "round", "hue": 250.0, "colour": "white" });
    assert_eq!(
        asked(&calls, "create_bot"),
        [json!({ "name": "Ada", "avatar": avatar })]
    );
    assert_eq!(
        asked(&calls, "start_bot"),
        [
            json!({ "id": "b2", "harness": "claude_code", "model": "haiku", "effort": "low", "fast": true, "permissionMode": "auto" })
        ]
    );
    assert!(form::form(&app).is_none());
    assert_eq!((app.nav.page, app.nav.session.as_deref()), (Page::Task, Some("chat-2")));
}

#[test]
fn a_chat_that_would_not_start_is_tried_again_on_the_same_bot() {
    let (mut app, calls) = app(&[("create_bot", made()), ("start_bot", json!("!claude is not installed"))]);
    new_bot(&mut app, "Ada");
    press(&mut app);
    assert_eq!(error(&app).as_deref(), Some("claude is not installed"));
    assert!(form::form(&app).is_some_and(|f| f.ready() && f.made.is_some()));
    answer(&mut app, &calls, &[("start_bot", chat())]);
    press(&mut app);
    assert_eq!(order(&calls), ["create_bot", "start_bot", "start_bot"]);
    assert!(form::form(&app).is_none());
}

#[test]
fn it_will_not_close_while_it_works() {
    let (mut app, _) = app(&[]);
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.busy = true);
    form::close(&mut app);
    assert!(form::form(&app).is_some());
    change(&mut app, |f| f.busy = false);
    form::close(&mut app);
    assert!(form::form(&app).is_none());
}

#[test]
fn a_stance_the_agent_lacks_is_sent_as_what_it_runs() {
    let (mut app, calls) = app(&[("create_bot", made()), ("start_bot", chat())]);
    app.prefs.set("ade.composerPrefs", json!({ "harness": "pi" }));
    new_bot(&mut app, "Ada");
    press(&mut app);
    let sent = &asked(&calls, "start_bot")[0];
    assert_eq!(
        (&sent["permissionMode"], &sent["model"]),
        (&json!("bypassPermissions"), &json!(""))
    );
}

#[test]
fn nothing_picked_yet_starts_on_the_agents_own_default() {
    let (mut app, calls) = app(&[
        ("create_bot", made()),
        ("start_bot", chat()),
        ("list_models", models("opus")),
    ]);
    new_bot(&mut app, "Ada");
    press(&mut app);
    assert_eq!(asked(&calls, "list_models"), [json!({ "harness": "claude_code" })]);
    let sent = &asked(&calls, "start_bot")[0];
    assert_eq!(
        (&sent["model"], &sent["effort"], &sent["fast"]),
        (&json!("opus"), &json!("high"), &json!(false))
    );
}

fn edit(app: &mut App) {
    app.act(Action::EditBot("bot".into()), &mut Tx::default());
}

#[test]
fn edit_sends_a_stance_only_when_it_was_moved() {
    let (mut app, calls) = app(&[("edit_bot", json!({}))]);
    app.nav.page = Page::Issues;
    edit(&mut app);
    assert_eq!(app.nav.page, Page::Issues, "it opens where the reader is");
    change(&mut app, |f| f.name = TextEdit::new("Dev"));
    press(&mut app);
    edit(&mut app);
    change(&mut app, |f| f.stance = ApprovalPolicy::Plan);
    press(&mut app);
    let avatar = json!({ "shape": "cloud", "hue": 250.0, "colour": "blue" });
    assert_eq!(
        asked(&calls, "edit_bot"),
        [
            json!({ "id": "bot", "name": "Dev", "avatar": avatar }),
            json!({ "id": "bot", "name": "Developer", "avatar": avatar, "permissionMode": "plan" }),
        ]
    );
    assert!(form::form(&app).is_none());
}

#[test]
fn an_edit_keeps_what_was_typed_when_the_list_moves() {
    let (mut app, _) = app(&[]);
    edit(&mut app);
    change(&mut app, |f| f.name = TextEdit::new("Dev"));
    app.store.land_bots(json!([made()]));
    let form = form::form(&app).expect("still open");
    assert_eq!(form.name.text, "Dev");
    assert_eq!(form.editing.as_ref().map(|b| b.id.as_str()), Some("bot"));
}

#[test]
fn a_bot_with_no_chat_has_no_stance_to_pick() {
    let (mut app, _) = app(&[]);
    app.store.land_sessions(json!([]));
    edit(&mut app);
    let form = form::form(&app).expect("open");
    assert_eq!(form::harness(&app, form), None);
}

#[test]
fn cloud_without_a_plan_says_what_it_costs() {
    let (mut app, _) = app(&[("cloud_api", cloud(Value::Null))]);
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = CLOUD.into());
    let said = |app: &App| verb(app, form::form(app).expect("open"));
    assert_eq!(said(&app), "Subscribe · $12/mo");
    app.part_mut::<State>().cloud = Some(CloudBots {
        price_cents: 1250.0,
        plan: None,
    });
    assert_eq!(said(&app), "Subscribe · $12.5/mo");
    app.part_mut::<State>().cloud = Some(CloudBots {
        price_cents: 1200.0,
        plan: Some(json!({ "name": "Cloud" })),
    });
    assert_eq!(said(&app), "Create");
}

#[test]
fn a_checkout_left_unpaid_makes_no_bot() {
    let (mut app, calls) = app(&[("cloud_api", cloud(Value::Null)), ("create_bot", made())]);
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = CLOUD.into());
    press(&mut app);
    assert_eq!(error(&app).as_deref(), Some("Error: No plan yet."));
    assert!(asked(&calls, "create_bot").is_empty());
}

#[test]
fn a_failed_create_keeps_the_cloud_machine_for_the_retry() {
    let plan = cloud(json!({ "name": "Cloud" }));
    let (mut app, calls) = app(&[
        ("cloud_api", plan),
        ("start_cloud_machine", json!("cm")),
        ("create_bot", json!("!disk full")),
    ]);
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = CLOUD.into());
    press(&mut app);
    press(&mut app);
    assert_eq!(asked(&calls, "start_cloud_machine").len(), 1);
    assert_eq!(asked(&calls, "create_bot").len(), 2);
    assert_eq!(error(&app).as_deref(), Some("disk full"));
}

fn moving(app: &mut App, to: &str) {
    edit(app);
    change(app, |f| f.move_to = Some(to.into()));
}

#[test]
fn a_move_packs_carries_makes_and_leaves() {
    let (mut app, calls) = app(&[
        ("edit_bot", json!({})),
        ("export_bot", json!({ "path": "/tmp/pack" })),
        ("carry_bot", json!("/tmp/landed")),
        ("import_bot", made()),
        ("leave_bot", json!({ "deleted": true })),
    ]);
    app.part_mut::<State>().servers = vec![remote("connected")];
    moving(&mut app, "s1");
    assert_eq!(verb(&app, form::form(&app).expect("open")), "Move");
    press(&mut app);
    assert_eq!(
        order(&calls),
        ["edit_bot", "export_bot", "carry_bot", "import_bot", "leave_bot"]
    );
    assert_eq!(
        asked(&calls, "carry_bot"),
        [json!({ "from": "local", "to": "s1", "path": "/tmp/pack" })]
    );
    assert_eq!(asked(&calls, "import_bot"), [json!({ "path": "/tmp/landed" })]);
    assert_eq!(
        asked(&calls, "leave_bot"),
        [json!({ "id": "bot", "export": "/tmp/pack" })]
    );
    assert!(form::form(&app).is_none());
}

#[test]
fn a_moved_bot_opens_once_its_chat_is_listed() {
    let (mut app, _) = app(&[]);
    app.part_mut::<State>().moved = Some(serde_json::from_value(made()).expect("a bot"));
    app.nav.page = Page::Issues;
    let tick = |app: &mut App| Bots.event("bots_changed", &Value::Null, app, &mut Tx::default());
    app.store.land_bots(json!([made()]));
    tick(&mut app);
    assert_eq!(app.nav.page, Page::Issues, "listed, but with no chat yet");
    app.store.land_sessions(json!([chat()]));
    tick(&mut app);
    assert_eq!(app.nav.session.as_deref(), Some("chat-2"));
}

#[test]
fn a_pack_nobody_took_is_cleared_from_both_ends() {
    let (mut app, calls) = app(&[
        ("edit_bot", json!({})),
        ("export_bot", json!({ "path": "/tmp/pack" })),
        ("carry_bot", json!("/tmp/landed")),
        ("import_bot", json!("!unknown command import_bot")),
        ("drop_bot_export", json!(null)),
    ]);
    app.part_mut::<State>().servers = vec![remote("connected")];
    moving(&mut app, "s1");
    press(&mut app);
    assert_eq!(
        asked(&calls, "drop_bot_export"),
        [json!({ "path": "/tmp/landed" }), json!({ "path": "/tmp/pack" })]
    );
    let form = form::form(&app).expect("still open");
    assert_eq!(form.error, Some(Failure::TooOld("s1".into())));
    assert_eq!(error(&app).as_deref(), Some("Studio needs an update"));
    assert!(!form.busy);
}

#[test]
fn a_move_to_cloud_asks_for_the_agents_sign_in() {
    let steps = |accounts: Value| {
        [
            ("cloud_api", cloud(json!({ "name": "Cloud" }))),
            ("edit_bot", json!({})),
            ("start_cloud_machine", json!("cm")),
            ("export_bot", json!({ "path": "/tmp/pack" })),
            ("carry_bot", json!("/tmp/landed")),
            ("import_bot", made()),
            ("leave_bot", json!({})),
            ("agent_accounts", accounts),
            ("get_integrations", json!({ "github": { "userName": "ada" } })),
        ]
    };
    let accounts =
        |state: &str| json!([{ "harness": "claude_code", "accounts": [{ "label": "Ada", "state": state }] }]);
    let (mut app, calls) = app(&steps(accounts("logged_out")));
    app.part_mut::<State>().servers = vec![cloud_machine()];
    moving(&mut app, CLOUD);
    press(&mut app);
    let ask = form::form(&app).and_then(|f| f.sign_in.clone()).expect("asked");
    assert_eq!((ask.server.as_str(), ask.agent), ("cm", "Claude Code"));
    form::shut(&mut app);
    answer(&mut app, &calls, &steps(accounts("logged_in")));
    moving(&mut app, CLOUD);
    press(&mut app);
    assert!(form::form(&app).is_none());
    let kept = app.prefs.get("dray.cloudSignIns").expect("kept");
    assert_eq!(
        (&kept["cm"]["claude"], &kept["cm"]["gh"]),
        (&json!("Ada"), &json!("ada"))
    );
    // Asleep, it is no less signed in than it last was.
    answer(&mut app, &calls, &steps(json!("!not connected")));
    moving(&mut app, CLOUD);
    press(&mut app);
    assert!(form::form(&app).is_none());
}

#[test]
fn a_bot_already_on_cloud_shows_cloud_and_saves() {
    let (mut app, _) = app(&[]);
    app.part_mut::<State>().servers = vec![cloud_machine()];
    app.store.land_bots(json!([{
        "id": "bot", "name": "Developer", "path": "dray://cm/home/ada/.dray/bots/developer", "created": "2025-12-01T09:00:00Z",
    }]));
    edit(&mut app);
    let form = form::form(&app).expect("open");
    assert_eq!(shown_server(&app, form), CLOUD);
    change(&mut app, |f| f.move_to = Some(CLOUD.into()));
    let form = form::form(&app).expect("open");
    assert_eq!(verb(&app, form), "Save");
}

#[test]
fn a_delete_asks_first_then_opens_the_first_bot_left() {
    let (mut app, calls) = app(&[("delete_bot", json!(null)), ("list_bots", json!([made()]))]);
    app.store.land_sessions(json!([chat()]));
    app.act(Action::DeleteBot("bot".into()), &mut Tx::default());
    assert!(asked(&calls, "delete_bot").is_empty());
    crate::delete(&mut app, &mut Tx::default());
    assert_eq!(asked(&calls, "delete_bot"), [json!({ "id": "bot" })]);
    assert_eq!(app.nav.session.as_deref(), Some("chat-2"));
}

#[test]
fn a_delete_goes_by_the_sidebars_own_order() {
    let placed = json!({ "id": "b3", "name": "Bo", "path": "/b3", "created": "2026-01-02T12:00:00Z", "order": 0 });
    let third = ui_base::store::fixture::session_json(
        "chat-3",
        "Bo",
        "2026-01-02T12:00:00Z",
        json!({ "cwd": "/b3", "projectPath": "/b3" }),
    );
    let (mut app, _) = app(&[("delete_bot", json!(null)), ("list_bots", json!([made(), placed]))]);
    app.store.land_sessions(json!([chat(), third]));
    app.act(Action::DeleteBot("bot".into()), &mut Tx::default());
    crate::delete(&mut app, &mut Tx::default());
    assert_eq!(app.nav.session.as_deref(), Some("chat-3"));
}

#[test]
fn deleting_the_last_bot_leaves_the_new_task_page() {
    let (mut app, _) = app(&[("delete_bot", json!(null)), ("list_bots", json!([]))]);
    app.nav.page = Page::Task;
    app.act(Action::DeleteBot("bot".into()), &mut Tx::default());
    crate::delete(&mut app, &mut Tx::default());
    assert_eq!(app.nav.page, Page::NewTask);
}
