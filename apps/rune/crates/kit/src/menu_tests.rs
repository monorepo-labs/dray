use rune::{Cx, Env, KeyEvent, Mods, Runtime};

use super::*;

#[derive(Default)]
struct App {
    open: bool,
    passing: bool,
    /// Whether the trigger is to get no focus back.
    loose: bool,
    sub: Option<String>,
    picked: Vec<&'static str>,
}

fn pick(name: &'static str) -> Item<App> {
    Item::new(name).on_select(move |s: &mut App, _: &mut Tx| s.picked.push(name))
}

/// The menu a row opens: Fork ▸ (New worktree, Here ▸ (Now, Later)), Pin, Model ▸ (Opus), and a
/// few more to walk past.
fn view(s: &App, cx: &mut Cx<App>) -> El {
    // As the app's own window has it.
    cx.web_focus();
    let look = Look::new(ui_theme::Palette::ALL[0], true, false);
    let mut layer = Layer::new();
    if s.open {
        let here = Item::new("Here").submenu(vec![pick("Now").into(), pick("Later").into()]);
        let mut entries: Vec<Entry<App>> = vec![
            Item::new("Fork")
                .submenu(vec![
                    Item::new("Locked").disabled(true).into(),
                    pick("New worktree").into(),
                    here.into(),
                ])
                .into(),
            pick("Pin").into(),
            Item::new("Model").submenu(vec![pick("Opus").into()]).into(),
            Entry::Separator,
            pick("Rename").keep_open().into(),
            pick("Delete").danger().into(),
        ];
        if s.loose {
            let act = |_: &mut App, tx: &mut Tx| tx.focus("under", true);
            entries.push(Item::new("Go under").on_select(act).into());
        }
        let menu = Menu::new("m", At::Key("more".into(), Side::Bottom), entries);
        let menu = if s.loose { menu.no_focus_return() } else { menu };
        menu.width(160.0)
            .modal(!s.passing)
            .submenus(s.sub.clone(), |s: &mut App, sub| s.sub = sub)
            .build(&look, &mut layer, |s: &mut App, _| (s.open, s.sub) = (false, None));
    }
    let more = el().key("more").size(80.0, 24.0).role("button").focusable(true);
    let more = menu_trigger(more, |s: &mut App, _: &mut Tx| s.open = !s.open);
    let under = el()
        .key("under")
        .absolute(600.0, 300.0)
        .size(80.0, 24.0)
        .focusable(true)
        .on_press(|s: &mut App, _: &mut Tx| s.picked.push("under"));
    menus_close_on_blur::<App>(
        col().w_full().h_full().child(more).child(under).children(layer),
        |_, _, _| {},
    )
}

const FORK: &str = "m/0";
const PIN: &str = "m/1";
const MODEL: &str = "m/2";
const NEW: &str = "m/0/sub/1";
const HERE: &str = "m/0/sub/2";

fn app(open: bool) -> Runtime<App> {
    let state = App { open, ..App::default() };
    let mut rt = Runtime::new(state, view, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    rt
}

fn wait(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 60.0).round() as usize {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    let found = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    found.unwrap_or_else(|| panic!("no `{key}`")).target
}

fn point(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    wait(rt, 0.05);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    wait(rt, 0.05);
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn sub(rt: &Runtime<App>) -> Option<&str> {
    rt.state.sub.as_deref()
}

#[test]
fn a_menu_hangs_4_under_its_trigger_and_a_submenu_off_its_rows_edge() {
    let mut rt = app(true);
    let trigger = rect(&rt, "more");
    let menu = rect(&rt, "m");
    assert_eq!(menu[..3], [trigger[0], trigger[1] + trigger[3] + 4.0, 160.0]);
    click(&mut rt, FORK);
    let (row, inner) = (rect(&rt, FORK), rect(&rt, "m/0/sub"));
    assert_eq!(inner[..2], [row[0] + row[2], row[1]]);
    assert!(inner[2] >= 96.0);
}

#[test]
fn a_submenu_opens_once_the_pointer_rests() {
    let mut rt = app(true);
    point(&mut rt, FORK);
    wait(&mut rt, 0.05);
    assert_eq!(sub(&rt), None);
    wait(&mut rt, 0.1);
    assert_eq!(sub(&rt), Some("Fork"));
    point(&mut rt, NEW);
    wait(&mut rt, 0.5);
    assert_eq!(sub(&rt), Some("Fork"), "the pointer went inside");
}

#[test]
fn a_click_opens_it_at_once_and_never_shuts_it() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    assert_eq!(sub(&rt), Some("Fork"));
    click(&mut rt, FORK);
    assert_eq!(sub(&rt), Some("Fork"));
    assert!(rt.state.open);
}

#[test]
fn another_row_shuts_it_and_another_submenu_takes_over_after_its_own_rest() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    wait(&mut rt, 0.2);
    // Straight down, which is not on the way to the submenu.
    point(&mut rt, PIN);
    wait(&mut rt, 0.4);
    assert_eq!(sub(&rt), None);

    click(&mut rt, FORK);
    point(&mut rt, MODEL);
    wait(&mut rt, 0.03);
    assert_ne!(sub(&rt), Some("Model"));
    wait(&mut rt, 0.5);
    assert_eq!(sub(&rt), Some("Model"));
}

