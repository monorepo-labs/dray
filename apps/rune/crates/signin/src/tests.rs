//! React has no tests of its own for these three files, so these hold the rules
//! its comments and effects state.

use std::cell::RefCell;

use rune::{Key, KeyEvent, Mods, Runtime, TextEdit, Tx};
use ui_base::dray_core::harness::Harness;
use ui_base::{App, Reply, Value, dray_core, json, kit, snapshot};

use crate::accounts::{self, shown};
use crate::dialog::{self, is_open};
use crate::method::{KeyPick, choices, want_choices, with_choices};
use crate::wire::{list, read};
use crate::*;

/// A call waiting to be answered.
struct Asked {
    server: String,
    cmd: String,
    args: Value,
    land: Land,
}

thread_local! {
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(Vec::new()) };
    static CLOSED: RefCell<Vec<(bool, Option<Failure>)>> = const { RefCell::new(Vec::new()) };
}

fn app() -> App {
    ASKED.take();
    CLOSED.take();
    let mut app = App::bare();
    app.part_mut::<Machines>().call = |_, server, cmd, args, land| {
        ASKED.with_borrow_mut(|all| {
            all.push(Asked {
                server: server.into(),
                cmd: cmd.into(),
                args,
                land,
            })
        });
    };
    app
}

/// Takes the oldest waiting call, which must be `cmd`.
fn take(cmd: &str) -> Asked {
    let at = ASKED.with_borrow(|all| all.iter().position(|a| a.cmd == cmd));
    let at = at.unwrap_or_else(|| panic!("no {cmd} waiting, only {:?}", waiting()));
    ASKED.with_borrow_mut(|all| all.remove(at))
}

fn waiting() -> Vec<String> {
    ASKED.with_borrow(|all| all.iter().map(|a| a.cmd.clone()).collect())
}

fn answer(app: &mut App, cmd: &str, reply: Reply) -> Value {
    let asked = take(cmd);
    (asked.land)(app, reply, &mut Tx::default());
    asked.args
}

fn sign_in(app: &mut App, agent: SignInAgent) {
    dialog::open(app, "t", LOCAL, agent, |_, signed_in, failure, _| {
        CLOSED.with_borrow_mut(|all| all.push((signed_in, failure)))
    });
}

fn choices_reply() -> Reply {
    Ok(json!({
        "options": [
            { "id": "oauth", "label": "Sign in", "needsKey": false },
            { "id": "api_key", "label": "API key", "needsKey": true },
        ],
        "providers": [{ "id": "openai", "label": "OpenAI" }],
    }))
}

fn key_method() -> Option<AuthOption> {
    Some(AuthOption {
        id: "api_key".into(),
        needs_key: true,
        ..AuthOption::default()
    })
}

fn said(text: &str) -> Option<Failure> {
    Some(Failure::Said(text.into()))
}

// The wire.

#[test]
fn choices_read_as_the_core_writes_them() {
    let fixture: Value = serde_json::from_str(include_str!("../fixtures/choices.json")).unwrap();
    for harness in Harness::ALL {
        let written = serde_json::to_value(dray_core::accounts::sign_in_choices(harness)).unwrap();
        let back: SignInChoices = read(written.clone()).unwrap();
        let options = written["options"].as_array().unwrap();
        assert_eq!(back.options.len(), options.len());
        for (ours, theirs) in back.options.iter().zip(options) {
            assert_eq!(json!(ours.id), theirs["id"]);
            assert_eq!(json!(ours.needs_key), theirs["needsKey"]);
        }
        assert_eq!(back.providers.len(), written["providers"].as_array().unwrap().len());
        if let Some(kept) = fixture.get(harness.wire_name()) {
            assert_eq!(*kept, written, "{harness:?}");
        }
    }
}

#[test]
fn accounts_read_as_the_core_writes_them() {
    let written = serde_json::to_value(dray_core::accounts::AgentAccounts {
        harness: Harness::Pi,
        label: "pi".into(),
        installed: true,
        accounts: vec![dray_core::accounts::Account {
            provider: Some("openai".into()),
            label: "OpenAI".into(),
            state: dray_core::accounts::AccountState::LoggedOut,
            detail: Some("No key".into()),
            auth_type: Some("API key".into()),
            can_sign_out: true,
            can_change_method: true,
            signs_in_elsewhere: true,
        }],
        providers: Vec::new(),
        provider_freeform: true,
        login_hint: Some("hint".into()),
        error: Some("error".into()),
    });
    let read: Vec<AgentAccounts> = list(json!([written.unwrap(), { "harness": 3 }]));
    let [agent] = read.as_slice() else {
        panic!("an unread entry costs itself alone")
    };
    let account = &agent.accounts[0];
    assert_eq!(
        (agent.harness, agent.installed, agent.provider_freeform),
        (Harness::Pi, true, true)
    );
    assert_eq!(
        (agent.login_hint.as_deref(), agent.error.as_deref()),
        (Some("hint"), Some("error"))
    );
    assert_eq!(
        (account.provider.as_deref(), account.state),
        (Some("openai"), AccountState::LoggedOut)
    );
    assert_eq!(account.auth_type.as_deref(), Some("API key"));
    assert!(account.can_sign_out && account.can_change_method && account.signs_in_elsewhere);
    let odd: Account = read_one(json!({ "label": "x", "state": "half" }));
    assert_eq!(odd.state, AccountState::Unknown);
}

fn read_one<T: serde::de::DeserializeOwned>(value: Value) -> T {
    read(value).unwrap()
}

