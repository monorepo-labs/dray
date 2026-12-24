//! The window's own hooks, driven as a window drives them.

use std::sync::Arc;

use rune::{AppSpec, Env, Key, PhysicalInput, PhysicalKeyCode as Code, Runtime, TextEdit, el, key_from_dom};
use ui_wire::Answer;

use super::*;
use crate::{DigitRow, Mods, fixture};

/// What the parts were told, in order.
#[derive(Default)]
struct Log(Vec<String>);

/// How [`Probe`] behaves, set by each test.
#[derive(Default)]
struct Set {
    claims: bool,
    first: bool,
    hold: Option<Hold>,
    rows: Option<Vec<String>>,
    broken: bool,
    /// A dialog that is up.
    dialog: bool,
    field: Option<TextEdit>,
}

struct Probe;

fn log(app: &mut App, said: impl Into<String>) {
    app.part_mut::<Log>().0.push(said.into());
}

impl Part for Probe {
    fn id(&self) -> &'static str {
        "probe"
    }

    fn init(&self, app: &mut App) {
        log(app, "init");
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let set = app.part::<Set>()?;
        assert!(!set.broken, "a broken view");
        let Place::Frame = place else { return None };
        if app.menu("menu").is_some() {
            let entries = vec![ui_kit::Item::new("One").into()];
            app.float(|layer| {
                ui_kit::Menu::new("menu", At::Point(50.0, 50.0), entries).build(
                    app.look(),
                    layer,
                    |app: &mut App, _| app.menu = None,
                )
            });
        }
        if set.dialog {
            app.float(|layer| {
                ui_kit::Dialog::new("dialog", "Sure?").build(app.look(), layer, |app: &mut App, _| {
                    app.part_mut::<Set>().dialog = false
                })
            });
        }
        let field = set.field.as_ref().map(|edit| {
            ui_kit::input(app.look(), "field", edit, "", |field| {
                field.on_edit(|app: &mut App| app.part_mut::<Set>().field.as_mut().expect("drawn"))
            })
        });
        let bad = el()
            .key("bad")
            .size(20.0, 20.0)
            .on_press(|_: &mut App, _: &mut Tx| panic!("a broken handler"));
        let more = el()
            .key("more")
            .size(20.0, 20.0)
            .on_press(|app: &mut App, _: &mut Tx| app.open_menu("menu", At::Point(50.0, 50.0)));
        Some(rune::col().w_full().h_full().children(field).child(bad).child(more))
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let known = Shortcut::ALL.iter().find(|s| pressed(app, **s, key, tx));
        let name = known.map(|s| s.id().to_string()).unwrap_or(Press::of(key, tx).key);
        log(app, format!("key {name}"));
        app.part_mut::<Set>().claims
    }

    fn key_first(&self, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Set>().first
    }

    fn digit(&self, row: DigitRow, slot: usize, app: &mut App, _: &mut Tx) -> bool {
        log(app, format!("{} {slot}", row.id()));
        true
    }

    fn escape(&self, app: &mut App, _: &mut Tx) -> bool {
        log(app, "escape");
        true
    }

    fn hold(&self, app: &App) -> Option<Hold> {
        app.part::<Set>()?.hold
    }

    fn jump_rows(&self, app: &App) -> Option<Vec<String>> {
        app.part::<Set>()?.rows.clone()
    }

    fn focus(&self, focused: bool, app: &mut App, _: &mut Tx) {
        log(app, format!("focus {focused}"));
    }

    fn moved(&self, app: &mut App, _: &mut Tx) {
        let to = app.selected().unwrap_or("none").to_string();
        log(app, format!("moved {to}"));
    }

    fn followed(&self, project: &str, app: &mut App, _: &mut Tx) {
        log(app, format!("followed {project}"));
    }

    fn crashed(&self, _: &rune::PanicReport, app: &mut App) {
        log(app, "crashed");
    }
}

fn start(set: Set) -> Runtime<App> {
    started(set).0
}

