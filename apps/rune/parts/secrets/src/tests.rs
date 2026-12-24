//! The cards pressed and typed in, against a wire that keeps what was sent.

use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Runtime, col};
use ui_base::store::fixture::event_json;
use ui_base::{App, Place, Reply, Value, fixture, json, snapshot};

use crate::machines::{LOCAL, Machine};
use crate::state::{Choice, State};

const CHAT: &str = "idle";

type Sent = Arc<Mutex<Vec<(String, Value)>>>;

struct Stage {
    rt: Runtime<App>,
    sent: Sent,
}

/// `payloads` open in the chat being read. `answer` is what the server says
/// to each command; `None` is an ordinary yes.
fn stage(
    payloads: Vec<Value>,
    set: impl FnOnce(&mut App),
    answer: impl Fn(&str, &Value) -> Option<Reply> + Send + Sync + Clone + 'static,
) -> Stage {
    let mut app = App::with_parts(&[&crate::Secrets]);
    fixture::world(&mut app);
    let sent = Sent::default();
    let wired = [
        ("vault_status", json!({ "keeper": "keychain", "state": "open" })),
        ("list_secrets", json!([])),
        ("answer_secret_requests", Value::Null),
        ("secret_delivery_key", json!("a-public-key")),
        ("seal_secret_for", json!({ "sealed": "s" })),
        (
            "reset_vault",
            json!({ "keeper": "passphrase", "state": "no_passphrase" }),
        ),
    ]
    .map(|(cmd, yes)| {
        let (sent, answer) = (sent.clone(), answer.clone());
        let reply = move |args: &Value| {
            sent.lock().unwrap().push((cmd.into(), args.clone()));
            answer(cmd, args).unwrap_or_else(|| Reply::Ok(yes.clone()))
        };
        (cmd.to_string(), Arc::new(reply) as _)
    });
    app.answers_with(wired);
    app.store.open(CHAT);
    app.nav.session = Some(CHAT.into());
    for (i, payload) in payloads.into_iter().enumerate() {
        event(&mut app, &format!("t{i}"), payload);
    }
    set(&mut app);
    app.stage((560.0, 900.0), |app| {
        let events = &app.store.chats[CHAT].events;
        let open = events.iter().filter(|e| match crate::ask::Ask::of(e) {
            Some(ask) => crate::ask::is_open(app, CHAT, &ask.id),
            None => false,
        });
        col()
            .w(560.0)
            .padding(24.0)
            .children(open.filter_map(|e| app.draw(Place::Ask(e))))
    });
    let mut rt = snapshot::headless(app, (560.0, 900.0));
    rt.frame(0.1);
    Stage { rt, sent }
}

fn event(app: &mut App, id: &str, payload: Value) {
    app.store.event("agent_event", &event_json(CHAT, id, 60, payload));
}

impl Stage {
    fn press(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.rt.frame(0.2);
        }
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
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

    fn state(&mut self) -> &mut State {
        self.rt.state.part_mut::<State>()
    }

    /// The arguments of every `cmd` sent, in order.
    fn sent(&self, cmd: &str) -> Vec<Value> {
        let sent = self.sent.lock().unwrap();
        sent.iter().filter(|(c, _)| c == cmd).map(|(_, a)| a.clone()).collect()
    }

    fn answer(&self) -> Value {
        let mut sent = self.sent("answer_secret_requests");
        assert_eq!(sent.len(), 1, "one answer: {sent:?}");
        sent.remove(0)
    }
}

fn yes(_: &str, _: &Value) -> Option<Reply> {
    None
}

