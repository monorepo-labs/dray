//! What each press asks of the server, and what its answer does. React has no
//! tests for these two files; the cases are read off them.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, SecretInput, TextEdit, Tx};
use ui_base::dray_core::vault::VaultState;
use ui_base::{App, Place, Reply, Value, json};

use ui_vault::{LOCAL, fixture};

use crate::state::{self, Card, Mode, State, card_gone, card_shown, first_savable, open_dialog};
use crate::{Adding, Secret, VaultSettings, hear};

thread_local! {
    static SENT: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
    /// The vault's state, and the passphrase it opens with.
    static VAULT: RefCell<(&'static str, &'static str)> = const { RefCell::new(("locked", "correct horse")) };
    /// Commands that fail, with why.
    static REFUSED: RefCell<Vec<(&'static str, &'static str)>> = const { RefCell::new(Vec::new()) };
}

fn answer(cmd: &str, args: &Value) -> Reply {
    SENT.with_borrow_mut(|sent| sent.push((cmd.into(), args.clone())));
    if let Some(why) = REFUSED.with_borrow(|r| r.iter().find(|(c, _)| *c == cmd).map(|(_, why)| *why)) {
        return Err(why.into());
    }
    VAULT.with_borrow_mut(|(state, opens)| {
        let old = args["old"].as_str().or(args["passphrase"].as_str());
        match cmd {
            "list_secrets" => {
                return Ok(json!([
                    { "name": "GITHUB_TOKEN", "modified": "2026-11-20T12:00:00Z", "always": true },
                    { "name": "NPM_TOKEN", "modified": "2026-11-02T12:00:00Z" },
                ]));
            }
            "unlock_vault" | "change_vault_passphrase" if *state != "no_passphrase" && old != Some(*opens) => {
                return Err("wrong passphrase".into());
            }
            "unlock_vault" | "change_vault_passphrase" => *state = "open",
            "lock_vault" => *state = "locked",
            "reset_vault" => *state = "no_passphrase",
            "vault_status" => {}
            _ => return Ok(Value::Null),
        }
        Ok(json!({ "keeper": "passphrase", "state": *state }))
    })
}

const CMDS: &[&str] = &[
    "list_secrets",
    "vault_status",
    "unlock_vault",
    "lock_vault",
    "change_vault_passphrase",
    "reset_vault",
    "save_secret",
    "set_secret_always",
    "delete_secret",
];

/// The tab up on This Mac, its vault in `state`.
fn app(state: &'static str) -> App {
    let mut app = App::with_parts(&[&VaultSettings]);
    app.answer_with(CMDS, answer);
    VAULT.set((state, "correct horse"));
    REFUSED.take();
    vault_is(&mut app, "passphrase", state);
    card_shown(&mut app, LOCAL);
    SENT.take();
    app
}

fn vault_is(app: &mut App, keeper: &str, state: &str) {
    ui_vault::hear(
        app,
        LOCAL,
        "vault_changed",
        &json!({ "keeper": keeper, "state": state }),
    );
}

/// What has been sent since last asked.
fn sent() -> Vec<(String, Value)> {
    SENT.take()
}

fn call(cmd: &str, args: Value) -> (String, Value) {
    (cmd.into(), args)
}

fn refuse(cmd: &'static str, why: &'static str) {
    REFUSED.with_borrow_mut(|r| r.push((cmd, why)));
}

fn card(app: &App) -> &Card {
    &app.part::<State>().unwrap().cards[LOCAL]
}

fn vault(app: &App) -> Option<VaultState> {
    ui_vault::vault(app, LOCAL).map(|v| v.state)
}

fn type_in(app: &mut App, typed: &[&str]) {
    let card = app.part_mut::<State>().cards.get_mut(LOCAL).unwrap();
    card.values = typed.iter().map(|t| SecretInput::new(*t)).collect();
}

fn dialog(app: &mut App) -> &mut Adding {
    app.part_mut::<State>().dialog.as_mut().expect("the dialog is open")
}

