//! Cards on a screen, answered with keys and clicks as a reader does.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rune::{Key, KeyEvent, Mods, Runtime, Tx, col};
use ui_base::dray_core::events::AgentEvent;
use ui_base::servers::{LOCAL, fixture::server_json as server};
use ui_base::store::fixture::event_json;
use ui_base::{App, Page, Part, Place, Value, View, fixture, json, kit, offscreen};

use crate::Cards;

/// Whether a dialog is over the chat.
#[derive(Default)]
struct Over(bool);

type Sent = Arc<Mutex<Vec<(String, Value)>>>;

/// The chat "asking" with these cards up, and what they sent.
struct Desk {
    window: Runtime<App>,
    sent: Sent,
}

fn permission(request: &str) -> Value {
    json!({
        "type": "permission_requested", "requestId": request, "toolUseId": "t", "toolName": "Bash",
        "description": "Delete it", "input": { "command": "rm -r out" },
        "options": [
            { "id": "deny", "label": "Deny", "kind": "deny", "behavior": "deny" },
            { "id": "rule", "label": "Always", "kind": "always_rule", "behavior": "allow" },
            { "id": "once", "label": "Allow once", "kind": "once", "behavior": "allow" },
        ],
    })
}

fn question(words: &str, options: &[&str], many: bool) -> Value {
    let options: Vec<_> = options
        .iter()
        .map(|l| json!({ "label": l, "description": null, "preview": null }))
        .collect();
    json!({ "question": words, "header": null, "multiSelect": many, "freeText": true, "options": options })
}

fn questions(request: &str, all: &[Value]) -> Value {
    json!({ "type": "questions_asked", "requestId": request, "toolUseId": "t", "questions": all })
}

fn two() -> Value {
    questions(
        "q",
        &[
            question("Which?", &["pnpm", "npm", "bun"], false),
            question("Checks?", &["Types", "Tests", "Lint"], true),
        ],
    )
}

impl Desk {
    fn new(cards: &[(&str, Value)]) -> Desk {
        Desk::staged(cards, |_| {})
    }

    /// `change` has the last word on the app before its first frame.
    fn staged(cards: &[(&str, Value)], change: impl FnOnce(&mut App)) -> Desk {
        let mut app = App::bare();
        app.use_parts(&[&Cards]);
        fixture::world(&mut app);
        app.store.asks.clear();
        let sent = Sent::default();
        let all = sent.clone();
        let lost = AtomicBool::new(true);
        app.answer_with(
            &["respond_permission", "answer_questions", "mark_session_read"],
            move |cmd, args| {
                if args["requestId"] == "lost" && lost.swap(false, Ordering::Relaxed) {
                    return Err("lost the connection to This Mac".into());
                }
                if cmd != "mark_session_read" {
                    all.lock().expect("one thread").push((cmd.into(), args.clone()));
                }
                Ok(Value::Null)
            },
        );
        app.nav.page = Page::Task;
        app.open("asking");
        change(&mut app);
        app.part_mut::<Over>();
        app.stage((768.0, 760.0), |app| {
            let open = app.nav.session.as_deref();
            // "site" is the other pane of the grid, and "child" a subtask of "asking".
            let card = |a: &AgentEvent| match a.session_id.as_str() {
                "child" => app.draw(Place::AskBeside(a)),
                id if id == "site" || Some(id) == open => app.draw(Place::Ask(a)),
                _ => None,
            };
            let cards = app.store.asks.iter().filter_map(card);
            if app.part::<Over>().is_some_and(|o| o.0) {
                let shut = |app: &mut App, _: &mut Tx| app.part_mut::<Over>().0 = false;
                app.float(|layer| kit::Dialog::new("over", "Over").build(app.look(), layer, shut));
            }
            col().padding(24.0).gap(24.0).children(cards)
        });
        for (i, (session, card)) in cards.iter().enumerate() {
            let event = event_json(session, &format!("a{i}"), 20 + i as u64, card.clone());
            app.store.event("agent_event", &event);
        }
        let mut desk = Desk {
            window: offscreen(app),
            sent,
        };
        desk.wait();
        desk
    }

    fn wait(&mut self) {
        for _ in 0..10 {
            self.window.frame(1.0 / 60.0);
        }
    }

    fn press(&mut self, key: Key) -> &mut Self {
        self.press_with(key, Mods::default())
    }

    fn press_with(&mut self, key: Key, mods: Mods) -> &mut Self {
        self.window.key(KeyEvent { key, mods });
        self.wait();
        self
    }

    fn write(&mut self, words: &str) -> &mut Self {
        for c in words.chars() {
            self.press(Key::Text(c.to_string()));
        }
        self
    }

    fn click(&mut self, key: &str) -> &mut Self {
        self.window.click(key);
        self.wait();
        self
    }

