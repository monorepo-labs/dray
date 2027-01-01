//! The cards pressed and typed in, against a wire that keeps what was sent.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{CopyError, Key, KeyEvent, Mods, Runtime, col};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::store::{Load, fixture::event_json};
use ui_base::{App, Cover, Page, PanelTab, Part, Place, Reply, Value, View, fixture, json};
use ui_vault::LOCAL;
use ui_vault::fixture::{machine, status, vault_is};

use crate::bits::clock;
use crate::sign_in::{COPIED, READ};
use crate::state::{Answer, Choice, Sharing, State};

const CHAT: &str = "idle";

struct Call {
    server: String,
    cmd: String,
    args: Value,
}

type Sent = Arc<Mutex<Vec<Call>>>;

/// The chat as it was, still drawn.
#[derive(Default)]
struct Held(Option<Rc<ui_turns::Transcript>>);

struct Stage {
    rt: Runtime<App>,
    sent: Sent,
}

/// `payloads` open in the chat being read. `answer` is what a server
/// says to each command; `None` is an ordinary yes.
fn stage(
    payloads: Vec<Value>,
    set: impl FnOnce(&mut App),
    answer: impl Fn(&str, &str) -> Option<Reply> + Send + Sync + 'static,
) -> Stage {
    let mut app = App::with_parts(&[&ui_vault::Vaults, &crate::Secrets, &Gate]);
    fixture::world(&mut app);
    let sent = Sent::default();
    let cmds = [
        "vault_status",
        "list_secrets",
        "answer_secret_requests",
        "secret_delivery_key",
        "seal_secret_for",
        "reset_vault",
        "unlock_vault",
        "resume_boat",
    ];
    let seen = sent.clone();
    let said = Arc::new(move |server: &str, cmd: &str, args: &Value| {
        seen.lock().unwrap().push(Call {
            server: server.into(),
            cmd: cmd.into(),
            args: args.clone(),
        });
        let yes = || match cmd {
            "vault_status" | "unlock_vault" => status(Keeper::Passphrase, VaultState::Open),
            "list_secrets" => json!([]),
            "secret_delivery_key" => json!("a-public-key"),
            "seal_secret_for" => json!({ "sealed": "s" }),
            "reset_vault" => status(Keeper::Passphrase, VaultState::NoPassphrase),
            _ => Value::Null,
        };
        answer(server, cmd).unwrap_or_else(|| Reply::Ok(yes()))
    });
    let there = said.clone();
    app.answer_with(&cmds, move |cmd, args| said(LOCAL, cmd, args));
    app.answer_elsewhere(move |server, cmd, args| there(server, cmd, args));
    app.store.open(CHAT).load = Load::Ready;
    app.nav.session = Some(CHAT.into());
    app.nav.page = Page::Task;
    for (i, payload) in payloads.into_iter().enumerate() {
        event(&mut app, &format!("t{i}"), payload);
    }
    set(&mut app);
    app.stage((560.0, 900.0), |app| {
        let open = app.transcript(CHAT);
        // The transcript holds the last card a moment after it is answered.
        let held = app.part::<Held>().and_then(|h| h.0.clone());
        let open = held.or(open);
        let open = open.iter().flat_map(|t| &t.asks);
        // Its rows are there only while the chat is what is read, and one can
        // be scrolled away, which the panel stands for here.
        let there = app.nav.page == Page::Task && app.nav.view == View::Chat && app.nav.panel.is_none();
        let open = open.filter(|_| there);
        let page = col()
            .w(560.0)
            .padding(24.0)
            .children(open.filter_map(|e| app.draw(Place::Ask(e))))
            .child(rune::el().key("composer").size(100.0, 20.0).focusable(true));
        ui_vault::Vaults.hears(page, app)
    });
    let mut stage = Stage {
        rt: ui_base::offscreen(app),
        sent,
    };
    stage.settle();
    stage
}

fn event(app: &mut App, id: &str, payload: Value) {
    app.store.event("agent_event", &event_json(CHAT, id, 60, payload));
}

impl Stage {
    fn press(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    fn press_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.rt.frame(0.2);
        }
    }

    fn key(&mut self, key: Key) {
        let mods = Mods::default();
        let key = KeyEvent { key, mods };
        if !self.dropped(&key) {
            self.rt.key(key);
        }
        self.settle();
    }

    /// The vault hears each key first, as the window has it.
    fn dropped(&mut self, key: &KeyEvent) -> bool {
        let mut dropped = false;
        self.rt
            .update(|app, tx| dropped = ui_vault::Vaults.key_first(key, app, tx));
        dropped
    }

    fn type_in(&mut self, key: &str, text: &str) {
        self.press(key);
        self.key(Key::Text(text.into()));
    }

    fn there(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn focused(&mut self) -> String {
        let mut at = String::new();
        self.rt.update(|_, tx| at = tx.focused().unwrap_or_default().into());
        at
    }

    fn go(&mut self, to: impl FnOnce(&mut App) + 'static) {
        self.rt.update(move |app, _| to(app));
        self.settle();
    }

    fn state(&mut self) -> &mut State {
        self.rt.state.part_mut::<State>()
    }

    /// The arguments of every `cmd` sent, in order.
    fn sent(&self, cmd: &str) -> Vec<Value> {
        let sent = self.sent.lock().unwrap();
        sent.iter().filter(|c| c.cmd == cmd).map(|c| c.args.clone()).collect()
    }

    /// Lets `by` pass on the card's clock.
    fn wait(&mut self, by: Duration) {
        for then in clock::pass(by) {
            self.rt.update(then);
        }
        self.settle();
    }

    /// Ends the copy under way and answers what it was of.
    fn copies(&mut self, took: bool) -> String {
        let write = self.rt.take_copy_request().expect("a copy");
        let end = if took {
            Ok(())
        } else {
            Err(CopyError::Failed("no".into()))
        };
        self.rt.complete_copy(write.id().expect("one that answers"), end);
        self.settle();
        write.content().text().to_string()
    }

    /// The name Open and Copy go by, and Open's box.
    fn open_and_copy(&self) -> (String, String, [f32; 4]) {
        let all = self.rt.elements();
        let of = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).expect("a button");
        let name = |key: &str| of(key).accessible_name.clone().unwrap_or_default();
        (name(OPEN), name("secret/q/copy"), of(OPEN).rect)
    }

    fn answer(&self) -> Value {
        let mut sent = self.sent("answer_secret_requests");
        assert_eq!(sent.len(), 1, "one answer: {sent:?}");
        sent.remove(0)
    }
}