/// Refuses every answer with `why`.
fn no(why: &'static str) -> impl Fn(&str, &Value) -> Option<Reply> + Send + Sync + Clone {
    move |cmd, _| (cmd == "answer_secret_requests").then(|| Reply::Err(json!(why)))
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

fn vault(app: &mut App, server: &str, state: &str) {
    let status = serde_json::from_value(json!({ "keeper": "passphrase", "state": state })).unwrap();
    let m = &mut app.part_mut::<State>().machines;
    m.vaults.insert(server.into(), Some(status));
    m.names.entry(server.into()).or_default();
}

/// A second machine, unlocked, holding `names`.
fn vps(app: &mut App, names: &[&str]) {
    vault(app, LOCAL, "open");
    vault(app, "vps", "open");
    let m = &mut app.part_mut::<State>().machines;
    m.others.push(Machine {
        id: "vps".into(),
        name: "vps".into(),
        boat: false,
    });
    m.names
        .insert("vps".into(), names.iter().map(|n| n.to_string()).collect());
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
    assert_eq!(s.focused(), "secret/q/vault/:GITHUB_TOKEN");
    s.key(Key::Down);
    assert_eq!(s.focused(), "secret/q/vault/:NPM_TOKEN");
    s.key(Key::Down);
    assert_eq!(s.focused(), "secret/q/vault/:NPM_TOKEN", "the end is the end");
    s.key(Key::Enter);
    let row = |c: &Choice| matches!(c, Choice::Row(r) if r.name == "NPM_TOKEN");
    assert!(s.state().single("q").chosen.as_ref().is_some_and(row));
    s.press("secret/q/another");
    s.key(Key::Escape);
    assert!(s.rt.state.menu.is_none());
    assert_eq!(s.focused(), "secret/q/another");
}

#[test]
fn a_locked_machines_secret_cannot_be_picked() {
    let set = |app: &mut App| {
        vps(app, &["GITHUB_TOKEN"]);
        vault(app, "vps", "locked");
    };
    let mut s = stage(vec![ask(json!({}))], set, yes);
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
    let mut s = stage(vec![ask(json!({}))], |app| vps(app, &["GITHUB_TOKEN"]), yes);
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
    let mut s = stage(
        vec![ask(json!({}))],
        |app| vps(app, &["GH_TOKEN"]),
        no("the secret did not open"),
    );
    s.press("secret/q/saved");
    s.press("secret/q/vault/vps:GH_TOKEN");
    s.press("secret/q/main");
    assert_eq!(
        s.state().single("q").error.as_deref(),
        Some("vps needs updating to send a secret under another name")
    );
}

#[test]
fn a_wrong_passphrase_reddens_and_offers_a_reset() {
    let set = |app: &mut App| vault(app, LOCAL, "locked");
    let mut s = stage(vec![saved()], set, no("wrong passphrase"));
    assert_eq!(s.focused(), "secret/q/unlock");
    s.key(Key::Enter);
    assert!(s.sent("answer_secret_requests").is_empty());
    s.key(Key::Text("nope".into()));
    s.key(Key::Enter);
    assert_eq!(s.answer()["passphrase"], "nope");
    assert_eq!(s.state().single("q").error, None);
    assert!(s.state().single("q").wrong && s.there("secret/q/forgot"));
    s.type_in("secret/q/unlock", "x");
    assert!(!s.state().single("q").wrong, "typing takes the red away");

    s.state().single("q").wrong = true;
    s.rt.invalidate();
    s.settle();
    s.press("secret/q/forgot");
    s.press("secret/q/reset");
    assert_eq!(s.sent("reset_vault").len(), 1);
    // Nothing saved is left: a paste, and a first passphrase.
    assert_eq!(s.focused(), "secret/q/value");
    assert!(s.there("secret/q/new") && !s.there("secret/q/saved") && !s.there("secret/q/back"));
}

#[test]
fn a_first_passphrase_goes_with_the_value_it_guards() {
    let mut s = stage(vec![ask(json!({}))], |app| vault(app, LOCAL, "no_passphrase"), yes);
    s.type_in("secret/q/value", "v");
    s.type_in("secret/q/new", "correct horse");
    s.type_in("secret/q/repeat", "correct hors");
    s.press("secret/q/share");
    assert!(s.sent("answer_secret_requests").is_empty());
    s.type_in("secret/q/repeat", "e");
    s.key(Key::Enter);
    assert_eq!(s.answer()["passphrase"], "correct horse");
}

#[test]
fn a_card_beside_another_chat_takes_no_caret() {
    let mut s = stage(vec![ask(json!({}))], |app| app.nav.session = Some("site".into()), yes);
    assert_eq!(s.focused(), "");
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
    let mut s = stage(group(), |app| vps(app, &["ONE"]), yes);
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