    /// The calls made since last asked.
    fn sent(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.sent.lock().expect("one thread"))
    }

    /// The one answer given to questions, by question.
    fn answers(&self) -> Value {
        let sent = self.sent();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, "answer_questions");
        sent[0].1["answers"].clone()
    }

    /// The one option picked, and the card it was for.
    fn picked(&self) -> (String, String) {
        let sent = self.sent();
        assert_eq!(sent.len(), 1, "{sent:?}");
        let word = |key: &str| sent[0].1[key].as_str().unwrap_or_default().to_string();
        (word("requestId"), word("optionId"))
    }

    fn shows(&self, words: &str) -> bool {
        let all = self.window.elements();
        all.iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn focused(&self) -> Option<String> {
        let all = self.window.elements();
        all.iter().find(|e| e.focused).and_then(|e| e.key.clone())
    }

    /// Goes to another chat, or back.
    fn open(&mut self, session: &'static str) -> &mut Self {
        self.window.update(move |app, tx| {
            app.open(session);
            Cards.frame(0.0, app, tx);
        });
        self.wait();
        self
    }

    /// Focuses another pane of the grid, which no chat comes on screen for.
    fn focus(&mut self, session: &'static str) -> &mut Self {
        self.window.update(move |app, tx| {
            let visit = app.nav.visit;
            app.open(session);
            app.nav.visit = visit;
            Cards.frame(0.0, app, tx);
        });
        self.wait();
        self
    }

    /// The server says the card is closed.
    fn decided(&mut self, request: &'static str) -> &mut Self {
        self.window.update(move |app, tx| {
            let card = json!({ "type": "permission_decided", "requestId": request, "optionId": null, "behavior": "deny", "automatic": true });
            app.server_event("agent_event", event_json("asking", "d", 90, card), tx);
        });
        self.wait();
        self
    }
}

fn digit(n: u8) -> Key {
    Key::Text(n.to_string())
}

fn cmd() -> Mods {
    Mods {
        cmd: true,
        ..Mods::default()
    }
}

#[test]
fn return_allows_once_and_only_once() {
    let mut desk = Desk::new(&[("asking", permission("p"))]);
    desk.press(Key::Enter).press(Key::Enter).click("option:deny");
    assert_eq!(desk.picked(), ("p".into(), "once".into()));
}

#[test]
fn a_number_moves_the_pick_in_the_order_drawn() {
    let mut desk = Desk::new(&[("asking", permission("p"))]);
    desk.press(digit(3)).press(digit(7));
    assert!(desk.sent().is_empty());
    desk.press(Key::Enter);
    assert_eq!(desk.picked().1, "deny");
}

#[test]
fn a_click_answers() {
    let mut desk = Desk::new(&[("asking", permission("p"))]);
    desk.click("option:rule");
    assert_eq!(desk.picked().1, "rule");
}

#[test]
fn keys_with_a_modifier_are_not_the_cards() {
    let mut desk = Desk::new(&[("asking", permission("p"))]);
    desk.press_with(Key::Enter, cmd()).press_with(digit(3), cmd());
    assert!(desk.sent().is_empty());
}

#[test]
fn the_chats_own_card_has_the_keys_before_a_childs() {
    let mut desk = Desk::new(&[("child", permission("crew")), ("asking", permission("own"))]);
    desk.press(Key::Enter);
    assert_eq!(desk.picked().0, "own");
    desk.press(Key::Enter);
    assert_eq!(desk.picked().0, "crew");
    desk.press(Key::Enter);
    assert!(desk.sent().is_empty());
}

#[test]
fn a_clicked_card_has_the_keys_until_it_goes() {
    let mut desk = Desk::new(&[("asking", permission("own")), ("child", permission("crew"))]);
    desk.click("ask:crew").press(Key::Enter);
    assert_eq!(desk.picked().0, "crew");
    desk.press(Key::Enter);
    assert_eq!(desk.picked().0, "own");
}

#[test]
fn a_panes_own_card_has_no_keys_until_the_pane_is_focused() {
    let mut desk = Desk::new(&[("site", permission("pane"))]);
    desk.click("ask:pane").press(digit(2)).press(Key::Enter);
    assert!(desk.sent().is_empty());
    assert!(!desk.shows("1"));
    desk.focus("site").press(Key::Enter);
    assert_eq!(desk.picked().0, "pane");
}

#[test]
fn a_panes_question_waits_for_the_focus_to_take_the_caret_and_the_keys() {
    let mut desk = Desk::new(&[("site", two())]);
    desk.press(digit(2)).press(Key::Enter);
    assert_eq!(desk.focused(), None);
    desk.focus("site");
    assert_eq!(desk.focused().as_deref(), Some("q:0:item"));
    // Nothing was picked behind the reader's back.
    desk.press(Key::Enter);
    assert!(desk.shows("Which?"));
    // Once is enough, though the focus goes and comes back.
    desk.click("q:0:text").focus("asking").focus("site");
    assert_eq!(desk.focused().as_deref(), Some("q:0:text"));
}