fn yes(_: &str, _: &str) -> Option<Reply> {
    None
}

/// Refuses every answer with `why`.
fn no(why: &'static str) -> impl Fn(&str, &str) -> Option<Reply> + Send + Sync {
    move |_, cmd| (cmd == "answer_secret_requests").then(|| Reply::Err(json!(why)))
}

fn ask(more: Value) -> Value {
    let mut ask =
        json!({ "type": "secret_requested", "requestId": "q", "name": "GITHUB_TOKEN", "reason": "Sign gh in" });
    ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ask
}

fn saved() -> Value {
    ask(json!({ "savedNames": ["GITHUB_TOKEN", "NPM_TOKEN"], "closest": "GITHUB_TOKEN" }))
}

fn group() -> Vec<Value> {
    let one = |id: &str, more: Value| {
        let mut one = ask(json!({ "requestId": id, "name": id.to_uppercase(), "group": "g" }));
        one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        one
    };
    vec![
        one("one", json!({})),
        one("two", json!({})),
        one(
            "three",
            json!({ "savedNames": ["THREE", "OLD_THREE"], "closest": "THREE" }),
        ),
    ]
}

fn vault(app: &mut App, server: &str, state: VaultState) {
    vault_is(app, server, Keeper::Passphrase, state);
}

/// A second machine beside this one, unlocked.
fn vps(app: &mut App) {
    machine(app, "vps", "vps", "a-chat-there");
    vault(app, LOCAL, VaultState::Open);
    vault(app, "vps", VaultState::Open);
}

/// The second machine holds `name`; this one holds nothing.
fn kept(name: &'static str) -> impl Fn(&str, &str) -> Option<Reply> + Send + Sync {
    move |server, cmd| (server == "vps" && cmd == "list_secrets").then(|| Ok(json!([{ "name": name }])))
}

#[test]
fn a_pasted_value_is_trimmed_sent_once_and_wiped() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    assert_eq!(s.focused(), "secret/q/value");
    s.key(Key::Enter);
    assert!(
        s.sent("answer_secret_requests").is_empty(),
        "a blank field sends nothing"
    );
    s.type_in("secret/q/value", " ghp_x ");
    s.key(Key::Enter);
    s.press("secret/q/share");
    assert_eq!(
        s.answer(),
        json!({
            "sessionId": CHAT,
            "answers": [{
                "requestId": "q", "value": "ghp_x", "keep": true, "keepOnTask": false,
                "useSaved": false, "always": false, "from": null,
            }],
            "passphrase": null,
        })
    );
    assert!(s.state().single("q").value.text.is_empty());
}

#[test]
fn letting_agents_use_it_keeps_it_too() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.press("secret/q/keep");
    s.press("secret/q/auto");
    // Held on while Auto is.
    s.press("secret/q/keep/label");
    s.type_in("secret/q/value", "v");
    s.press("secret/q/share");
    let sent = &s.answer()["answers"][0];
    assert_eq!((&sent["keep"], &sent["always"]), (&json!(true), &json!(true)));
}

#[test]
fn a_decline_sends_no_value() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.press("secret/q/decline");
    let sent = &s.answer()["answers"][0];
    assert_eq!(
        (&sent["value"], &sent["keep"], &sent["useSaved"]),
        (&Value::Null, &json!(false), &json!(false))
    );
}

#[test]
fn a_refusal_is_said_and_can_be_tried_again() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, no("disk full"));
    s.type_in("secret/q/value", "v");
    s.press("secret/q/share");
    assert_eq!(s.state().single("q").error.as_deref(), Some("disk full"));
    assert_eq!(s.state().single("q").value.text, "v");
    s.press("secret/q/share");
    assert_eq!(s.sent("answer_secret_requests").len(), 2);
}

#[test]
fn a_saved_one_goes_by_its_name_and_the_caret_waits_on_it() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    assert_eq!(s.focused(), "secret/q/main");
    s.key(Key::Enter);
    let sent = &s.answer()["answers"][0];
    assert_eq!(
        (&sent["useSaved"], &sent["from"], &sent["keep"]),
        (&json!(true), &json!("GITHUB_TOKEN"), &json!(false))
    );
}

#[test]
fn paste_and_back_take_the_caret_and_drop_what_was_typed() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/paste");
    assert_eq!(s.focused(), "secret/q/value");
    s.key(Key::Text("typed".into()));
    s.press("secret/q/back");
    assert_eq!(s.focused(), "secret/q/main");
    assert!(s.state().single("q").value.text.is_empty());
    s.press("secret/q/paste");
    assert!(s.state().single("q").value.text.is_empty());
}