#[test]
fn showing_a_card_reads_what_is_saved() {
    let app = app("locked");
    let names: Vec<_> = card(&app)
        .secrets
        .iter()
        .flatten()
        .map(|s| (s.name.as_str(), s.always))
        .collect();
    assert_eq!(names, [("GITHUB_TOKEN", true), ("NPM_TOKEN", false)]);
}

#[test]
fn a_wrong_passphrase_keeps_the_form_and_says_so() {
    let mut app = app("locked");
    let tx = &mut Tx::default();
    state::unlock(&mut app, LOCAL, tx);
    assert_eq!((card(&app).mode, card(&app).values.len()), (Mode::Unlock, 1));
    // Nothing typed, nothing sent.
    state::submit(&mut app, LOCAL);
    assert!(SENT.take().is_empty());

    type_in(&mut app, &["nope"]);
    state::submit(&mut app, LOCAL);
    assert_eq!(card(&app).error.as_deref(), Some("wrong passphrase"));
    assert_eq!((card(&app).mode, card(&app).busy), (Mode::Unlock, false));
    assert!(!card(&app).values[0].is_empty());

    type_in(&mut app, &["correct horse"]);
    state::submit(&mut app, LOCAL);
    assert_eq!(vault(&app), Some(VaultState::Open));
    assert_eq!((card(&app).mode, card(&app).error.as_ref()), (Mode::Idle, None));
    assert!(card(&app).values.is_empty());
}

#[test]
fn too_many_wrong_ones_hold_the_form_until_the_wait_ends() {
    let mut app = app("locked");
    let tx = &mut Tx::default();
    state::unlock(&mut app, LOCAL, tx);
    refuse("unlock_vault", "Too many tries. Try again in 1 min.");
    type_in(&mut app, &["nope"]);
    state::submit(&mut app, LOCAL);
    let left = |app: &App, mode| state::wait_left(app, LOCAL, mode);
    assert!(left(&app, Mode::Unlock) > 0 && left(&app, Mode::Change) > 0);
    assert_eq!(left(&app, Mode::Set), 0);
    assert_eq!(
        (card(&app).mode, card(&app).error.as_ref()),
        (Mode::Unlock, None),
        "the countdown is the line, so none is left once it ends"
    );

    SENT.take();
    type_in(&mut app, &["correct horse"]);
    state::submit(&mut app, LOCAL);
    assert!(sent().is_empty(), "the button is off, and Return with it");

    REFUSED.take();
    vault_is(&mut app, "passphrase", "locked");
    state::submit(&mut app, LOCAL);
    assert_eq!(vault(&app), Some(VaultState::Open));
}

#[test]
fn cancelling_drops_what_was_typed_and_the_error() {
    let mut app = app("locked");
    let tx = &mut Tx::default();
    state::unlock(&mut app, LOCAL, tx);
    type_in(&mut app, &["nope"]);
    state::submit(&mut app, LOCAL);
    state::open(&mut app, LOCAL, Mode::Idle, tx);
    state::unlock(&mut app, LOCAL, tx);
    assert!(card(&app).values[0].is_empty() && card(&app).error.is_none());
}

#[test]
fn a_keystores_vault_is_asked_with_no_form() {
    let mut app = app("locked");
    vault_is(&mut app, "secret_service", "locked");
    SENT.take();
    VAULT.set(("locked", ""));
    state::unlock(&mut app, LOCAL, &mut Tx::default());
    assert_eq!(sent(), [call("unlock_vault", json!({ "passphrase": "" }))]);
    assert_eq!(card(&app).mode, Mode::Idle);
}

#[test]
fn a_new_passphrase_must_be_long_enough_and_match() {
    let mut app = app("no_passphrase");
    state::open(&mut app, LOCAL, Mode::Set, &mut Tx::default());
    for (typed, ready, differs) in [
        (["", ""], false, false),
        (["short", "short"], false, false),
        (["correct horse", "correct"], false, true),
        (["correct horse", "correct horse"], true, false),
    ] {
        type_in(&mut app, &typed);
        assert_eq!(
            (card(&app).ready(), card(&app).differs()),
            (ready, differs),
            "{typed:?}"
        );
    }
    state::submit(&mut app, LOCAL);
    assert_eq!(sent(), [call("unlock_vault", json!({ "passphrase": "correct horse" }))]);
    assert_eq!(vault(&app), Some(VaultState::Open));
}