#[test]
fn a_sign_in_names_its_agent_as_the_picker_does() {
    assert_eq!(SignInAgent::Gh.label(), "GitHub");
    assert_eq!(SignInAgent::Gh.harness(), None);
    for harness in Harness::ALL {
        let agent = SignInAgent::of(harness).unwrap();
        assert_eq!(agent.harness(), Some(harness));
        assert_eq!(agent.label(), harness.label());
    }
}

// Failures.

#[test]
fn unknown_command_reads_as_the_server_needing_an_update() {
    let app = App::bare();
    let old = Failure::newer(&json!("unknown command agent_login_start"), "vps");
    assert_eq!(old, Failure::TooOld { server: "vps".into() });
    assert_eq!(old.words(&app), "vps needs an update");
    let other = Failure::newer(&json!({ "message": "Refused the key" }), "vps");
    assert_eq!(other, Failure::Said("Refused the key".into()));
}

// The pick.

#[test]
fn a_key_is_ready_with_a_method_a_key_and_any_provider_asked_for() {
    let mut told: SignInChoices = read(choices_reply().unwrap()).unwrap();
    let mut pick = KeyPick {
        key: TextEdit::new(" k "),
        ..KeyPick::default()
    };
    assert!(!pick.ready(&told), "the login is picked");
    pick.method = key_method();
    assert!(!pick.ready(&told), "no provider");
    pick.provider = Some("openai".into());
    assert!(pick.ready(&told));
    pick.key = TextEdit::new("  ");
    assert!(!pick.ready(&told), "blank key");
    pick.key = TextEdit::new("k");
    pick.provider = None;
    told.providers.clear();
    assert!(pick.ready(&told), "this agent asks for no provider");
}

#[test]
fn choices_are_asked_of_this_mac_once_and_again_after_a_failure() {
    let mut app = app();
    want_choices(&mut app, Harness::Pi);
    answer(&mut app, "agent_sign_in_choices", Err(json!("down")));
    assert_eq!(choices(&app, Some(Harness::Pi)), SignInChoices::default());
    want_choices(&mut app, Harness::Pi);
    let asked = take("agent_sign_in_choices");
    assert_eq!(
        (asked.server.as_str(), &asked.args),
        (LOCAL, &json!({ "harness": "pi" }))
    );
    (asked.land)(&mut app, choices_reply(), &mut Tx::default());
    want_choices(&mut app, Harness::Pi);
    assert_eq!(waiting(), [""; 0]);
    with_choices(&mut app, Harness::Pi, &mut Tx::default(), |app, told, _| {
        assert_eq!(told.options.len(), 2);
        app.nav.session = Some("told at once".into());
    });
    assert!(app.nav.session.is_some());
}

// The dialog.

#[test]
fn a_pasted_code_signs_in() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    let asked = answer(&mut app, "agent_login_start", Ok(json!({ "url": "https://x" })));
    assert_eq!(asked, json!({ "agent": "claude" }));
    assert!(!waiting().contains(&"agent_login_wait".into()), "nothing to wait on");
    dialog::submit(&mut app, "t");
    assert!(!waiting().contains(&"agent_login_finish".into()), "no code yet");
    dialog::dialog(&mut app, "t").unwrap().code = TextEdit::new(" abc \n");
    dialog::submit(&mut app, "t");
    dialog::submit(&mut app, "t");
    assert_eq!(
        answer(&mut app, "agent_login_finish", Ok(Value::Null)),
        json!({ "code": "abc" })
    );
    assert_eq!(CLOSED.take(), [(true, None)]);
    assert!(!is_open(&app, "t"));
    assert_eq!(waiting(), ["agent_sign_in_choices"], "sent once, and nothing cancelled");
}

#[test]
fn a_rejected_code_gets_a_fresh_link_and_keeps_its_reason() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "one" })));
    dialog::dialog(&mut app, "t").unwrap().code = TextEdit::new("abc");
    dialog::submit(&mut app, "t");
    answer(&mut app, "agent_login_finish", Err(json!("Wrong code")));
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert!(it.start.is_none() && it.code.text.is_empty() && !it.busy);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "two" })));
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert_eq!(
        (it.start.as_ref().unwrap().url.as_str(), &it.error),
        ("two", &said("Wrong code"))
    );

    it.code = TextEdit::new("abc");
    dialog::submit(&mut app, "t");
    answer(&mut app, "agent_login_finish", Err(json!("Wrong code")));
    answer(&mut app, "agent_login_start", Err(json!("No link")));
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert_eq!(it.error, said("Wrong code · No link"));
}

#[test]
fn a_device_code_waits_until_the_page_is_done() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    assert_eq!(waiting(), ["agent_login_start"], "gh has no choices and no install");
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    answer(&mut app, "agent_login_wait", Ok(json!(false)));
    answer(&mut app, "agent_login_wait", Ok(json!(true)));
    assert_eq!(CLOSED.take(), [(true, None)]);
    assert_eq!(waiting(), [""; 0]);
}

fn on_screen(app: &mut App) -> (Option<String>, Option<Failure>) {
    let it = dialog::dialog(app, "t").unwrap();
    (it.start.as_ref().and_then(|s| s.code.clone()), it.error.clone())
}