#[test]
fn return_in_the_menu_takes_the_first_and_puts_the_caret_on_it() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/another");
    assert_eq!(s.focused(), "secret/q/vault/search");
    s.key(Key::Text("npm".into()));
    s.key(Key::Enter);
    assert!(s.rt.state.menu.is_none());
    assert_eq!(s.focused(), "secret/q/main");
    s.press("secret/q/main");
    assert_eq!(s.answer()["answers"][0]["from"], "NPM_TOKEN");
}

#[test]
fn down_leaves_the_search_for_the_rows() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/another");
    s.key(Key::Down);
    assert_eq!(s.focused(), "secret/q/vault/2");
    s.key(Key::Down);
    assert_eq!(s.focused(), "secret/q/vault/4");
    s.key(Key::Down);
    assert_eq!(s.focused(), "secret/q/vault/4", "the end is the end");
    s.key(Key::Enter);
    let row = |c: &Choice| matches!(c, Choice::Row(r) if r.name == "NPM_TOKEN");
    assert!(s.state().single("q").chosen.as_ref().is_some_and(row));
    s.press("secret/q/another");
    s.key(Key::Escape);
    assert!(s.rt.state.menu.is_none());
    assert_eq!(s.focused(), "secret/q/another");
}

#[test]
fn a_menu_opens_as_the_button_goes_down_and_shuts_with_the_windows_focus() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    let (x, y) = s.rt.find("secret/q/another").expect("the arrow");
    s.rt.pointer_move(x, y);
    s.rt.pointer_down(x, y);
    s.settle();
    assert!(s.there("secret/q/vault/search"));
    s.rt.pointer_up(x, y);
    s.settle();
    assert_eq!(s.focused(), "secret/q/vault/search");
    s.key(Key::Text("npm".into()));
    s.rt.window_focus(false);
    s.settle();
    assert!(s.rt.state.menu.is_none());
    assert!(s.state().query.text.is_empty());
}

#[test]
fn up_stays_in_the_search_and_letters_are_the_searchs() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/another");
    s.key(Key::Up);
    assert_eq!(s.focused(), "secret/q/vault/search");
    s.key(Key::Text("zz".into()));
    assert_eq!(s.state().query.text, "zz");
    s.key(Key::Enter);
    assert!(s.rt.state.menu.is_some(), "nothing matches, so nothing is taken");
}

#[test]
fn the_row_under_the_pointer_is_the_one_lit() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/another");
    let point = |s: &mut Stage, key: &str| {
        let (x, y) = s.rt.find(key).expect("a row");
        s.rt.pointer_move(x, y);
        s.settle();
    };
    point(&mut s, "secret/q/vault/4");
    assert_eq!(s.focused(), "secret/q/vault/4");
    assert!(!s.state().in_search, "so Return's own row goes dark");
    point(&mut s, "secret/q/vault/2");
    assert_eq!(s.focused(), "secret/q/vault/2");
    point(&mut s, "secret/q/vault/search");
    assert_eq!(s.focused(), "secret/q/vault", "off the rows, none is lit");
}

#[test]
fn a_card_that_goes_takes_its_menu_and_search_with_it() {
    let mut s = stage(vec![saved()], |_| {}, yes);
    s.press("secret/q/another");
    s.key(Key::Text("npm".into()));
    let closed = json!({ "type": "secret_answered", "requestId": "q", "name": "GITHUB_TOKEN", "outcome": "used" });
    s.go(move |app| event(app, "done", closed));
    assert!(s.rt.state.menu.is_none());
    assert!(s.state().query.text.is_empty());
}

#[test]
fn a_locked_machines_secret_cannot_be_picked() {
    let set = |app: &mut App| {
        vps(app);
        vault(app, "vps", VaultState::Locked);
    };
    let mut s = stage(vec![ask(json!({}))], set, kept("GITHUB_TOKEN"));
    assert_eq!(s.focused(), "secret/q/value", "a locked one is not offered");
    s.press("secret/q/saved");
    s.press("secret/q/vault/vps:GITHUB_TOKEN");
    assert_eq!(s.state().single("q").chosen, None);
    s.press("secret/q/vault/search");
    s.key(Key::Enter);
    assert_eq!(s.state().single("q").chosen, None);
}

#[test]
fn one_saved_elsewhere_is_sealed_there() {
    let mut s = stage(vec![ask(json!({}))], vps, kept("GITHUB_TOKEN"));
    s.press("secret/q/main");
    assert_eq!(
        s.sent("secret_delivery_key"),
        [json!({ "sessionId": CHAT, "requestId": "q" })]
    );
    assert_eq!(
        s.sent("seal_secret_for"),
        [json!({ "name": "GITHUB_TOKEN", "publicKey": "a-public-key", "asked": "GITHUB_TOKEN" })]
    );
    assert_eq!(
        s.answer()["answers"][0],
        json!({ "requestId": "q", "sealed": { "sealed": "s" }, "machine": "vps", "keep": false, "always": false })
    );
}

#[test]
fn an_older_machine_cannot_seal_under_another_name() {
    let (held, refuse) = (kept("GH_TOKEN"), no("the secret did not open"));
    let mut s = stage(vec![ask(json!({}))], vps, move |server, cmd| {
        held(server, cmd).or_else(|| refuse(server, cmd))
    });
    s.press("secret/q/saved");
    s.press("secret/q/vault/2");
    s.press("secret/q/main");
    assert_eq!(
        s.state().single("q").error.as_deref(),
        Some("vps needs updating to send a secret under another name")
    );
}