#[test]
fn a_childs_card_has_the_keys_with_a_panes_beside_it() {
    let mut desk = Desk::new(&[("site", permission("pane")), ("child", permission("crew"))]);
    desk.press(digit(3)).press(Key::Enter);
    assert_eq!(desk.picked(), ("crew".into(), "deny".into()));
}

#[test]
fn a_card_answered_in_a_pane_stays_answered_as_the_focus_moves() {
    let mut desk = Desk::new(&[("site", permission("pane"))]);
    desk.click("option:once");
    assert_eq!(desk.picked().0, "pane");
    desk.focus("site")
        .press(Key::Enter)
        .focus("asking")
        .focus("site")
        .press(Key::Enter);
    assert!(desk.sent().is_empty());
}

#[test]
fn a_question_takes_the_caret_and_is_answered_by_keys_alone() {
    let mut desk = Desk::new(&[("asking", two())]);
    assert_eq!(desk.focused().as_deref(), Some("q:0:item"));
    assert!(desk.shows("Question 1 of 2"));
    // Nothing is chosen yet, so Return has nothing to go on with.
    desk.press(Key::Enter);
    assert!(desk.shows("Which?"));
    // Where one answer is asked for, its number is the answer.
    desk.press(digit(2));
    assert!(desk.shows("Checks?"));
    desk.press(digit(1)).press(digit(3)).press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Which?": "npm", "Checks?": "Types, Lint" }));
}

#[test]
fn a_lone_question_is_sent_by_its_number() {
    let one = questions("q", &[question("Which?", &["pnpm", "npm"], false)]);
    let mut desk = Desk::new(&[("asking", one)]);
    desk.press(digit(2));
    assert_eq!(desk.answers(), json!({ "Which?": "npm" }));
    // It went once: another press finds nothing to answer.
    desk.press(digit(1)).click("q:0:choice-0");
    assert!(desk.sent().is_empty());
}

#[test]
fn the_number_after_the_last_choice_goes_to_the_box() {
    let one = questions("q", &[question("Which?", &["pnpm", "npm"], false)]);
    let mut desk = Desk::new(&[("asking", one)]);
    desk.press(digit(3));
    assert_eq!(desk.focused().as_deref(), Some("q:0:text"));
    desk.write("2 of them").press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Which?": "2 of them" }));
}

#[test]
fn a_question_met_behind_another_view_takes_the_caret_on_the_way_back() {
    let mut desk = Desk::staged(&[("asking", two())], |app| app.nav.view = View::Browser);
    assert_eq!(desk.focused(), None);
    desk.window.update(|app, _| app.nav.view = View::Chat);
    desk.wait();
    assert_eq!(desk.focused().as_deref(), Some("q:0:item"));
}

#[test]
fn arrows_pick_nothing_and_step_between_questions() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.press(Key::Down).press(Key::Down).press(Key::Right);
    assert_eq!(desk.focused().as_deref(), Some("q:0:choice-1"));
    assert!(desk.shows("Which?"), "a press would answer, so none is made");
    desk.press(Key::Up).press(Key::Up);
    assert_eq!(desk.focused().as_deref(), Some("q:0:text"));
    // From the box, Up is the caret's own.
    desk.press(Key::Up);
    assert_eq!(desk.focused().as_deref(), Some("q:0:text"));
    desk.press_with(Key::Enter, cmd());
    assert!(desk.shows("Which?"));
    desk.click("q:0:choice-0");
    assert!(desk.shows("Checks?"));
    desk.press(Key::Right);
    assert!(desk.shows("Checks?"));
    desk.press(Key::Left);
    assert!(desk.shows("Which?"));
    desk.press(Key::Right);
    assert!(desk.shows("Checks?"));
}

#[test]
fn words_of_ones_own_take_a_radios_place_and_join_the_ticks() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.press(digit(1)).press(Key::Left);
    desk.click("q:0:text").write("deno 2").press(Key::Enter);
    desk.press(digit(2)).click("q:1:text").write("Smoke").press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Which?": "deno 2", "Checks?": "Tests, Smoke" }));
}

#[test]
fn shift_return_is_a_new_line_in_the_box() {
    let mut desk = Desk::new(&[("asking", questions("q", &[question("Why?", &[], false)]))]);
    assert_eq!(desk.focused().as_deref(), Some("q:0:text"));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    desk.write("a")
        .press_with(Key::Enter, shift)
        .write("b")
        .press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Why?": "a\nb" }));
}

