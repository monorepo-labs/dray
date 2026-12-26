//! The window's own hooks, driven as a window drives them.

use std::sync::Arc;

use rune::{AppSpec, Env, Key, PhysicalInput, PhysicalKeyCode as Code, Runtime, TextEdit, el, key_from_dom};
use ui_wire::Answer;

use super::*;
use crate::{DigitRow, Mods, Shortcut, fixture, pressed};

/// What the parts were told, in order.
#[derive(Default)]
struct Log(Vec<String>);

/// How [`Probe`] behaves, set by each test.
#[derive(Default)]
struct Set {
    claims: bool,
    first: bool,
    cover: Option<Cover>,
    /// The cover has a dialog of its own up, and the frame's holds the field.
    asks: bool,
    /// A server event breaks it.
    fails: bool,
    rows: Option<Vec<String>>,
    broken: bool,
    /// A dialog that is up.
    dialog: bool,
    /// One over everything is.
    top: bool,
    field: Option<TextEdit>,
}

/// What the window gave it, which a reload carries over.
#[derive(Default)]
struct Kept(u32);

struct Probe;

fn log(app: &mut App, said: impl Into<String>) {
    app.part_mut::<Log>().0.push(said.into());
}

impl Part for Probe {
    fn id(&self) -> &'static str {
        "probe"
    }

    fn init(&self, app: &mut App) {
        assert!(app.prefs.bool("test.dead") != Some(true), "a part that cannot start");
        log(app, "init");
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let set = app.part::<Set>()?;
        assert!(!set.broken, "a broken view");
        if matches!(place, Place::Top) && set.top {
            app.float(|layer| ui_kit::Dialog::new("top", "Quit?").build(app.look(), layer, |_: &mut App, _| {}));
        }
        let Place::Frame = place else {
            let Place::Cover = place else { return None };
            if set.asks {
                app.float(|layer| ui_kit::Dialog::new("asked", "Sure?").build(app.look(), layer, |_: &mut App, _| {}));
            }
            return Some(el().key("covering").w_full().h_full());
        };
        let mut field = set.field.as_ref().map(|edit| {
            ui_kit::input(app.look(), "field", edit, "", |field| {
                field.on_edit(|app: &mut App| app.part_mut::<Set>().field.as_mut().expect("drawn"))
            })
        });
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
                let mut dialog = ui_kit::Dialog::new("dialog", "Sure?");
                if set.asks {
                    dialog = dialog.child(field.take().unwrap_or_else(el));
                }
                dialog.build(app.look(), layer, |app: &mut App, _| {
                    app.part_mut::<Set>().dialog = false
                })
            });
        }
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

    fn key_last(&self, key: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        if key.key == Key::Escape && key.mods == rune::Mods::NONE {
            log(app, "last");
        }
        true
    }

    fn cover(&self, app: &App) -> Option<Cover> {
        app.part::<Set>()?.cover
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

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        match action {
            Action::Follow(project) => log(app, format!("follow {project}")),
            _ => return false,
        }
        true
    }

    fn event(&self, name: &str, _: &Value, app: &mut App, _: &mut Tx) {
        let set = app.part_mut::<Set>();
        assert!(!(set.fails && name == "broken"), "a broken event");
    }

    fn reloaded(&self, before: &mut App, app: &mut App) {
        app.part_mut::<Kept>().0 = std::mem::take(&mut before.part_mut::<Kept>().0);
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

/// As with the caret in a field or the focus on a button, where the window hears
/// the key ahead of the tooltip itself.
#[test]
fn an_escape_is_spent_on_an_open_tooltip_before_any_part_has_it() {
    let mut rt = start(Set {
        claims: true,
        ..Set::default()
    });
    rt.state.tips.hover("back", true, None);
    let escape = |app: &mut App| app.key(&Key::Escape.into(), &mut Tx::default());
    assert!(escape(&mut rt.state) && !rt.state.tips.is_open("back"));
    assert!(said(&mut rt).is_empty());
    assert!(escape(&mut rt.state));
    assert_eq!(said(&mut rt), ["key Escape"]);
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

#[test]
fn a_menu_goes_with_its_page_and_one_opened_on_the_way_stays() {
    let mut rt = start(Set::default());
    let up = |rt: &mut Runtime<App>, f: fn(&mut App, &mut Tx)| {
        rt.update(f);
        rt.frame(0.01);
        rt.state.menu.is_some()
    };
    let open: fn(&mut App, &mut Tx) = |app, _| app.open_menu("menu", At::Point(50.0, 50.0));
    assert!(up(&mut rt, open));
    assert!(!up(&mut rt, |app, tx| app.act(Action::Go(Page::Issues), tx)));
    assert!(up(&mut rt, open));
    assert!(!up(&mut rt, |app, _| app.open("working")), "to a task");
    assert!(up(&mut rt, open));
    assert!(up(&mut rt, |app, _| app.open("working")), "already on it");
    assert!(!up(&mut rt, |app, tx| app.act(Action::OpenSettings("general"), tx)));
    let both: fn(&mut App, &mut Tx) = |app, tx| {
        app.act(Action::Go(Page::NewTask), tx);
        app.open_menu("menu", At::Point(50.0, 50.0));
    };
    assert!(up(&mut rt, both), "opened with the page, it is the page's");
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
        rt.state.nav.settings = Some("about");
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
            cover: Some(Cover::Instead),
            claims: true,
            ..Set::default()
        });
        press(&mut rt, "c", "b", Code::KeyB);
        press(&mut rt, "a", "1", Code::Digit1);
        press(&mut rt, "", "Escape", Code::Escape);
        // The page on top hears them, and nothing names a shortcut to it.
        assert_eq!(said(&mut rt), ["key b", "key 1", "key Escape"]);
        assert_eq!(rt.state.selected(), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn ctrl_q_asks_to_quit_from_anywhere() {
        for cover in [None, Some(Cover::Over), Some(Cover::Instead)] {
            let mut rt = start(Set {
                cover,
                ..Set::default()
            });
            press(&mut rt, "c", "q", Code::KeyQ);
            assert!(rt.quit_consent.take().is_some(), "under {cover:?}");
            press(&mut rt, "cs", "q", Code::KeyQ);
            assert!(rt.quit_consent.is_none());
            assert_eq!(said(&mut rt), ["key q"], "and no part hears it");
            rt.state.quit_asked = true;
            press(&mut rt, "c", "q", Code::KeyQ);
            let drawn = cover.is_none();
            assert_eq!(
                rt.quit_consent.take().is_none(),
                drawn,
                "asked already, under {cover:?}"
            );
            rt.state.crashed = true;
            press(&mut rt, "c", "q", Code::KeyQ);
            assert!(rt.quit_consent.is_some(), "the crash screen has no question");
        }
        let mut rt = start(Set::default());
        // Settings is recording it.
        (rt.state.nav.settings, rt.state.part_mut::<Set>().first) = (Some("shortcuts"), true);
        press(&mut rt, "c", "q", Code::KeyQ);
        assert!(rt.quit_consent.is_none());
        rt.state.nav.settings = None;
        rt.state.clear_chord(Shortcut::Quit);
        press(&mut rt, "c", "q", Code::KeyQ);
        assert!(rt.quit_consent.is_none(), "unbound");
    }

    #[test]
    fn an_escape_nothing_answered_goes_to_the_shell() {
        let mut rt = start(Set::default());
        press(&mut rt, "", "Escape", Code::Escape);
        press(&mut rt, "s", "Escape", Code::Escape);
        assert_eq!(said(&mut rt), ["key Escape", "last", "key Escape"]);
    }

    #[test]
    fn an_escape_in_a_field_is_heard_and_leaves_the_focus_there() {
        let mut rt = start(Set {
            field: Some(TextEdit::new("")),
            ..Set::default()
        });
        rt.click("field");
        press(&mut rt, "", "Escape", Code::Escape);
        assert_eq!(said(&mut rt), ["key Escape", "last"]);
        press(&mut rt, "", "x", Code::KeyX);
        assert_eq!(rt.state.part::<Set>().unwrap().field.as_ref().unwrap().text, "x");
    }
}

/// The menu a field has where the system shows none.
#[cfg(target_os = "linux")]
mod field_menu {
    use super::*;

    /// A field holding "two words", the second picked out, and its menu up.
    fn open(set: Set) -> Runtime<App> {
        let mut edit = TextEdit::new("two words");
        edit.set_selection(4, 9);
        let mut rt = start(Set {
            field: Some(edit),
            ..set
        });
        rt.frame(0.5);
        rt.update(|_, tx| tx.focus("field", false));
        rt.frame(0.1);
        let (x, y) = rt.find("field/text").or_else(|| rt.find("field")).expect("drawn");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.5);
        rt.frame(0.5);
        said(&mut rt);
        rt
    }

    fn up(rt: &Runtime<App>) -> bool {
        rt.state.field_menu.is_some()
    }

    fn text(rt: &mut Runtime<App>) -> String {
        rt.state.part_mut::<Set>().field.as_ref().unwrap().text.to_string()
    }

    fn all_picked(rt: &mut Runtime<App>) -> bool {
        rt.state.part_mut::<Set>().field.as_ref().unwrap().range() == (0, 9)
    }

    #[test]
    fn a_pressed_row_acts_on_the_field_which_keeps_the_keyboard() {
        let mut rt = open(Set::default());
        assert!(up(&rt));
        click(&mut rt, "field-menu/1");
        let copied = rt.take_copy_request().expect("a copy");
        assert!(!up(&rt) && "two words".contains(copied.content().text()));
        press(&mut rt, "c", "a", Code::KeyA);
        assert!(all_picked(&mut rt));
    }

    #[test]
    fn the_arrows_pick_and_no_key_reaches_the_field_under_it() {
        let mut rt = open(Set::default());
        press(&mut rt, "", "x", Code::KeyX);
        press(&mut rt, "", "ArrowUp", Code::ArrowUp);
        press(&mut rt, "", "Enter", Code::Enter);
        assert!(!up(&rt) && all_picked(&mut rt));
        assert_eq!(text(&mut rt), "two words");
        assert_eq!(said(&mut rt), [""; 0]);
    }

    #[test]
    fn escape_or_a_press_elsewhere_shuts_it_and_nothing_else() {
        let mut rt = open(Set::default());
        press(&mut rt, "", "Escape", Code::Escape);
        assert!(!up(&rt) && said(&mut rt).is_empty());
        let mut rt = open(Set::default());
        rt.pointer_down(700.0, 500.0);
        rt.pointer_up(700.0, 500.0);
        rt.frame(0.1);
        assert!(!up(&rt));
        press(&mut rt, "c", "a", Code::KeyA);
        assert!(all_picked(&mut rt));
    }

    #[test]
    fn it_goes_with_its_page() {
        let mut rt = open(Set::default());
        rt.update(|app, tx| app.act(Action::Go(Page::Issues), tx));
        rt.frame(0.1);
        assert!(!up(&rt));
    }

    #[test]
    fn a_dialogs_field_has_one_that_leaves_the_dialog_up() {
        let mut rt = open(Set {
            dialog: true,
            asks: true,
            ..Set::default()
        });
        assert!(up(&rt));
        click(&mut rt, "field-menu/3");
        assert!(rt.state.part_mut::<Set>().dialog && !up(&rt));
        assert!(all_picked(&mut rt));
    }
}