#[test]
fn a_wrong_passphrase_reddens_and_offers_a_reset() {
    let set = |app: &mut App| vault(app, LOCAL, VaultState::Locked);
    let mut s = stage(vec![saved()], set, no("wrong passphrase"));
    assert_eq!(s.focused(), "secret/q/unlock/text");
    s.key(Key::Enter);
    assert!(s.sent("answer_secret_requests").is_empty());
    s.key(Key::Text("nope".into()));
    s.key(Key::Enter);
    assert_eq!(s.answer()["passphrase"], "nope");
    assert_eq!(s.state().single("q").error, None);
    assert!(s.state().single("q").wrong && s.there("secret/q/forgot"));
    s.type_in("secret/q/unlock/text", "x");
    assert!(!s.state().single("q").wrong, "typing takes the red away");

    s.state().single("q").wrong = true;
    s.rt.invalidate();
    s.settle();
    s.press("secret/q/forgot");
    s.press("secret/q/reset");
    assert_eq!(s.sent("reset_vault").len(), 1);
    // Nothing saved is left: a paste, and a first passphrase.
    assert_eq!(s.focused(), "secret/q/value");
    assert!(s.there("secret/q/new/text") && !s.there("secret/q/saved") && !s.there("secret/q/back"));
}

/// Asked for under a name nothing is saved as.
fn gh_token(names: &[&str]) -> Value {
    ask(json!({ "name": "GH_TOKEN", "savedNames": names, "closest": "GITHUB_TOKEN" }))
}

fn locks(app: &mut App) {
    vault(app, LOCAL, VaultState::Locked);
}

#[test]
fn a_locked_card_names_another_saved_secret_before_it_goes() {
    let mut s = stage(vec![saved()], locks, yes);
    assert!(!s.there("secret/q/pick"), "the title says it already");
    s = stage(vec![gh_token(&["GITHUB_TOKEN"])], locks, yes);
    assert!(s.there("secret/q/pick"));
    s.press("secret/q/pick");
    assert!(s.rt.state.menu.is_none(), "there is no other to pick");
}

#[test]
fn a_pick_on_a_locked_card_puts_the_caret_in_the_passphrase() {
    let mut s = stage(vec![gh_token(&["GITHUB_TOKEN", "NPM_TOKEN"])], locks, yes);
    s.press("secret/q/pick");
    s.key(Key::Text("npm".into()));
    s.key(Key::Enter);
    assert_eq!(s.focused(), "secret/q/unlock/text");
    s.key(Key::Text("correct horse".into()));
    s.key(Key::Enter);
    let sent = s.answer();
    assert_eq!(sent["passphrase"], "correct horse");
    assert_eq!(sent["answers"][0]["from"], "NPM_TOKEN");
}

const WAIT: &str = "Too many tries. Try again in 5 min.";

#[test]
fn too_many_wrong_passphrases_hold_the_card_until_the_wait_is_over() {
    let mut s = stage(vec![saved()], locks, no(WAIT));
    s.key(Key::Text("nope".into()));
    s.key(Key::Enter);
    assert_eq!(s.sent("answer_secret_requests").len(), 1);
    assert!(ui_vault::vault_wait(&s.rt.state, LOCAL) > 290_000);
    let c = s.state().single("q");
    assert!(!c.wrong && c.error.is_none() && !c.busy(), "the countdown says it");
    assert!(s.there("secret/q/forgot"));
    s.type_in("secret/q/unlock/text", "x");
    s.key(Key::Enter);
    s.press("secret/q/open");
    assert_eq!(s.sent("answer_secret_requests").len(), 1, "no try goes meanwhile");
    s.state().single("q").unlock.clear();
    s.rt.invalidate();
    s.settle();
    s.press("secret/q/paste");
    assert!(s.there("secret/q/value"), "an empty field keeps Paste in reach");
}

#[test]
fn a_group_waits_too_and_can_still_be_declined() {
    let mut s = stage(group(), locks, no(WAIT));
    s.type_in("secret/one/field", "1");
    s.type_in("secret/two/field", "2");
    s.type_in("secret/one/unlock/text", "nope");
    s.key(Key::Enter);
    assert!(!s.state().group("one").wrong && s.state().group("one").error.is_none());
    s.key(Key::Enter);
    s.press("secret/one/share");
    assert_eq!(s.sent("answer_secret_requests").len(), 1);
    s.press("secret/one/decline");
    let sent = s.sent("answer_secret_requests");
    assert_eq!((sent.len(), &sent[1]["passphrase"]), (2, &Value::Null));
}

#[test]
fn a_tasks_machine_waits_apart_from_this_one() {
    let task = json!({
        "sessionId": "far", "title": "Deploy", "machine": "vps", "machineId": "vps",
        "requestId": "r1", "keeps": true, "savedThere": true, "locked": true,
    });
    let there = json!({ "savedNames": ["GITHUB_TOKEN"], "closest": "GITHUB_TOKEN", "task": task });
    let mut s = stage(vec![ask(there)], |_| {}, no(WAIT));
    s.key(Key::Text("nope".into()));
    s.key(Key::Enter);
    let app = &s.rt.state;
    assert_eq!(ui_vault::vault_wait(app, LOCAL), 0);
    assert!(ui_vault::vault_wait(app, "local/vps") > 0);
    assert!(!s.there("secret/q/forgot"), "that vault is not this card's to reset");
}

#[test]
fn a_first_passphrase_goes_with_the_value_it_guards() {
    let mut s = stage(
        vec![ask(json!({}))],
        |app| vault(app, LOCAL, VaultState::NoPassphrase),
        yes,
    );
    s.type_in("secret/q/value", "v");
    s.type_in("secret/q/new/text", "correct horse");
    s.type_in("secret/q/repeat/text", "correct hors");
    s.press("secret/q/share");
    assert!(s.sent("answer_secret_requests").is_empty());
    s.type_in("secret/q/repeat/text", "e");
    s.key(Key::Enter);
    assert_eq!(s.answer()["passphrase"], "correct horse");
}

