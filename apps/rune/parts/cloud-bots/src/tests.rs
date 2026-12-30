//! What the page asks for and when, over a wire that answers from here. React
//! has no tests of its own for this tab; each case is one of its effects or
//! promise chains.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rune::{Cx, Env, Runtime, Side, Tx, col};
use ui_base::cloud::{MachineSignIns, SignInAgent};
use ui_base::kit::At;
use ui_base::servers::LOCAL;
use ui_base::servers::fixture::server_json;
use ui_base::{App, Place, Reply, Value, json};

use crate::far::answer_far;
use crate::page::{ADD_MENU, HOURS_MENU};
use crate::state::{self, Body, CloudTab, Setup};
use crate::{CloudBots, signin};

/// A server that can fail one command and answers the rest as a paid account
/// with its machine up. Every call is kept, a remote's under `m1:`.
struct World {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

type Over = &'static [(&'static str, fn() -> Reply)];

fn machine(status: &str) -> Value {
    let more = json!({ "name": "Cloud", "status": status, "cloud": true, "cloudBot": true, "kind": "cloud" });
    json!([server_json("m1", more)])
}

fn account_json(plan: bool) -> Value {
    json!({
        "payments": true, "priceCents": 1200, "includedHours": 100, "centsPerHour": 12, "creditDollars": [10],
        "org": { "id": "o", "name": "Acme", "slug": "acme" }, "machine": null,
        "plan": plan.then(|| json!({ "name": "Cloud", "status": "active", "periodEnd": "2026-01-09T12:00:00Z", "ends": false })),
        "hours": null,
    })
}

fn bot(id: &str, path: &str) -> Value {
    json!({ "id": id, "name": "Developer", "path": path, "created": "2025-12-01T09:00:00Z", "avatar": null })
}

fn chat(id: &str, cwd: &str, created: &str, more: Value) -> Value {
    let item = json!({ "cwd": cwd, "projectPath": cwd, "created": created });
    let mut item = ui_base::store::fixture::session_json(id, "Developer", created, item);
    for (k, v) in more.as_object().into_iter().flatten() {
        item[k] = v.clone();
    }
    item
}

/// A paid account's usual answers.
fn usual(name: &str) -> Reply {
    Ok(match name {
        "cloud_api" => account_json(true),
        "account_state" => json!({ "user": { "id": "u" } }),
        "cloud_info" => json!({ "on": true, "listed": true }),
        "list_servers" => machine("connected"),
        "start_cloud_machine" => json!("m1"),
        "list_bots" => json!([]),
        "m1:list_bots" | "m1:list_session_index_items" => json!([]),
        "m1:agent_accounts" => json!([
            { "harness": "codex", "accounts": [{ "label": "Codex", "state": "logged_in", "detail": null }] },
            { "harness": "grok", "accounts": [{ "label": "Grok", "state": "logged_in", "detail": "ada@x.ai" }] },
        ]),
        "m1:get_integrations" => json!({ "github": { "userName": "ada" } }),
        "m1:create_bot" => bot("new", "/cloud/new"),
        // As the wire hands it over: a snapshot's own answers are never qualified.
        "m1:finish_bot_move" => bot("moved", "dray://m1/cloud/moved"),
        "m1:list_models" => ["gpt-6.2-luna", "gpt-6.2-terra"]
            .map(|id| json!({ "id": id, "label": id, "arg": id, "efforts": [], "defaultEffort": null, "supportsFast": false }))
            .into(),
        "m1:start_bot" => chat("started", "/cloud/new", "2026-01-01T12:00:00Z", Value::Null),
        "begin_bot_move" => json!({ "path": "/tmp/packed", "bytes": 1 }),
        "carry_bot" => json!("/cloud/landed"),
        // Asked how it ended, the old server says it gave the bot up.
        "leave_bot_move" | "drop_bot_move" => json!({ "kept": false, "tasks": 0 }),
        "m1:receive_bot_move" | "resume_boat" => Value::Null,
        other => return Err(format!("unexpected `{other}`").into()),
    })
}