#[test]
fn a_dropped_wait_or_a_lapsed_code_gets_a_fresh_code_by_itself() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "0" })));
    for code in ["1", "2", "3", "4", "5"] {
        dialog::dialog(&mut app, "t").unwrap().copied = true;
        answer(&mut app, "agent_login_wait", Err(json!("connection reset")));
        assert_eq!(on_screen(&mut app), (None, None), "the dead code is off the screen");
        assert!(!dialog::dialog(&mut app, "t").unwrap().copied);
        let fresh = Ok(json!({ "url": "x", "code": code }));
        assert_eq!(answer(&mut app, "agent_login_again", fresh), json!({ "agent": "gh" }));
        assert_eq!(on_screen(&mut app), (Some(code.into()), None));
    }
    answer(&mut app, "agent_login_wait", Err(json!("connection reset")));
    assert_eq!(on_screen(&mut app), (Some("5".into()), said("connection reset")));
    assert_eq!(waiting(), [""; 0], "five are enough");
}

#[test]
fn a_wait_another_code_would_not_help_says_why_it_ended() {
    // No fresh code to be had, then a server from before it could say.
    for reply in [Ok(Value::Null), Err(json!("unknown command agent_login_again"))] {
        let mut app = app();
        sign_in(&mut app, SignInAgent::Gh);
        answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
        answer(&mut app, "agent_login_wait", Err(json!("access_denied")));
        answer(&mut app, "agent_login_again", reply);
        assert_eq!(on_screen(&mut app), (Some("AB".into()), said("access_denied")));
        assert_eq!(waiting(), [""; 0]);
    }
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    answer(&mut app, "agent_login_wait", Err(json!("connection reset")));
    answer(&mut app, "agent_login_again", Err(json!("GitHub gave no sign-in link")));
    assert_eq!(on_screen(&mut app), (None, said("GitHub gave no sign-in link")));
}

#[test]
fn a_fresh_code_for_a_dialog_since_closed_is_dropped() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    answer(&mut app, "agent_login_wait", Err(json!("connection reset")));
    dialog::close(&mut app, "t", false, &mut Tx::default());
    assert_eq!(CLOSED.take(), [(false, None)]);
    answer(&mut app, "agent_login_again", Ok(json!({ "url": "x", "code": "CD" })));
    assert_eq!(waiting(), ["agent_login_cancel"], "nothing waits on it");
}

#[test]
fn a_failed_login_is_told_as_it_fails() {
    thread_local!(static TOLD: RefCell<Vec<Failure>> = const { RefCell::new(Vec::new()) });
    let mut app = app();
    let tell = |_: &mut App, failure: &Failure| TOLD.with_borrow_mut(|all| all.push(failure.clone()));
    dialog::open_telling(&mut app, "t", LOCAL, SignInAgent::Gh, |_, _, _, _| (), tell);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    answer(&mut app, "agent_login_wait", Err(json!("access_denied")));
    assert_eq!(TOLD.take(), [], "not while another code may do");
    answer(&mut app, "agent_login_again", Ok(Value::Null));
    assert_eq!(Some(TOLD.take()), said("access_denied").map(|f| vec![f]));
}

#[test]
fn a_page_nothing_here_can_open_says_so() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    dialog::page_opened(&mut app, "t", Ok(()));
    assert_eq!(on_screen(&mut app).1, None);
    dialog::page_opened(&mut app, "t", Err(rune::OpenUrlError::Failed("no browser".into())));
    let Some(Failure::NoBrowser(words)) = on_screen(&mut app).1 else {
        panic!("its own failure, for the report of it")
    };
    assert!(words.contains("no browser"), "{words}");
}

#[test]
fn closing_cancels_the_login_on_its_machine_and_says_why() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    let late = take("agent_login_wait");
    dialog::dialog(&mut app, "t").unwrap().error = said("Slow");
    dialog::close(&mut app, "t", false, &mut Tx::default());
    assert_eq!(CLOSED.take(), [(false, said("Slow"))]);
    answer(&mut app, "agent_login_cancel", Err(json!("unknown command")));
    (late.land)(&mut app, Ok(json!(true)), &mut Tx::default());
    assert_eq!(CLOSED.take(), [], "a wait since dropped closes nothing");
}

#[test]
fn a_screen_that_goes_cancels_and_tells_nobody() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    dialog::forget(&mut app, "t");
    assert_eq!(waiting(), ["agent_login_start", "agent_login_cancel"]);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x" })));
    assert_eq!(waiting(), ["agent_login_cancel"]);
    assert_eq!(CLOSED.take(), []);
}

#[test]
fn a_missing_agent_is_installed_before_its_login() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Grok);
    answer(
        &mut app,
        "agent_availability",
        Ok(json!([{ "harness": "pi", "available": true }, { "harness": "grok", "available": false }])),
    );
    assert_eq!(
        dialog::dialog(&mut app, "t").unwrap().step.as_deref(),
        Some("Installing Grok Build")
    );
    assert!(!waiting().contains(&"agent_login_start".into()));
    assert_eq!(
        answer(&mut app, "install_agent", Ok(Value::Null)),
        json!({ "harness": "grok" })
    );
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().step, None);
    take("agent_login_start");
}

#[test]
fn claude_is_installed_only_where_the_machine_said_it_lacks_it() {
    let lacking = || json!([{ "harness": "claude_code", "available": false, "label": "Claude Code" }]);
    let mut app = app();
    app.store.land_agents_of(LOCAL, lacking());
    sign_in(&mut app, SignInAgent::Claude);
    assert!(!waiting().contains(&"agent_login_start".into()));
    answer(&mut app, "agent_availability", Ok(lacking()));
    assert_eq!(
        answer(&mut app, "install_agent", Err(json!("unknown command install_agent"))),
        json!({ "harness": "claude_code" })
    );
    let old = Some(Failure::TooOld { server: LOCAL.into() });
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().error, old);
}