#[test]
fn a_card_beside_another_chat_takes_no_caret() {
    let mut s = stage(vec![ask(json!({}))], |app| app.nav.session = Some("site".into()), yes);
    assert_eq!(s.focused(), "");
}

#[test]
fn a_card_up_beside_another_chat_takes_the_caret_once_its_own_is_read() {
    let beside = |app: &mut App| app.nav.session = Some("site".into());
    let read = |app: &mut App| app.nav.session = Some(CHAT.into());
    let code = sign_in(json!({ "paste": true }));
    for (asks, at) in [
        (vec![ask(json!({}))], "secret/q/value"),
        (vec![code], "secret/q/value"),
        (group(), "secret/one/field"),
        // A button takes it only as it comes up.
        (vec![saved()], ""),
    ] {
        let mut s = stage(asks, beside, yes);
        assert_eq!(s.focused(), "");
        s.go(read);
        assert_eq!(s.focused(), at);
        s.press("composer");
        s.rt.invalidate();
        s.settle();
        assert_eq!(s.focused(), "composer", "once each time");
    }
}

#[test]
fn only_its_own_cards_are_drawn() {
    let app = App::with_parts(&[&crate::Secrets]);
    let drawn = |payload| {
        app.draw(Place::Ask(
            &serde_json::from_value(event_json(CHAT, "e", 1, payload)).unwrap(),
        ))
    };
    assert!(drawn(ask(json!({}))).is_some());
    let other = json!({ "type": "questions_asked", "requestId": "q", "toolUseId": "t", "questions": [] });
    assert!(drawn(other).is_none(), "another part answers for it");
}

#[test]
fn an_answered_card_goes_with_all_it_held() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    let closed = event_json(
        CHAT,
        "done",
        70,
        json!({ "type": "secret_answered", "requestId": "q", "name": "GITHUB_TOKEN", "outcome": "withdrawn" }),
    );
    s.rt.update(move |app, _| {
        app.store.event("agent_event", &closed);
    });
    s.settle();
    assert!(!s.there("secret/q/value"));
    assert!(s.state().singles.is_empty());
}

#[test]
fn a_group_goes_out_as_one_answer() {
    let mut s = stage(group(), |_| {}, yes);
    assert_eq!(s.focused(), "secret/one/field");
    s.key(Key::Text("1".into()));
    // As in the web form, whose Share is still disabled.
    s.key(Key::Enter);
    assert!(s.sent("answer_secret_requests").is_empty());
    assert_eq!(s.focused(), "secret/one/field");
    s.press("secret/one/row/keep");
    s.press("secret/two/row/decline");
    s.press("secret/three/row/auto");
    s.press("secret/one/share");
    assert_eq!(
        s.answer()["answers"],
        json!([
            { "requestId": "one", "value": "1", "keep": true, "always": false, "keepOnTask": false },
            { "requestId": "two" },
            { "requestId": "three", "useSaved": true, "always": true, "from": "THREE" },
        ])
    );
}

#[test]
fn a_declined_row_can_be_taken_back_and_comes_back_empty() {
    let mut s = stage(group(), |_| {}, yes);
    s.type_in("secret/two/field", "2");
    s.press("secret/two/row/decline");
    assert!(!s.there("secret/two/field"));
    s.press("secret/two/row/undo");
    assert!(s.there("secret/two/field"));
    let g = s.state().group("one");
    assert!(g.fields["two"].value.text.is_empty() && !g.fields["two"].filled);
}

#[test]
fn the_cards_cross_declines_every_row() {
    let mut s = stage(group(), |_| {}, yes);
    s.press("secret/one/decline");
    assert_eq!(
        s.answer()["answers"],
        json!([{ "requestId": "one" }, { "requestId": "two" }, { "requestId": "three" }])
    );
}

#[test]
fn a_groups_saved_row_picks_another_in_a_dialog() {
    let mut s = stage(group(), |_| {}, yes);
    s.press("secret/three/row/saved");
    assert_eq!(s.focused(), "secret/one/picker/0");
    s.key(Key::Down);
    s.key(Key::Enter);
    s.press("secret/one/row/decline");
    s.press("secret/two/row/decline");
    s.press("secret/one/share");
    assert_eq!(s.answer()["answers"][2]["from"], "OLD_THREE");
}

#[test]
fn a_groups_row_saved_elsewhere_is_sealed_with_the_rest() {
    let mut s = stage(group(), vps, kept("ONE"));
    assert_eq!(s.focused(), "", "the first paste field is behind Use from");
    s.type_in("secret/two/field", "2");
    s.press("secret/one/share");
    let answers = s.answer()["answers"].clone();
    assert_eq!(
        answers[0],
        json!({ "requestId": "one", "sealed": { "sealed": "s" }, "machine": "vps" })
    );
    assert_eq!(answers[1]["value"], "2");
}

#[test]
fn an_answered_field_leaves_and_the_rest_stay() {
    let mut s = stage(group(), |_| {}, yes);
    s.type_in("secret/two/field", "2");
    let closed = event_json(
        CHAT,
        "done",
        70,
        json!({ "type": "secret_answered", "requestId": "three", "name": "THREE", "outcome": "used" }),
    );
    s.rt.update(move |app, _| {
        app.store.event("agent_event", &closed);
    });
    s.settle();
    assert!(!s.there("secret/three/row"));
    assert_eq!(s.state().group("one").fields["two"].value.text, "2");
}

fn sign_in(more: Value) -> Value {
    let mut shown = json!({ "service": "Claude" });
    shown.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ask(json!({ "url": "https://claude.ai/x", "signIn": shown }))
}