impl World {
    fn open(over: Over) -> (App, World) {
        World::with(over, |_| {})
    }

    fn with(over: Over, before: impl FnOnce(&mut App)) -> (App, World) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut app = App::with_parts(&[&CloudBots]);
        let kept = calls.clone();
        let known = over.iter().find(|(cmd, _)| *cmd == "list_servers");
        let servers = known.map_or_else(|| usual("list_servers"), |(_, answer)| answer());
        let answer = Arc::new(move |name: &str, args: Value| {
            kept.lock().unwrap().push((name.to_string(), args));
            let own = over.iter().find(|(cmd, _)| *cmd == name);
            own.map_or_else(|| usual(name), |(_, answer)| answer())
        });
        let cmds = [
            "cloud_api",
            "account_state",
            "cloud_info",
            "list_bots",
            "start_cloud_machine",
            "resume_boat",
            "begin_bot_move",
            "carry_bot",
            "receive_bot_move",
            "leave_bot_move",
            "drop_bot_move",
            "finish_bot_move",
            "list_session_index_items",
            "agent_accounts",
            "get_integrations",
        ];
        let here = answer.clone();
        app.answer_with(&cmds, move |cmd, args| {
            // The cloud store's own calls reach a snapshot with no server's name.
            let there = matches!(
                cmd,
                "agent_accounts"
                    | "get_integrations"
                    | "receive_bot_move"
                    | "finish_bot_move"
                    | "list_session_index_items"
            );
            let name = if there { format!("m1:{cmd}") } else { cmd.into() };
            here(&name, args.clone())
        });
        answer_far(&app, move |name, args| answer(name, args));
        before(&mut app);
        if let Ok(list) = servers {
            land(&mut app, list);
        }
        state::opened(&mut app);
        (app, World { calls })
    }

    /// The commands asked for since last looked.
    fn asked(&self) -> Vec<String> {
        let calls = std::mem::take(&mut *self.calls.lock().unwrap());
        calls.into_iter().map(|(name, _)| name).collect()
    }

    fn args(&self, name: &str) -> Value {
        let calls = self.calls.lock().unwrap();
        let found = calls.iter().find(|(n, _)| n == name);
        found.unwrap_or_else(|| panic!("`{name}` was not asked")).1.clone()
    }

    fn count(&self, name: &str) -> usize {
        self.calls.lock().unwrap().iter().filter(|(n, _)| n == name).count()
    }
}

