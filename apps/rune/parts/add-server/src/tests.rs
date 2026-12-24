//! The dialogs' own flow, answered from fixtures.

use rune::{El, Key, KeyEvent, Mods, Runtime, Side, Tx, col, el};
use serde::Deserialize;
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::kit::At;
use ui_base::{Action, App, Part, Place, Reply, ServerAsk, Tailscale, Value, json};
use ui_settings_rows::{header_action, header_lead};

use crate::host_key::Then;
use crate::setup::{Connect, Step};
use crate::{AddServer, State, add, host_key, scene, setup};

const LINE: &str = "ssh root@203.0.113.7";

fn app(replies: &[(&str, Reply)]) -> App {
    let mut app = App::with_parts(&[&AddServer, &Servers]);
    scene::replies(&mut app, replies);
    app
}

/// Stands for the Servers tab, which links what it is handed.
struct Servers;

#[derive(Default)]
struct Linked(Vec<(String, String)>);

impl Part for Servers {
    fn id(&self) -> &'static str {
        "servers"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        let Action::Server(ServerAsk::Link { server, org }) = action else {
            return false;
        };
        let link = (server.clone(), org.id.clone());
        app.part_mut::<Linked>().0.push(link);
        true
    }
}

fn org(id: &str) -> LinkedOrg {
    LinkedOrg {
        id: id.into(),
        name: id.into(),
        slug: id.into(),
    }
}

/// The calls named `cmd`, less the ticket each add mints for itself.
fn sent(calls: &scene::Sent, cmd: &str) -> Vec<Value> {
    let calls = calls.lock().unwrap();
    let of = calls.iter().filter(|(name, _)| name == cmd);
    of.map(|(_, args)| {
        let mut args = args.clone();
        args.as_object_mut().unwrap().remove("ticket");
        args
    })
    .collect()
}

fn ticket(calls: &scene::Sent, cmd: &str) -> String {
    let calls = calls.lock().unwrap();
    let (_, args) = calls.iter().find(|(name, _)| name == cmd).expect("a call");
    args["ticket"].as_str().expect("a ticket").to_string()
}

fn ask(app: &mut App, ask: ServerAsk) {
    app.act(Action::Server(ask), &mut Tx::default());
}

fn adding(replies: &[(&str, Reply)]) -> App {
    let mut app = app(replies);
    ask(&mut app, ServerAsk::Add(vec![]));
    scene::type_ssh(&mut app, LINE, " vps ");
    app
}

fn trust_host() -> Reply {
    Err(json!({
        "message": "This Mac has never connected to 203.0.113.7.",
        "fix": { "kind": "trust_host", "host": "203.0.113.7", "keyType": "ED25519", "fingerprint": "SHA256:x" },
    }))
}

fn missing() -> Reply {
    Err(json!({ "message": "Dray isn't installed on 203.0.113.7.", "fix": { "kind": "install" } }))
}

fn survey(git: bool, gh: bool, command: Option<&str>) -> Reply {
    Ok(json!({
        "os": "Linux",
        "tools": [
            { "id": "git", "name": "git", "found": git },
            { "id": "gh", "name": "GitHub CLI", "found": gh },
        ],
        "gitCommand": command,
    }))
}

fn step(app: &mut App) -> Step {
    app.part_mut::<State>().setup.as_ref().expect("a setup").step.clone()
}

fn up(status: &str) -> Value {
    json!([{ "id": "vps1", "status": status }])
}

#[test]
fn an_add_that_lands_closes_the_dialog() {
    let mut app = adding(&[("add_ssh_server", Ok(json!({ "id": "vps1" })))]);
    scene::submit(&mut app);
    assert!(app.part_mut::<State>().add.is_none());
}

#[test]
fn an_add_over_ssh_sends_the_line_as_typed_and_the_name_trimmed() {
    let mut app = adding(&[]);
    let calls = scene::replies(&mut app, &[("add_ssh_server", Err(json!("no")))]);
    scene::submit(&mut app);
    scene::type_ssh(&mut app, LINE, "  ");
    scene::submit(&mut app);
    let named = |name: Value| json!({ "line": LINE, "name": name });
    assert_eq!(
        sent(&calls, "add_ssh_server"),
        [named(json!("vps")), named(Value::Null)]
    );
    assert!(!ticket(&calls, "add_ssh_server").is_empty());
}