#[test]
fn a_slanted_path_to_the_submenu_keeps_it_open() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    let from = rect(&rt, FORK);
    let to = rect(&rt, HERE);
    let (x0, y0) = (from[0] + from[2] - 40.0, from[1] + from[3] - 2.0);
    let (x1, y1) = (to[0] + 6.0, to[1] + to[3] / 2.0);
    rt.pointer_move(x0, y0);
    rt.frame(1.0 / 60.0);
    let mut crossed = false;
    for step in 1..=10 {
        let t = step as f32 / 10.0;
        let y = y0 + (y1 - y0) * t;
        let x = x0 + (x1 - x0) * t;
        crossed |= x < to[0] && y > from[1] + from[3];
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(sub(&rt), Some("Fork"), "at step {step}");
    }
    assert!(crossed, "the path has to cross the row below");
}

#[test]
fn arrows_go_in_and_back_out_a_level_at_a_time() {
    let mut rt = app(true);
    press(&mut rt, Key::Down);
    if focused(&rt).as_deref() != Some(FORK) {
        press(&mut rt, Key::Up);
    }
    assert_eq!(focused(&rt).as_deref(), Some(FORK));
    press(&mut rt, Key::Right);
    assert_eq!(sub(&rt), Some("Fork"));
    assert_eq!(focused(&rt).as_deref(), Some(NEW), "past the one it can't take");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(sub(&rt), Some("Fork\nHere"));
    assert_eq!(focused(&rt).as_deref(), Some("m/0/sub/2/sub/0"));
    press(&mut rt, Key::Left);
    assert_eq!((sub(&rt), focused(&rt).as_deref()), (Some("Fork"), Some(HERE)));
    press(&mut rt, Key::Left);
    assert_eq!((sub(&rt), focused(&rt).as_deref()), (None, Some(FORK)));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some(PIN));
}

#[test]
fn escape_shuts_the_whole_menu_and_gives_the_trigger_focus_back() {
    let mut rt = app(false);
    click(&mut rt, "more");
    assert!(rt.state.open);
    click(&mut rt, FORK);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Escape);
    assert!(!rt.state.open);
    wait(&mut rt, 0.3);
    assert_eq!(focused(&rt).as_deref(), Some("more"));
}

#[test]
fn a_menu_told_not_to_gives_no_focus_back_but_keeps_what_a_pick_put_somewhere() {
    for (key, ends) in [(None, None), (Some("m/6"), Some("under"))] {
        let mut rt = app(false);
        rt.state.loose = true;
        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Enter);
        assert!(rt.state.open);
        match key {
            Some(row) => click(&mut rt, row),
            None => press(&mut rt, Key::Escape),
        }
        wait(&mut rt, 0.3);
        assert!(!rt.state.open);
        assert_eq!(focused(&rt).as_deref(), ends);
    }
}

#[test]
fn a_pick_deep_inside_runs_and_shuts_the_menu() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    click(&mut rt, HERE);
    click(&mut rt, "m/0/sub/2/sub/1");
    assert_eq!(rt.state.picked, ["Later"]);
    assert!(!rt.state.open);
}

#[test]
fn a_row_that_asks_again_leaves_the_menu_up() {
    let mut rt = app(true);
    click(&mut rt, "m/4");
    assert_eq!(rt.state.picked, ["Rename"]);
    assert!(rt.state.open);
}

#[test]
fn a_press_outside_shuts_it() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    rt.pointer_down(700.0, 400.0);
    rt.pointer_up(700.0, 400.0);
    wait(&mut rt, 0.05);
    assert!(!rt.state.open);
    assert!(rt.state.picked.is_empty());
}