fn started(set: Set) -> (Runtime<App>, AppHandle<App>) {
    let init = || {
        let mut app = App::with_parts(&[&Probe]);
        fixture::world(&mut app);
        app
    };
    let spec = AppSpec {
        fonts: &[],
        ..crate::window::spec(init)
    };
    let host = crate::window::host(spec);
    let handle = host.handle();
    let mut rt = host.headless_runtime((800.0, 600.0), Env::default());
    *rt.state.part_mut::<Set>() = set;
    rt.frame(0.0);
    rt.state.part_mut::<Log>().0.clear();
    (rt, handle)
}

fn said(rt: &mut Runtime<App>) -> Vec<String> {
    std::mem::take(&mut rt.state.part_mut::<Log>().0)
}

/// `c` the accelerator, `a` Alt, `s` Shift.
fn held(mods: &str) -> rune::Mods {
    let cmd = mods.contains('c');
    rune::Mods {
        cmd,
        ctrl: cmd && !crate::platform::MAC,
        logo: cmd && crate::platform::MAC,
        alt: mods.contains('a'),
        shift: mods.contains('s'),
    }
}

fn press(rt: &mut Runtime<App>, mods: &str, key: &str, code: Code) {
    let mods = held(mods);
    let key = match key.chars().next() {
        Some(c) if mods.cmd && key.len() == 1 => Key::Command(c),
        _ => key_from_dom(key).expect("a key"),
    };
    rt.key_with(KeyEvent { key, mods }, code, None);
    rt.frame(0.01);
}

fn hold_down(rt: &mut Runtime<App>, mods: &str, secs: f64) {
    rt.physical_input(PhysicalInput::Modifiers(held(mods)));
    rt.frame(0.0);
    rt.frame(secs);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.01);
}

mod keys {
    use super::*;

    fn with_field(set: Set) -> Runtime<App> {
        let mut rt = start(Set {
            field: Some(TextEdit::new("two words")),
            ..set
        });
        click(&mut rt, "field/text");
        said(&mut rt);
        rt
    }

    fn typed(rt: &mut Runtime<App>) -> String {
        rt.state.part_mut::<Set>().field.as_ref().unwrap().text.to_string()
    }

    #[test]
    fn a_shortcut_reaches_the_parts_ahead_of_a_focused_field() {
        let mut rt = with_field(Set {
            claims: true,
            ..Set::default()
        });
        press(&mut rt, "cs", "ArrowUp", Code::ArrowUp);
        press(&mut rt, "c", "b", Code::KeyB);
        assert_eq!(said(&mut rt), ["key session.prev", "key sidebar.toggle"]);
    }

    #[test]
    fn typing_never_reaches_the_parts() {
        let mut rt = with_field(Set::default());
        press(&mut rt, "", "x", Code::KeyX);
        assert!(typed(&mut rt).contains('x'));
        assert!(said(&mut rt).is_empty());
    }

    /// A disabled chord is the field's, and is offered once.
    #[test]
    fn a_shortcut_nobody_claims_is_offered_once_and_left_to_the_field() {
        let mut rt = with_field(Set::default());
        press(&mut rt, "c", "a", Code::KeyA);
        press(&mut rt, "cs", "ArrowUp", Code::ArrowUp);
        assert_eq!(said(&mut rt), ["key session.prev"]);
        // All of it selected, then the selection drawn back to the start.
        let field = rt.state.part_mut::<Set>().field.as_ref().unwrap();
        assert_eq!((field.anchor, field.focus), (0, 0));
    }

    /// ⌘⇧← selects to the line's start in every field.
    #[test]
    fn the_subtab_chords_are_a_fields_own() {
        let mut rt = with_field(Set::default());
        press(&mut rt, "cs", "ArrowLeft", Code::ArrowLeft);
        assert!(!said(&mut rt).contains(&"key subtab.prev".to_string()));
        let mut rt = start(Set::default());
        press(&mut rt, "cs", "ArrowLeft", Code::ArrowLeft);
        assert_eq!(said(&mut rt), ["key subtab.prev"]);
    }

    #[test]
    fn a_menu_takes_a_key_before_the_chord_is_read() {
        let mut rt = start(Set {
            first: true,
            claims: true,
            ..Set::default()
        });
        press(&mut rt, "s", "Tab", Code::Tab);
        assert!(said(&mut rt).is_empty());
        // The digits are read ahead of it.
        press(&mut rt, "c", "1", Code::Digit1);
        assert_eq!(said(&mut rt), ["tab.pick 0"]);
    }