#[test]
fn an_install_that_fails_stops_there() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Grok);
    answer(
        &mut app,
        "agent_availability",
        Ok(json!([{ "harness": "grok", "available": false }])),
    );
    answer(&mut app, "install_agent", Err(json!("No space")));
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert_eq!(
        (it.step.clone(), it.error.clone(), it.ready),
        (None, said("No space"), false)
    );
    assert!(!waiting().contains(&"agent_login_start".into()));
}

#[test]
fn a_probe_that_fails_goes_on_to_the_login() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Grok);
    answer(&mut app, "agent_availability", Err(json!("no")));
    take("agent_login_start");
}

#[test]
fn a_server_is_asked_by_name_and_named_as_the_app_does() {
    let mut app = App::bare();
    app.answers(&[("update_server", json!("current"))]);
    let more = json!({ "name": "Studio", "release": "0.22.1" });
    app.machines.servers.list = vec![ui_base::servers::fixture::server("box", more)];
    let machines = Machines::default();
    assert_eq!((machines.name)(&app, "box"), "Studio");
    assert!(!(machines.asleep)(&app, "box"));
    let now = (machines.release)(&app, "box");
    assert_eq!((now.connected, now.version.as_deref()), (true, Some("0.22.1")));
    assert_eq!((machines.release)(&app, "gone"), Release::default());
    (machines.update)(
        &mut app,
        "box",
        Box::new(|_, reply, _| assert_eq!(reply, Ok(json!("current")))),
    );
}

#[test]
fn a_sleeping_machine_is_woken_first() {
    thread_local!(static WAKE: RefCell<Option<Land>> = const { RefCell::new(None) });
    let mut app = app();
    let machines = app.part_mut::<Machines>();
    machines.asleep = |_, _| true;
    machines.wake = |_, _, brief, land| {
        assert!(!brief, "a login needs the usual idle time");
        drop(WAKE.replace(Some(land)));
    };
    sign_in(&mut app, SignInAgent::Claude);
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().step.as_deref(), Some("Starting"));
    assert_eq!(waiting(), ["agent_sign_in_choices"]);
    WAKE.take().unwrap()(&mut app, Err(json!("out of hours")), &mut Tx::default());
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert_eq!(it.step, None);
    let Some(Failure::Said(why)) = &it.error else {
        panic!("no reason given")
    };
    assert!(
        why.starts_with("Couldn't start This ") && why.ends_with(": out of hours"),
        "{why}"
    );

    dialog::restart(&mut app, "t");
    WAKE.take().unwrap()(&mut app, Ok(Value::Null), &mut Tx::default());
    take("agent_login_start");
}

#[test]
fn picking_the_key_ends_the_login_and_picking_it_back_starts_another() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Codex);
    answer(&mut app, "agent_sign_in_choices", choices_reply());
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x", "code": "AB" })));
    let late = take("agent_login_wait");
    dialog::pick(&mut app, "t", |pick| pick.method = key_method());
    answer(&mut app, "agent_login_cancel", Ok(Value::Null));
    (late.land)(
        &mut app,
        Err(json!("The sign-in ended. Start again.")),
        &mut Tx::default(),
    );
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().error, None);
    dialog::pick(&mut app, "t", |pick| pick.provider = Some("openai".into()));
    assert_eq!(waiting(), [""; 0], "still on the key");
    dialog::pick(&mut app, "t", |pick| pick.method = None);
    take("agent_login_start");
}

#[test]
fn a_key_is_saved_trimmed_and_a_refused_one_stays() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Codex);
    answer(&mut app, "agent_sign_in_choices", choices_reply());
    dialog::pick(&mut app, "t", |pick| {
        pick.method = key_method();
        pick.provider = Some("openai".into());
        pick.key = TextEdit::new(" sk ");
    });
    ASKED.take();
    dialog::submit(&mut app, "t");
    let asked = answer(&mut app, "add_agent_account", Err(json!("Too short")));
    assert_eq!(
        asked,
        json!({ "harness": "codex", "provider": "openai", "auth": "api_key", "key": "sk" })
    );
    let it = dialog::dialog(&mut app, "t").unwrap();
    assert_eq!(
        (it.error.clone(), it.pick.key.text.as_str(), it.busy),
        (said("Too short"), " sk ", false)
    );
    dialog::submit(&mut app, "t");
    answer(&mut app, "add_agent_account", Ok(Value::Null));
    assert_eq!(CLOSED.take(), [(true, None)]);
    assert!(
        dialog::dialog(&mut app, "t").unwrap().pick.key.text.is_empty(),
        "the key is dropped"
    );
}

#[test]
fn an_updated_server_starts_the_sign_in_again() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    answer(
        &mut app,
        "agent_login_start",
        Err(json!("unknown command agent_login_start")),
    );
    let old = Some(Failure::TooOld { server: LOCAL.into() });
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().error, old);
    dialog::restart(&mut app, "t");
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().error, None);
    answer(&mut app, "agent_login_cancel", Ok(Value::Null));
    take("agent_login_start");
}

// `AgentSignIn.test.ts`.

#[test]
fn a_code_refused_after_the_sign_in_closed_starts_no_other_login() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x" })));
    dialog::dialog(&mut app, "t").unwrap().code = TextEdit::new("abc");
    dialog::submit(&mut app, "t");
    dialog::close(&mut app, "t", false, &mut Tx::default());
    answer(&mut app, "agent_login_finish", Err(json!("Invalid code")));
    answer(&mut app, "agent_login_cancel", Ok(Value::Null));
    assert!(!waiting().contains(&"agent_login_start".into()));
    assert_eq!(dialog::dialog(&mut app, "t").unwrap().error, None);
}