#[test]
fn an_add_by_address_sends_its_token() {
    let mut app = adding(&[]);
    let calls = scene::replies(&mut app, &[("add_server", Ok(json!({ "id": "vps1" })))]);
    scene::type_address(&mut app, "wss://m7q2", "abc", "box");
    scene::submit(&mut app);
    let args = json!({ "url": "wss://m7q2", "token": "abc", "name": "box" });
    assert_eq!(sent(&calls, "add_server"), [args]);
    assert!(!ticket(&calls, "add_server").is_empty());
}

#[test]
fn cancel_stops_the_add_that_is_out_and_no_other() {
    let mut app = adding(&[]);
    let calls = scene::replies(&mut app, &[("cancel_add_server", Ok(Value::Null))]);
    add::leave(&mut app);
    assert!(calls.lock().unwrap().is_empty(), "none is out");
    ask(&mut app, ServerAsk::Add(vec![]));
    scene::adding(&mut app, None);
    add::leave(&mut app);
    assert_eq!(ticket(&calls, "cancel_add_server"), "scene");
}

#[test]
fn nothing_typed_adds_nothing() {
    let mut app = adding(&[]);
    scene::type_ssh(&mut app, "  ", "vps");
    scene::submit(&mut app);
    let add = app.part_mut::<State>().add.as_ref().unwrap();
    assert!(!add.started && add.failure.is_none());
}

#[test]
fn a_token_is_wanted_beside_an_address() {
    let mut app = adding(&[("add_server", Ok(json!({ "id": "vps1" })))]);
    scene::type_address(&mut app, "wss://m7q2", "", "");
    scene::submit(&mut app);
    assert!(app.part_mut::<State>().add.is_some());
    scene::type_address(&mut app, "wss://m7q2", "abc", "");
    scene::submit(&mut app);
    assert!(app.part_mut::<State>().add.is_none());
}

#[test]
fn an_answer_after_cancel_does_nothing() {
    let mut app = adding(&[]);
    scene::adding(&mut app, None);
    let tried = app.part_mut::<State>().add.take().unwrap().attempt(None);
    ask(&mut app, ServerAsk::Add(vec![]));
    scene::hears(&mut app, "server_adding", json!("finding"));
    for late in [Ok(json!({ "id": "vps1" })), missing(), trust_host(), Err(json!("no"))] {
        add::land(&mut app, "scene", tried.clone(), late, &mut Tx::default());
        let state = app.part_mut::<State>();
        let add = state.add.as_ref().expect("the new dialog stays");
        assert!(add.stage.is_none() && !add.started && add.failure.is_none());
        assert!(state.setup.is_none() && state.trust.is_none());
    }
}

#[test]
fn an_add_goes_by_what_it_was_pressed_with() {
    let mut app = adding(&[("survey_server", survey(true, true, None))]);
    ask(&mut app, ServerAsk::Orgs(vec![org("a"), org("b")]));
    scene::adding(&mut app, None);
    let tried = app.part_mut::<State>().add.as_ref().unwrap().attempt(None);
    scene::type_ssh(&mut app, "ssh root@other", "other");
    app.prefs.set("dray.addServerOrg", "b");
    add::land(&mut app, "scene", tried, missing(), &mut Tx::default());
    let setup = app.part_mut::<State>().setup.as_ref().expect("a setup");
    assert_eq!((setup.line.as_str(), setup.name.as_str()), (LINE, "vps"));
    let Connect::Add { org, .. } = &setup.connect else {
        panic!()
    };
    assert_eq!(org.as_ref().map(|o| o.id.as_str()), Some("a"));
}

/// A host key's yes still saving, both dialogs cancelled since: what its answer needs.
fn left_saving(app: &mut App) -> (u64, Then) {
    scene::submit(app);
    let trust = app.part_mut::<State>().trust.take().expect("a question");
    add::leave(app);
    (trust.run, trust.then)
}

