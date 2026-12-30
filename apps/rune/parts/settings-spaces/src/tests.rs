//! The three tabs driven as a reader drives them: by pointer and by key.

use rune::{El, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode as Code, Runtime, col};
use ui_base::store::fixture::project;
use ui_base::{App, Place, Shortcut, chord, json, keycaps, label, snapshot};

use crate::{SettingsSpaces, ops, state};

const ACCEL: Mods = Mods {
    ctrl: !cfg!(target_os = "macos"),
    ..Mods::CMD
};

#[derive(Default)]
struct Tab(&'static str);

fn view(app: &App) -> El {
    let tab = app.part::<Tab>().unwrap().0;
    col()
        .w(576.0)
        .children((!tab.is_empty()).then(|| app.draw(Place::SettingsTab(tab))).flatten())
}

fn open(tab: &'static str) -> Runtime<App> {
    let mut app = App::with_parts(&[&SettingsSpaces]);
    app.prefs.set("ade.spaces", json!(["Work", "Personal", "Side"]));
    app.store
        .land_projects(json!(["/a/one", "/a/two", "/a/three"].map(project)));
    app.answers(&[("retag_space", json!(app.store.projects))]);
    app.part_mut::<Tab>().0 = tab;
    app.nav.settings = Some(tab);
    let size = (576.0, 2400.0);
    app.stage(size, view);
    let mut rt = snapshot::runtime(app, size);
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<App>) {
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
}

fn middle(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let found = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key));
    let [x, y, w, h] = found.unwrap_or_else(|| panic!("no {key}")).rect;
    (x + w / 2.0, y + h / 2.0)
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref() == Some(text))
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = middle(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rest(rt);
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rest(rt);
}

fn hold(rt: &mut Runtime<App>, key: Code, pressed: bool, mods: Mods) {
    rt.physical_input(PhysicalInput::Key {
        key,
        mods,
        pressed,
        repeat: false,
        text: None,
        consumed_mods: Mods::NONE,
    });
    rest(rt);
}

fn write(rt: &mut Runtime<App>, words: &str) {
    for c in words.chars() {
        press(rt, Key::Text(c.into()), Mods::NONE);
    }
}

fn spaces(rt: &Runtime<App>) -> Vec<String> {
    ops::spaces(&rt.state)
}

fn recording(rt: &Runtime<App>) -> bool {
    state(&rt.state).shortcuts.row().is_some()
}

const THEME: &str = "shortcut/theme.next";

#[test]
fn a_chord_pressed_on_a_recording_row_is_the_binding() {
    let mut rt = open("shortcuts");
    tap(&mut rt, THEME);
    assert!(recording(&rt));
    press(&mut rt, Key::Command('n'), ACCEL);
    assert!(says(&rt, &format!("Already used by {}.", label(Shortcut::SessionNew))));
    assert!(recording(&rt), "still listening");
    press(&mut rt, Key::Command('y'), ACCEL);
    assert!(!recording(&rt));
    assert_eq!(keycaps(&rt.state, Shortcut::ThemeNext).last().unwrap(), "Y");
}

#[test]
fn a_recording_row_hears_the_keys_that_would_press_or_leave_it() {
    let mut rt = open("shortcuts");
    let was = chord(&rt.state, Shortcut::ThemeNext);
    tap(&mut rt, THEME);
    for key in [Key::Enter, Key::Text(" ".into()), Key::Tab, Key::Down] {
        press(&mut rt, key.clone(), Mods::NONE);
        assert!(recording(&rt), "{key:?} was taken from it");
    }
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(!recording(&rt));
    assert_eq!(chord(&rt.state, Shortcut::ThemeNext), was);
    // Focus stays on the row, so Return starts it again.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(recording(&rt));
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(chord(&rt.state, Shortcut::ThemeNext), None);
}

#[test]
fn another_row_or_a_click_away_ends_a_recording() {
    let mut rt = open("shortcuts");
    tap(&mut rt, THEME);
    tap(&mut rt, "shortcut/zoom.in");
    assert_eq!(state(&rt.state).shortcuts.row(), Some("zoom.in"));
    tap(&mut rt, "shortcuts/search/text");
    assert!(!recording(&rt));
}

