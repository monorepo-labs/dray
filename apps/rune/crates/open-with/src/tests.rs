use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, Tx, col};
use ui_base::{App, json};

use crate::apps::{OpenWith, picture};
use crate::button::{answered, retire};
use crate::launch::{REVEALED, open_with};
use crate::*;

fn app(name: &str, kind: Kind) -> ExternalApp {
    ExternalApp {
        path: format!("/Applications/{name}.app"),
        name: name.into(),
        kind,
        icon: None,
        folders: true,
        picture: None,
    }
}

fn detected() -> Vec<ExternalApp> {
    vec![
        app("Zed", Kind::Editor),
        app("Cursor", Kind::Editor),
        app("Ghostty", Kind::Terminal),
        app("Finder", Kind::Files),
    ]
}

fn names(apps: Vec<&ExternalApp>) -> Vec<&str> {
    apps.into_iter().map(|a| a.name.as_str()).collect()
}

fn name(app: Option<&ExternalApp>) -> Option<&str> {
    app.map(|a| a.name.as_str())
}

// `openWith.test.ts`, case for case.

#[test]
fn file_choices_drop_terminals_and_keep_the_order() {
    assert_eq!(names(file_opener_choices(&detected())), ["Zed", "Cursor", "Finder"]);
}

#[test]
fn a_file_falls_back_to_finder_when_nothing_is_stored() {
    assert_eq!(name(pick_file_opener(&detected(), None)), Some("Finder"));
}

#[test]
fn a_file_takes_the_stored_editor() {
    let stored = Some("/Applications/Cursor.app");
    assert_eq!(name(pick_file_opener(&detected(), stored)), Some("Cursor"));
}

#[test]
fn a_file_falls_back_to_finder_when_the_stored_editor_is_gone() {
    let stored = Some("/Applications/Uninstalled.app");
    assert_eq!(name(pick_file_opener(&detected(), stored)), Some("Finder"));
}

#[test]
fn a_file_ignores_a_stored_terminal() {
    let stored = Some("/Applications/Ghostty.app");
    assert_eq!(name(pick_file_opener(&detected(), stored)), Some("Finder"));
}

#[test]
fn a_file_has_no_opener_when_nothing_was_detected() {
    assert_eq!(name(pick_file_opener(&[], Some("/Applications/Zed.app"))), None);
}

fn text_editor() -> ExternalApp {
    ExternalApp {
        folders: false,
        ..app("Text Editor", Kind::Editor)
    }
}

#[test]
fn a_folder_leaves_out_an_editor_that_cannot_open_one() {
    let with_finder = [
        text_editor(),
        app("Ghostty", Kind::Terminal),
        app("Finder", Kind::Files),
    ];
    assert_eq!(names((DIR_OPENER.choices)(&with_finder)), ["Ghostty", "Finder"]);
    let two = [text_editor(), app("Ghostty", Kind::Terminal)];
    assert_eq!(name((DIR_OPENER.pick)(&two, None)), Some("Ghostty"));
    let stored = text_editor().path;
    assert_eq!(name((DIR_OPENER.pick)(&two, Some(&stored))), Some("Ghostty"));
}

#[test]
fn a_file_is_still_offered_that_editor() {
    let apps = [text_editor(), app("Finder", Kind::Files)];
    let stored = text_editor().path;
    assert_eq!(name(pick_file_opener(&apps, Some(&stored))), Some("Text Editor"));
}

#[test]
fn a_known_editor_is_asked_for_the_line_through_its_own_scheme() {
    let url = |name| line_url(&app(name, Kind::Editor), "/Users/me/a.ts", Some(12));
    assert_eq!(url("Cursor").as_deref(), Some("cursor://file/Users/me/a.ts:12"));
    assert_eq!(url("Zed").as_deref(), Some("zed://file/Users/me/a.ts:12"));
}

#[test]
fn a_line_url_escapes_each_segment_and_leaves_the_slashes() {
    let cursor = app("Cursor", Kind::Editor);
    let url = line_url(&cursor, "/Users/me/My Project/#1/a.ts", Some(3));
    assert_eq!(url.as_deref(), Some("cursor://file/Users/me/My%20Project/%231/a.ts:3"));
}