/// The row drawn lit, which is not the focused one until a key or the pointer
/// has shown it.
fn lit(rt: &Runtime<App>) -> Option<String> {
    let mut rows = rt.elements().into_iter().filter(|e| !e.exiting);
    let row = rows.find(|e| {
        e.key.as_deref().is_some_and(|key| key.starts_with("m/"))
            && e.role == "menuitem"
            && e.effective_fill.is_some_and(|c| c.a > 0.01)
    });
    row.and_then(|e| e.key)
}

#[test]
fn opened_by_the_pointer_no_row_is_lit_and_by_a_key_the_first_is() {
    let mut rt = app(false);
    click(&mut rt, "more");
    wait(&mut rt, 0.2);
    assert!(rt.state.open);
    assert_eq!(lit(&rt), None);
    press(&mut rt, Key::Up);
    assert_eq!(lit(&rt).as_deref(), Some("m/5"), "Up starts from the last");

    for key in [Key::Text(" ".into()), Key::Enter, Key::Down] {
        let mut rt = app(false);
        press(&mut rt, Key::Tab);
        press(&mut rt, key);
        wait(&mut rt, 0.2);
        assert!(rt.state.open);
        assert_eq!(lit(&rt).as_deref(), Some(FORK));
    }
}

#[test]
fn it_opens_as_the_button_goes_down() {
    let mut rt = app(false);
    rt.pointer_move(40.0, 12.0);
    rt.pointer_down(40.0, 12.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.open);
    rt.pointer_up(40.0, 12.0);
    wait(&mut rt, 0.2);
    assert!(rt.state.open, "letting go does nothing more");
}

#[test]
fn arrows_stop_at_the_ends_and_a_page_goes_all_the_way() {
    let mut rt = app(false);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some(FORK));
    press(&mut rt, Key::PageDown);
    assert_eq!(focused(&rt).as_deref(), Some("m/5"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("m/5"));
    press(&mut rt, Key::PageUp);
    assert_eq!(focused(&rt).as_deref(), Some(FORK));
    press(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(FORK), "Tab stays put");
    assert!(rt.state.open);
}

#[test]
fn leaving_the_open_row_away_from_its_submenu_shuts_that() {
    let mut rt = app(true);
    // Down the page a little, so there is room to its left.
    click(&mut rt, FORK);
    let [x, y, w, h] = rect(&rt, FORK);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + 8.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(sub(&rt), Some("Fork"));
    rt.pointer_move(x - 2.0, y + h / 2.0);
    wait(&mut rt, 0.05);
    assert_eq!(sub(&rt), None);
    assert!(rt.state.open);
}

#[test]
fn it_shuts_as_the_window_loses_focus() {
    let mut rt = app(true);
    click(&mut rt, FORK);
    rt.window_focus(false);
    wait(&mut rt, 0.05);
    assert!(!rt.state.open);
}

#[test]
fn a_press_outside_lands_only_where_the_menu_lets_it_through() {
    for (passing, picked) in [(false, vec![]), (true, vec!["under"])] {
        let mut rt = app(false);
        rt.state.passing = passing;
        click(&mut rt, "more");
        wait(&mut rt, 0.2);
        click(&mut rt, FORK);
        assert!(rt.state.open);
        click(&mut rt, "under");
        assert!(!rt.state.open);
        assert_eq!(rt.state.picked, picked);
    }
}

#[test]
fn one_that_lets_presses_through_still_takes_the_keys() {
    let mut rt = app(false);
    rt.state.passing = true;
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    wait(&mut rt, 0.2);
    assert_eq!(lit(&rt).as_deref(), Some(FORK));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some(PIN));
    press(&mut rt, Key::Escape);
    wait(&mut rt, 0.2);
    assert!(!rt.state.open);
    assert_eq!(focused(&rt).as_deref(), Some("more"));
    click(&mut rt, "more");
    wait(&mut rt, 0.2);
    assert!(rt.state.open);
    click(&mut rt, "more");
    assert!(!rt.state.open, "the trigger shuts it");
}