#[test]
fn the_next_sign_in_waits_for_the_last_ones_cancel_to_land() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    answer(&mut app, "agent_login_start", Ok(json!({ "url": "x" })));
    dialog::dialog(&mut app, "t").unwrap().code = TextEdit::new("abc");
    dialog::submit(&mut app, "t");
    sign_in(&mut app, SignInAgent::Antigravity);
    answer(&mut app, "agent_availability", Ok(json!([])));
    let started = |cmd: &String| cmd == "agent_login_start";
    assert!(!waiting().iter().any(started));
    // The first one's code landing now is no word on this one.
    answer(&mut app, "agent_login_finish", Ok(Value::Null));
    assert!(is_open(&app, "t"));
    answer(&mut app, "agent_login_cancel", Err(json!("offline")));
    assert_eq!(take("agent_login_start").args, json!({ "agent": "antigravity" }));
}

#[test]
fn the_next_sign_in_starts_with_no_copy_tick() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Codex);
    answer(
        &mut app,
        "agent_login_start",
        Ok(json!({ "url": "x", "code": "ABCD-1234" })),
    );
    let mut rt = drawn(app);
    rt.click("sign-in/t/copy");
    settle(&mut rt);
    assert!(dialog::dialog(&mut rt.state, "t").unwrap().copied);
    sign_in(&mut rt.state, SignInAgent::Gh);
    assert!(!dialog::dialog(&mut rt.state, "t").unwrap().copied);
}

// The accounts.

fn who(label: &str) -> Reply {
    Ok(json!([{ "harness": "codex", "label": label }]))
}

fn label(app: &App, id: &str) -> Option<String> {
    Some(shown(app, id)?.agents.as_ref()?.first()?.label.clone())
}

#[test]
fn the_last_answer_is_drawn_while_a_fresh_one_reads() {
    let mut app = app();
    accounts::open(&mut app, "tab", LOCAL, "/a");
    let first = shown(&app, "tab").unwrap();
    assert!(first.agents.is_none() && first.busy);
    assert_eq!(answer(&mut app, "agent_accounts", who("one")), json!({ "cwd": "/a" }));
    accounts::shut(&mut app, "tab");
    accounts::open(&mut app, "tab", LOCAL, "/a");
    assert_eq!(label(&app, "tab").as_deref(), Some("one"));
    assert!(shown(&app, "tab").unwrap().busy);
    accounts::open(&mut app, "tab", LOCAL, "/a");
    assert_eq!(waiting(), ["agent_accounts"], "already reading that");
}

#[test]
fn another_directorys_late_answer_draws_nothing_here() {
    let mut app = app();
    accounts::open(&mut app, "tab", LOCAL, "/a");
    accounts::open(&mut app, "tab", LOCAL, "/b");
    answer(&mut app, "agent_accounts", who("a"));
    let now = shown(&app, "tab").unwrap();
    assert!(now.agents.is_none() && now.busy, "the live read is still running");
    answer(&mut app, "agent_accounts", who("b"));
    assert_eq!(label(&app, "tab").as_deref(), Some("b"));
    accounts::open(&mut app, "tab", LOCAL, "/a");
    assert_eq!(label(&app, "tab").as_deref(), Some("a"), "kept for its own directory");
}

#[test]
fn the_newest_read_issued_is_the_one_kept() {
    let mut app = app();
    accounts::open(&mut app, "one", LOCAL, "");
    accounts::open(&mut app, "two", LOCAL, "");
    let (old, new) = (take("agent_accounts"), take("agent_accounts"));
    (new.land)(&mut app, who("new"), &mut Tx::default());
    (old.land)(&mut app, who("old"), &mut Tx::default());
    accounts::open(&mut app, "three", LOCAL, "");
    assert_eq!(label(&app, "three").as_deref(), Some("new"));
}

#[test]
fn a_failed_refresh_keeps_the_rows() {
    let mut app = app();
    accounts::open(&mut app, "tab", "vps", "");
    assert_eq!(ASKED.with_borrow(|all| all[0].server.clone()), "vps");
    answer(&mut app, "agent_accounts", who("one"));
    accounts::refresh(&mut app, "tab");
    answer(&mut app, "agent_accounts", Err(json!("offline")));
    let now = shown(&app, "tab").unwrap();
    assert_eq!((now.error.as_deref(), now.busy), (Some("offline"), false));
    assert_eq!(label(&app, "tab").as_deref(), Some("one"));
}

#[test]
fn a_write_reads_again_and_says_whether_it_took() {
    let mut app = app();
    accounts::open(&mut app, "tab", "vps", "/a");
    answer(&mut app, "agent_accounts", who("one"));
    let told = |app: &mut App, took: bool, _: &mut Tx| app.nav.session = Some(took.to_string());
    accounts::add(&mut app, "tab", Harness::Codex, None, "api_key", Some("k"), told);
    let args = answer(&mut app, "add_agent_account", Err(json!("Too short")));
    assert_eq!(
        args,
        json!({ "harness": "codex", "provider": null, "auth": "api_key", "key": "k" })
    );
    assert_eq!(shown(&app, "tab").unwrap().error.as_deref(), Some("Too short"));
    assert_eq!(app.nav.session, None, "told once the rows are read");
    let asked = take("agent_accounts");
    assert_eq!(asked.server, "vps");
    (asked.land)(&mut app, who("one"), &mut Tx::default());
    assert_eq!(app.nav.session.as_deref(), Some("false"));
    let error = |app: &App| shown(app, "tab").unwrap().error.clone();
    assert_eq!(error(&app).as_deref(), Some("Too short"), "the read keeps it");
    accounts::reread(&mut app, "tab");
    answer(&mut app, "agent_accounts", who("one"));
    assert_eq!(error(&app).as_deref(), Some("Too short"), "so does the window's return");
    accounts::refresh(&mut app, "tab");
    assert_eq!(error(&app), None);
    answer(&mut app, "agent_accounts", who("one"));

    accounts::sign_out(&mut app, "tab", Harness::Pi, Some("openai"));
    let args = answer(&mut app, "sign_out_agent", Ok(Value::Null));
    assert_eq!(args, json!({ "harness": "pi", "provider": "openai" }));
    take("agent_accounts");
}