#[test]
fn changing_sends_the_old_one_with_the_new() {
    let mut app = app("open");
    state::open(&mut app, LOCAL, Mode::Change, &mut Tx::default());
    type_in(&mut app, &["", "battery staple", "battery staple"]);
    assert!(!card(&app).ready());
    type_in(&mut app, &["correct horse", "battery staple", "battery staple"]);
    state::submit(&mut app, LOCAL);
    let args = json!({ "old": "correct horse", "new": "battery staple" });
    assert_eq!(sent(), [call("change_vault_passphrase", args)]);
}

#[test]
fn locking_and_resetting_move_the_glyph() {
    let mut app = app("open");
    state::lock(&mut app, LOCAL);
    assert_eq!(vault(&app), Some(VaultState::Locked));
    state::open(&mut app, LOCAL, Mode::Reset, &mut Tx::default());
    state::reset(&mut app, LOCAL);
    assert_eq!(
        (vault(&app), card(&app).mode),
        (Some(VaultState::NoPassphrase), Mode::Idle)
    );
}

#[test]
fn a_change_of_what_is_saved_is_read_while_the_card_is_up() {
    let mut app = app("open");
    hear(&mut app, LOCAL, "vault_changed");
    hear(&mut app, "remotebox", "secrets_changed");
    assert!(SENT.take().is_empty());
    hear(&mut app, LOCAL, "secrets_changed");
    assert_eq!(sent(), [call("list_secrets", json!({}))]);
    card_gone(&mut app, LOCAL);
    hear(&mut app, LOCAL, "secrets_changed");
    assert!(SENT.take().is_empty());
}

#[test]
fn a_remotes_calls_go_to_it() {
    let mut app = app("open");
    app.part_mut::<State>()
        .cards
        .insert("remotebox".into(), Card::default());
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let heard = asked.clone();
    app.answer_elsewhere(move |server, cmd, _| {
        heard.lock().unwrap().push(format!("{server}: {cmd}"));
        Ok(json!({ "keeper": "passphrase", "state": "locked" }))
    });
    state::lock(&mut app, "remotebox");
    assert_eq!(*asked.lock().unwrap(), ["remotebox: lock_vault"]);
    assert!(sent().is_empty());
}

#[test]
fn add_opens_on_the_first_machine_that_takes_a_save() {
    let mut app = app("locked");
    assert_eq!(first_savable(&app), None);
    fixture::machine(&mut app, "remotebox", "remotebox", "s");
    open_dialog(&mut app, None, None);
    assert_eq!(dialog(&mut app).server, "remotebox");
}

#[test]
fn a_save_sets_auto_after_the_value_lands() {
    let mut app = app("open");
    open_dialog(&mut app, None, None);
    let d = dialog(&mut app);
    d.name = TextEdit::new(" NEW_TOKEN ");
    assert!(!d.ready(false));
    d.value = SecretInput::new("  ");
    assert!(!d.ready(false));
    d.value = SecretInput::new(" abc \n");
    d.auto = true;
    assert!(d.ready(false));
    state::save(&mut app);
    let saved = json!({ "name": "NEW_TOKEN", "value": "abc", "passphrase": null });
    let auto = json!({ "name": "NEW_TOKEN", "on": true });
    let read = call("list_secrets", json!({}));
    assert_eq!(
        sent(),
        [read, call("save_secret", saved), call("set_secret_always", auto)]
    );
    assert!(app.part::<State>().unwrap().dialog.is_none());
}

#[test]
fn replacing_leaves_auto_alone_unless_it_moved() {
    let mut app = app("open");
    let github = Secret {
        name: "GITHUB_TOKEN".into(),
        always: true,
        ..Secret::default()
    };
    open_dialog(&mut app, Some(LOCAL), Some(github));
    SENT.take();
    let d = dialog(&mut app);
    assert!(d.auto);
    d.value = SecretInput::new("abc");
    state::save(&mut app);
    let sent: Vec<_> = SENT.take().into_iter().map(|(cmd, _)| cmd).collect();
    assert_eq!(sent, ["save_secret"]);
}