mod cover {
    use super::*;

    #[test]
    fn a_veil_leaves_the_app_only_its_own_shortcuts() {
        let mut rt = start(Set {
            cover: Some(Cover::Veil),
            rows: Some(vec!["idle".into()]),
            ..Set::default()
        });
        let before = rt.state.look().palette;
        press(&mut rt, "c", "b", Code::KeyB);
        press(&mut rt, "a", "1", Code::Digit1);
        press(&mut rt, "ca", "t", Code::KeyT);
        assert!(!said(&mut rt).iter().any(|s| s.contains("sidebar.toggle")));
        assert_eq!(rt.state.selected(), None);
        assert!(rt.state.look().palette != before);
    }

    #[test]
    fn a_dialog_open_under_a_veil_is_still_there_beneath_it() {
        let mut rt = start(Set {
            cover: Some(Cover::Veil),
            asks: true,
            dialog: true,
            ..Set::default()
        });
        rt.frame(0.5);
        let drawn: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        let at = |key: &str| drawn.iter().position(|k| k == key);
        assert!(at("dialog-dialog").is_some());
        assert!(at("asked-dialog") > at("dialog-dialog"), "{drawn:?}");
    }

    #[test]
    fn what_goes_over_everything_is_over_a_veil_and_gone_under_a_page() {
        let up = |cover| {
            let mut rt = start(Set {
                cover,
                asks: cover.is_some(),
                top: true,
                ..Set::default()
            });
            rt.frame(0.5);
            let drawn: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
            let at = |key: &str| drawn.iter().position(|k| k == key);
            at("top-dialog").map(|top| Some(top) > at("asked-dialog"))
        };
        assert_eq!(up(None), Some(true));
        assert_eq!(up(Some(Cover::Veil)), Some(true));
        assert_eq!(up(Some(Cover::Instead)), None);
    }