    #[test]
    fn a_rebound_chord_answers_and_the_old_one_does_not() {
        let mut rt = start(Set::default());
        let j = crate::Chord {
            key: "j".into(),
            ..Shortcut::Search.default_chord()
        };
        rt.state.set_chord(Shortcut::Search, j);
        press(&mut rt, "c", "j", Code::KeyJ);
        press(&mut rt, "c", "f", Code::KeyF);
        assert_eq!(said(&mut rt), ["key search", "key f"]);
    }

    #[test]
    fn settings_leave_only_the_apps_own_shortcuts() {
        let mut rt = start(Set::default());
        rt.state.nav.page = Page::Settings;
        rt.frame(0.0);
        let before = rt.state.look().palette;
        press(&mut rt, "c", "b", Code::KeyB);
        press(&mut rt, "ca", "t", Code::KeyT);
        assert_eq!(said(&mut rt), ["key b", "key theme.next"]);
        assert!(rt.state.look().palette != before);
    }

    #[test]
    fn a_gate_over_the_app_leaves_it_no_key() {
        let mut rt = start(Set {
            hold: Some(Hold::All),
            claims: true,
            ..Set::default()
        });
        press(&mut rt, "c", "b", Code::KeyB);
        press(&mut rt, "a", "1", Code::Digit1);
        press(&mut rt, "", "Escape", Code::Escape);
        assert!(said(&mut rt).is_empty());
        assert_eq!(rt.state.selected(), None);
    }

    #[test]
    fn an_escape_nothing_answered_goes_to_the_shell() {
        let mut rt = start(Set::default());
        press(&mut rt, "", "Escape", Code::Escape);
        press(&mut rt, "s", "Escape", Code::Escape);
        assert_eq!(said(&mut rt), ["key Escape", "escape", "key Escape"]);
    }
}

mod escape {
    use super::*;

    #[test]
    fn shuts_a_menu_and_leaves_what_is_under_it() {
        let mut rt = start(Set::default());
        click(&mut rt, "more");
        rt.frame(0.3);
        assert!(rt.find("menu").is_some());
        press(&mut rt, "", "Escape", Code::Escape);
        assert_eq!(rt.state.menu, None);
        assert_eq!(said(&mut rt), Vec::<String>::new());
    }

    #[test]
    fn shuts_a_dialog_and_leaves_what_is_under_it() {
        let mut rt = start(Set {
            dialog: true,
            ..Set::default()
        });
        rt.frame(0.3);
        // A press on its plain text takes the focus off its button.
        rt.pointer_down(380.0, 300.0);
        rt.pointer_up(380.0, 300.0);
        rt.frame(0.1);
        assert!(rt.state.part_mut::<Set>().dialog);
        press(&mut rt, "", "Escape", Code::Escape);
        assert!(!rt.state.part_mut::<Set>().dialog);
        assert_eq!(said(&mut rt), Vec::<String>::new());
    }
}

mod digits {
    use super::*;

    fn rows() -> Option<Vec<String>> {
        Some(["done", "idle", "site"].map(String::from).to_vec())
    }

    fn with_rows() -> Runtime<App> {
        start(Set {
            rows: rows(),
            ..Set::default()
        })
    }

    #[test]
    fn a_digit_under_the_modifier_opens_that_row() {
        let mut rt = with_rows();
        press(&mut rt, "a", "2", Code::Digit2);
        assert_eq!(rt.state.selected(), Some("idle"));
        press(&mut rt, "a", "9", Code::Digit9);
        assert_eq!(rt.state.selected(), Some("idle"));
        assert_eq!(said(&mut rt), ["moved idle"]);
    }

    #[test]
    fn the_numbers_go_up_once_the_modifier_is_held_and_not_before() {
        let mut rt = with_rows();
        hold_down(&mut rt, "a", 0.2);
        assert_eq!(rt.state.jump_digit("done"), None);
        rt.frame(0.15);
        assert_eq!(rt.state.jump_digit("done"), Some('1'));
        assert_eq!(rt.state.jump_digit("site"), Some('3'));
        assert_eq!(rt.state.jump_digit("asking"), None);
        hold_down(&mut rt, "", 0.0);
        assert_eq!(rt.state.jump_digit("done"), None);
    }