#[test]
fn an_account_that_cannot_be_read_goes_alone() {
    let mut app = app();
    accounts::open(&mut app, "tab", LOCAL, "");
    let pi = json!({
        "harness": "pi", "label": "pi",
        "accounts": [{ "label": "ada" }, { "label": 7 }, null],
        "providers": [{ "id": 7 }, { "id": "openai" }],
    });
    answer(&mut app, "agent_accounts", Ok(json!([pi, { "harness": 7 }])));
    let agents = accounts::shown(&app, "tab").unwrap().agents.clone().unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!((agents[0].accounts.len(), agents[0].providers.len()), (1, 1));
}

#[test]
fn a_forms_ways_in_follow_its_provider() {
    let mut app = app();
    let ways = || Ok(json!([{ "id": "api_key", "label": "API key", "needsKey": true }]));
    accounts::want_options(&mut app, "tab", LOCAL, Some(Harness::Pi), Some("openai"));
    accounts::want_options(&mut app, "tab", LOCAL, Some(Harness::Pi), Some("xai"));
    let late = take("agent_auth_options");
    answer(&mut app, "agent_auth_options", ways());
    (late.land)(&mut app, Ok(json!([])), &mut Tx::default());
    assert_eq!(accounts::options(&app, "tab").len(), 1);
    accounts::want_options(&mut app, "tab", LOCAL, Some(Harness::Pi), Some("nope"));
    assert_eq!(
        accounts::options(&app, "tab").len(),
        1,
        "the old ones stay up meanwhile"
    );
    answer(&mut app, "agent_auth_options", Err(json!("no")));
    assert!(accounts::options(&app, "tab").is_empty());
    accounts::want_options(&mut app, "tab", LOCAL, None, None);
    assert_eq!(waiting(), [""; 0]);
}

// The dialog, drawn and driven.

fn drawn(app: App) -> Runtime<App> {
    let mut app = app;
    app.stage((900.0, 700.0), |app| {
        dialog::float(app, "t");
        rune::el()
    });
    let mut rt = snapshot::runtime(app, (900.0, 700.0));
    settle(&mut rt);
    rt
}

/// Long enough for the card to have faded in or out.
fn settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn hit(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn focused(rt: &Runtime<App>) -> String {
    let held = rt.elements().into_iter().find(|e| e.focused && !e.exiting);
    held.and_then(|e| e.key).unwrap_or_default()
}

fn land(rt: &mut Runtime<App>, cmd: &str, reply: Reply) -> Value {
    let asked = take(cmd);
    rt.update(|app, tx| (asked.land)(app, reply, tx));
    settle(rt);
    asked.args
}

/// The dialog of an agent that takes a key, its choices known as it opens.
fn told(agent: SignInAgent) -> App {
    let mut app = app();
    want_choices(&mut app, agent.harness().unwrap());
    answer(&mut app, "agent_sign_in_choices", choices_reply());
    sign_in(&mut app, agent);
    app
}

#[test]
fn the_keyboard_starts_on_cancel_where_there_is_no_method() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    let mut rt = drawn(app);
    assert_eq!(focused(&rt), "sign-in/t/cancel");
    assert!(
        rt.find_by_role("button", "Sign in").is_err(),
        "a device flow has nothing to send"
    );
    hit(&mut rt, Key::Enter);
    assert_eq!(CLOSED.take(), [(false, None)]);
    assert!(!is_open(&rt.state, "t"));
}

#[test]
fn a_key_is_picked_and_saved_from_the_keyboard() {
    let mut rt = drawn(told(SignInAgent::Codex));
    assert_eq!(focused(&rt), "sign-in/t/choice/method/oauth");
    hit(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), "sign-in/t/choice/method/api_key");
    hit(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), "sign-in/t/choice/key/text", "the key takes the keyboard");
    rt.update(|app, _| dialog::dialog(app, "t").unwrap().pick.key = TextEdit::new("sk"));
    settle(&mut rt);
    assert!(rt.find_by_role("button", "Save").unwrap().disabled, "no provider yet");

    rt.click("sign-in/t/choice/provider");
    settle(&mut rt);
    rt.click_by_role("menuitem", "OpenAI");
    settle(&mut rt);
    assert!(!rt.find_by_role("button", "Save").unwrap().disabled);
    rt.click("sign-in/t/choice/key/text");
    ASKED.take();
    hit(&mut rt, Key::Enter);
    let args = land(&mut rt, "add_agent_account", Ok(Value::Null));
    assert_eq!(
        args,
        json!({ "harness": "codex", "provider": "openai", "auth": "api_key", "key": "sk" })
    );
    assert_eq!(CLOSED.take(), [(true, None)]);
}

