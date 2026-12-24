//! The dialogs' own flow, answered from fixtures.

use rune::{Side, Tx};
use ui_base::dray_core::org_link::LinkedOrg;
use ui_base::kit::At;
use ui_base::{Action, App, Part, Reply, ServerAsk, Value, json};

use crate::host_key::Then;
use crate::setup::{Connect, Step};
use crate::{AddServer, State, add, scene};

const LINE: &str = "ssh root@203.0.113.7";

fn app(replies: &[(&str, Reply)]) -> App {
    let mut app = App::with_parts(&[&AddServer]);
    scene::replies(&mut app, replies);
    app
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
    let org = |id: &str| LinkedOrg {
        id: id.into(),
        name: id.into(),
        slug: id.into(),
    };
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

#[test]
fn a_key_saved_after_both_dialogs_were_cancelled_still_adds() {
    // React's bug, kept: the yes was pressed, and the add it stands for goes out.
    let mut app = adding(&[("add_ssh_server", trust_host())]);
    scene::submit(&mut app);
    let Then::Add(tried) = app.part_mut::<State>().trust.take().unwrap().then else {
        panic!()
    };
    app.part_mut::<State>().add = None;
    scene::replies(&mut app, &[("add_ssh_server", Err(json!("no")))]);
    add::run(&mut app, tried);
    assert!(
        app.part_mut::<State>().add.is_none(),
        "and its failure has nowhere to show"
    );
}

#[test]
fn leaving_the_tab_takes_the_dialogs_and_lets_an_add_finish() {
    let mut app = adding(&[]);
    ask(&mut app, ServerAsk::Leave);
    assert!(app.part_mut::<State>().add.is_none());
    ask(&mut app, ServerAsk::Orgs(vec![]));
    assert!(app.part_mut::<State>().add.is_none(), "new orgs open nothing");

    ask(&mut app, ServerAsk::Add(vec![]));
    scene::adding(&mut app, None);
    ask(&mut app, ServerAsk::Leave);
    assert!(app.part_mut::<State>().add.as_ref().unwrap().gone);
    ask(&mut app, ServerAsk::Add(vec![]));
    let add = app.part_mut::<State>().add.as_ref().unwrap();
    assert!(!add.gone && !add.busy(), "the next one starts fresh");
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
    scene::replies(
        &mut app,
        &[
            ("trust_host_key", Ok(Value::Null)),
            ("add_ssh_server", Ok(json!({ "id": "vps1" }))),
        ],
    );
    scene::trust(&mut app);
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
    let mut app = app(&[
        ("survey_server", survey(true, true, None)),
        ("install_on_server", Ok(Value::Null)),
        ("set_server_on", Ok(Value::Null)),
        ("list_servers", Ok(up("connecting"))),
    ]);
    ask(&mut app, set_up());
    scene::install(&mut app);
    assert_eq!(step(&mut app), Step::Connecting(Some("vps1".into())));
    scene::hears(&mut app, "servers_changed", up("connected"));
    assert_eq!(step(&mut app), Step::SigningIn("vps1".into()));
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
    assert_eq!(log.first().map(String::as_str), Some("line 1"));
    assert_eq!(log.last().map(String::as_str), Some("line 400"));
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

#[test]
fn a_press_goes_with_the_need_it_was_for() {
    let mut app = app(&[]);
    let start = json!({ "kind": "start", "fix": true });
    scene::pressed(&mut app, "local", &start, None);
    scene::hears(&mut app, "remote_access_changed", json!({ "need": start }));
    assert!(app.part_mut::<State>().presses.contains_key("local"));
    scene::hears(
        &mut app,
        "remote_access_changed",
        json!({ "need": { "kind": "https", "url": null } }),
    );
    assert!(app.part_mut::<State>().presses.is_empty());
}