#[test]
fn a_digit_row_is_set_by_the_modifiers_held() {
    let mut rt = open("shortcuts");
    tap(&mut rt, "shortcut/session.jump");
    let held = Mods {
        shift: true,
        ..Mods::ALT
    };
    hold(&mut rt, Code::AltLeft, true, Mods::ALT);
    hold(&mut rt, Code::ShiftLeft, true, held);
    hold(&mut rt, Code::ShiftLeft, false, Mods::ALT);
    hold(&mut rt, Code::AltLeft, false, Mods::NONE);
    assert!(!recording(&rt));
    assert_eq!(
        rt.state.prefs.get("ade.digitChords"),
        Some(json!({ "session.jump": { "meta": false, "ctrl": false, "alt": true, "shift": true } })).as_ref()
    );
}

#[test]
fn leaving_the_window_with_modifiers_down_binds_nothing() {
    let mut rt = open("shortcuts");
    tap(&mut rt, "shortcut/session.jump");
    let held = Mods {
        shift: true,
        ..Mods::ALT
    };
    hold(&mut rt, Code::AltLeft, true, Mods::ALT);
    hold(&mut rt, Code::ShiftLeft, true, held);
    // As every platform reports it: the modifiers first, then the focus.
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.window_focus(false);
    rest(&mut rt);
    assert!(!recording(&rt));
    assert_eq!(rt.state.prefs.get("ade.digitChords"), None);
}

#[test]
fn a_recording_row_keeps_the_apps_own_chords_from_the_app() {
    let mut rt = open("shortcuts");
    let before = rt.state.look().palette;
    let theme = |rt: &mut Runtime<App>| {
        let mods = Mods { alt: true, ..ACCEL };
        press(rt, Key::Command('t'), mods);
    };
    tap(&mut rt, "shortcut/zoom.in");
    theme(&mut rt);
    assert!(rt.state.look().palette == before);
    assert!(says(&rt, &format!("Already used by {}.", label(Shortcut::ThemeNext))));
    press(&mut rt, Key::Escape, Mods::NONE);
    theme(&mut rt);
    assert!(rt.state.look().palette != before);
}

#[test]
fn a_letter_on_a_digit_row_is_told_what_to_hold_and_keeps_to_that_row() {
    let mut rt = open("shortcuts");
    let hint = if cfg!(target_os = "macos") {
        "Hold ⌘, ⌃ or ⌥."
    } else {
        "Hold Ctrl or Alt."
    };
    tap(&mut rt, "shortcut/session.jump");
    let a = KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods::NONE,
    };
    rt.key(a.clone());
    rt.key_up(a);
    rest(&mut rt);
    assert!(says(&rt, hint));
    assert!(recording(&rt), "still listening");
    tap(&mut rt, "shortcut/pane.focus");
    assert!(says(&rt, hint), "another row's click leaves it");
    tap(&mut rt, "shortcut/session.jump");
    assert!(!says(&rt, hint));
}

#[test]
fn escape_empties_the_search_before_it_leaves_the_page() {
    let mut rt = open("shortcuts");
    tap(&mut rt, "shortcuts/search/text");
    write(&mut rt, "zzz");
    assert!(says(&rt, "No shortcut matches."));
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(shows(&rt, THEME));
}

#[test]
fn a_space_is_made_renamed_and_removed() {
    let mut rt = open("spaces");
    tap(&mut rt, "spaces/add");
    write(&mut rt, "Home");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(spaces(&rt), ["Work", "Personal", "Side", "Home"]);

    tap(&mut rt, "space/Home/rename");
    write(&mut rt, "ly");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(spaces(&rt).last().unwrap(), "Home");
    tap(&mut rt, "space/Home/rename");
    write(&mut rt, "ly");
    tap(&mut rt, "spaces/commit");
    assert_eq!(spaces(&rt).last().unwrap(), "Homely");

    tap(&mut rt, "space/Homely/remove");
    tap(&mut rt, "space/Homely/keep");
    assert_eq!(spaces(&rt).len(), 4);
    tap(&mut rt, "space/Homely/remove");
    tap(&mut rt, "space/Homely/confirm");
    assert_eq!(spaces(&rt), ["Work", "Personal", "Side"]);
}