#[test]
fn there_is_no_line_url_with_no_line_or_no_known_scheme() {
    let url = |name, line| line_url(&app(name, Kind::Editor), "/Users/me/a.ts", line);
    assert_eq!(url("Cursor", None), None);
    assert_eq!(url("Cursor", Some(0)), None);
    assert_eq!(url("Nova", Some(12)), None);
    assert_eq!(url("Finder", Some(12)), None);
}

// What React's file leaves to its hook and its component.

#[test]
fn the_other_schemes_are_spelled_as_react_spells_them() {
    let url = |name| line_url(&app(name, Kind::Editor), "/a b/é.ts", Some(7)).unwrap();
    assert_eq!(url("Visual Studio Code"), "vscode://file/a%20b/%C3%A9.ts:7");
    assert_eq!(
        url("Visual Studio Code - Insiders"),
        "vscode-insiders://file/a%20b/%C3%A9.ts:7"
    );
    assert_eq!(url("Windsurf"), "windsurf://file/a%20b/%C3%A9.ts:7");
    assert_eq!(url("Zed Preview"), "zed-preview://file/a%20b/%C3%A9.ts:7");
    assert_eq!(url("MacVim"), "mvim://open?url=file:///a%20b/%C3%A9.ts&line=7");
    assert_eq!(url("BBEdit"), "x-bbedit://open?url=file:///a%20b/%C3%A9.ts&line=7");
}

#[test]
fn a_terminal_button_lists_terminals_and_names_the_one_it_opens() {
    let apps = detected();
    assert_eq!(names((TERMINAL_OPENER.choices)(&apps)), ["Ghostty"]);
    let pick = (TERMINAL_OPENER.pick)(&apps, Some("/Applications/Zed.app")).unwrap();
    assert_eq!(pick.name, "Ghostty");
    assert_eq!(TERMINAL_OPENER.label.unwrap()(pick), "Open in Ghostty");
    assert_eq!(TERMINAL_OPENER.hint.unwrap()(pick, "/w"), "Opens /w in Ghostty");
}

fn listed(more: &[(&str, ui_base::Value)]) -> App {
    let mut app = App::bare();
    let list = json!([
        { "path": "/Applications/Zed.app", "name": "Zed", "kind": "editor", "icon": null, "folders": true },
        { "path": "/Finder.app", "name": "Finder", "kind": "files", "icon": null, "folders": true },
    ]);
    let mut answers = vec![("list_open_apps", list)];
    answers.extend(more.iter().cloned());
    app.answers(&answers);
    app
}

#[test]
fn a_read_that_fails_keeps_the_last_list() {
    let mut app = listed(&[]);
    assert!(apps(&app).is_none());
    refresh(&mut app);
    assert_eq!(apps(&app).unwrap().len(), 2);
    app.answers(&[]);
    refresh(&mut app);
    assert_eq!(apps(&app).unwrap().len(), 2);
}

#[test]
fn a_button_draws_for_a_local_path_alone() {
    let mut app = listed(&[]);
    refresh(&mut app);
    assert!(open_in_button(&app, "t", "/w", &DIR_OPENER, None).is_some());
    assert!(open_in_button(&app, "t", "dray://box/w", &DIR_OPENER, None).is_none());
}

#[test]
fn a_launch_that_fails_says_why_and_one_that_works_says_nothing() {
    let mut app = listed(&[("open_in_app", json!(null))]);
    refresh(&mut app);
    let zed = apps(&app).unwrap()[0].clone();
    let press = |app: &mut App| {
        open_with(
            app,
            &DIR_OPENER,
            &zed,
            "/w",
            None,
            &mut Tx::default(),
            |app, done, _| {
                answered(app, "here".into(), done);
            },
        );
    };
    let said = |app: &mut App| {
        app.part_mut::<OpenWith>()
            .failed
            .get("here")
            .map(|(_, why)| why.clone())
    };
    press(&mut app);
    assert_eq!(said(&mut app), None);
    app.answers(&[]);
    press(&mut app);
    assert_eq!(said(&mut app).as_deref(), Some("no fixture for `open_in_app`"));
}