    /// A row that moved while the modifier was held opens the task wearing the digit.
    #[test]
    fn a_digit_opens_the_row_that_wears_it() {
        let mut rt = with_rows();
        hold_down(&mut rt, "a", 0.4);
        rt.state.part_mut::<Set>().rows.as_mut().unwrap().reverse();
        press(&mut rt, "a", "1", Code::Digit1);
        assert_eq!(rt.state.selected(), Some("done"));
        assert_eq!(rt.state.jump_digit("done"), None);
    }

    #[test]
    fn another_key_or_modifier_or_leaving_the_window_takes_them_down() {
        let mut rt = with_rows();
        hold_down(&mut rt, "a", 0.4);
        press(&mut rt, "a", "x", Code::KeyX);
        assert_eq!(rt.state.jump_digit("done"), None);

        let mut rt = with_rows();
        hold_down(&mut rt, "a", 0.4);
        hold_down(&mut rt, "ac", 0.4);
        assert_eq!(rt.state.jump_digit("done"), None);
        // Letting go of ⌘ again is no new hold of ⌥.
        hold_down(&mut rt, "a", 0.4);
        assert_eq!(rt.state.jump_digit("done"), None);

        let mut rt = with_rows();
        hold_down(&mut rt, "a", 0.4);
        rt.window_focus(false);
        rt.frame(0.0);
        assert_eq!(rt.state.jump_digit("done"), None);
    }

    #[test]
    fn the_other_rows_go_to_the_parts_and_a_real_shortcut_wins_its_digit() {
        let mut rt = with_rows();
        press(&mut rt, "ca", "3", Code::Digit3);
        press(&mut rt, "c", "1", Code::Digit1);
        press(&mut rt, "c", "0", Code::Digit0);
        assert_eq!(said(&mut rt), ["pane.focus 2", "tab.pick 0", "key zoom.reset"]);
    }

    #[test]
    fn settings_leave_the_digits_alone() {
        let mut rt = with_rows();
        rt.state.nav.page = Page::Settings;
        rt.frame(0.0);
        hold_down(&mut rt, "a", 0.4);
        assert_eq!(rt.state.jump_digit("done"), None);
        press(&mut rt, "a", "2", Code::Digit2);
        assert_eq!(rt.state.selected(), None);
    }

    #[test]
    fn without_a_sidebar_the_digits_follow_the_lists_own_order() {
        let mut rt = start(Set::default());
        press(&mut rt, "a", "1", Code::Digit1);
        assert!(rt.state.selected().is_some());
    }

    #[test]
    fn held_modifiers_read_as_a_browser_names_them() {
        let accel = Mods::of(held("c"));
        assert_eq!((accel.meta, accel.ctrl), (crate::platform::MAC, !crate::platform::MAC));
    }
}

mod crash {
    use super::*;

    #[test]
    fn a_view_that_cannot_be_drawn_leaves_a_way_back() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        rt.state.prefs.set("ade.mode", "light");
        rt.state.part_mut::<Set>().broken = true;
        rt.frame(0.01);
        rt.frame(0.01);
        assert!(said(&mut rt).contains(&"crashed".into()));
        // No shortcut acts on an app that is not there.
        press(&mut rt, "ca", "l", Code::KeyL);
        press(&mut rt, "a", "1", Code::Digit1);
        assert_eq!(said(&mut rt), Vec::<String>::new());
        click(&mut rt, "crash/reload");
        rt.frame(0.01);
        assert!(rt.panic_report().is_none());
        assert_eq!(rt.find("crash/reload"), None);
        // As a page that loaded again: nothing selected, the choices kept.
        assert_eq!(rt.state.selected(), None);
        assert_eq!(rt.state.prefs.str("ade.mode"), Some("light"));
        assert_eq!(said(&mut rt), ["init"]);
    }

    #[test]
    fn one_that_keeps_failing_never_costs_the_window() {
        let (mut rt, handle) = started(Set::default());
        rt.state.handle = Some(handle);
        for _ in 0..4 {
            click(&mut rt, "bad");
            assert_eq!(rt.find("crash/reload"), None);
            rt.frame(0.01);
            assert!(rt.panic_report().is_none());
        }
        assert_eq!(said(&mut rt), ["crashed"; 4]);
    }

    #[test]
    fn an_answer_from_before_a_reload_is_dropped() {
        let mut app = App::with_parts(&[&Probe]);
        let life = app.life;
        app.reload();
        app.of(life, |_| panic!("it asked for this before the reload"));
    }

    #[test]
    fn a_handler_that_fails_is_reported_and_the_window_carries_on() {
        let mut rt = start(Set::default());
        click(&mut rt, "bad");
        rt.frame(0.01);
        assert_eq!(rt.find("crash/reload"), None);
        assert!(rt.find("bad").is_some());
        assert_eq!(said(&mut rt), ["crashed"]);
    }
}