#[test]
fn done_says_so_and_a_pasted_code_is_sent() {
    let mut s = stage(vec![sign_in(json!({ "code": "2F14" }))], |_| {}, yes);
    s.press("secret/q/done");
    assert_eq!(s.answer()["answers"], json!([{ "requestId": "q", "done": true }]));

    let mut s = stage(vec![sign_in(json!({ "paste": true }))], |_| {}, yes);
    assert_eq!(s.focused(), "secret/q/value");
    s.key(Key::Enter);
    s.key(Key::Text(" abc ".into()));
    s.key(Key::Enter);
    assert_eq!(s.answer()["answers"], json!([{ "requestId": "q", "value": "abc" }]));

    let mut s = stage(vec![sign_in(json!({}))], |_| {}, yes);
    s.press("secret/q/decline");
    assert_eq!(s.answer()["answers"], json!([{ "requestId": "q" }]));
}

const OPEN: &str = "secret/q/open";
const LINK: &str = "https://claude.ai/x";

fn device() -> Stage {
    stage(vec![sign_in(json!({ "code": "2F14" }))], |_| {}, yes)
}

#[test]
fn open_copies_the_code_says_so_then_opens_the_link() {
    let mut s = device();
    let (said, copy, at) = s.open_and_copy();
    assert_eq!((said.as_str(), copy.as_str()), ("Open claude.ai", "Copy"));
    s.press(OPEN);
    assert_eq!(s.open_and_copy().0, "Open claude.ai", "not before it is copied");
    assert_eq!(s.copies(true), "2F14");
    assert_eq!(s.open_and_copy(), ("Code copied".into(), copy.clone(), at));
    assert!(s.state().sign_in("q").copied.is_some(), "Copy is checked with it");
    s.wait(READ - Duration::from_millis(1));
    assert!(s.rt.take_url_requests().is_empty());
    s.wait(Duration::from_millis(1));
    assert_eq!(s.rt.take_url_requests(), [LINK]);
    assert_eq!(s.open_and_copy().0, "Code copied");
    s.wait(COPIED - READ);
    assert_eq!(s.open_and_copy(), (said, copy, at));
    assert!(s.state().sign_in("q").copied.is_none());
    assert!(s.rt.take_url_requests().is_empty());

    s.press(OPEN);
    s.copies(true);
    s.wait(READ);
    assert_eq!(s.rt.take_url_requests(), [LINK], "it opens again");
}

#[test]
fn a_second_press_on_open_while_it_waits_does_nothing() {
    let mut s = device();
    s.press(OPEN);
    s.press(OPEN);
    s.copies(true);
    s.press(OPEN);
    assert!(s.rt.take_copy_request().is_none());
    s.wait(READ);
    s.wait(READ);
    assert_eq!(s.rt.take_url_requests(), [LINK]);
}

#[test]
fn a_copy_that_fails_opens_the_link_at_once_and_says_nothing() {
    let mut s = device();
    s.press(OPEN);
    s.copies(false);
    assert_eq!(s.rt.take_url_requests(), [LINK]);
    assert_eq!(s.open_and_copy().0, "Open claude.ai");
    assert!(s.state().sign_in("q").copied.is_none());
    s.wait(COPIED);
    assert!(s.rt.take_url_requests().is_empty());
}

#[test]
fn open_with_no_code_to_copy_opens_at_once() {
    for more in [json!({}), json!({ "paste": true })] {
        let mut s = stage(vec![sign_in(more)], |_| {}, yes);
        s.press(OPEN);
        assert!(s.rt.take_copy_request().is_none());
        assert_eq!(s.rt.take_url_requests(), [LINK]);
    }
}

#[test]
fn copy_alone_leaves_open_as_it_is() {
    let mut s = device();
    s.press("secret/q/copy");
    assert_eq!(s.copies(true), "2F14");
    assert!(s.state().sign_in("q").copied.is_some());
    assert_eq!(s.open_and_copy().0, "Open claude.ai");
    s.wait(COPIED);
    assert!(s.rt.take_url_requests().is_empty());
}

#[test]
fn the_link_opens_though_its_card_is_gone() {
    let mut s = device();
    s.press(OPEN);
    s.copies(true);
    s.go(|app| app.nav.session = None);
    s.go(|app| app.part_mut::<State>().forget("q"));
    s.wait(READ);
    assert_eq!(s.rt.take_url_requests(), [LINK]);
    s.wait(COPIED);
    assert!(s.state().sign_ins.is_empty());
}

#[test]
fn a_task_elsewhere_is_answered_where_it_runs() {
    let set = |app: &mut App| machine(app, "vps", "vps", CHAT);
    let mut s = stage(vec![ask(json!({}))], set, yes);
    s.type_in("secret/q/value", "v");
    s.press("secret/q/share");
    assert_eq!(s.answer()["sessionId"], CHAT);
    let sent = s.sent.lock().unwrap();
    let to = sent.iter().find(|c| c.cmd == "answer_secret_requests");
    assert_eq!(to.map(|c| c.server.as_str()), Some("vps"));
}

#[test]
fn a_decline_closes_its_card_while_its_machine_is_down() {
    let down = |app: &mut App| {
        machine(app, "vps", "vps", CHAT);
        app.machines.servers.list[0].status = ui_base::dray_core::servers::ServerStatus::Connecting;
    };
    let mut s = stage(vec![ask(json!({}))], down, yes);
    s.press("secret/q/decline");
    assert!(s.sent("answer_secret_requests").is_empty());
    assert!(!s.there("secret/q/decline"));
}