/// The app's list of servers is now `list`, and each one up says hello.
fn land(app: &mut App, list: Value) {
    app.heard_from(LOCAL, "servers_changed", list, &mut Tx::default());
    if app.machines.servers.connected("m1") {
        app.heard_from("m1", "live_state", json!({}), &mut Tx::default());
    }
    state::catch_up(app);
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn setup(app: &App) -> &Setup {
    let page = app.part::<CloudTab>().and_then(|c| c.page.as_ref()).expect("a page");
    match &page.body {
        Body::Setup(setup) => setup,
        _ => panic!("the steps are not up"),
    }
}

fn on_machine(app: &App) -> bool {
    let page = app.part::<CloudTab>().and_then(|c| c.page.as_ref()).expect("a page");
    matches!(page.body, Body::Machine(_))
}

fn down() -> Reply {
    Ok(machine("disconnected"))
}

fn nothing() -> Reply {
    Ok(Value::Null)
}

fn refused() -> Reply {
    Err("refused".into())
}

fn has_a_bot() -> Reply {
    Ok(json!([bot("moved", "/cloud/moved")]))
}

#[test]
fn a_signed_out_reader_is_asked_to_sign_in_and_nothing_else() {
    let (mut app, _) = World::open(&[("cloud_api", || Err("signed_out".into()))]);
    assert!(state::signed_out(app.cloud.cloud_bots().error.as_deref()));
    let page = app.part_mut::<CloudTab>().page.as_ref().unwrap();
    assert!(matches!(page.body, Body::Unread));
}

#[test]
fn a_failed_read_keeps_the_account_last_read() {
    let (mut app, _) = World::open(&[]);
    app.answer_with(&["cloud_api"], |_, _| refused());
    state::refresh(&mut app);
    let read = app.cloud.cloud_bots();
    assert_eq!(read.error.as_deref(), Some("refused"));
    assert!(read.bots.is_some());
    setup(&app);
}

#[test]
fn a_plan_with_no_bot_shows_the_steps_and_reads_the_machine() {
    let (app, world) = World::open(&[]);
    assert_eq!(world.count("start_cloud_machine"), 0);
    // Codex signed in with no name of its own goes by its label, and leads Grok.
    assert_eq!(setup(&app).agent(), Some(SignInAgent::Codex));
    let signs = &setup(&app).signs;
    assert_eq!(signs.who(SignInAgent::Codex), Some("Codex"));
    assert_eq!(signs.who(SignInAgent::Gh), Some("ada"));
    assert_eq!(signs.who(SignInAgent::Claude), None);
}

#[test]
fn no_plan_starts_no_machine() {
    let (app, world) = World::open(&[("cloud_api", || Ok(account_json(false))), ("list_servers", down)]);
    assert!(on_machine(&app));
    assert_eq!(world.count("start_cloud_machine"), 0);
}

#[test]
fn the_machine_is_made_once_and_a_failure_waits_for_retry() {
    let (mut app, world) = World::open(&[("list_servers", || Ok(json!([]))), ("start_cloud_machine", refused)]);
    assert_eq!(world.count("start_cloud_machine"), 1);
    assert_eq!(setup(&app).start.error.as_deref(), Some("refused"));
    land(&mut app, machine("connecting"));
    assert_eq!(world.count("start_cloud_machine"), 1);
    state::start_machine(&mut app);
    assert_eq!(world.count("start_cloud_machine"), 2);
}

#[test]
fn a_machine_that_pauses_later_is_woken_again() {
    let (mut app, world) = World::open(&[("list_servers", down)]);
    assert_eq!(world.count("start_cloud_machine"), 1);
    land(&mut app, machine("connected"));
    land(&mut app, machine("disconnected"));
    assert_eq!(world.count("start_cloud_machine"), 2);
    // Still down says nothing new.
    land(&mut app, machine("disconnected"));
    assert_eq!(world.count("start_cloud_machine"), 2);
}

#[test]
fn a_bot_on_cloud_shows_the_machine_and_a_sleeping_one_is_left_asleep() {
    let (mut app, world) = World::open(&[("m1:list_bots", has_a_bot)]);
    assert!(on_machine(&app));
    land(&mut app, machine("disconnected"));
    world.asked();
    state::closed(&mut app);
    state::opened(&mut app);
    // `list_servers` answers up here, so the page is put to sleep by hand.
    land(&mut app, machine("disconnected"));
    let page = app.part::<CloudTab>().unwrap().page.as_ref().unwrap();
    assert_eq!(page.signs().unwrap().who(SignInAgent::Grok), Some("ada@x.ai"));
    assert!(!world.asked().contains(&"start_cloud_machine".to_string()));
}

#[test]
fn a_read_that_fails_answers_what_was_last_read_in_full() {
    let (mut app, _) = World::open(&[]);
    app.answer_with(&["agent_accounts", "get_integrations"], |_, _| refused());
    state::signed_in(&mut app, true);
    assert_eq!(setup(&app).signs.who(SignInAgent::Codex), Some("Codex"));
    // Kept in the store's own words: an agent signed out is left out, never a
    // null, which would cost every machine's sign-ins as the file is next read.
    let kept: MachineSignIns = app.cloud.kept_sign_ins("m1").expect("kept");
    let who: Vec<_> = kept.keys().copied().collect();
    assert_eq!(who, [SignInAgent::Codex, SignInAgent::Gh, SignInAgent::Grok]);
}

#[test]
fn create_makes_the_bot_and_its_chat_on_the_agent_signed_in() {
    let (mut app, world) = World::open(&[]);
    world.asked();
    state::add_bot(&mut app);
    assert_eq!(
        world.args("m1:create_bot"),
        json!({ "name": "Cloud Bot", "avatar": { "shape": "round", "hue": 250, "colour": "white" }, "space": null })
    );
    // Codex on a ChatGPT login serves no `gpt-6.2-sol` here, so its first is taken.
    assert_eq!(
        world.args("m1:start_bot"),
        json!({
            "id": "new", "harness": "codex", "model": "gpt-6.2-luna",
            "effort": null, "fast": false, "permissionMode": "auto",
        })
    );
    assert_eq!(
        world.asked(),
        [
            "m1:create_bot",
            "m1:list_bots",
            "m1:list_session_index_items",
            "m1:list_models",
            "m1:start_bot",
            // Ahead as it is listed, then whole as it opens, for the copy on disk.
            "m1:get_session_by_id",
            "m1:get_session_by_id",
            // The chat opened, for its composer's picker.
            "m1:list_models",
            "m1:set_open_chats"
        ]
    );
    // The wire learnt where the chat lives, so it is read from there too.
    assert_eq!(app.nav.session.as_deref(), Some("started"));
}

#[test]
fn models_that_wont_list_leave_the_agents_default() {
    let (mut app, world) = World::open(&[("m1:list_models", refused)]);
    state::add_bot(&mut app);
    assert_eq!(world.args("m1:start_bot")["model"], "gpt-6.2-sol");
}

#[test]
fn a_failed_create_stays_on_the_steps_and_says_why() {
    let (mut app, world) = World::open(&[("m1:create_bot", refused)]);
    state::add_bot(&mut app);
    let add = &setup(&app).add;
    assert!(!add.busy);
    assert_eq!(add.error.as_deref(), Some("refused"));
    assert_eq!(world.count("m1:start_bot"), 0);
    assert_eq!(app.nav.session, None);
}

#[test]
fn a_bot_whose_chat_would_not_start_is_kept_and_only_its_chat_tried_again() {
    static TRIED: AtomicBool = AtomicBool::new(false);
    fn start() -> Reply {
        match TRIED.swap(true, Ordering::Relaxed) {
            false => refused(),
            true => usual("m1:start_bot"),
        }
    }
    let (mut app, world) = World::open(&[("m1:start_bot", start)]);
    state::add_bot(&mut app);
    assert_eq!(setup(&app).add.error.as_deref(), Some("refused"));
    assert_eq!(state::add_label(&app), "Try again");
    world.asked();
    state::add_bot(&mut app);
    assert_eq!(world.count("m1:create_bot"), 0);
    assert_eq!(app.nav.session.as_deref(), Some("started"));
}

#[test]
fn only_this_machines_bots_are_offered_to_move() {
    let (app, _) = World::with(&[], |app| {
        let bots = json!([bot("a", "/bots/a"), bot("b", "dray://m1/bots/b")]);
        app.store.land_bots(bots);
    });
    let ids: Vec<_> = state::bots_here(&app).map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["a"]);
}