#[test]
fn a_failure_goes_after_its_own_time_and_not_an_earlier_ones() {
    let mut app = App::bare();
    let said = |app: &mut App, at: &str| app.part_mut::<OpenWith>().failed.contains_key(at);
    answered(&mut app, "a".into(), Err("one".into()));
    answered(&mut app, "b".into(), Err("two".into()));
    answered(&mut app, "a".into(), Err("three".into()));
    retire(&mut app, "a", 1);
    assert!(said(&mut app, "a"));
    retire(&mut app, "a", 3);
    assert!(!said(&mut app, "a"));
    assert!(said(&mut app, "b"));
    answered(&mut app, "b".into(), Ok(()));
    assert!(!said(&mut app, "b"));
}

#[test]
fn an_icon_is_read_from_its_data_url_and_a_bad_one_is_none() {
    let svg = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCA4IDgiPjxyZWN0IHdpZHRoPSI4IiBoZWlnaHQ9IjgiIGZpbGw9InJlZCIvPjwvc3ZnPg==";
    assert_eq!(picture(svg).unwrap().size(), (64, 64));
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    assert!(picture(png).is_some());
    assert!(picture("data:image/png;base64,AAAA").is_none());
    assert!(picture("https://example.com/a.png").is_none());
}

// The button and its menu, pressed and typed at.

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
const OPEN: &str = "open-in/t/ade.openWith/open";
const PICK: &str = "open-in/t/ade.openWith/pick";
const MENU: &str = "open-in/t/ade.openWith/menu";

/// What is on the test's screen.
#[derive(Default)]
struct Screen(Option<fn(&App) -> Option<El>>);

/// Draws `button`, and what it floats, as the window does.
fn drive(mut app: App, button: fn(&App) -> Option<El>) -> Runtime<App> {
    app.part_mut::<Screen>().0 = Some(button);
    let view = |app: &App, cx: &mut Cx<App>| {
        cx.web_focus();
        let button = app.part::<Screen>().and_then(|s| s.0).and_then(|draw| draw(app));
        let mut layer = Vec::new();
        app.float(|over| layer = std::mem::take(over));
        col().w_full().h_full().children(button).children(layer)
    };
    let mut rt = Runtime::new(app, view, (400.0, 400.0), Env::default());
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<App>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn has_failed(rt: &mut Runtime<App>, button: &str) -> bool {
    rt.state.part_mut::<OpenWith>().failed.contains_key(button)
}

fn dir(app: &App) -> Option<El> {
    open_in_button(app, "t", "/w", &DIR_OPENER, None)
}

#[test]
fn appearing_asks_for_the_list_and_opening_the_menu_asks_again() {
    let mut rt = drive(listed(&[]), dir);
    assert_eq!(apps(&rt.state).unwrap().len(), 2);
    rt.state.answers(&[(
        "list_open_apps",
        json!([
            { "path": "/z", "name": "Zed", "kind": "editor", "icon": null, "folders": true },
        ]),
    )]);
    click(&mut rt, PICK);
    assert!(rt.state.menu(MENU).is_some());
    assert_eq!(apps(&rt.state).unwrap().len(), 1);
}

#[test]
fn picking_stores_the_app_and_opens_nothing() {
    // With no answer for `open_in_app`, a launch would leave a failure behind.
    let mut rt = drive(listed(&[]), dir);
    click(&mut rt, PICK);
    click(&mut rt, &format!("{MENU}/2"));
    assert_eq!(rt.state.prefs.str(OPEN_DIR_KEY), Some("/Finder.app"));
    assert!(rt.state.menu(MENU).is_none());
    assert!(rt.state.part_mut::<OpenWith>().failed.is_empty());
}

#[test]
fn a_failed_press_marks_the_button_until_it_is_retired() {
    let mut rt = drive(listed(&[]), dir);
    click(&mut rt, OPEN);
    assert!(has_failed(&mut rt, "open-in/t/ade.openWith"));
    retire(&mut rt.state, "open-in/t/ade.openWith", 1);
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_failed(&mut rt, "open-in/t/ade.openWith"));
    // The pointer is still there, so its tooltip stays shut until it leaves.
    let hushed = |rt: &mut Runtime<App>| rt.state.part_mut::<OpenWith>().hushed.is_some();
    assert!(hushed(&mut rt));
    click(&mut rt, PICK);
    assert!(!hushed(&mut rt));
}