    #[test]
    fn a_dialog_over_a_full_window_page_is_drawn_with_it_and_over_it() {
        for cover in [Cover::Over, Cover::Instead] {
            let mut rt = start(Set {
                cover: Some(cover),
                asks: true,
                // Its frame has one up too, which nobody can reach.
                dialog: true,
                ..Set::default()
            });
            // The frame that mounts it, not the next.
            assert!(rt.find("asked-dialog").is_some());
            assert_eq!(rt.find("dialog-dialog"), None);
            rt.frame(0.5);
            let drawn: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).collect();
            let at = |key: &str| drawn.iter().position(|k| k == key);
            assert!(at("asked-dialog") > at("covering"), "{drawn:?}");
        }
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
        assert_eq!(rt.state.jump_digit("done").as_deref(), Some("1"));
        assert_eq!(rt.state.jump_digit("site").as_deref(), Some("3"));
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
        rt.state.nav.settings = Some("about");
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

    fn stopped(set: Set) -> Runtime<App> {
        let mut rt = start(Set { broken: true, ..set });
        rt.frame(0.01);
        assert!(rt.find("crash/reload").is_some());
        said(&mut rt);
        rt
    }

    /// Its keys are off until a reload, so nothing else may bring the window back.
    #[test]
    fn a_part_that_fails_under_the_crash_screen_leaves_it_up() {
        let mut rt = stopped(Set {
            fails: true,
            ..Set::default()
        });
        rt.state.part_mut::<Set>().broken = false;
        for _ in 0..3 {
            rt.update(|app, tx| app.server_event("broken", json!({}), tx));
            rt.frame(0.01);
            assert!(rt.find("crash/reload").is_some());
        }
        assert!(rt.state.crashed);
        assert_eq!(said(&mut rt), ["crashed"; 3]);
    }