/// Opens the page with one bot on this machine, picked to move.
fn moving(over: Over) -> (App, World) {
    let (mut app, world) = World::with(over, |app| app.store.land_bots(json!([bot("a", "/bots/a")])));
    state::pick(&mut app, Some("a".into()));
    assert_eq!(state::add_label(&app), "Move Developer");
    world.asked();
    state::add_bot(&mut app);
    (app, world)
}

#[test]
fn move_carries_the_bot_over_and_opens_the_chat_it_had() {
    let (app, world) = moving(&[("m1:list_session_index_items", || {
        Ok(json!([
            chat("newest", "dray://m1/cloud/moved/", "2026-01-03T00:00:00Z", Value::Null),
            chat("older", "dray://m1/cloud/moved", "2026-01-01T00:00:00Z", Value::Null),
            chat(
                "settled",
                "dray://m1/cloud/moved",
                "2026-01-04T00:00:00Z",
                json!({ "archived": true })
            ),
            chat(
                "elsewhere",
                "dray://m1/cloud/other",
                "2026-01-05T00:00:00Z",
                Value::Null
            ),
        ]))
    })]);
    assert_eq!(
        world.args("carry_bot"),
        json!({ "from": "local", "to": "m1", "path": "/tmp/packed" })
    );
    let id = world.args("begin_bot_move")["moveId"].clone();
    assert_eq!(world.args("begin_bot_move"), json!({ "id": "a", "moveId": id }));
    assert_eq!(
        world.args("m1:receive_bot_move"),
        json!({ "moveId": id, "path": "/cloud/landed" })
    );
    assert_eq!(world.args("leave_bot_move"), json!({ "moveId": id }));
    assert_eq!(world.args("m1:finish_bot_move"), json!({ "moveId": id }));
    assert_eq!(world.count("m1:start_bot"), 0);
    assert_eq!(app.nav.session.as_deref(), Some("newest"));
}