#[test]
fn the_keyboard_opens_the_menu_and_closing_it_leaves_focus_nowhere() {
    for key in [Key::Down, Key::Enter] {
        let mut rt = drive(listed(&[]), dir);
        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Tab);
        press(&mut rt, key.clone());
        assert!(rt.state.menu(MENU).is_some());
        press(&mut rt, Key::Escape);
        assert!(rt.state.menu(MENU).is_none());
        // Nothing has focus, so the same key does nothing now.
        press(&mut rt, key.clone());
        assert!(rt.state.menu(MENU).is_none());
    }
}

#[test]
fn a_failure_coming_and_going_leaves_focus_on_the_button() {
    let mut rt = drive(listed(&[]), dir);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert!(has_failed(&mut rt, "open-in/t/ade.openWith"));
    assert_eq!(rt.presented_focus_key(), Some(OPEN));
    retire(&mut rt.state, "open-in/t/ade.openWith", 1);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some(OPEN));
}

#[test]
fn a_button_that_leaves_takes_its_menu_and_its_failure_with_it() {
    let mut rt = drive(listed(&[]), dir);
    click(&mut rt, OPEN);
    click(&mut rt, PICK);
    assert!(rt.state.menu(MENU).is_some());
    rt.state.part_mut::<Screen>().0 = None;
    rt.invalidate();
    settle(&mut rt);
    assert!(rt.state.menu(MENU).is_none());
    assert!(rt.state.part_mut::<OpenWith>().failed.is_empty());
}

#[test]
fn a_file_manager_selects_a_file_and_says_so_when_it_is_gone() {
    let file = |app: &App| open_in_button(app, "t", FILE, &FILE_OPENER, None);
    let mut rt = drive(listed(&[]), file);
    click(&mut rt, "open-in/t/ade.openFileWith/open");
    assert_eq!(REVEALED.take(), [std::fs::canonicalize(FILE).unwrap()]);

    let gone = |app: &App| open_in_button(app, "t", "/no/such/file", &FILE_OPENER, None);
    let mut rt = drive(listed(&[]), gone);
    click(&mut rt, "open-in/t/ade.openFileWith/open");
    assert!(REVEALED.take().is_empty());
    assert!(has_failed(&mut rt, "open-in/t/ade.openFileWith"));
}

#[test]
fn a_file_link_falls_back_to_selecting_the_file() {
    let link = |_: &App| {
        let link = rune::text("a.ts").key("link").role("link");
        Some(link.on_press(|app: &mut App, _: &mut Tx| open_file(app, FILE, Some(3))))
    };
    // An editor that will not start, then no app at all.
    let mut app = listed(&[]);
    app.prefs.set(OPEN_FILE_KEY, "/Applications/Zed.app");
    let mut none = App::bare();
    none.answers(&[("list_open_apps", json!([]))]);
    for app in [app, none] {
        let mut rt = drive(app, link);
        click(&mut rt, "link");
        assert_eq!(REVEALED.take(), [std::fs::canonicalize(FILE).unwrap()]);
    }
}

#[test]
fn a_file_link_opens_the_stored_editor_and_selects_nothing() {
    let link = |_: &App| {
        let link = rune::text("a.ts").key("link").role("link");
        Some(link.on_press(|app: &mut App, _: &mut Tx| open_file(app, FILE, None)))
    };
    let mut app = listed(&[("open_in_app", json!(null))]);
    app.prefs.set(OPEN_FILE_KEY, "/Applications/Zed.app");
    let mut rt = drive(app, link);
    click(&mut rt, "link");
    assert!(REVEALED.take().is_empty());
}