    #[test]
    fn a_reload_that_fails_keeps_the_preferences() {
        let mut rt = stopped(Set::default());
        rt.state.prefs.set("ade.theme", "gruvbox");
        rt.state.prefs.set("test.dead", true);
        click(&mut rt, "crash/reload");
        assert_eq!(rt.state.prefs.str("ade.theme"), Some("gruvbox"));
        rt.state.prefs.set("test.dead", false);
        click(&mut rt, "crash/reload");
        rt.frame(0.01);
        assert_eq!(rt.find("crash/reload"), None);
        assert_eq!(rt.state.prefs.str("ade.theme"), Some("gruvbox"));
    }

    #[test]
    fn a_reload_hands_over_what_the_window_set_up() {
        let mut rt = stopped(Set::default());
        rt.state.part_mut::<Kept>().0 = 7;
        click(&mut rt, "crash/reload");
        assert_eq!(rt.state.part_mut::<Kept>().0, 7);
    }

    /// Told it was away, and back under the crash screen, it would read nothing
    /// and poll nothing until the reader left once more.
    #[test]
    fn coming_back_under_the_crash_screen_is_kept_by_the_reload() {
        let mut rt = start(Set::default());
        rt.window_focus(false);
        rt.frame(0.0);
        rt.update(|app, _| app.part_mut::<Set>().broken = true);
        rt.frame(0.01);
        rt.frame(0.01);
        assert!(rt.find("crash/reload").is_some());
        said(&mut rt);
        rt.window_focus(true);
        rt.frame(0.01);
        assert_eq!(said(&mut rt), Vec::<String>::new(), "no part hears it");
        click(&mut rt, "crash/reload");
        assert!(rt.state.window.get().focused);
    }