#[test]
fn a_skipped_question_is_left_out() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.press(digit(1)).press(Key::Left).click("skip").click("skip");
    assert_eq!(desk.answers(), json!({}));
}

#[test]
fn next_stays_on_a_question_with_no_answer() {
    let all = [
        question("Checks?", &["Types", "Tests"], true),
        question("Which?", &["pnpm", "npm"], false),
    ];
    let mut desk = Desk::new(&[("asking", questions("q", &all))]);
    desk.click("next");
    assert!(desk.shows("Checks?") && desk.shows("Question 1 of 2"));
    desk.press(digit(1)).click("next");
    assert!(desk.shows("Which?"));
    desk.click("previous");
    assert!(desk.shows("Checks?"));
}

#[test]
fn a_half_filled_card_outlives_a_visit_to_another_chat() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.press(digit(3)).click("q:1:text").open("done").open("asking");
    assert!(desk.shows("Checks?"));
    assert_eq!(desk.focused().as_deref(), Some("q:1:item"));
    desk.press(digit(1)).press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Which?": "bun", "Checks?": "Types" }));
}

#[test]
fn a_closed_cards_answers_go_with_it() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.press(digit(3))
        .press(Key::Enter)
        .decided("q")
        .open("done")
        .open("asking");
    desk.window.update(|app, _| {
        app.store.event("agent_event", &event_json("asking", "a9", 99, two()));
    });
    desk.wait();
    assert!(desk.shows("Which?"));
}

#[test]
fn a_childs_question_leaves_the_caret_alone() {
    let mut desk = Desk::new(&[("child", two())]);
    assert_eq!(desk.focused(), None);
    // The keys still reach it, with nothing else up.
    desk.press(digit(2));
    assert!(desk.shows("Checks?"));
}

#[test]
fn a_dialog_over_the_chat_has_the_keys() {
    let mut desk = Desk::new(&[("asking", permission("own"))]);
    desk.window.update(|app, _| app.part_mut::<Over>().0 = true);
    desk.wait();
    desk.press(digit(2)).press(Key::Enter);
    assert!(desk.sent().is_empty());
    // It may be its own close button that Return pressed.
    desk.window.update(|app, _| app.part_mut::<Over>().0 = false);
    desk.wait();
    desk.press(Key::Enter);
    assert_eq!(desk.picked(), ("own".into(), "once".into()));
}

#[test]
fn a_held_number_ticks_once() {
    let mut desk = Desk::new(&[(
        "asking",
        questions("q", &[question("Checks?", &["Types", "Tests"], true)]),
    )]);
    desk.press(digit(1));
    let held = KeyEvent {
        key: digit(1),
        mods: Mods::default(),
    };
    desk.window.repeat_key(held);
    desk.wait();
    desk.press(Key::Enter);
    assert_eq!(desk.answers(), json!({ "Checks?": "Types" }));
}

#[test]
fn a_skip_is_asked_again_after_a_visit_elsewhere() {
    let mut desk = Desk::new(&[("asking", two())]);
    desk.click("skip").open("done").open("asking");
    desk.press(digit(1)).press(Key::Enter);
    assert!(desk.sent().is_empty());
}

#[test]
fn an_answer_nobody_heard_closes_its_card_and_goes_once_the_server_is_back() {
    let mut desk = Desk::new(&[("asking", permission("lost"))]);
    desk.press(Key::Enter);
    assert!(desk.sent().is_empty());
    desk.window.update(|app, tx| {
        assert!(app.store.asks.is_empty());
        for status in ["disconnected", "connected"] {
            let here = server(LOCAL, json!({ "status": status }));
            app.heard_from(LOCAL, "local_server_changed", json!(here), tx);
        }
    });
    assert_eq!(desk.picked(), ("lost".into(), "once".into()));
}

/// Its box runs on under the child's card, which the click is on.
#[test]
fn a_card_scrolled_behind_another_is_not_the_one_clicked() {
    let mut own = permission("own");
    own["description"] = "Delete it. ".repeat(900).into();
    let mut desk = Desk::new(&[("asking", own), ("child", permission("crew"))]);
    desk.window.update(|app, _| {
        app.stage((768.0, 760.0), |app| {
            let card = |i: usize| {
                let ask = &app.store.asks[i];
                let place = if i == 0 { Place::Ask(ask) } else { Place::AskBeside(ask) };
                app.draw(place).expect("a card")
            };
            col()
                .size(768.0, 760.0)
                .child(
                    col()
                        .key("page")
                        .w_full()
                        .h(300.0)
                        .scroll(rune::ScrollSpec::default())
                        .child(card(0)),
                )
                .child(card(1))
        });
    });
    desk.wait();
    desk.click("ask:crew").press(Key::Enter);
    assert_eq!(desk.picked().0, "crew");
}