#[test]
fn an_ask_behind_a_locked_vault_unlocks_it_and_goes_with_its_answer() {
    let unlock = json!({ "type": "vault_unlock_requested", "requestId": "u", "names": ["NPM_TOKEN"] });
    let set = |app: &mut App| vault(app, LOCAL, VaultState::Locked);
    let mut s = stage(vec![unlock], set, yes);
    assert_eq!(s.focused(), "vault/u/form/passphrase/text");
    s.key(Key::Text("correct horse".into()));
    s.key(Key::Enter);
    assert_eq!(s.sent("unlock_vault"), [json!({ "passphrase": "correct horse" })]);
    let closed = event_json(
        CHAT,
        "done",
        70,
        json!({ "type": "secret_answered", "requestId": "u", "name": "NPM_TOKEN", "outcome": "unlocked" }),
    );
    s.rt.update(move |app, _| {
        app.store.event("agent_event", &closed);
    });
    s.settle();
    assert!(!s.there("vault/u"));
}

#[test]
fn a_paste_waits_through_another_view_and_takes_the_caret_back() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.view = View::Changes);
    assert_eq!(s.focused(), "");
    s.go(|app| app.nav.view = View::Chat);
    assert_eq!(s.focused(), "secret/q/value");
    assert_eq!(s.state().single("q").value.text, "half a tok");
}

#[test]
fn a_card_scrolled_back_takes_no_caret_and_keeps_its_value() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.panel = Some(PanelTab::Docs));
    s.press("composer");
    s.go(|app| app.nav.panel = None);
    assert_eq!(s.focused(), "composer");
    assert_eq!(s.state().single("q").value.text, "half a tok");
}

#[test]
fn a_value_scrolled_away_goes_with_its_chat() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.panel = Some(PanelTab::Docs));
    // By way of Settings, where no chat is up and this one is still the last.
    s.go(|app| app.nav.page = Page::Settings);
    assert!(!s.state().singles.is_empty());
    s.go(|app| (app.nav.page, app.nav.session) = (Page::Task, Some("site".into())));
    assert!(s.state().singles.is_empty());

    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.panel = Some(PanelTab::Docs));
    s.go(|app| (app.nav.page, app.nav.session) = (Page::NewTask, None));
    assert!(s.state().singles.is_empty(), "New task leaves the chat");
}

/// Stands in for the sign-in page.
struct Gate;

#[derive(Default)]
struct Covered(Option<Cover>);

impl Part for Gate {
    fn id(&self) -> &'static str {
        "gate"
    }
    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<Covered>().and_then(|c| c.0)
    }
}

#[test]
fn a_page_over_the_app_keeps_what_is_typed_and_one_in_its_place_wipes_it() {
    let cover = |s: &mut Stage, cover| s.go(move |app| app.part_mut::<Covered>().0 = cover);
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.panel = Some(PanelTab::Docs));
    cover(&mut s, Some(Cover::Over));
    cover(&mut s, None);
    assert_eq!(s.state().single("q").value.text, "half a tok");
    // Gone on from under the page: the chat was left all the same.
    cover(&mut s, Some(Cover::Over));
    s.go(|app| (app.nav.page, app.nav.session) = (Page::NewTask, None));
    cover(&mut s, None);
    assert!(s.state().singles.is_empty());

    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.nav.panel = Some(PanelTab::Docs));
    cover(&mut s, Some(Cover::Instead));
    assert!(s.state().singles.is_empty());
}

#[test]
fn a_second_ask_makes_the_card_a_group_that_starts_over() {
    let mut asks = group();
    let second = asks.remove(1);
    asks.truncate(1);
    let mut s = stage(asks, |_| {}, yes);
    s.type_in("secret/one/value", "half a tok");
    s.go(move |app| event(app, "later", second));
    assert_eq!(s.focused(), "secret/one/field");
    assert!(s.state().singles.is_empty());
    s.key(Key::Text("1".into()));
    let closed = json!({ "type": "secret_answered", "requestId": "two", "name": "TWO", "outcome": "withdrawn" });
    s.go(move |app| event(app, "done", closed));
    assert_eq!(s.focused(), "secret/one/value");
    assert!(s.state().groups.is_empty() && s.state().single("one").value.text.is_empty());
}

#[test]
fn a_group_asks_every_machine_and_one_refusal_sends_nothing() {
    let answer = |server: &str, cmd: &str| match (server, cmd) {
        ("vps", "list_secrets") => Some(Ok(json!([{ "name": "ONE" }, { "name": "TWO" }]))),
        ("vps", "seal_secret_for") => Some(Err(json!("that machine is locked"))),
        _ => None,
    };
    let mut s = stage(group(), vps, answer);
    s.press("secret/one/share");
    assert_eq!(s.sent("seal_secret_for").len(), 2);
    assert!(s.sent("answer_secret_requests").is_empty());
    let g = s.state().group("one");
    assert_eq!((g.error.as_deref(), g.sending), (Some("vps is locked"), None));
}

#[test]
fn a_stopped_sandbox_wakes_for_a_value_and_not_for_a_decline() {
    let asleep = |app: &mut App| {
        machine(app, "box", "box", CHAT);
        let server = json!({ "id": "box", "name": "box", "kind": "boat", "boat": { "phase": "stopped" } });
        app.cloud.set_servers(vec![serde_json::from_value(server).unwrap()]);
    };
    let mut s = stage(vec![ask(json!({}))], asleep, yes);
    s.type_in("secret/q/value", "v");
    s.press("secret/q/share");
    let order: Vec<String> = s.sent.lock().unwrap().iter().map(|c| c.cmd.clone()).collect();
    let at = |cmd: &str| order.iter().position(|c| c == cmd);
    assert!(at("resume_boat").is_some() && at("resume_boat") < at("answer_secret_requests"));

    let mut s = stage(vec![ask(json!({}))], asleep, yes);
    s.press("secret/q/decline");
    assert!(s.sent("resume_boat").is_empty());
    s.answer();

    let refuse = |_: &str, cmd: &str| (cmd == "resume_boat").then(|| Err(json!("no credit left")));
    let mut s = stage(vec![ask(json!({}))], asleep, refuse);
    s.type_in("secret/q/value", "v");
    s.press("secret/q/share");
    assert_eq!(s.state().single("q").error.as_deref(), Some("no credit left"));
    assert!(s.sent("answer_secret_requests").is_empty());
}