mod going {
    use super::*;

    fn act(rt: &mut Runtime<App>, action: Action) {
        rt.state.act(action, &mut Tx::default());
        rt.frame(0.0);
    }

    /// The world's sessions, with `id` hidden under `parent`.
    fn hide(rt: &mut Runtime<App>, id: &str, more: Value) {
        let mut item = serde_json::to_value(rt.state.store.session("idle").unwrap()).unwrap();
        item["sessionId"] = json!(id);
        item["hidden"] = json!(true);
        item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let answer: Answer = Arc::new(move |args: &Value| {
            if args["sessionId"] == item["sessionId"] {
                Ok(item.clone())
            } else {
                Err(json!("no such session"))
            }
        });
        rt.state.fixture_wire(Wire::fixture(HashMap::from([(
            "session_index_item".to_string(),
            answer,
        )])));
    }

    #[test]
    fn a_notice_opens_its_session_over_whatever_covers_it() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        act(&mut rt, Action::OpenSettings(""));
        act(&mut rt, Action::OpenNotice("site".into()));
        assert_eq!((rt.state.nav.page, rt.state.selected()), (Page::Task, Some("site")));
        let heard = said(&mut rt);
        assert!(heard.contains(&format!("followed {}", fixture::SITE)), "{heard:?}");
    }

    #[test]
    fn a_hidden_one_opens_its_parent() {
        let mut rt = start(Set::default());
        hide(&mut rt, "review", json!({ "parentSessionId": "working" }));
        act(&mut rt, Action::OpenNotice("review".into()));
        assert_eq!(rt.state.selected(), Some("working"));
    }

    #[test]
    fn one_adopted_since_opens_where_it_was_adopted() {
        let mut rt = start(Set::default());
        hide(
            &mut rt,
            "review",
            json!({ "parentSessionId": "gone", "adoptedBy": "done" }),
        );
        act(&mut rt, Action::OpenNotice("review".into()));
        assert_eq!(rt.state.selected(), Some("done"));
    }

    #[test]
    fn one_whose_parent_is_gone_opens_itself() {
        let mut rt = start(Set::default());
        hide(&mut rt, "review", json!({ "parentSessionId": "gone" }));
        act(&mut rt, Action::OpenNotice("review".into()));
        assert_eq!(rt.state.selected(), Some("review"));
    }

    #[test]
    fn one_that_is_gone_moves_nobody() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        rt.state.answers(&[("session_index_item", Value::Null)]);
        act(&mut rt, Action::OpenNotice("deleted".into()));
        assert_eq!(rt.state.selected(), Some("idle"));
    }

    #[test]
    fn one_the_server_cannot_answer_for_opens_anyway() {
        let mut rt = start(Set::default());
        act(&mut rt, Action::OpenNotice("elsewhere".into()));
        assert_eq!(rt.state.selected(), Some("elsewhere"));
    }

    #[test]
    fn a_notice_gives_way_to_any_later_move() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        let land = |app: &mut App, since| app.land_notice(since, "site".into(), false, &mut Tx::default());

        // Away and back again is still a move.
        let since = rt.state.place();
        rt.state.open("done");
        rt.state.open("idle");
        land(&mut rt.state, since);
        assert_eq!(rt.state.selected(), Some("idle"));

        let since = rt.state.place();
        rt.state.prefs.set("ade.projectFilter", fixture::DRAY);
        land(&mut rt.state, since);
        assert_eq!(rt.state.selected(), Some("idle"));

        // Opening a panel or a page is not one.
        let since = rt.state.place();
        rt.state.nav.panel = Some(PanelTab::Changes);
        rt.state.nav.page = Page::Pulls;
        land(&mut rt.state, since);
        assert_eq!(rt.state.selected(), Some("site"));
    }

    #[test]
    fn a_hidden_session_can_be_opened_itself() {
        let mut rt = start(Set::default());
        hide(&mut rt, "review", json!({ "parentSessionId": "working" }));
        rt.state.open_following("review", &mut Tx::default());
        assert_eq!(rt.state.selected(), Some("review"));
        assert!(said(&mut rt).contains(&format!("followed {}", fixture::DRAY)));
    }

    #[test]
    fn settings_close_back_to_what_they_covered() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        act(&mut rt, Action::Go(Page::Pulls));
        act(&mut rt, Action::OpenSettings(""));
        rt.state.close_settings();
        assert_eq!(rt.state.nav.page, Page::Pulls);
    }

    #[test]
    fn the_new_task_page_selects_none() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        rt.frame(0.0);
        act(&mut rt, Action::Go(Page::Issues));
        assert_eq!(rt.state.selected(), Some("idle"));
        act(&mut rt, Action::Go(Page::NewTask));
        assert_eq!(rt.state.nav.session, None);
        assert_eq!(said(&mut rt), ["moved idle", "moved none"]);
    }

    #[test]
    fn the_parts_hear_the_window_come_and_go() {
        let mut rt = start(Set::default());
        rt.window_focus(false);
        rt.frame(0.0);
        rt.window_focus(true);
        rt.frame(0.0);
        assert!(rt.state.focused);
        assert_eq!(said(&mut rt), ["focus false", "focus true"]);
    }
}