#[test]
fn a_moved_bot_with_no_chat_starts_one() {
    let (_, world) = moving(&[]);
    assert_eq!(world.args("m1:start_bot")["id"], "moved");
}

#[test]
fn a_move_that_cant_be_carried_is_undone_at_both_ends() {
    let (app, world) = moving(&[
        ("carry_bot", refused),
        ("drop_bot_move", nothing),
        ("m1:drop_bot_move", nothing),
    ]);
    let undone = ["drop_bot_move", "m1:drop_bot_move"].map(|cmd| world.count(cmd));
    assert_eq!(undone, [1, 1]);
    assert_eq!(world.count("m1:finish_bot_move"), 0);
    assert_eq!(setup(&app).add.error.as_deref(), Some("refused"));
}

#[test]
fn a_move_the_machine_wont_take_never_asks_the_bot_to_go() {
    let (app, world) = moving(&[
        ("m1:receive_bot_move", || Err("unknown command receive_bot_move".into())),
        ("drop_bot_move", nothing),
        ("m1:drop_bot_move", nothing),
    ]);
    assert_eq!(world.count("leave_bot_move"), 0);
    let undone = ["drop_bot_move", "m1:drop_bot_move"].map(|cmd| world.count(cmd));
    assert_eq!(undone, [1, 1]);
    assert_eq!(setup(&app).add.error.as_deref(), Some("Cloud needs an update"));
}

#[test]
fn a_move_wakes_the_machine_first() {
    // Read while up, then gone to sleep before the press.
    let (mut app, world) = World::with(&[], |app| app.store.land_bots(json!([bot("a", "/bots/a")])));
    state::pick(&mut app, Some("a".into()));
    land(&mut app, machine("disconnected"));
    world.asked();
    state::add_bot(&mut app);
    let asked = world.asked();
    let at = |cmd: &str| asked.iter().position(|c| c == cmd).expect(cmd);
    assert!(at("resume_boat") < at("begin_bot_move"));
}

#[test]
fn closing_the_page_keeps_only_the_account_and_the_skip() {
    let (mut app, _) = World::open(&[("start_cloud_machine", refused), ("list_servers", down)]);
    assert!(setup(&app).start.error.is_some());
    state::closed(&mut app);
    assert!(app.part::<CloudTab>().unwrap().page.is_none());
    assert!(app.cloud.cloud_bots().bots.is_some());
    // Skipping GitHub is the one thing the steps remember.
    state::skip_github(&mut app);
    state::opened(&mut app);
    assert!(state::github_skipped(&app));
    assert!(!setup(&app).add.busy);
}

/// The list is still to come: a paid reader sees the plan,
/// not steps that can't work, and nothing is started for them.
#[test]
fn with_no_server_list_there_are_no_steps_and_no_machine_is_started() {
    let (mut app, world) = World::open(&[("list_servers", refused)]);
    assert!(on_machine(&app));
    assert_eq!(world.count("start_cloud_machine"), 0);
    land(&mut app, machine("connected"));
    setup(&app);
}