/// Three numbered rows, the second already picked.
fn numbered() -> Runtime<App> {
    let draw = |s: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        if s.open {
            let row = |digit, name| pick(name).checkbox(name == "two").digit(digit).into();
            let entries = vec![row(1, "one"), row(2, "two"), row(3, "three")];
            Menu::new("m", At::Point(0.0, 0.0), entries).build(&look, &mut layer, |s: &mut App, _| s.open = false);
        }
        col().w_full().h_full().children(layer)
    };
    let state = App {
        open: true,
        ..App::default()
    };
    let mut rt = Runtime::new(state, draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

#[test]
fn a_digit_picks_its_row_and_shuts_the_menu() {
    let mut rt = numbered();
    press(&mut rt, Key::Text("4".into()));
    assert!(rt.state.picked.is_empty() && rt.state.open);
    press(&mut rt, Key::Text("3".into()));
    assert_eq!(rt.state.picked, ["three"]);
    assert!(!rt.state.open);
}

#[test]
fn a_digit_with_a_modifier_is_somebody_elses() {
    let mut rt = numbered();
    let mods = Mods {
        alt: true,
        ..Mods::default()
    };
    let key = Key::Text("3".into());
    rt.key(KeyEvent { key, mods });
    wait(&mut rt, 0.05);
    assert!(rt.state.picked.is_empty() && rt.state.open);
}

/// Radix starts a menu of checkboxes at its first row, checked or not.
#[test]
fn the_arrows_start_from_the_top_of_a_checkbox_menu() {
    let mut rt = numbered();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.picked, ["one"]);
}

#[test]
fn a_long_label_wraps_in_a_menu_of_a_set_width() {
    let draw = |_: &App, _: &mut Cx<App>| {
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        let entries = vec![pick("One").into(), pick("Waiting on a customer to answer").into()];
        let menu = Menu::new("m", At::Point(0.0, 0.0), entries).width(160.0);
        menu.build(&look, &mut layer, |_: &mut App, _| {});
        col().w_full().h_full().children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(rect(&rt, "m/0")[3], 28.0);
    assert_eq!(rect(&rt, "m/1")[3], 48.0);
}

#[test]
fn a_menu_with_a_search_starts_there_and_can_give_focus_to_another_than_its_anchor() {
    let draw = |s: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        if s.open {
            let search = el().key("search").size(80.0, 24.0).focusable(true);
            let entries = vec![Entry::El(search), pick("One").into()];
            Menu::new("m", At::Key("box".into(), Side::Bottom), entries)
                .first("search")
                .returns_to("more")
                .build(&look, &mut layer, |s: &mut App, _| s.open = false);
        }
        let more = el().key("more").size(24.0, 24.0).role("button").focusable(true);
        let more = menu_trigger(more, |s: &mut App, _: &mut Tx| s.open = true);
        let holds = col().key("box").size(200.0, 40.0).child(more);
        col().w_full().h_full().child(holds).children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "more");
    assert_eq!(focused(&rt).as_deref(), Some("search"));
    assert_eq!(rect(&rt, "m")[1], 44.0, "it hangs off the box");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.open);
    assert_eq!(focused(&rt).as_deref(), Some("more"));
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("search"), "by the keys too");
}

#[test]
fn below_a_search_the_row_under_the_pointer_takes_the_focus_and_lets_it_go() {
    let draw = |s: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        if s.open {
            let search = el().key("search").size(80.0, 24.0).focusable(true);
            let entries = vec![Entry::El(search), pick("One").into(), pick("Two").into()];
            Menu::new("m", At::Key("more".into(), Side::Bottom), entries)
                .first("search")
                .build(&look, &mut layer, |s: &mut App, _| s.open = false);
        }
        let more = el().key("more").size(24.0, 24.0).role("button").focusable(true);
        let more = menu_trigger(more, |s: &mut App, _: &mut Tx| s.open = true);
        col().w_full().h_full().child(more).children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "more");
    for (over, held) in [("m/1", "m/1"), ("m/2", "m/2"), ("m/1", "m/1"), ("search", "m")] {
        let (x, y) = rt.find(over).expect("on screen");
        rt.pointer_move(x, y);
        wait(&mut rt, 0.05);
        assert_eq!(focused(&rt).as_deref(), Some(held), "over {over}");
    }
}

