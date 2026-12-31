//! What each button asks the server for. React has no test of this dialog, so
//! these pin what its code does.

use std::sync::{Arc, Mutex};

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, Tx, col, el};
use serde_json::{Value, json};
use ui_base::cloud::{Server, ServerStatus, SignInAgent};
use ui_base::dray_core::events::ApprovalPolicy;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::ModelId;
use ui_base::store::LOCAL;
use ui_base::{Action, App, Page, Part, Typing, fixture};

use crate::form::{self, bought, change, shown_server, submit, verb};
use crate::server::CLOUD;
use crate::view::{float, has_choice};
use crate::{Bots, State};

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
    app.answer_everywhere(&cmds, move |cmd, args| {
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

fn studio() -> Server {
    Server {
        id: "s1".into(),
        name: "Studio".into(),
        on: true,
        status: ServerStatus::Connected,
        ..Server::default()
    }
}

fn cloud_machine() -> Server {
    Server {
        id: "cm".into(),
        name: "Bots".into(),
        cloud: true,
        cloud_bot: true,
        ..studio()
    }
}

fn error(app: &App) -> Option<String> {
    form::form(app)?.error.as_ref().map(|e| e.text.clone())
}

/// What the new-task composer was last left on.
fn picked(app: &mut App, prefs: Value) {
    let kept = |key: &str| (key == ui_base::store::PREFS_KEY).then(|| prefs.clone());
    app.chats(|store| store.restore_picks(kept));
}

#[test]
fn new_bot_opens_over_the_new_task_page_on_auto() {
    let (mut app, _) = app(&[]);
    app.nav.page = Page::Task;
    picked(&mut app, json!({ "harness": "claude_code", "permissionMode": "plan" }));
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
    picked(
        &mut app,
        json!({ "harness": "claude_code", "modelByHarness": { "claude_code": "haiku" }, "effortByModel": { "haiku": "low" }, "fast": true }),
    );
    new_bot(&mut app, " Ada ");
    press(&mut app);
    let avatar = json!({ "shape": "round", "hue": 250.0, "colour": "white" });
    assert_eq!(
        asked(&calls, "create_bot"),
        [json!({ "name": "Ada", "avatar": avatar, "space": null })]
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
fn a_bot_made_while_a_space_is_up_goes_into_it() {
    let (mut app, calls) = app(&[("create_bot", made()), ("start_bot", chat())]);
    app.prefs.set("ade.spaces", json!(["Work"]));
    for (space, sent) in [
        (Some("Work"), json!("Work")),
        (Some("Gone"), Value::Null),
        (None, Value::Null),
    ] {
        app.prefs.set("ade.space", space);
        new_bot(&mut app, "Ada");
        press(&mut app);
        assert_eq!(asked(&calls, "create_bot").last().unwrap()["space"], sent, "{space:?}");
    }
}

#[test]
fn the_models_are_read_only_once_the_bot_is_made() {
    let (mut app, calls) = app(&[("create_bot", json!("!offline")), ("list_models", models("haiku"))]);
    new_bot(&mut app, "Ada");
    press(&mut app);
    assert_eq!(error(&app).as_deref(), Some("offline"));
    assert!(asked(&calls, "list_models").is_empty());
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
    picked(&mut app, json!({ "harness": "pi" }));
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
fn cloud_is_offered_once_the_reader_is_signed_in_to_dray() {
    let offered = |plan| {
        let (mut app, _) = app(&[("cloud_api", plan)]);
        new_bot(&mut app, "Ada");
        has_choice(&app)
    };
    assert!(offered(cloud(Value::Null)));
    assert!(!offered(json!("!signed_out")));
}

#[test]
fn cloud_without_a_plan_says_what_it_costs() {
    let priced = |cents: f64, plan: Value| {
        let (mut app, _) = app(&[("cloud_api", json!({ "priceCents": cents, "plan": plan }))]);
        new_bot(&mut app, "Ada");
        change(&mut app, |f| f.server = CLOUD.into());
        verb(&app, form::form(&app).expect("open"))
    };
    assert_eq!(priced(1200.0, Value::Null), "Subscribe · $12/mo");
    assert_eq!(priced(1250.0, Value::Null), "Subscribe · $12.5/mo");
    assert_eq!(priced(1200.0, json!({ "name": "Cloud" })), "Create");
}

#[test]
fn no_bot_is_made_until_the_plan_is_paid_for() {
    let (mut app, calls) = app(&[("cloud_api", cloud(Value::Null)), ("create_bot", made())]);
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = CLOUD.into());
    press(&mut app);
    assert!(form::form(&app).is_some_and(|f| f.busy), "it waits on the checkout");
    assert!(asked(&calls, "create_bot").is_empty());
    assert_eq!(bought(Ok(true)), Ok(()));
    assert_eq!(bought(Ok(false)).unwrap_err().text, "Error: No plan yet.");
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

/// Every step of a move done, the old server saying it gave the bot up.
fn steps() -> Vec<(&'static str, Value)> {
    vec![
        ("edit_bot", json!({})),
        ("list_session_index_items", json!([chat()])),
        ("begin_bot_move", json!({ "path": "/tmp/pack", "bytes": 1 })),
        ("carry_bot", json!("/tmp/landed")),
        ("receive_bot_move", Value::Null),
        ("leave_bot_move", json!({ "kept": false, "tasks": 0 })),
        ("drop_bot_move", json!({ "kept": false, "tasks": 0 })),
        ("finish_bot_move", made()),
    ]
}

fn but(mut steps: Vec<(&'static str, Value)>, cmd: &str, reply: Value) -> Vec<(&'static str, Value)> {
    let step = steps.iter_mut().find(|(c, _)| *c == cmd);
    step.expect("a step").1 = reply;
    steps
}

#[test]
fn a_move_is_begun_carried_received_left_and_finished() {
    let (mut app, calls) = app(&steps());
    app.cloud.set_servers(vec![studio()]);
    moving(&mut app, "s1");
    assert_eq!(verb(&app, form::form(&app).expect("open")), "Move");
    press(&mut app);
    let mut order = order(&calls);
    order.retain(|c| c != "list_session_index_items");
    assert_eq!(
        order,
        [
            "edit_bot",
            "begin_bot_move",
            "carry_bot",
            "receive_bot_move",
            "leave_bot_move",
            "drop_bot_move",
            "finish_bot_move",
        ]
    );
    assert_eq!(
        asked(&calls, "carry_bot"),
        [json!({ "from": "local", "to": "s1", "path": "/tmp/pack" })]
    );
    assert_eq!(asked(&calls, "begin_bot_move")[0]["id"], "bot");
    assert_eq!(asked(&calls, "receive_bot_move")[0]["path"], "/tmp/landed");
    assert!(form::form(&app).is_none());
}

#[test]
fn a_bot_at_work_stays_where_it_is() {
    let (mut app, calls) = app(&steps());
    app.cloud.set_servers(vec![studio()]);
    moving(&mut app, "s1");
    let bot = app.store.bots.iter().find(|b| b.id == "bot").cloned().expect("a bot");
    let id = app.store.bot_session(&bot).expect("its chat").session_id.clone();
    let status = |app: &mut App, now: &str| {
        app.store
            .event("session_status", &json!({ "sessionId": id, "status": now }));
    };
    status(&mut app, "in_progress");
    assert!(app.store.bot_working("bot"));
    assert!(!form::can_submit(&app, form::form(&app).expect("open")));
    press(&mut app);
    assert!(asked(&calls, "edit_bot").is_empty());
    // Its name can still be saved: only the move waits.
    change(&mut app, |f| f.move_to = None);
    assert!(form::can_submit(&app, form::form(&app).expect("open")));
    change(&mut app, |f| f.move_to = Some("s1".into()));
    status(&mut app, "idle");
    press(&mut app);
    assert_eq!(asked(&calls, "begin_bot_move").len(), 1);
}

#[test]
fn what_is_half_written_leaves_one_chat_for_the_other() {
    let (mut app, _) = app(&[]);
    let tx = &mut Tx::default();
    let typed = |session: &str, text: &str| {
        Action::Typed(Typing {
            session: Some(session.into()),
            text: text.into(),
            ..Typing::default()
        })
    };
    let file = |name: &str| {
        let file = json!({ "path": format!("/{name}"), "name": name, "size": 1, "mimeType": "image/png", "isImage": true, "preview": null });
        vec![serde_json::from_value(file).expect("a file")]
    };
    app.act(typed("old", "half a sentence"), tx);
    ui_attachments::restore(&mut app, Some("old"), file("a.png"), tx);
    let unsent = app.take_unsent("old", tx);
    assert_eq!(unsent.text, "half a sentence");
    assert!(ui_attachments::files(&app, Some("old")).is_empty());
    assert!(app.take_unsent("old", tx).is_empty(), "taken once");

    app.act(typed("there", "typed since"), tx);
    ui_attachments::restore(&mut app, Some("there"), file("b.png"), tx);
    app.put_unsent("there", unsent, tx);
    let there = app.take_unsent("there", tx);
    assert_eq!(there.text, "half a sentence\n\ntyped since");
    let names: Vec<_> = there.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["b.png", "a.png"]);
    // Sent, or deleted by hand: there is nothing left to go along.
    app.act(typed("there", "x"), tx);
    app.act(typed("there", ""), tx);
    assert!(app.take_unsent("there", tx).is_empty());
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
fn a_move_the_new_server_wont_take_is_undone_at_both_ends() {
    let refused = but(steps(), "receive_bot_move", json!("!unknown command receive_bot_move"));
    let (mut app, calls) = app(&but(refused, "drop_bot_move", Value::Null));
    app.cloud.set_servers(vec![studio()]);
    moving(&mut app, "s1");
    press(&mut app);
    assert!(asked(&calls, "leave_bot_move").is_empty());
    assert_eq!(asked(&calls, "drop_bot_move").len(), 2);
    let form = form::form(&app).expect("still open");
    assert_eq!(form.error.as_ref().and_then(|e| e.too_old.as_deref()), Some("s1"));
    assert_eq!(error(&app).as_deref(), Some("Studio needs an update"));
    assert!(!form.busy);
}

#[test]
fn a_move_to_cloud_asks_for_the_agents_sign_in() {
    let steps = |accounts: Value| {
        let mut all = steps();
        all.extend([
            ("cloud_api", cloud(json!({ "name": "Cloud" }))),
            ("start_cloud_machine", json!("cm")),
            ("agent_accounts", accounts),
            ("get_integrations", json!({ "github": { "userName": "ada" } })),
        ]);
        all
    };
    let accounts =
        |state: &str| json!([{ "harness": "claude_code", "accounts": [{ "label": "Ada", "state": state }] }]);
    let (mut app, calls) = app(&steps(accounts("logged_out")));
    app.cloud.set_servers(vec![cloud_machine()]);
    moving(&mut app, CLOUD);
    press(&mut app);
    assert!(ui_signin::dialog::is_open(&app, form::SIGN_IN));
    ui_signin::dialog::forget(&mut app, form::SIGN_IN);
    form::shut(&mut app);
    answer(&mut app, &calls, &steps(accounts("logged_in")));
    moving(&mut app, CLOUD);
    press(&mut app);
    assert!(form::form(&app).is_none());
    let kept = app.cloud.kept_sign_ins("cm").expect("kept");
    assert_eq!(kept.get(&SignInAgent::Claude).map(String::as_str), Some("Ada"));
    // Asleep, it is no less signed in than it last was.
    answer(&mut app, &calls, &steps(json!("!not connected")));
    moving(&mut app, CLOUD);
    press(&mut app);
    assert!(form::form(&app).is_none());
}

#[test]
fn a_bot_already_on_cloud_shows_cloud_and_saves() {
    let (mut app, _) = app(&[]);
    app.cloud.set_servers(vec![cloud_machine()]);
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
    crate::delete(&mut app);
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
    crate::delete(&mut app);
    assert_eq!(app.nav.session.as_deref(), Some("chat-3"));
}

#[test]
fn a_delete_opens_a_bot_with_no_chat_on_its_own_page() {
    let (mut app, _) = app(&[("delete_bot", json!(null)), ("list_bots", json!([made()]))]);
    app.act(Action::DeleteBot("bot".into()), &mut Tx::default());
    crate::delete(&mut app);
    assert_eq!(app.nav.new_bot.as_deref(), Some("b2"));
    assert_eq!((app.nav.page, app.nav.session.as_deref()), (Page::NewTask, None));
}

#[test]
fn deleting_the_last_bot_leaves_the_new_task_page() {
    let (mut app, _) = app(&[("delete_bot", json!(null)), ("list_bots", json!([]))]);
    app.nav.page = Page::Task;
    app.act(Action::DeleteBot("bot".into()), &mut Tx::default());
    crate::delete(&mut app);
    assert_eq!(app.nav.page, Page::NewTask);
}

/// The dialogs over an empty window, with `key` pressed as a keyboard would.
fn window(app: App) -> (Runtime<App>, impl Fn(&mut Runtime<App>, Key, Mods)) {
    fn view(app: &App, cx: &mut Cx<App>) -> El {
        cx.web_focus();
        float(app);
        let composer = el().key("composer").size(10.0, 10.0).focusable(true);
        col().w_full().h_full().child(composer).children(app.take_layer())
    }
    let settle = |rt: &mut Runtime<App>| {
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    };
    let mut rt = Runtime::new(app, view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let key = move |rt: &mut Runtime<App>, key, mods| {
        rt.key(KeyEvent { key, mods });
        settle(rt);
    };
    (rt, key)
}

#[test]
fn opening_on_the_name_or_a_tab_into_it_selects_it() {
    let (mut app, _) = app(&[]);
    edit(&mut app);
    let name = |rt: &Runtime<App>| {
        rt.state
            .part::<State>()
            .unwrap()
            .form
            .as_ref()
            .unwrap()
            .name
            .text
            .clone()
    };
    let (mut rt, key) = window(app);
    key(&mut rt, Key::Text("s".into()), Mods::default());
    assert_eq!(name(&rt), "s");
    key(&mut rt, Key::Tab, Mods::default());
    key(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    key(&mut rt, Key::Text("B".into()), Mods::default());
    assert_eq!(name(&rt), "B");
}

/// The composer of the page under it takes the focus as it arrives.
#[test]
fn new_bot_opens_on_the_name_over_a_page_taking_the_focus() {
    for (asks, name) in [(false, ""), (true, "s")] {
        let (mut app, _) = app(&[]);
        app.act(Action::Go(Page::NewBot), &mut Tx::default());
        let (mut rt, key) = window(app);
        rt.update(|app, tx| {
            tx.focus("composer", false);
            if asks {
                Bots.frame(0.0, app, tx);
            }
        });
        key(&mut rt, Key::Text("s".into()), Mods::default());
        assert_eq!(form::form(&rt.state).unwrap().name.text, name);
    }
}

fn launched(bots: Value) -> App {
    let mut app = App::with_parts(&[&Bots]);
    app.store.land_bots(bots);
    app
}

fn framed(app: &mut App) -> (Page, Option<String>) {
    Bots.frame(0.0, app, &mut Tx::default());
    (app.nav.page, app.nav.session.clone())
}

#[test]
fn a_launch_opens_the_first_bots_chat_once_the_tasks_are_in() {
    let mut app = launched(json!([made()]));
    assert_eq!(framed(&mut app), (Page::NewTask, None));
    assert_eq!(app.nav.new_bot, None, "its chat may only not be listed yet");
    app.store.land_sessions(json!([chat()]));
    app.store.lists_read = [LOCAL.to_string()].into();
    assert_eq!(framed(&mut app), (Page::Task, Some("chat-2".into())));
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    assert_eq!(framed(&mut app), (Page::NewTask, None), "a launch happens once");
}

#[test]
fn a_launch_leaves_a_reader_who_went_somewhere_first() {
    let goes = [
        Action::Go(Page::NewTask),
        Action::Go(Page::Issues),
        Action::OpenSettings("general"),
    ];
    for go in goes {
        let mut app = launched(json!([made()]));
        app.act(go.clone(), &mut Tx::default());
        let page = framed(&mut app).0;
        app.nav.settings = None;
        app.store.land_sessions(json!([chat()]));
        app.store.lists_read = [LOCAL.to_string(), "s1".into()].into();
        assert_eq!(framed(&mut app), (page, None), "{go:?}");
    }
}

#[test]
fn a_launch_on_the_feed_opens_no_bot() {
    let mut app = launched(json!([made()]));
    app.turn_feed(true, &mut Tx::default());
    app.nav.page = Page::Feed;
    app.store.land_sessions(json!([chat()]));
    app.store.lists_read = [LOCAL.to_string()].into();
    assert_eq!(framed(&mut app), (Page::Feed, None));
}

#[test]
fn the_feed_turned_off_while_it_is_up_lands_on_the_first_bot_under_settings() {
    let mut app = launched(json!([made()]));
    app.turn_feed(true, &mut Tx::default());
    app.nav.page = Page::Feed;
    app.store.land_sessions(json!([chat()]));
    app.store.lists_read = [LOCAL.to_string()].into();
    framed(&mut app);
    app.nav.settings = Some("labs");
    app.turn_feed(false, &mut Tx::default());
    assert_eq!(framed(&mut app), (Page::Task, Some("chat-2".into())));
    assert_eq!(app.nav.settings, Some("labs"), "the reader is still in Settings");
}

#[test]
fn the_feed_turned_off_from_elsewhere_moves_nothing() {
    let mut app = launched(json!([made()]));
    app.turn_feed(true, &mut Tx::default());
    app.nav.page = Page::Feed;
    app.store.land_sessions(json!([chat()]));
    app.store.lists_read = [LOCAL.to_string()].into();
    framed(&mut app);
    app.act(Action::Go(Page::NewTask), &mut Tx::default());
    app.turn_feed(false, &mut Tx::default());
    assert_eq!(framed(&mut app), (Page::NewTask, None));
}

#[test]
fn a_launch_waits_for_the_first_bots_own_server() {
    let mut bot = made();
    bot["path"] = json!(ui_base::store::place::qualify("/home/ada/.dray/bots/ada", "s1"));
    let mut app = launched(json!([bot]));
    app.store.lists_read = [LOCAL.to_string()].into();
    assert_eq!(framed(&mut app), (Page::NewTask, None));
    assert_eq!(app.nav.new_bot, None);
    app.store.lists_read.insert("s1".into());
    framed(&mut app);
    assert_eq!(app.nav.new_bot.as_deref(), Some("b2"), "heard, and it has no chat yet");
}

/// What a machine says of its agents: Claude Code as `claude`, Codex signed
/// out, pi unread and Grok not installed.
fn agents(claude: &str) -> Value {
    let agent = |id: &str, installed: bool, state: &str| json!({ "harness": id, "installed": installed, "accounts": [{ "label": id, "state": state }] });
    json!([
        agent("claude_code", true, claude),
        agent("codex", true, "logged_out"),
        agent("pi", true, "unknown"),
        agent("grok", false, "logged_out"),
    ])
}

/// A server a bot can be made on, whose sign-ins end as `waited` says.
fn signing(accounts: Value, waited: Value) -> Vec<(&'static str, Value)> {
    vec![
        ("agent_accounts", accounts),
        (
            "agent_login_start",
            json!({ "url": "https://example.com", "code": "AB-CD" }),
        ),
        ("agent_login_wait", waited),
        ("agent_login_again", json!("!gone")),
        ("agent_login_cancel", Value::Null),
        ("refresh_models", Value::Null),
        ("list_models", models("opus")),
        ("create_bot", made()),
        ("start_bot", chat()),
    ]
}

fn signed_out(app: &App) -> &[Harness] {
    &form::form(app).expect("open").signed_out
}

fn pick(app: &mut App, harness: Harness) -> bool {
    app.offer(&Action::PickAgent { harness, step: false }, &mut Tx::default())
}

fn signing_in(app: &App) -> bool {
    ui_signin::dialog::is_open(app, form::SIGN_IN)
}

#[test]
fn new_bot_takes_the_pick_of_an_agent_known_to_be_signed_out_alone() {
    let (mut app, _) = app(&signing(agents("logged_in"), json!("!gone")));
    assert!(!pick(&mut app, Harness::Codex), "the composer's own pick is as it was");
    new_bot(&mut app, "Ada");
    assert_eq!(signed_out(&app), [Harness::Codex]);
    for other in [Harness::ClaudeCode, Harness::Pi, Harness::Grok] {
        assert!(!pick(&mut app, other), "{other:?}");
    }
    assert!(!signing_in(&app));
}

#[test]
fn a_sign_in_closed_early_keeps_the_agent_from_before() {
    let (mut app, _) = app(&signing(agents("logged_in"), json!("!gone")));
    new_bot(&mut app, "Ada");
    assert!(pick(&mut app, Harness::Codex));
    assert!(signing_in(&app));
    let (mut rt, key) = window(app);
    key(&mut rt, Key::Escape, Mods::default());
    assert!(!signing_in(&rt.state));
    assert_eq!(rt.state.store.controls.harness, Harness::ClaudeCode);
    assert_eq!(signed_out(&rt.state), [Harness::Codex]);
}

#[test]
fn a_sign_in_that_lands_picks_the_agent_and_takes_its_mark_off() {
    let (mut app, calls) = app(&signing(agents("logged_in"), json!("!gone")));
    new_bot(&mut app, "Ada");
    let codex =
        json!([{ "harness": "codex", "installed": true, "accounts": [{ "label": "Codex", "state": "logged_in" }] }]);
    answer(&mut app, &calls, &signing(codex, json!(true)));
    assert!(pick(&mut app, Harness::Codex));
    assert!(!signing_in(&app));
    assert_eq!(app.store.controls.harness, Harness::Codex);
    assert!(signed_out(&app).is_empty());
    press(&mut app);
    assert_eq!(asked(&calls, "start_bot")[0]["harness"], "codex");
}

#[test]
fn create_signs_in_an_agent_it_opened_on_signed_out() {
    let (mut app, calls) = app(&signing(agents("logged_out"), json!("!gone")));
    new_bot(&mut app, "Ada");
    press(&mut app);
    assert!(signing_in(&app));
    assert!(asked(&calls, "create_bot").is_empty());
    assert!(form::form(&app).is_some_and(|f| !f.busy));
}

#[test]
fn a_state_that_cannot_be_read_marks_and_holds_nothing() {
    let unread = json!([{ "harness": "claude_code", "installed": true, "accounts": [], "error": "timed out" }]);
    for accounts in [json!("!not connected"), agents("unknown"), unread] {
        let (mut app, calls) = app(&signing(accounts, json!("!gone")));
        new_bot(&mut app, "Ada");
        assert!(!signed_out(&app).contains(&Harness::ClaudeCode));
        press(&mut app);
        assert_eq!(asked(&calls, "create_bot").len(), 1);
    }
}

#[test]
fn the_state_is_the_picked_machines_and_a_late_answer_is_dropped() {
    let (mut app, _) = app(&signing(agents("logged_out"), json!("!gone")));
    app.cloud.set_servers(vec![studio()]);
    new_bot(&mut app, "Ada");
    let mut heard = Vec::new();
    app.part_mut::<ui_signin::Machines>().call = |app, server, _, _, land| {
        app.part_mut::<Late>().0.push((server.into(), land));
    };
    form::read_sign_ins(&mut app);
    change(&mut app, |f| (f.server, f.signed_out) = ("s1".into(), Vec::new()));
    form::read_sign_ins(&mut app);
    for (server, land) in std::mem::take(&mut app.part_mut::<Late>().0) {
        let claude = if server == LOCAL { "logged_out" } else { "logged_in" };
        heard.push(server);
        land(&mut app, Ok(agents(claude)), &mut Tx::default());
        let marked = signed_out(&app).contains(&Harness::ClaudeCode);
        assert!(!marked, "this machine's own is not the picked one's");
    }
    assert_eq!(heard, [LOCAL, "s1"]);
    assert_eq!(signed_out(&app), [Harness::Codex]);
    change(&mut app, |f| (f.server, f.signed_out) = (CLOUD.into(), Vec::new()));
    form::read_sign_ins(&mut app);
    change(&mut app, |f| f.signed_out = vec![Harness::Codex]);
    form::read_sign_ins(&mut app);
    assert!(signed_out(&app).is_empty(), "so nothing is held either");
    assert!(
        app.part_mut::<Late>().0.is_empty(),
        "a machine not made yet has none to ask"
    );
}

/// The list of machines as this one tells it: Studio, `status`.
fn remote(status: &str) -> Value {
    json!([{
        "id": "s1", "name": "Studio", "named": false, "url": "wss://box", "on": true, "status": status,
        "beta": false, "app": false, "transcription": false, "restarting": false, "terminalTabs": true,
        "cloud": false, "cloudBot": false, "kind": "linux",
    }])
}

#[test]
fn a_machine_that_comes_up_is_asked_again_and_only_then() {
    let (mut app, calls) = app(&signing(agents("logged_in"), json!("!gone")));
    let hear = |app: &mut App, status| app.heard_from(LOCAL, "servers_changed", remote(status), &mut Tx::default());
    let asks = || asked(&calls, "agent_accounts").len();
    hear(&mut app, "connecting");
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = "s1".into());
    form::read_sign_ins(&mut app);
    let before = asks();
    hear(&mut app, "connecting");
    assert_eq!(asks(), before);
    hear(&mut app, "connected");
    hear(&mut app, "connected");
    assert_eq!(asks(), before + 1);
}

#[test]
fn the_chord_and_a_bot_being_made_open_no_sign_in() {
    let (mut app, _) = app(&signing(agents("logged_in"), json!("!gone")));
    new_bot(&mut app, "Ada");
    let step = |harness| Action::PickAgent { harness, step: true };
    assert!(app.offer(&step(Harness::Codex), &mut Tx::default()));
    assert!(!app.offer(&step(Harness::Pi), &mut Tx::default()));
    change(&mut app, |f| f.busy = true);
    assert!(pick(&mut app, Harness::Codex));
    assert!(!signing_in(&app));
}

fn row(id: &str, free: Option<bool>) -> Value {
    json!({ "id": id, "label": id, "arg": id, "efforts": [], "defaultEffort": null, "free": free })
}

/// A machine whose OpenCode holds `account` and lists `list`.
fn opencode(account: Value, list: Value, waited: Value) -> Vec<(&'static str, Value)> {
    let accounts = json!([{ "harness": "opencode", "installed": true, "accounts": [account] }]);
    let mut answers = signing(accounts, waited);
    answers.retain(|(cmd, _)| *cmd != "list_models");
    answers.push(("list_models", list));
    answers
}

fn logged_out() -> Value {
    json!({ "label": "OpenCode", "state": "logged_out" })
}

/// One free model, one with a price and one it says nothing of.
fn mixed() -> Value {
    json!([
        row("oc/free", Some(true)),
        row("oc/paid", Some(false)),
        row("oc/unsaid", None)
    ])
}

/// New bot on a signed-out OpenCode, on `model`.
fn on_opencode(model: &str, list: Value, waited: Value) -> (App, Calls) {
    let (mut app, calls) = app(&opencode(logged_out(), list, waited));
    new_bot(&mut app, "Ada");
    let harness = Harness::OpenCode;
    assert!(!pick(&mut app, harness), "it can be picked signed out");
    app.chats(|store| {
        store.set_harness(harness);
        store.set_model(ModelId::new(model), None);
    });
    (app, calls)
}

fn pick_model(app: &mut App, model: &str, step: bool) -> bool {
    let model = ModelId::new(model);
    app.offer(
        &Action::PickModel {
            model,
            effort: None,
            step,
        },
        &mut Tx::default(),
    )
}

#[test]
fn a_signed_out_opencode_is_unmarked_and_makes_a_bot_on_a_free_model() {
    let (mut app, calls) = on_opencode("oc/free", mixed(), json!("!gone"));
    assert_eq!(signed_out(&app), [Harness::OpenCode]);
    assert!(form::marked(form::form(&app).unwrap()).is_empty());
    press(&mut app);
    assert!(!signing_in(&app));
    assert_eq!(asked(&calls, "start_bot")[0]["model"], "oc/free");
}

#[test]
fn its_other_models_are_signed_in_for() {
    for other in ["oc/paid", "oc/unsaid", "oc/unlisted"] {
        let (mut app, _) = on_opencode("oc/free", mixed(), json!("!gone"));
        assert!(pick_model(&mut app, other, true), "the chord goes past it");
        assert!(!signing_in(&app));
        assert!(!pick_model(&mut app, "oc/free", false));
        assert!(pick_model(&mut app, other, false));
        assert!(signing_in(&app), "{other}");
        let (mut rt, key) = window(app);
        key(&mut rt, Key::Escape, Mods::default());
        assert!(!signing_in(&rt.state));
        assert_eq!(rt.state.store.controls.model.as_str(), "oc/free");

        let (mut app, calls) = on_opencode(other, mixed(), json!("!gone"));
        press(&mut app);
        assert!(signing_in(&app), "{other}, already picked");
        assert!(asked(&calls, "create_bot").is_empty());
        assert!(form::form(&app).is_some_and(|f| !f.busy));
    }
}

#[test]
fn with_no_model_picked_it_takes_all_of_them_being_free() {
    for (other, made) in [(true, 1), (false, 0)] {
        let list = json!([row("oc/free", Some(true)), row("oc/other", Some(other))]);
        let (mut app, calls) = on_opencode("", list, json!("!gone"));
        press(&mut app);
        assert_eq!(asked(&calls, "create_bot").len(), made);
        assert_eq!(signing_in(&app), !other);
    }
}

#[test]
fn a_sign_in_picks_the_model_it_was_for_where_it_covers_it() {
    for (provider, on) in [("oc", "oc/paid"), ("openai", "oc/free")] {
        let (mut app, calls) = on_opencode("oc/free", mixed(), json!(true));
        let account = json!({ "provider": provider, "label": provider, "state": "logged_in" });
        answer(&mut app, &calls, &opencode(account, mixed(), json!(true)));
        assert!(pick_model(&mut app, "oc/paid", false));
        assert!(!signing_in(&app));
        assert_eq!(app.store.controls.model.as_str(), on, "signed in to {provider}");
        assert!(signed_out(&app).is_empty());
    }
}

#[test]
fn a_model_is_free_by_the_word_of_the_machine_the_bot_will_run_on() {
    let (mut app, _) = on_opencode("oc/unsaid", mixed(), json!("!gone"));
    app.cloud.set_servers(vec![studio()]);
    app.part_mut::<ui_signin::Machines>().call = |app, server, _, _, land| {
        app.part_mut::<Late>().0.push((server.into(), land));
    };
    change(&mut app, |f| f.server = "s1".into());
    form::read_sign_ins(&mut app);
    let there = json!([row("oc/paid", Some(true))]);
    app.answer_everywhere(&["list_models"], move |_, _| Ok(there.clone()));
    let (on, land) = app.part_mut::<Late>().0.remove(0);
    assert_eq!(on, "s1");
    let out = json!([{ "harness": "opencode", "installed": true, "accounts": [logged_out()] }]);
    land(&mut app, Ok(out), &mut Tx::default());
    assert!(!pick_model(&mut app, "oc/paid", false));
    assert!(pick_model(&mut app, "oc/free", true), "which only this machine lists");
}

/// New bot on Studio, which has every agent but Claude Code and Codex, an added
/// one gone from it too. This machine has them all. `waited` ends a sign-in.
fn on_studio(waited: Value) -> (App, Calls) {
    let (mut app, calls) = app(&[]);
    let heard = calls.clone();
    let cmds = [
        "agent_accounts",
        "agent_availability",
        "install_agent",
        "agent_login_start",
        "agent_login_wait",
        "agent_login_cancel",
        "refresh_models",
        "list_models",
        "list_bots",
        "create_bot",
        "start_bot",
    ];
    let bots = json!(app.store.bots);
    app.answer_everywhere(&cmds, move |cmd, args| {
        heard.lock().unwrap().push((cmd.into(), args.clone()));
        let put = |harness: &str| asked(&heard, "install_agent").iter().any(|a| a["harness"] == harness);
        Ok(match cmd {
            "agent_accounts" => {
                let agent = |id: &str| json!({ "harness": id, "installed": put(id), "accounts": [{ "label": id, "state": "logged_out" }] });
                json!([agent("claude_code"), agent("codex")])
            }
            "agent_availability" => studios(&put),
            "agent_login_start" => json!({ "url": "https://example.com", "code": "AB-CD" }),
            "agent_login_wait" if waited != true => return Err(waited.clone()),
            "agent_login_wait" => json!(true),
            "list_models" => models("opus"),
            "list_bots" => bots.clone(),
            "create_bot" => made(),
            "start_bot" => chat(),
            _ => Value::Null,
        })
    });
    app.heard_from(LOCAL, "servers_changed", remote("connected"), &mut Tx::default());
    app.store.land_agents_of(LOCAL, studios(&|_| true));
    app.store.land_agents_of("s1", studios(&|_| false));
    new_bot(&mut app, "Ada");
    change(&mut app, |f| f.server = "s1".into());
    (app, calls)
}

/// The agents of a machine where only those `put` there run, and pi.
fn studios(put: &dyn Fn(&str) -> bool) -> Value {
    let agent = |id: &str, there: bool| json!({ "harness": id, "available": there, "label": id, "reason": format!("{id} is gone") });
    let mut added = agent("acp:kiro", put("acp:kiro"));
    added["acp"] = json!({});
    json!([
        agent("claude_code", put("claude_code")),
        agent("codex", put("codex")),
        agent("pi", true),
        added,
    ])
}

fn missing(app: &App, harness: Harness) -> bool {
    app.store
        .missing_on(&form::runs_on(app, form::form(app).unwrap()).unwrap(), harness)
        .is_some()
}

#[test]
fn create_installs_an_agent_the_picked_server_lacks_and_makes_no_bot() {
    let (mut app, calls) = on_studio(json!("gone"));
    press(&mut app);
    assert!(signing_in(&app));
    assert_eq!(asked(&calls, "install_agent"), [json!({ "harness": "claude_code" })]);
    assert!(asked(&calls, "create_bot").is_empty());
    assert!(form::form(&app).is_some_and(|f| !f.busy));
}

#[test]
fn a_missing_agent_is_the_picked_servers_own() {
    let (mut app, calls) = on_studio(json!("gone"));
    assert!(missing(&app, Harness::ClaudeCode));
    change(&mut app, |f| f.server = LOCAL.into());
    assert!(!missing(&app, Harness::ClaudeCode));
    assert!(!pick(&mut app, Harness::Codex), "this machine has it");
    press(&mut app);
    assert!(asked(&calls, "install_agent").is_empty());
    assert_eq!(asked(&calls, "create_bot").len(), 1);
}

#[test]
fn a_server_that_does_not_say_what_it_has_still_makes_a_bot() {
    let (mut app, calls) = on_studio(json!("gone"));
    app.store.land_agents_of("s1", json!([]));
    assert!(!pick(&mut app, Harness::Codex));
    press(&mut app);
    assert!(!signing_in(&app));
    assert_eq!(asked(&calls, "create_bot").len(), 1);
}

#[test]
fn a_missing_agent_is_installed_and_signed_in_as_it_is_picked() {
    let (mut app, calls) = on_studio(json!(true));
    let step = Action::PickAgent {
        harness: Harness::Codex,
        step: true,
    };
    assert!(app.offer(&step, &mut Tx::default()), "the chord goes past it");
    assert!(asked(&calls, "install_agent").is_empty());
    assert!(!pick(&mut app, Harness::Pi));
    assert!(pick(&mut app, Harness::Codex));
    assert_eq!(asked(&calls, "install_agent"), [json!({ "harness": "codex" })]);
    assert!(!signing_in(&app));
    assert_eq!(app.store.controls.harness, Harness::Codex);
    assert!(!missing(&app, Harness::Codex));
    assert!(missing(&app, Harness::ClaudeCode));
}

#[test]
fn an_install_whose_sign_in_is_closed_leaves_the_agent_signed_out() {
    let (mut app, _) = on_studio(json!("gone"));
    press(&mut app);
    let (mut rt, key) = window(app);
    key(&mut rt, Key::Escape, Mods::default());
    assert!(!signing_in(&rt.state));
    assert!(!missing(&rt.state, Harness::ClaudeCode));
    assert_eq!(signed_out(&rt.state), [Harness::ClaudeCode]);
}

#[test]
fn a_missing_agent_dray_cannot_install_says_why_and_makes_no_bot() {
    let (mut app, calls) = on_studio(json!("gone"));
    let kiro = serde_json::from_value(json!("acp:kiro")).unwrap();
    app.chats(|store| store.set_harness(kiro));
    press(&mut app);
    assert_eq!(error(&app).as_deref(), Some("acp:kiro is gone"));
    assert!(asked(&calls, "create_bot").is_empty());
    assert!(form::form(&app).is_some_and(|f| !f.busy));
}

#[test]
fn an_edited_bot_is_saved_whatever_its_server_lacks() {
    let (mut app, calls) = on_studio(json!("gone"));
    app.store.land_agents_of(LOCAL, studios(&|_| false));
    let bot = app.store.bots[0].clone();
    app.act(Action::EditBot(bot.id), &mut Tx::default());
    press(&mut app);
    assert!(!signing_in(&app));
    assert!(asked(&calls, "install_agent").is_empty());
}

/// Calls a test answers itself.
#[derive(Default)]
struct Late(Vec<(String, ui_signin::Land)>);