#[test]
fn no_machine_is_made_before_the_accounts_own_are_listed() {
    let (mut app, world) = World::open(&[
        ("cloud_info", || Ok(json!({ "on": true, "listed": false }))),
        ("list_servers", || Ok(json!([]))),
    ]);
    assert!(on_machine(&app));
    assert_eq!(world.count("start_cloud_machine"), 0);
    app.heard_from(
        LOCAL,
        "cloud_changed",
        json!({ "on": true, "listed": true }),
        &mut Tx::default(),
    );
    state::catch_up(&mut app);
    setup(&app);
    assert_eq!(world.count("start_cloud_machine"), 1);
}

#[test]
fn step_1s_menu_goes_once_an_agent_is_signed_in() {
    let (mut app, _) = World::open(&[("m1:agent_accounts", || Ok(json!([])))]);
    assert!(setup(&app).agent().is_none());
    app.open_menu(ADD_MENU, At::Key(ADD_MENU.into(), Side::Bottom));
    app.answer_with(&["agent_accounts", "get_integrations"], |cmd, _| {
        usual(&format!("m1:{cmd}"))
    });
    state::signed_in(&mut app, true);
    assert!(setup(&app).agent().is_some());
    assert!(app.menu.is_none());
}

#[test]
fn an_account_read_by_another_part_settles_the_page() {
    let (mut app, _) = World::open(&[("cloud_api", || Ok(account_json(false)))]);
    assert!(on_machine(&app));
    assert!(!state::catch_up(&mut app));
    app.answer_with(&["cloud_api"], |_, _| Ok(account_json(true)));
    app.cloud.want_bots();
    assert!(state::catch_up(&mut app));
    setup(&app);
    assert!(!state::catch_up(&mut app));
}

#[test]
fn a_machine_from_before_bots_has_none_and_one_out_of_reach_keeps_its_own() {
    let (mut app, _) = World::open(&[("m1:list_bots", has_a_bot)]);
    app.answer_with(&[], |_, _| refused());
    answer_far(&app, |_, _| refused());
    state::read_bots(&mut app, "m1", |_, _| {});
    assert!(on_machine(&app));
    app.answer_with(&[], |_, _| refused());
    answer_far(&app, |_, _| Err("unknown command `list_bots`".into()));
    state::read_bots(&mut app, "m1", |_, _| {});
    assert!(!on_machine(&app));
}

#[test]
fn a_menu_goes_with_the_page_and_with_its_button() {
    let (mut app, _) = World::open(&[("m1:list_bots", has_a_bot)]);
    let open = |app: &mut App, id: &str| app.open_menu(id, At::Key(id.into(), Side::Bottom));
    open(&mut app, HOURS_MENU);
    state::closed(&mut app);
    assert!(app.menu.is_none());
    state::opened(&mut app);
    open(&mut app, ADD_MENU);
    app.land_bots("m1", json!([]));
    state::settle(&mut app, false);
    assert!(app.menu.is_none());
    // Another part's is not this page's to close.
    open(&mut app, "sidebar");
    state::closed(&mut app);
    assert!(app.menu.is_some());
}

#[test]
fn step_3_starts_over_once_its_agent_signs_out() {
    let (mut app, _) = World::with(&[("begin_bot_move", refused), ("drop_bot_move", nothing)], |app| {
        app.store.land_bots(json!([bot("a", "/bots/a")]))
    });
    state::pick(&mut app, Some("a".into()));
    state::add_bot(&mut app);
    assert!(setup(&app).add.error.is_some());
    app.answer_with(&["agent_accounts", "get_integrations"], |_, _| Ok(json!([])));
    state::signed_in(&mut app, true);
    assert!(setup(&app).agent().is_none());
    assert_eq!(setup(&app).picked, None);
    assert_eq!(setup(&app).add.error, None);
}