#[test]
fn picking_the_login_back_holds_no_method() {
    let mut rt = drawn(told(SignInAgent::Codex));
    for (id, keyed) in [("api_key", true), ("oauth", false)] {
        rt.click(&format!("sign-in/t/choice/method/{id}"));
        settle(&mut rt);
        rt.update(|app, _| assert_eq!(dialog::dialog(app, "t").unwrap().pick.method.is_some(), keyed));
    }
}

#[test]
fn the_word_key_focuses_its_field() {
    let mut rt = drawn(told(SignInAgent::Codex));
    rt.click("sign-in/t/choice/method/api_key");
    settle(&mut rt);
    assert_eq!(
        focused(&rt),
        "sign-in/t/choice/key/text",
        "a press beside it leaves it the caret"
    );
    rt.click("sign-in/t/choice/provider");
    settle(&mut rt);
    hit(&mut rt, Key::Escape);
    assert_ne!(focused(&rt), "sign-in/t/choice/key/text");
    rt.click("sign-in/t/choice/key/text/label");
    settle(&mut rt);
    assert_eq!(focused(&rt), "sign-in/t/choice/key/text");
}

#[test]
fn the_word_provider_goes_to_its_menu_and_down_opens_it() {
    let mut rt = drawn(told(SignInAgent::Codex));
    rt.click("sign-in/t/choice/method/api_key");
    settle(&mut rt);
    rt.click("sign-in/t/choice/provider/label");
    settle(&mut rt);
    assert_eq!(focused(&rt), "sign-in/t/choice/provider");
    assert!(rt.find_by_role("button", "Provider: Pick a provider").is_ok());
    hit(&mut rt, Key::Down);
    assert!(rt.find_by_role("menuitem", "OpenAI").is_ok());
}

#[test]
fn one_click_takes_the_whole_device_code() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    answer(
        &mut app,
        "agent_login_start",
        Ok(json!({ "url": "x", "code": "2F14-494A" })),
    );
    let mut rt = drawn(app);
    rt.click("sign-in/t/copy/code");
    settle(&mut rt);
    assert_eq!(rt.selected_text().as_deref(), Some("2F14-494A"));
}

#[test]
fn a_menu_left_open_closes_with_its_dialog() {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Gh);
    app.open_menu(
        "sign-in/t/choice/provider",
        kit::At::Key("x".into(), rune::Side::Bottom),
    );
    dialog::close(&mut app, "t", true, &mut Tx::default());
    assert!(app.menu.is_none());
}

#[test]
fn a_machine_still_waking_starts_nothing_for_a_key() {
    thread_local!(static WAKE: RefCell<Option<Land>> = const { RefCell::new(None) });
    let mut app = app();
    let machines = app.part_mut::<Machines>();
    machines.asleep = |_, _| true;
    machines.wake = |_, _, brief, land| {
        assert!(!brief, "a login needs the usual idle time");
        drop(WAKE.replace(Some(land)));
    };
    sign_in(&mut app, SignInAgent::Codex);
    answer(&mut app, "agent_sign_in_choices", choices_reply());
    dialog::pick(&mut app, "t", |pick| {
        pick.method = key_method();
        pick.provider = Some("openai".into());
        pick.key = TextEdit::new("sk");
    });
    dialog::submit(&mut app, "t");
    assert_eq!(waiting(), [""; 0], "not before the machine is up");
    WAKE.take().unwrap()(&mut app, Ok(Value::Null), &mut Tx::default());
    assert_eq!(waiting(), [""; 0], "and no login for a key");
    dialog::submit(&mut app, "t");
    take("add_agent_account");
}

// The update line.

thread_local! {
    static RELEASE: RefCell<Release> = RefCell::new(Release::default());
    static UPDATE: RefCell<Option<Land>> = const { RefCell::new(None) };
}

fn release(version: &str) {
    RELEASE.set(Release {
        connected: true,
        restarting: false,
        version: Some(version.into()),
    });
}