    /// Unhandled, a Mac leaves full screen on Escape and shuts the window on ⌘W.
    #[test]
    fn the_crash_screen_takes_the_keys_the_system_would_act_on() {
        let mut rt = stopped(Set::default());
        let mut takes = |mods, key| rt.state.key(&KeyEvent { key, mods: held(mods) }, &mut Tx::default());
        assert!(takes("", Key::Escape));
        assert_eq!(takes("c", Key::Command('w')), crate::platform::MAC);
        assert!(!takes("c", Key::Command('b')));
        assert!(said(&mut rt).is_empty());
    }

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
        act(&mut rt, Action::Go(Page::Pulls));
        act(&mut rt, Action::OpenSettings("about"));
        act(&mut rt, Action::OpenNotice("site".into()));
        assert_eq!((rt.state.nav.page, rt.state.selected()), (Page::Task, Some("site")));
        assert_eq!(rt.state.nav.settings, None);
        let heard = said(&mut rt);
        assert!(heard.contains(&format!("follow {}", fixture::SITE)), "{heard:?}");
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
        assert_eq!(rt.state.store.error.as_deref(), Some("Session not found."));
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
        let land = |app: &mut App, since| app.land_notice(since, "site", None, Err(Value::Null), &mut Tx::default());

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

        // Nor is New Task lost for having nothing selected to clear.
        let since = rt.state.place();
        act(&mut rt, Action::Go(Page::NewTask));
        act(&mut rt, Action::Go(Page::NewTask));
        rt.state.nav.session = None;
        land(&mut rt.state, since);
        assert_eq!(rt.state.selected(), None);
        let since = rt.state.place();
        act(&mut rt, Action::Go(Page::NewTask));
        land(&mut rt.state, since);
        assert_eq!(rt.state.selected(), None, "a second New Task is a move too");
    }

    /// Only the click leaves a page. The answer selects under what was opened since.
    #[test]
    fn a_notice_lands_under_a_page_opened_since() {
        let mut rt = start(Set::default());
        rt.state.open("idle");
        let land = |app: &mut App, since| app.land_notice(since, "site", None, Err(Value::Null), &mut Tx::default());
        for page in [Page::Pulls, Page::Issues] {
            rt.state.open("idle");
            let since = rt.state.place();
            rt.state.nav.panel = Some(PanelTab::Changes);
            act(&mut rt, Action::Go(page));
            act(&mut rt, Action::OpenSettings("about"));
            land(&mut rt.state, since);
            let nav = &rt.state.nav;
            assert_eq!((nav.page, nav.settings), (page, Some("about")));
            assert_eq!(nav.session.as_deref(), Some("site"));
        }
    }

    #[test]
    fn a_notices_panel_opens_on_its_own_task_and_never_the_one_left() {
        let mut rt = start(Set::default());
        let pull = Some(PanelTab::Pull);
        let land = |app: &mut App, since, found| app.land_notice(since, "site", pull, found, &mut Tx::default());
        rt.state.open("idle");
        let since = rt.state.place();
        land(&mut rt.state, since, Ok(None));
        assert_eq!((rt.state.selected(), rt.state.nav.panel), (Some("idle"), None));
        let since = rt.state.place();
        land(&mut rt.state, since, Err(Value::Null));
        assert_eq!((rt.state.selected(), rt.state.nav.panel), (Some("site"), pull));
    }

    #[test]
    fn a_hidden_session_can_be_opened_itself() {
        let mut rt = start(Set::default());
        hide(&mut rt, "review", json!({ "parentSessionId": "working" }));
        rt.state.nav.settings = Some("about");
        rt.state.open_following("review", None, &mut Tx::default());
        assert_eq!(rt.state.nav.settings, None);
        assert_eq!(rt.state.selected(), Some("review"));
        assert!(said(&mut rt).contains(&format!("follow {}", fixture::DRAY)));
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
        assert!(rt.state.window.get().focused);
        assert_eq!(said(&mut rt), ["focus false", "focus true"]);
    }
}