#[test]
fn a_checkout_with_no_page_of_its_own_reads_the_plan_at_once() {
    let (mut app, world) = World::open(&[("cloud_api", || Ok(account_json(false)))]);
    world.asked();
    let calls = world.calls.clone();
    app.answer_with(&["cloud_api"], move |cmd, args| {
        calls.lock().unwrap().push((cmd.into(), args.clone()));
        Ok(match text(&args["method"]) {
            "POST" => json!({ "url": null }),
            _ => account_json(true),
        })
    });
    state::subscribe(&mut app);
    let calls = world.calls.lock().unwrap();
    let paths: Vec<_> = calls.iter().map(|(_, a)| text(&a["path"])).collect();
    assert_eq!(paths, ["bots/checkout", "bots"]);
    let page = app.part::<CloudTab>().unwrap().page.as_ref().unwrap();
    assert!(!page.plan.busy);
    assert!(matches!(page.body, Body::Setup(_)));
}

#[test]
fn a_failed_payment_page_says_so_beside_its_own_button() {
    let (mut app, _) = World::open(&[]);
    app.answer_with(&["cloud_api"], |_, _| refused());
    state::buy_hours(&mut app, 10.0);
    let errors = |app: &App| {
        let page = app.part::<CloudTab>().unwrap().page.as_ref().unwrap();
        (page.plan.error.clone(), page.hours_error.clone())
    };
    assert_eq!(errors(&app), (None, Some("refused".into())));
    state::manage(&mut app);
    assert_eq!(errors(&app).0.as_deref(), Some("refused"));
    state::subscribe(&mut app);
    let page = app.part::<CloudTab>().unwrap().page.as_ref().unwrap();
    assert!(!page.plan.busy);
}

#[test]
fn subscribe_and_buy_hours_lead_to_a_checkout() {
    for (plan, button) in [(false, "cloud/subscribe"), (true, "cloud/buy-hours")] {
        let mut app = App::with_parts(&[&CloudBots]);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        app.answer_with(&["cloud_api"], move |_, args| {
            if args["method"] == "POST" {
                kept.lock().unwrap().push(text(&args["path"]).to_string());
                return refused();
            }
            Ok(account_json(plan))
        });
        state::opened(&mut app);
        let view = |app: &App, _: &mut Cx<App>| {
            let page = app.draw(Place::SettingsTab("cloud"));
            col().w_full().h_full().children(page).children(app.take_layer())
        };
        let mut rt = Runtime::new(app, view, (640.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.click(button);
        rt.frame(0.0);
        let hours = rt.find_all_by_role("menuitem", "83 h").len();
        let asked = asked.lock().unwrap();
        match plan {
            false => assert_eq!((asked.as_slice(), hours), (["bots/checkout".to_string()].as_slice(), 0)),
            true => assert_eq!((asked.len(), hours), (0, 1)),
        }
    }
}

#[test]
fn a_sign_in_opens_on_the_machine_reads_again_and_goes_with_its_page() {
    let (mut app, world) = World::open(&[("m1:list_bots", has_a_bot)]);
    app.part_mut::<ui_signin::Machines>().call = |app, server, cmd, _, land| {
        assert!(server == "m1" || !cmd.starts_with("agent_login"), "`{cmd}` on {server}");
        let reply = match cmd {
            "agent_login_start" => Ok(json!({ "url": "https://login.example", "code": "AB-12" })),
            "agent_login_wait" => Ok(json!(true)),
            _ => Ok(json!([])),
        };
        land(app, reply, &mut Tx::default());
    };
    world.asked();
    // A device login that ends well closes its own dialog.
    state::sign_in(&mut app, SignInAgent::Codex);
    assert!(!signin::is_open(&app));
    assert_eq!(world.asked(), ["m1:agent_accounts", "m1:get_integrations"]);

    // GitHub's is no agent, and one still waiting goes with the page.
    app.part_mut::<ui_signin::Machines>().call = |_, _, _, _, _| ();
    state::sign_in(&mut app, SignInAgent::Gh);
    assert!(signin::is_open(&app));
    land(&mut app, machine("connected"));
    assert!(signin::is_open(&app));
    state::closed(&mut app);
    assert!(!signin::is_open(&app));
    // So does one whose machine is gone.
    state::opened(&mut app);
    state::sign_in(&mut app, SignInAgent::Grok);
    land(&mut app, json!([]));
    assert!(!signin::is_open(&app));
}