#[test]
fn a_dialog_reads_again_what_is_saved() {
    let mut app = app("open");
    let forget = |app: &mut App| state::state(app).cards.get_mut(LOCAL).unwrap().secrets = None;
    forget(&mut app);
    open_dialog(&mut app, None, None);
    assert!(card(&app).secrets.is_some());
    forget(&mut app);
    state::pick_machine(&mut app, LOCAL);
    // Auto on the server and off in the dialog: the save has to turn it off.
    let d = dialog(&mut app);
    d.name = TextEdit::new("GITHUB_TOKEN");
    d.value = SecretInput::new("abc");
    SENT.take();
    state::save(&mut app);
    let off = json!({ "name": "GITHUB_TOKEN", "on": false });
    assert_eq!(sent().last(), Some(&call("set_secret_always", off)));
}

#[test]
fn a_first_save_sets_the_vaults_passphrase() {
    let mut app = app("no_passphrase");
    open_dialog(&mut app, None, None);
    SENT.take();
    let d = dialog(&mut app);
    d.name = TextEdit::new("NEW_TOKEN");
    d.value = SecretInput::new("abc");
    d.passphrase = SecretInput::new("correct horse");
    d.repeat = SecretInput::new("correct");
    assert!(d.differs() && !d.ready(true));
    state::save(&mut app);
    assert!(SENT.take().is_empty());
    dialog(&mut app).repeat = SecretInput::new("correct horse");
    state::save(&mut app);
    let args = json!({ "name": "NEW_TOKEN", "value": "abc", "passphrase": "correct horse" });
    assert_eq!(sent(), [call("save_secret", args)]);
}

#[test]
fn a_refused_save_stays_open_with_the_reason() {
    let mut app = app("open");
    open_dialog(&mut app, None, None);
    let d = dialog(&mut app);
    d.name = TextEdit::new("NEW_TOKEN");
    d.value = SecretInput::new("abc");
    d.auto = true;
    refuse("save_secret", "the vault on this machine is locked");
    state::save(&mut app);
    let d = dialog(&mut app);
    assert_eq!(d.error.as_deref(), Some("the vault on this machine is locked"));
    assert!(!d.busy && !d.value.is_empty());

    // Saved, but Auto refused: the value is gone, and as in React the button
    // stays lit and does nothing until a value is typed again.
    REFUSED.take();
    refuse("set_secret_always", "no");
    state::save(&mut app);
    SENT.take();
    let d = dialog(&mut app);
    assert!(d.value.is_empty() && d.ready(false));
    state::save(&mut app);
    assert!(SENT.take().is_empty());
}

#[test]
fn auto_is_set_though_the_tab_closed_mid_save() {
    let mut app = app("open");
    state::value_saved(&mut app, 1, LOCAL, "NEW_TOKEN", Some(true), Ok(Value::Null));
    let args = json!({ "name": "NEW_TOKEN", "on": true });
    assert_eq!(sent(), [call("set_secret_always", args)]);
    state::value_saved(&mut app, 1, LOCAL, "NEW_TOKEN", Some(true), Err("no".into()));
    assert!(sent().is_empty());
}

#[test]
fn a_dialog_that_is_saving_cannot_be_closed() {
    let mut app = app("open");
    open_dialog(&mut app, None, None);
    dialog(&mut app).busy = true;
    state::close_dialog(&mut app);
    dialog(&mut app).busy = false;
    state::close_dialog(&mut app);
    assert!(app.part::<State>().unwrap().dialog.is_none());
}

#[test]
fn a_deleted_row_waits_for_the_list_and_a_refused_one_says_why() {
    let mut app = app("open");
    let tx = &mut Tx::default();
    state::ask_delete(&mut app, LOCAL, "NPM_TOKEN", true, tx);
    state::delete(&mut app, LOCAL, "NPM_TOKEN");
    let row = &card(&app).rows["NPM_TOKEN"];
    assert!(row.deleting && row.busy);

    refuse("delete_secret", "disk is full");
    state::ask_delete(&mut app, LOCAL, "GITHUB_TOKEN", true, tx);
    state::delete(&mut app, LOCAL, "GITHUB_TOKEN");
    let row = &card(&app).rows["GITHUB_TOKEN"];
    assert!(!row.deleting && !row.busy);
    assert_eq!(row.error.as_deref(), Some("disk is full"));
}