#[test]
fn asking_for_a_new_space_again_keeps_what_is_typed() {
    let mut rt = open("spaces");
    rt.update(|app, tx| crate::spaces::start_naming(app, String::new(), tx));
    rest(&mut rt);
    write(&mut rt, "Ho");
    rt.update(|app, tx| crate::spaces::start_naming(app, String::new(), tx));
    rest(&mut rt);
    write(&mut rt, "me");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(spaces(&rt).last().unwrap(), "Home");
}

#[test]
fn a_row_dragged_past_two_others_lands_after_them() {
    let mut rt = open("spaces");
    let (x, y) = middle(&rt, "Work");
    let to = middle(&rt, "Side").1;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x, y + (to - y) * step as f32 / 10.0);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(spaces(&rt), ["Work", "Personal", "Side"], "not before it is let go");
    rt.pointer_up(x, to);
    rest(&mut rt);
    assert_eq!(spaces(&rt), ["Personal", "Side", "Work"]);
}

#[test]
fn a_drag_starts_on_no_button_and_escape_drops_it() {
    let mut rt = open("spaces");
    let to = middle(&rt, "Side").1;
    for (key, escape) in [("space/Work/rename", false), ("Work", true)] {
        let (x, y) = middle(&rt, key);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x, to);
        rt.frame(1.0 / 60.0);
        if escape {
            press(&mut rt, Key::Escape, Mods::NONE);
        }
        rt.pointer_up(x, to);
        rest(&mut rt);
        assert_eq!(spaces(&rt), ["Work", "Personal", "Side"], "from {key}");
    }
}

#[test]
fn arrows_on_a_grip_move_its_row_and_focus_goes_with_it() {
    let mut rt = open("spaces");
    rt.update(|_, tx| tx.focus("grip", true));
    rest(&mut rt);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(spaces(&rt), ["Personal", "Side", "Work"]);
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(spaces(&rt), ["Personal", "Work", "Side"]);
}

#[test]
fn a_new_space_asked_for_elsewhere_opens_the_field() {
    let mut rt = open("");
    rt.update(|app, _| {
        app.nav.settings = Some("spaces/new");
        app.part_mut::<Tab>().0 = "spaces";
    });
    rest(&mut rt);
    rest(&mut rt);
    write(&mut rt, "Home");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(spaces(&rt).last().unwrap(), "Home");
}

#[test]
fn bots_are_listed_over_projects_and_filed_from_the_same_menu() {
    let mut rt = open("spaces");
    assert!(!says(&rt, "Bots"));
    let bot = |id: &str, takes: bool| {
        json!({
            "id": id, "name": id, "path": format!("/bots/{id}"), "created": "2026-01-01T00:00:00Z",
            "takesSpace": takes,
        })
    };
    rt.state.store.land_bots(json!([bot("ops", true), bot("old", false)]));
    rt.state.answers(&[("set_bot_space", json!(null))]);
    rt.invalidate();
    rest(&mut rt);
    assert!(says(&rt, "Bots") && says(&rt, "ops") && says(&rt, "old"));
    assert!(shows(&rt, "spaces/bot/ops") && !shows(&rt, "spaces/bot/old"));

    assert!(middle(&rt, "spaces/bot/old/row").1 < middle(&rt, "project//a/one/space").1);

    let ops = rt.state.store.bots.iter().find(|b| b.id == "ops").unwrap().clone();
    rt.state.chats(|store| store.set_bot_space(&ops, Some("Personal")));
    rt.invalidate();
    rest(&mut rt);
    let filed = rt.state.store.bots.iter().find(|b| b.id == "ops").unwrap();
    assert_eq!(filed.space.as_deref(), Some("Personal"));
    assert!(says(&rt, "Personal"));
}