#[test]
fn a_key_saved_after_both_dialogs_were_cancelled_still_adds() {
    // React's bug, kept: the yes was pressed, and the add it stands for goes out.
    let mut app = adding(&[("add_ssh_server", trust_host())]);
    let (run, then) = left_saving(&mut app);
    let calls = scene::replies(&mut app, &[("add_ssh_server", Err(json!("no")))]);
    host_key::answered(&mut app, run, then, Ok(Value::Null));
    assert_eq!(sent(&calls, "add_ssh_server"), [json!({ "line": LINE, "name": "vps" })]);
    assert!(
        app.part_mut::<State>().add.is_none(),
        "and its failure has nowhere to show"
    );
}

#[test]
fn a_key_saved_late_leaves_the_next_dialog_alone() {
    let added = |id: &str| Ok(json!({ "id": id }));
    for late in [added("old"), missing(), trust_host(), Err(json!("no"))] {
        let linked = late.is_ok();
        let mut app = adding(&[("add_ssh_server", trust_host())]);
        ask(&mut app, ServerAsk::Orgs(vec![org("a")]));
        let (run, then) = left_saving(&mut app);
        scene::replies(&mut app, &[("add_ssh_server", late)]);
        ask(&mut app, ServerAsk::Add(vec![org("b")]));
        scene::type_ssh(&mut app, "ssh root@other", "other");
        // The new dialog has an add of its own out.
        scene::adding(&mut app, None);
        let own = app.part_mut::<State>().add.as_ref().unwrap().attempt(None);

        host_key::answered(&mut app, run, then, Ok(Value::Null));
        let state = app.part_mut::<State>();
        assert!(state.setup.is_none() && state.trust.is_none());
        let add = state.add.as_ref().expect("the new dialog stays");
        assert!(add.failure.is_none() && add.ticket.as_deref() == Some("scene"));

        add::land(&mut app, "scene", own, added("new"), &mut Tx::default());
        let mut want = vec![("new".to_string(), "b".to_string())];
        if linked {
            want.insert(0, ("old".into(), "a".into()));
        }
        assert_eq!(app.part_mut::<Linked>().0, want);
    }
}