/// An answer that never comes back, so the card stays on its try.
fn sending(s: &mut Stage) {
    s.go(|app| app.part_mut::<State>().single("q").sending = Some(Answer::Saved));
}

#[test]
fn a_passphrase_on_its_way_keeps_its_caret_and_takes_no_typing() {
    // Typed again meanwhile, it would show in whatever took the caret.
    let mut s = stage(vec![saved()], locks, yes);
    s.key(Key::Text("half".into()));
    sending(&mut s);
    assert_eq!(s.focused(), "secret/q/unlock/text");
    s.key(Key::Text("more".into()));
    s.key(Key::Enter);
    let held = s.state().single("q").unlock.expose_secret(|p| p == "half");
    assert!(held, "nothing typed goes in");
    assert!(s.sent("answer_secret_requests").is_empty());
    let mut s = stage(group(), locks, yes);
    s.press("secret/one/unlock/text");
    s.go(|app| app.part_mut::<State>().group("one").sending = Some(Sharing::Share));
    assert_eq!(s.focused(), "secret/one/unlock/text");
}

#[test]
fn a_try_from_the_button_hands_the_caret_back() {
    let set = |app: &mut App| vault(app, LOCAL, VaultState::Locked);
    let mut s = stage(vec![saved()], set, no("wrong passphrase"));
    s.key(Key::Text("nope".into()));
    s.press("composer");
    s.press("secret/q/open");
    assert_eq!(s.answer()["passphrase"], "nope");
    assert_eq!(s.focused(), "secret/q/unlock/text");
    s.key(Key::Text("again".into()));
    assert!(!s.state().single("q").wrong, "typed over at once");
}

#[test]
fn a_press_on_the_card_leaves_the_caret_where_it_is() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "tok");
    let (x, field) = s.rt.find("secret/q/value").unwrap();
    let (_, top) = s.rt.find("secret/q/decline").unwrap();
    // Beside its title, in its words, and in the air above the field.
    for y in [top, (top + field) / 2.0, field - 22.0] {
        s.press_at(x, y);
        assert_eq!(s.focused(), "secret/q/value", "a press at {y}");
    }
    s.press("composer");
    assert_eq!(s.focused(), "composer", "off the card it moves");
}

#[test]
fn a_press_on_another_of_its_fields_still_moves_the_caret() {
    let set = |app: &mut App| vault(app, LOCAL, VaultState::NoPassphrase);
    let mut s = stage(vec![ask(json!({}))], set, yes);
    s.press("secret/q/value");
    s.press("secret/q/new/text");
    assert_eq!(s.focused(), "secret/q/new/text");
    s.press("secret/q/value");
    assert_eq!(s.focused(), "secret/q/value");
}

#[test]
fn a_card_held_a_moment_after_its_answer_keeps_the_caret() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    s.go(|app| app.part_mut::<Held>().0 = app.transcript(CHAT));
    answered(&mut s);
    assert_eq!(s.focused(), "secret/q/value");
    s.key(Key::Text("en".into()));
    s.go(|app| app.part_mut::<Held>().0 = None);
    assert!(!s.there("secret/q/value"));
    let rest = KeyEvent {
        key: Key::Text("!".into()),
        mods: Mods::default(),
    };
    assert!(s.dropped(&rest));
    assert!(s.state().singles.is_empty(), "what it held goes with it");
}

/// The card is answered from another device while its field is typed in.
fn closed(s: &mut Stage) {
    answered(s);
    assert!(!s.there("secret/q/value"), "the card is gone");
}

fn answered(s: &mut Stage) {
    let done = event_json(
        CHAT,
        "done",
        70,
        json!({ "type": "secret_answered", "requestId": "q", "name": "GITHUB_TOKEN", "outcome": "shared" }),
    );
    s.go(move |app| {
        app.store.event("agent_event", &done);
        crate::Secrets.event("agent_event", &done, app, &mut rune::Tx::default());
    });
}

#[test]
fn the_rest_of_a_secret_goes_nowhere_once_its_card_closes() {
    let text = |t: &str| KeyEvent {
        key: Key::Text(t.into()),
        mods: Mods::default(),
    };
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "half a tok");
    closed(&mut s);
    assert!(s.dropped(&text("e")) && s.dropped(&text("n")));
    // A press is the reader moving on.
    s.press("composer");
    assert!(!s.dropped(&text("h")));

    // Pressed in but never typed in, it holds nothing back.
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.press("secret/q/value");
    closed(&mut s);
    assert!(!s.dropped(&text("h")));
}

#[test]
fn a_field_being_sent_keeps_its_keys() {
    let mut s = stage(vec![ask(json!({}))], |_| {}, yes);
    s.type_in("secret/q/value", "a-token");
    s.key(Key::Enter);
    assert!(s.state().single("q").busy(), "sending until the answer comes back");
    assert_eq!(s.focused(), "secret/q/value");
    let paste = KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert!(s.dropped(&paste));
    let palette = KeyEvent {
        key: Key::Command('k'),
        ..paste
    };
    assert!(!s.dropped(&palette), "a shortcut is still one");
}