mod transcripts {
    use crate::Work;
    use ui_store::Load;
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
        app.answers(&[("get_session_by_id", snapshot)]);
        app.chats(|store| store.ensure_loaded("s", true));
    }

    fn asks(app: &App) -> Vec<String> {
        let transcript = app.transcript("s").expect("an open chat");
        transcript.asks.iter().map(|a| a.id.clone()).collect()
    }

    #[test]
    fn a_page_over_a_task_leaves_it_on_screen_and_a_new_task_does_not() {
        let mut app = App::bare();
        app.open("s");
        app.act(Action::Go(Page::Issues), &mut Tx::default());
        assert_eq!(app.on_screen(), Some("s"));
        app.act(Action::Go(Page::NewTask), &mut Tx::default());
        assert_eq!(app.on_screen(), None);
        app.act(Action::Go(Page::Issues), &mut Tx::default());
        assert_eq!(app.on_screen(), None);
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
    fn a_chat_not_held_draws_nothing_for_what_only_it_would_show() {
        let mut app = App::bare();
        let said = |app: &mut App, session: &str, payload: Value| {
            let event = Event {
                server: ui_wire::LOCAL.into(),
                name: "agent_event".into(),
                payload: event_json(session, "e", 1, payload),
            };
            app.signal(Signal::Event(event), &mut Tx::default())
        };
        let word = || json!({ "type": "assistant_text", "text": "hi" });
        let done = || json!({ "type": "turn_completed", "isError": false });
        open(&mut app, json!([]));
        app.nav.session = Some("other".into());
        assert!(
            said(&mut app, "s", word()),
            "a pane beside the chat in front may read it"
        );
        assert!(!said(&mut app, "never-opened", word()));
        assert!(!app.store.chats.contains_key("never-opened"));
        assert!(said(&mut app, "never-opened", done()), "a row may say so");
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

    #[test]
    fn a_bot_with_no_chat_leaves_no_task_open_under_it() {
        let mut app = App::bare();
        let mut tx = Tx::default();
        open(&mut app, json!([]));
        app.open("s");
        let bot = json!({ "id": "b", "name": "Bot", "path": "/bots/b", "created": AT });
        app.store.land_bots(json!([bot]));
        app.act(Action::OpenBot("b".into()), &mut tx);
        assert_eq!((app.nav.page, app.nav.session.as_deref()), (Page::NewTask, None));
        assert!(app.welcome_bot().is_none(), "it has nothing to say");
        app.store.bots[0].greeting = vec!["Hi!".into()];
        assert!(app.welcome_bot().is_some());
        app.set_view(NEW_TASK_ROW, View::Browser);
        assert_eq!(app.new_task_view(), View::Chat, "a greeting's page has no tabs");
        app.act(Action::Go(Page::Issues), &mut tx);
        assert_eq!(app.nav.new_bot.as_deref(), Some("b"), "Issues is a page over it");
        app.act(Action::Go(Page::NewTask), &mut tx);
        assert_eq!(app.nav.new_bot, None);
    }

    #[test]
    fn a_chat_that_failed_to_load_is_read_again() {
        let mut app = App::bare();
        app.store.land_transcript("s", Err("the link dropped".into()));
        let mut snapshot = session_json("s", "One", AT, json!({}));
        snapshot["events"] = json!([]);
        app.answers(&[("get_session_by_id", snapshot)]);
        app.prefetch("s");
        assert_eq!(app.store.chats["s"].load, Load::Ready);
    }

    /// Hears every failed call.
    struct Ear;

    #[derive(Default)]
    struct Heard(Vec<(String, Value, String)>);

    impl Part for Ear {
        fn id(&self) -> &'static str {
            "ear"
        }

        fn call_failed(&self, call: &FailedCall, app: &mut App) {
            let heard = (call.cmd.into(), call.args.clone(), error_text(call.error));
            app.part_mut::<Heard>().0.push(heard);
        }

        fn answer(&self, cmd: &str, _: &Value, _: &mut App) -> Option<Work> {
            let reply = match cmd {
                "network_hint" => Ok(Value::Null),
                "paste_attachments" => Err("the disk is full".into()),
                _ => return None,
            };
            Some(Box::new(move || reply))
        }
    }

    #[test]
    fn every_part_hears_a_call_the_app_answers_fail_before_its_caller_does() {
        let mut app = App::with_parts(&[&Ear]);
        app.call("network_hint", json!({}), |_, _, _| {});
        assert!(app.part::<Heard>().is_none());

        app.call("paste_attachments", json!({ "paths": [] }), |app, reply, _| {
            assert!(reply.is_err());
            assert_eq!(app.part::<Heard>().unwrap().0.len(), 1);
        });
        let heard = (
            "paste_attachments".into(),
            json!({ "paths": [] }),
            "the disk is full".into(),
        );
        assert_eq!(app.part::<Heard>().unwrap().0, [heard]);
    }

    /// The world with its first session finished and selected.
    fn finished(focused: bool, page: Page) -> (App, String) {
        let mut app = App::bare();
        crate::fixture::world(&mut app);
        app.answers(&[("mark_session_read", json!(null))]);
        let id = app.store.sessions[0].session_id.clone();
        (app.nav.session, app.nav.page) = (Some(id.clone()), page);
        app.window.set(WindowFacts {
            focused,
            ..WindowFacts::default()
        });
        let done = json!({ "sessionId": id, "status": "completed" });
        app.chats(|store| store.event("session_status", &done));
        (app, id)
    }

    fn read(focused: bool, page: Page) -> bool {
        let (app, id) = finished(focused, page);
        app.store.status_of(&id) == SessionStatus::Idle
    }

    #[test]
    fn a_finish_is_read_only_by_someone_looking() {
        assert!(read(true, Page::Task));
        assert!(read(true, Page::Settings), "it is still the selected chat");
        assert!(!read(false, Page::Task), "they are in another app");
        assert!(!read(true, Page::NewTask));
    }

    #[test]
    fn a_window_back_up_is_still_as_covered_as_it_was() {
        let (mut app, tx) = (App::bare(), &mut Tx::default());
        assert!(!app.buried(true, tx));
        app.shown(false, tx);
        app.shown(true, tx);
        assert!(app.out_of_sight());
        assert!(app.buried(false, tx));
        app.shown(false, tx);
        assert!(!app.buried(false, tx), "minimised, whatever lies over it");
    }

    #[test]
    fn a_hidden_finish_never_waits_on_the_reader() {
        let (mut app, id) = finished(false, Page::Task);
        assert_eq!(app.store.status_of(&id), SessionStatus::Completed);
        app.store.sessions[0].hidden = true;
        let done = json!({ "sessionId": id, "status": "completed" });
        app.chats(|store| store.event("session_status", &done));
        assert_eq!(app.store.status_of(&id), SessionStatus::Idle);
    }
}