#[test]
fn leaving_the_tab_takes_the_dialogs_and_new_orgs_open_none() {
    let mut app = adding(&[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    scene::guide(&mut app);
    ask(&mut app, ServerAsk::Leave);
    ask(&mut app, ServerAsk::Orgs(vec![]));
    let state = app.part_mut::<State>();
    assert!(state.add.is_none() && state.setup.is_none() && state.guide.is_none());
}

#[test]
fn an_add_left_behind_is_still_linked_under_another_dialog() {
    let mut app = adding(&[]);
    ask(&mut app, ServerAsk::Orgs(vec![org("a")]));
    scene::adding(&mut app, None);
    let tried = app.part_mut::<State>().add.as_ref().unwrap().attempt(None);
    ask(&mut app, ServerAsk::Leave);
    ask(&mut app, ServerAsk::Add(vec![org("b")]));
    let added = Ok(json!({ "id": "vps1" }));
    add::land(&mut app, "scene", tried.clone(), added.clone(), &mut Tx::default());
    // Counted once, however often it is answered.
    add::land(&mut app, "scene", tried, added, &mut Tx::default());
    assert_eq!(app.part_mut::<Linked>().0, [("vps1".to_string(), "a".to_string())]);
    let add = app.part_mut::<State>().add.as_ref().expect("the new dialog stays");
    assert!(!add.started && !add.busy());
}

#[test]
fn an_install_left_behind_is_still_saved_under_another_dialog() {
    let mut app = adding(&[
        ("add_ssh_server", missing()),
        ("survey_server", survey(true, true, None)),
    ]);
    ask(&mut app, ServerAsk::Orgs(vec![org("a")]));
    scene::submit(&mut app);
    scene::installing(&mut app, &[]);
    let job = setup::job(&mut app).unwrap();
    ask(&mut app, ServerAsk::Leave);
    ask(&mut app, set_up());
    let calls = scene::replies(
        &mut app,
        &[
            ("survey_server", survey(true, true, None)),
            ("add_ssh_server", Ok(json!({ "id": "new" }))),
        ],
    );
    setup::ran(&mut app, job, Ok(Value::Null));
    assert_eq!(sent(&calls, "add_ssh_server"), [json!({ "line": LINE, "name": "vps" })]);
    assert_eq!(app.part_mut::<Linked>().0, [("new".to_string(), "a".to_string())]);
    assert!(matches!(step(&mut app), Step::Picking(_)), "the other one is untouched");
}

#[test]
fn an_install_left_behind_that_fails_says_nothing_to_another_dialog() {
    let mut app = app(&[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    scene::installing(&mut app, &[]);
    let job = setup::job(&mut app).unwrap();
    ask(&mut app, ServerAsk::Leave);
    ask(&mut app, set_up());
    setup::ran(&mut app, job, Err(json!("curl: (6)")));
    let setup = app.part_mut::<State>().setup.as_ref().unwrap();
    assert!(setup.error.is_none() && matches!(setup.step, Step::Picking(_)));
}

#[test]
fn a_menu_open_as_the_add_lands_does_not_come_back_with_the_next() {
    let mut app = adding(&[("add_ssh_server", Ok(json!({ "id": "vps1" })))]);
    app.open_menu("add-server/org", At::Key("add-server/org".into(), Side::Bottom));
    scene::submit(&mut app);
    assert!(app.menu.is_none());
}

#[test]
fn a_server_that_came_up_while_the_link_was_down_is_read_again() {
    let mut app = app(&[
        ("survey_server", survey(true, true, None)),
        ("install_on_server", Ok(Value::Null)),
        ("set_server_on", Ok(Value::Null)),
        ("list_servers", Ok(up("connecting"))),
    ]);
    ask(&mut app, set_up());
    scene::install(&mut app);
    scene::replies(&mut app, &[("list_servers", Ok(up("connected")))]);
    AddServer.connected(&mut app);
    assert_eq!(step(&mut app), Step::SigningIn("vps1".into()));
}

#[test]
fn a_failure_stays_in_the_dialog_with_its_words() {
    let mut app = adding(&[("add_ssh_server", Err(json!("a bad line")))]);
    scene::submit(&mut app);
    let add = app.part_mut::<State>().add.as_ref().unwrap();
    assert_eq!(add.failure.as_ref().unwrap().message, "a bad line");
    assert!(add.started && !add.busy());
}

#[test]
fn a_key_never_seen_is_asked_about_then_added_again() {
    let mut app = adding(&[("add_ssh_server", trust_host())]);
    scene::submit(&mut app);
    assert!(app.part_mut::<State>().trust.is_some());
    let calls = scene::replies(
        &mut app,
        &[
            ("trust_host_key", Ok(Value::Null)),
            ("add_ssh_server", Ok(json!({ "id": "vps1" }))),
        ],
    );
    scene::trust(&mut app);
    let key = json!({ "line": LINE, "fingerprint": "SHA256:x" });
    assert_eq!(sent(&calls, "trust_host_key"), [key]);
    assert_eq!(sent(&calls, "add_ssh_server"), [json!({ "line": LINE, "name": "vps" })]);
    let state = app.part_mut::<State>();
    assert!(state.trust.is_none() && state.add.is_none());
}

#[test]
fn a_key_that_will_not_save_says_why() {
    let mut app = adding(&[("add_ssh_server", trust_host())]);
    scene::submit(&mut app);
    scene::replies(&mut app, &[("trust_host_key", Err(json!("the key changed")))]);
    scene::trust(&mut app);
    let trust = app.part_mut::<State>().trust.as_ref().unwrap();
    assert_eq!(trust.error.as_deref(), Some("the key changed"));
    assert!(!trust.busy);
}

#[test]
fn no_dray_there_moves_on_to_setting_it_up() {
    let mut app = adding(&[
        ("add_ssh_server", missing()),
        ("survey_server", survey(false, false, None)),
    ]);
    scene::submit(&mut app);
    assert!(app.part_mut::<State>().add.is_none());
    let setup = app.part_mut::<State>().setup.as_ref().unwrap();
    assert_eq!((setup.name.as_str(), setup.line.as_str()), ("vps", LINE));
    // git is on by default, since Dray needs it.
    assert_eq!(setup.picks, ["git"]);
}

#[test]
fn git_is_not_picked_where_it_is_there_or_takes_root() {
    for found in [
        survey(true, false, None),
        survey(false, false, Some("sudo apt install git")),
    ] {
        let mut app = app(&[("survey_server", found)]);
        ask(&mut app, set_up());
        assert!(app.part_mut::<State>().setup.as_ref().unwrap().picks.is_empty());
    }
}

fn set_up() -> ServerAsk {
    ServerAsk::SetUp {
        id: "vps1".into(),
        line: LINE.into(),
        name: "vps".into(),
    }
}

#[test]
fn an_install_connects_and_ends_on_the_logins() {
    let mut app = app(&[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    let calls = scene::replies(
        &mut app,
        &[
            ("survey_server", survey(true, true, None)),
            ("install_on_server", Ok(Value::Null)),
            ("set_server_on", Ok(Value::Null)),
            ("list_servers", Ok(up("connecting"))),
        ],
    );
    scene::toggle(&mut app, "gh");
    scene::install(&mut app);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            ("install_on_server".into(), json!({ "line": LINE, "picks": ["gh"] })),
            ("survey_server".into(), json!({ "line": LINE })),
            ("set_server_on".into(), json!({ "id": "vps1", "on": true })),
            ("list_servers".into(), json!({})),
        ]
    );
    assert_eq!(step(&mut app), Step::Connecting(Some("vps1".into())));
    scene::hears(&mut app, "servers_changed", up("connected"));
    assert_eq!(step(&mut app), Step::SigningIn("vps1".into()));
}

#[test]
fn a_late_answer_about_one_key_leaves_the_next_question_up() {
    let mut app = app(&[]);
    let calls = scene::replies(&mut app, &[("set_server_on", Ok(Value::Null))]);
    let fix = trust_host().unwrap_err()["fix"].clone();
    let about = |id: &str| ServerAsk::Trust {
        id: id.into(),
        line: LINE.into(),
        fix: fix.clone(),
    };
    ask(&mut app, about("a"));
    let first = app.part_mut::<State>().trust.take().unwrap();
    ask(&mut app, about("b"));
    host_key::answered(&mut app, first.run, first.then, Ok(Value::Null));
    assert_eq!(sent(&calls, "set_server_on"), [json!({ "id": "a", "on": true })]);
    let next = app.part_mut::<State>().trust.as_ref().expect("the second question");
    assert!(matches!(&next.then, Then::Connect(id) if id == "b"));
}

#[test]
fn rows_heard_before_the_link_dropped_are_read_again() {
    let mut app = app(&[
        ("survey_server", survey(true, true, None)),
        ("install_on_server", Ok(Value::Null)),
        ("set_server_on", Ok(Value::Null)),
        ("list_servers", Ok(up("connecting"))),
    ]);
    scene::hears(&mut app, "servers_changed", up("connected"));
    AddServer.connected(&mut app);
    ask(&mut app, set_up());
    scene::install(&mut app);
    assert_eq!(step(&mut app), Step::Connecting(Some("vps1".into())));
}

#[test]
fn a_server_already_up_is_not_waited_on() {
    let mut app = app(&[
        ("survey_server", survey(true, true, None)),
        ("install_on_server", Ok(Value::Null)),
        ("set_server_on", Ok(Value::Null)),
        ("list_servers", Ok(up("connected"))),
    ]);
    ask(&mut app, set_up());
    scene::install(&mut app);
    assert_eq!(step(&mut app), Step::SigningIn("vps1".into()));
}

#[test]
fn a_pick_that_did_not_install_is_named_and_can_be_left_out() {
    let mut app = app(&[
        ("survey_server", survey(true, false, None)),
        ("install_on_server", Ok(Value::Null)),
    ]);
    ask(&mut app, set_up());
    scene::toggle(&mut app, "gh");
    scene::install(&mut app);
    let setup = app.part_mut::<State>().setup.as_ref().unwrap();
    assert_eq!(setup.step, Step::Installing);
    assert_eq!(setup.unfinished, ["gh"]);
    assert_eq!(
        setup.error.as_deref(),
        Some("GitHub CLI did not install. Why is in the output above.")
    );
}

#[test]
fn the_log_keeps_its_last_lines_and_only_its_own_servers() {
    let mut app = app(&[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    scene::hears(&mut app, "server_installing", json!({ "line": LINE, "text": "early" }));
    scene::installing(&mut app, &[]);
    for i in 0..401 {
        let text = format!("line {i}");
        scene::hears(&mut app, "server_installing", json!({ "line": LINE, "text": text }));
    }
    scene::hears(
        &mut app,
        "server_installing",
        json!({ "line": "ssh other", "text": "not ours" }),
    );
    let log = &app.part_mut::<State>().setup.as_ref().unwrap().log;
    assert_eq!(log.len(), 400);
    let read = |line: Option<&String>| line.unwrap().replace(setup::BREAK, "");
    assert_eq!(
        (read(log.first()), read(log.last())),
        ("line 1".into(), "line 400".into())
    );
}

#[test]
fn asking_again_while_open_moves_only_the_orgs() {
    let mut app = adding(&[]);
    let org = LinkedOrg {
        id: "a".into(),
        name: "Acme".into(),
        slug: "acme".into(),
    };
    ask(&mut app, ServerAsk::Add(vec![org]));
    let add = app.part_mut::<State>().add.as_ref().unwrap();
    assert_eq!((add.line.text.as_str(), add.orgs.len()), (LINE, 1));
}

/// The need on screen, as the Servers tab would draw it.
#[derive(Default)]
struct Row(Option<Value>);

fn page(app: &App) -> El {
    let need = app.part::<Row>().and_then(|r| r.0.as_ref());
    let row = need.and_then(|need| app.draw(Place::Tailscale(Tailscale::Need("local", need))));
    col().size(600.0, 400.0).children(row)
}

fn wait(rt: &mut Runtime<App>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn change(rt: &mut Runtime<App>, f: impl FnOnce(&mut App)) {
    rt.update(|app, _| f(app));
    wait(rt);
}

fn needs(rt: &mut Runtime<App>, need: Option<Value>) {
    change(rt, |app| app.part_mut::<Row>().0 = need);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    rt.click(key);
    wait(rt);
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn a_press_asks_the_server_it_is_for() {
    let mut app = app(&[]);
    let calls = scene::replies(&mut app, &[("remote_access_fix", Err(json!("exit status 1")))]);
    let fix = |app: &mut App, server: &str| {
        let need = crate::wire::Need::deserialize(json!({ "kind": "start", "fix": true })).unwrap();
        crate::tailnet::fix(app, server.into(), need);
    };
    fix(&mut app, "vps1");
    assert!(
        calls.lock().unwrap().is_empty(),
        "another server's need is not this machine's"
    );
    assert!(app.part_mut::<State>().presses["vps1"].failed());
    fix(&mut app, "local");
    assert_eq!(sent(&calls, "remote_access_fix"), [json!({})]);
}

#[test]
fn a_press_and_the_guide_go_with_the_need_they_were_for() {
    let start = json!({ "kind": "start", "fix": true });
    let mut app = app(&[("remote_access_fix", Err(json!("exit status 1")))]);
    app.stage((600.0, 400.0), page);
    let mut rt = ui_base::offscreen(app);
    needs(&mut rt, Some(start.clone()));
    click(&mut rt, "tailscale/local/start/act");
    click(&mut rt, "tailscale/local/start/guide");
    let state = rt.state.part_mut::<State>();
    assert!(state.presses["local"].failed() && state.guide.is_some());
    needs(&mut rt, Some(json!({ "kind": "https", "url": null })));
    let state = rt.state.part_mut::<State>();
    assert!(state.presses.is_empty() && state.guide.is_none());

    // Nor is a failure there again for a reader who left the page and came back.
    needs(&mut rt, Some(start.clone()));
    click(&mut rt, "tailscale/local/start/act");
    needs(&mut rt, None);
    needs(&mut rt, Some(start));
    assert!(rt.state.part_mut::<State>().presses.is_empty());
}

#[test]
fn a_pasted_connect_line_fills_both_fields_and_return_adds_it() {
    let mut app = app(&[]);
    let calls = scene::replies(&mut app, &[("add_server", Err(json!("no")))]);
    ask(&mut app, ServerAsk::Add(vec![]));
    app.stage((600.0, 600.0), |_| el());
    let mut rt = ui_base::offscreen(app);
    wait(&mut rt);
    click(&mut rt, "add-server/other");
    let token = "0a".repeat(32);
    rt.paste(format!("wss://m7q2 {token}"));
    wait(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    wait(&mut rt);
    let args = json!({ "url": "wss://m7q2", "token": token, "name": null });
    assert_eq!(sent(&calls, "add_server"), [args]);
}

/// Stands for the accounts job, one agent's form up or not.
struct Agents;

#[derive(Default)]
struct Form(bool);

impl Part for Agents {
    fn id(&self) -> &'static str {
        "accounts"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::ServerAgents(_) = place else { return None };
        match app.part::<Form>().is_some_and(|f| f.0) {
            true => header_lead(el().key("back")),
            false => header_action(el().key("refresh")),
        }
        Some(el().key("agents"))
    }
}

/// Whether what `is` finds is in the box named `scroller`, and so scrolls with it.
fn inside(rt: &Runtime<App>, scroller: &str, is: impl Fn(&rune::ElementInfo) -> bool) -> bool {
    let found = rt.elements().into_iter().find(|e| is(e)).expect("drawn");
    let names = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(scroller));
    found.path.starts_with(&format!("{}/", names.expect("drawn").path))
}

#[test]
fn the_installers_lines_are_in_the_box_that_scrolls() {
    let mut app = app(&[("survey_server", survey(false, false, None))]);
    ask(&mut app, set_up());
    scene::installing(&mut app, &["Downloading dray"; 40]);
    app.stage((600.0, 400.0), |_| el());
    let mut rt = ui_base::offscreen(app);
    wait(&mut rt);
    let lines = |e: &rune::ElementInfo| e.text.as_ref().is_some_and(|t| t.contains('\n'));
    assert!(inside(&rt, "server-setup/log", lines));
}

#[test]
fn the_logins_put_their_controls_in_the_footer_and_a_form_hides_done() {
    let mut app = App::with_parts(&[&AddServer, &Agents]);
    scene::replies(&mut app, &[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    app.part_mut::<State>().setup.as_mut().unwrap().step = Step::SigningIn("vps1".into());
    app.stage((600.0, 400.0), |_| el());
    let mut rt = ui_base::offscreen(app);
    wait(&mut rt);
    let shown = |rt: &Runtime<App>| ["agents", "refresh", "back", "server-setup/done"].map(|k| shows(rt, k));
    assert_eq!(shown(&rt), [true, true, false, true]);
    assert!(inside(&rt, "server-setup/logins", |e| e.key.as_deref() == Some("agents")));
    change(&mut rt, |app| app.part_mut::<Form>().0 = true);
    assert_eq!(shown(&rt), [true, false, true, false]);
}

#[test]
fn return_presses_done_as_it_appears() {
    let mut app = App::with_parts(&[&AddServer, &Agents]);
    scene::replies(&mut app, &[("survey_server", survey(true, true, None))]);
    ask(&mut app, set_up());
    app.stage((600.0, 400.0), |_| el());
    let mut rt = ui_base::offscreen(app);
    wait(&mut rt);
    change(&mut rt, |app| {
        app.part_mut::<State>().setup.as_mut().unwrap().step = Step::SigningIn("vps1".into());
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    wait(&mut rt);
    assert!(rt.state.part_mut::<State>().setup.is_none());
}

#[test]
fn neither_the_key_question_nor_the_setup_has_a_cross() {
    let mut app = adding(&[("add_ssh_server", trust_host())]);
    scene::submit(&mut app);
    let mut setting = self::app(&[("survey_server", survey(false, false, None))]);
    ask(&mut setting, set_up());
    for (app, dialog) in [(app, "host-key"), (setting, "server-setup")] {
        let mut rt = ui_base::offscreen(app);
        wait(&mut rt);
        assert!(shows(&rt, &format!("{dialog}/cancel")), "{dialog} is up");
        assert!(!shows(&rt, &format!("{dialog}/close")), "{dialog} has its own way out");
    }
}

#[test]
fn a_try_from_the_button_leaves_the_caret_in_the_token() {
    let mut app = app(&[]);
    let calls = scene::replies(&mut app, &[("add_server", Err(json!("no")))]);
    ask(&mut app, ServerAsk::Add(vec![]));
    app.stage((600.0, 600.0), |_| el());
    let mut rt = ui_base::offscreen(app);
    wait(&mut rt);
    click(&mut rt, "add-server/other");
    rt.paste(format!("wss://m7q2 {}", "0a".repeat(32)));
    wait(&mut rt);
    click(&mut rt, "add-server/token/text");
    click(&mut rt, "add-server/go");
    assert_eq!(sent(&calls, "add_server").len(), 1);
    let focused = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("add-server/token/text"));
}