#[test]
fn the_first_entry_can_settle_the_width() {
    let draw = |_: &App, _: &mut Cx<App>| {
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        let long = "a-model-with-a-name-far-too-long-for-the-row-it-is-drawn-in";
        let entries = vec![
            Entry::El(el().key("head").size(240.0, 24.0)),
            pick(long).truncate().aside("High").into(),
            Entry::El(el().key("tail").h(10.0)),
        ];
        let menu = Menu::new("m", At::Point(0.0, 0.0), entries).head_width();
        menu.build(&look, &mut layer, |_: &mut App, _| {});
        col().w_full().h_full().children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(
        [rect(&rt, "head")[2], rect(&rt, "m/1")[2], rect(&rt, "tail")[2]],
        [240.0; 3]
    );
    let high = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("High"));
    let [x, _, w, _] = high.expect("its effort").target;
    let row = rect(&rt, "m/1");
    assert!(w > 20.0 && x + w <= row[0] + row[2] - 6.0, "whole, and inside the row");
}

#[test]
fn rows_of_one_label_open_their_own_submenus() {
    let draw = |s: &App, _: &mut Cx<App>| {
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        let row = |id: &str, picks| Item::new("Sonnet").id(id).submenu(vec![pick(picks).into()]).into();
        let entries = vec![row("a", "of a"), row("b", "of b")];
        Menu::new("m", At::Point(0.0, 0.0), entries)
            .submenus(s.sub.clone(), |s: &mut App, sub| s.sub = sub)
            .build(&look, &mut layer, |_: &mut App, _| {});
        col().w_full().h_full().children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    point(&mut rt, "m/1");
    wait(&mut rt, 0.3);
    assert_eq!(rt.state.sub.as_deref(), Some("b"));
    click(&mut rt, "m/1/sub/0");
    assert_eq!(rt.state.picked, ["of b"]);
}

#[test]
fn a_question_asked_from_the_keyboard_has_the_focus_on_cancel() {
    let draw = |s: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        let entries = match s.passing {
            false => vec![
                pick("Pin").into(),
                Item::new("Delete")
                    .keep_open()
                    .on_select(|s: &mut App, _: &mut Tx| s.passing = true)
                    .into(),
            ],
            true => vec![Entry::Confirm("Sure?".into(), [pick("Cancel"), pick("Yes")])],
        };
        Menu::new("m", At::Point(0.0, 0.0), entries).build(&look, &mut layer, |_: &mut App, _| {});
        col().w_full().h_full().children(layer)
    };
    let start = || {
        let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };
    let mut rt = start();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    wait(&mut rt, 0.05);
    assert_eq!(focused(&rt).as_deref(), Some("m/0/0"));
    // A press of the mouse lights neither answer.
    let mut rt = start();
    click(&mut rt, "m/1");
    wait(&mut rt, 0.05);
    assert_ne!(focused(&rt).as_deref(), Some("m/0/0"));
}

#[test]
fn a_menu_taller_than_its_room_gives_its_scroll_bar_8_points() {
    let draw = |_: &App, _: &mut Cx<App>| {
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        let mut layer = Layer::new();
        for (key, x, max) in [("roomy", 0.0, 400.0), ("tight", 300.0, 100.0)] {
            let entries = (0..9).map(|_| pick("One").into()).collect();
            let menu = Menu::new(key, At::Point(x, 0.0), entries).width(200.0);
            menu.max_height(max).build(&look, &mut layer, |_: &mut App, _| {});
        }
        col().w_full().h_full().children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    wait(&mut rt, 0.3);
    let width = |key| rect(&rt, key)[2];
    assert_eq!([width("roomy"), width("tight")], [200.0; 2]);
    assert_eq!([width("roomy/0"), width("tight/0")], [192.0, 184.0]);
}

#[test]
fn a_rows_title_opens_for_the_pointer_and_never_for_the_keyboard() {
    let draw = |_: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let look = Look::new(ui_theme::Palette::ALL[0], true, false);
        cx.help_look(crate::help_look(&look));
        let mut layer = Layer::new();
        let entries = vec![pick("One").title("/home/ada/one").into()];
        Menu::new("m", At::Point(0.0, 0.0), entries).build(&look, &mut layer, |_: &mut App, _| {});
        col().w_full().h_full().children(layer)
    };
    let mut rt = Runtime::new(App::default(), draw, (800.0, 480.0), Env::new(true, 1.0));
    rt.frame(0.0);
    press(&mut rt, Key::Down);
    wait(&mut rt, 2.0);
    assert_eq!(focused(&rt).as_deref(), Some("m/0"));
    assert_eq!(rt.help_tooltip().map(|(t, _)| t), None);
    point(&mut rt, "m/0");
    wait(&mut rt, 2.0);
    assert_eq!(rt.help_tooltip().map(|(t, _)| t), Some("/home/ada/one"));
}