#[test]
fn a_refused_auto_shows_on_its_row() {
    let mut app = app("open");
    refuse("set_secret_always", "NPM_TOKEN is not saved here");
    state::set_auto(&mut app, LOCAL, "NPM_TOKEN", true);
    assert_eq!(
        card(&app).rows["NPM_TOKEN"].error.as_deref(),
        Some("NPM_TOKEN is not saved here")
    );
}

/// The tab in a window of its own, as the app's view sets one up.
fn window(state: &'static str) -> Runtime<App> {
    fn view(app: &App, cx: &mut Cx<App>) -> El {
        cx.web_focus();
        cx.no_focus_rescue();
        app.draw(Place::SettingsTab("secrets")).unwrap()
    }
    let mut rt = Runtime::new(app(state), view, (576.0, 400.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn click(rt: &mut Runtime<App>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_press_on_a_fields_padding_or_lock_is_the_fields() {
    let mut rt = window("locked");
    rt.update(|app, tx| state::unlock(app, LOCAL, tx));
    rt.frame(1.0 / 60.0);
    let field = crate::card::value_key(LOCAL, 0);
    let (x, y) = rt.find(&format!("vault/{LOCAL}/value0")).unwrap();
    // The lock stands 10 in from the title's indent of 52.
    for (px, py) in [(69.0, y), (x, y - 13.0), (x, y + 13.0)] {
        rt.update(|_, tx| tx.blur());
        rt.frame(1.0 / 60.0);
        assert_eq!(focused(&rt), None);
        click(&mut rt, px, py);
        assert_eq!(focused(&rt).as_deref(), Some(field.as_str()));
    }
}

#[test]
fn a_wrong_try_from_the_button_leaves_the_caret_in_the_field() {
    let mut rt = window("locked");
    rt.update(|app, tx| state::unlock(app, LOCAL, tx));
    rt.frame(1.0 / 60.0);
    let field = crate::card::value_key(LOCAL, 0);
    rt.click(&field);
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("wrong".into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.click_by_role("button", "Unlock");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(sent().iter().any(|(cmd, _)| cmd == "unlock_vault"));
    assert_eq!(focused(&rt).as_deref(), Some(field.as_str()));
}

#[test]
fn a_field_on_its_way_keeps_the_caret_and_takes_no_typing() {
    let mut rt = window("locked");
    rt.update(|app, tx| state::unlock(app, LOCAL, tx));
    rt.frame(1.0 / 60.0);
    let field = crate::card::value_key(LOCAL, 0);
    rt.click(&field);
    rt.frame(1.0 / 60.0);
    rt.update(|app, _| app.part_mut::<State>().cards.get_mut(LOCAL).unwrap().busy = true);
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(focused(&rt).as_deref(), Some(field.as_str()));
    assert!(card(&rt.state).values[0].is_empty());
}

#[test]
fn down_opens_a_menu_and_a_lock_takes_it_away() {
    let mut rt = window("open");
    let menu = format!("secret-menu/{LOCAL}/NPM_TOKEN");
    let trigger = format!("{menu}/more");
    rt.update(|_, tx| tx.focus(trigger.clone(), true));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.menu(&menu).is_some());
    rt.update(|app, _| vault_is(app, "passphrase", "locked"));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.menu(&menu).is_none());
}

#[test]
fn a_vaults_menu_with_nothing_left_is_closed() {
    let mut app = app("open");
    app.open_menu(format!("vault-menu/{LOCAL}"), ui_base::kit::At::Point(0.0, 0.0));
    assert!(!crate::card::close_spent_menu(&mut app));
    state::state(&mut app).cards.get_mut(LOCAL).unwrap().secrets = Some(Vec::new());
    vault_is(&mut app, "passphrase", "no_passphrase");
    assert!(crate::card::close_spent_menu(&mut app));
    assert!(app.menu.is_none());
}