mod transcripts {
    use ui_store::fixture::{event_json, session_json};

    use super::*;

    const AT: &str = "2026-01-01T00:00:00Z";

    fn card(id: &str, seq: u64) -> Value {
        event_json(
            "s",
            id,
            seq,
            json!({ "type": "permission_requested", "requestId": id, "toolUseId": "t", "toolName": "Bash", "input": {}, "options": [] }),
        )
    }

    fn secret(id: &str, seq: u64) -> Value {
        event_json(
            "s",
            id,
            seq,
            json!({ "type": "secret_requested", "requestId": id, "name": "TOKEN", "reason": "to push" }),
        )
    }

    /// `s` open on `events`, with its turn running.
    fn open(app: &mut App, events: Value) {
        let mut snapshot = session_json("s", "One", AT, json!({ "status": "in_progress" }));
        app.store.land_sessions(json!([snapshot.clone()]));
        snapshot["events"] = events;
        app.store.land_transcript("s", Ok(snapshot));
    }

    fn asks(app: &App) -> Vec<String> {
        let transcript = app.transcript("s").expect("an open chat");
        transcript.asks.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn open_cards_of_every_kind_are_one_list_in_order() {
        let mut app = App::bare();
        open(&mut app, json!([secret("logged", 2)]));
        for event in [card("before", 1), card("after", 3)] {
            app.store.event("agent_event", &event);
        }
        assert_eq!(asks(&app), ["before", "logged", "after"]);
        let decided = json!({ "type": "permission_decided", "requestId": "before", "toolUseId": "t", "behavior": "allow", "label": "Allow" });
        app.store.event("agent_event", &event_json("s", "d", 4, decided));
        assert_eq!(asks(&app), ["logged", "after"]);
    }

    #[test]
    fn a_reconnect_that_swaps_the_cards_draws_the_new_ones() {
        let mut app = App::bare();
        open(&mut app, json!([]));
        app.store.event("agent_event", &card("old", 1));
        assert_eq!(asks(&app), ["old"]);
        app.store.event(
            "live_state",
            &json!({ "asks": [card("new", 2)], "tasks": [], "queued": [] }),
        );
        assert_eq!(asks(&app), ["new"]);
    }

    #[test]
    fn a_chat_let_go_and_opened_again_is_worked_out_afresh() {
        let mut app = App::bare();
        open(&mut app, json!([secret("a", 1)]));
        assert_eq!(asks(&app), ["a"]);
        app.store.chats.clear();
        open(&mut app, json!([secret("b", 1)]));
        assert_eq!(asks(&app), ["b"]);
    }
}