/// A dialog on `server`, which is too old to sign in from here.
fn too_old(server: &str) -> Runtime<App> {
    release("1");
    let mut app = app();
    let machines = app.part_mut::<Machines>();
    machines.release = |_, _| RELEASE.with_borrow(Release::clone);
    machines.update = |_, _, land| drop(UPDATE.replace(Some(land)));
    dialog::open(&mut app, "t", server, SignInAgent::Gh, |_, _, _, _| ());
    answer(&mut app, "agent_login_start", Err(json!("unknown command")));
    drawn(app)
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn answer_update(rt: &mut Runtime<App>, reply: Reply) {
    let land = UPDATE.take().expect("an update asked for");
    rt.update(|app, tx| land(app, reply, tx));
    settle(rt);
}

#[test]
fn an_old_server_updates_and_the_sign_in_starts_again() {
    let mut rt = too_old("vps");
    assert!(says(&rt, "vps needs an update"));
    rt.click_by_role("button", "Update");
    settle(&mut rt);
    answer_update(&mut rt, Ok(json!("restarting")));
    assert!(rt.find_by_role("button", "Updating…").unwrap().disabled);
    ASKED.take();
    release("2");
    rt.update(|_, _| ());
    settle(&mut rt);
    assert_eq!(waiting(), ["agent_login_cancel"]);
    land(&mut rt, "agent_login_cancel", Err(json!("unknown command")));

    // Still too old: it asks again rather than going round by itself.
    land(&mut rt, "agent_login_start", Err(json!("unknown command")));
    assert!(says(&rt, "vps needs an update"));
    assert_eq!(waiting(), [""; 0]);
    assert!(rt.find_by_role("button", "Update").is_ok());
}

#[test]
fn an_update_with_nothing_newer_or_refused_says_so() {
    let mut rt = too_old("vps");
    for (reply, words) in [
        (Ok(json!("current")), "No newer release yet"),
        (Err(json!("Read-only disk")), "Read-only disk"),
    ] {
        rt.click_by_role("button", "Update");
        settle(&mut rt);
        assert!(rt.find_by_role("button", "Updating…").is_ok());
        answer_update(&mut rt, reply);
        assert!(says(&rt, words));
        assert!(!rt.find_by_role("button", "Update").unwrap().disabled);
    }
}

#[test]
fn an_update_left_running_is_not_the_next_servers() {
    let mut rt = too_old("vps");
    rt.click_by_role("button", "Update");
    settle(&mut rt);
    rt.click("sign-in/t/cancel");
    settle(&mut rt);
    land(&mut rt, "agent_login_cancel", Ok(Value::Null));
    ASKED.take();
    release("2");
    rt.update(|app, _| dialog::open(app, "t", "other", SignInAgent::Gh, |_, _, _, _| ()));
    land(&mut rt, "agent_login_start", Err(json!("unknown command")));
    answer_update(&mut rt, Ok(json!("current")));
    assert!(says(&rt, "other needs an update"));
    assert!(!says(&rt, "No newer release yet"));
    assert_eq!(waiting(), [""; 0], "nothing started unasked");
}

#[test]
fn this_mac_is_offered_no_update() {
    let rt = too_old(LOCAL);
    assert!(rt.find_by_role("button", "Update").is_err());
}

#[test]
fn a_refresh_says_when_it_has_been_answered() {
    let mut app = app();
    accounts::open(&mut app, "tab", LOCAL, "/x");
    answer(&mut app, "agent_accounts", Ok(json!([])));
    accounts::refresh_then(&mut app, "tab", |app, _| app.nav.session = Some("read".into()));
    assert_eq!(app.nav.session, None);
    answer(&mut app, "agent_accounts", Err(json!("no")));
    assert_eq!(app.nav.session.as_deref(), Some("read"));
}

#[test]
fn another_agents_form_starts_with_no_ways_in() {
    let mut app = app();
    let ways = || Ok(json!([{ "id": "api_key", "label": "API key", "needsKey": true }]));
    accounts::want_options(&mut app, "tab", LOCAL, Some(Harness::Pi), None);
    answer(&mut app, "agent_auth_options", ways());
    accounts::want_options(&mut app, "tab", LOCAL, Some(Harness::ClaudeCode), None);
    assert!(accounts::options(&app, "tab").is_empty());
}

#[test]
fn a_form_hears_of_its_ways_in_only_while_it_wants_them() {
    #[derive(Default)]
    struct Heard(Vec<usize>);
    let mut app = app();
    let want = |app: &mut App, provider| {
        accounts::want_options_then(app, "tab", LOCAL, Some(Harness::Pi), Some(provider), |app| {
            let many = accounts::options(app, "tab").len();
            app.part_mut::<Heard>().0.push(many);
        });
    };
    want(&mut app, "openai");
    want(&mut app, "xai");
    let late = take("agent_auth_options");
    answer(&mut app, "agent_auth_options", Ok(json!([{ "id": "oauth" }])));
    (late.land)(&mut app, Ok(json!([])), &mut Tx::default());
    want(&mut app, "xai");
    assert_eq!(waiting(), [""; 0]);
    assert_eq!(app.part_mut::<Heard>().0, [1]);
}

/// A login whose site hands back a code to paste.
fn pasting() -> Runtime<App> {
    let mut app = app();
    sign_in(&mut app, SignInAgent::Claude);
    let reply = json!({ "url": "https://claude.ai/oauth", "code": null });
    answer(&mut app, "agent_login_start", Ok(reply));
    drawn(app)
}

#[test]
fn a_code_sent_from_the_button_keeps_the_caret() {
    let mut rt = pasting();
    let field = "sign-in/t/code/text";
    rt.click(field);
    settle(&mut rt);
    hit(&mut rt, Key::Text("c0de".into()));
    rt.click_by_role("button", "Sign in");
    settle(&mut rt);
    assert_eq!(focused(&rt), field, "while the code is checked");
    hit(&mut rt, Key::Text("more".into()));
    rt.update(|app, _| assert_eq!(dialog::dialog(app, "t").unwrap().code.text, "c0de"));
}

#[test]
fn a_press_on_the_dialog_leaves_the_caret_in_the_code() {
    let mut rt = pasting();
    rt.click("sign-in/t/code/text");
    settle(&mut rt);
    // Its foot, beside the buttons.
    let (_, y) = rt.find("sign-in/t/cancel").unwrap();
    let x = rt.find("sign-in/t/code/text").unwrap().0 - 100.0;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(focused(&rt), "sign-in/t/code/text");
}

#[test]
fn a_refused_code_leaves_the_caret_for_the_next_one() {
    let mut rt = pasting();
    let field = "sign-in/t/code/text";
    rt.click(field);
    settle(&mut rt);
    hit(&mut rt, Key::Text("old".into()));
    hit(&mut rt, Key::Enter);
    land(&mut rt, "agent_login_finish", Err(json!("Wrong code")));
    assert_eq!(focused(&rt), field, "while the fresh link loads");
    let reply = json!({ "url": "https://claude.ai/oauth", "code": null });
    land(&mut rt, "agent_login_start", Ok(reply));
    hit(&mut rt, Key::Text("new".into()));
    rt.update(|app, _| assert_eq!(dialog::dialog(app, "t").unwrap().code.text, "new"));
}
