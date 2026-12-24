use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::{Action, App, Nav, Page, PanelTab, Part, View, json};
use ui_docs::{Mode, active, docs, find, put};

use crate::{Docs, panel, steps};

const S: &str = "working";

/// A task with three docs open and its Docs tab on screen.
fn app() -> App {
    let mut app = App::with_parts(&[&Docs]);
    app.answers(&[
        ("read_doc", json!("one")),
        ("save_doc", json!("saved")),
        ("watch_docs", json!(null)),
    ]);
    app.nav = Nav {
        page: Page::Task,
        session: Some(S.into()),
        ..Nav::default()
    };
    for path in ["/A.md", "/B.md", "/C.md"] {
        open(&mut app, path);
    }
    app
}

fn open(app: &mut App, path: &str) {
    let action = Action::OpenFile {
        session: S.into(),
        path: path.into(),
        line: None,
    };
    app.act(action, &mut Tx::default());
}

fn on(app: &App) -> &str {
    active(app, S).map_or("", |d| &d.path)
}

fn press(app: &mut App, key: Key, shift: bool) -> bool {
    let mods = Mods {
        shift,
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        ..Mods::default()
    };
    Docs.key(&KeyEvent { key, mods }, app, &mut Tx::default())
}

#[test]
fn a_markdown_link_opens_here_and_brings_the_tab_forward() {
    let mut app = app();
    assert_eq!(app.nav.panel, Some(PanelTab::Docs));
    assert_eq!(docs(&app, S).len(), 3);
    app.nav.panel = None;
    open(&mut app, "/A.md");
    assert_eq!((on(&app), app.nav.panel), ("/A.md", Some(PanelTab::Docs)));
    assert_eq!(docs(&app, S).len(), 3);
}

#[test]
fn any_other_link_is_left_for_files() {
    let mut app = app();
    for path in ["/src/main.rs", "/docs/notes.md/"] {
        open(&mut app, path);
        assert_eq!(docs(&app, S).len(), 3, "{path}");
    }
}

#[test]
fn the_step_chords_stop_at_either_end() {
    let mut app = app();
    assert!(press(&mut app, Key::Right, true));
    assert_eq!(on(&app), "/C.md");
    press(&mut app, Key::Left, true);
    assert_eq!(on(&app), "/B.md");
    press(&mut app, Key::Left, true);
    press(&mut app, Key::Left, true);
    assert_eq!(on(&app), "/A.md");
}

#[test]
fn the_step_chords_are_let_go_while_editing_and_off_the_chat() {
    let mut app = app();
    assert!(steps(&app, S));
    ui_docs::set_mode(&mut app, S, "/C.md", Mode::Edit);
    assert!(!press(&mut app, Key::Left, true));
    ui_docs::set_mode(&mut app, S, "/C.md", Mode::View);
    app.nav.view = View::Changes;
    assert!(!press(&mut app, Key::Left, true));
    app.nav.view = View::Chat;
    app.nav.panel = Some(PanelTab::Changes);
    assert!(!press(&mut app, Key::Left, true));
}

#[test]
fn save_is_claimed_only_while_the_tab_is_on_screen() {
    let mut app = app();
    ui_docs::edit(&mut app, S, "/C.md").expect("read").replace_text("two");
    assert!(press(&mut app, Key::Command('s'), false));
    assert!(!find(&app, S, "/C.md").expect("open").dirty());
    app.nav.panel = None;
    assert!(!press(&mut app, Key::Command('s'), false));
}

#[test]
fn a_change_on_disk_reaches_only_the_session_on_screen() {
    let mut app = app();
    let held = find(&app, S, "/A.md").expect("open").clone();
    put(&mut app, "other", held);
    app.answers(&[("read_doc", json!("two"))]);
    Docs.event("doc_changed", &json!("/A.md"), &mut app, &mut Tx::default());
    let base = |app: &App, of| find(app, of, "/A.md").and_then(|d| d.ready()).map(|r| r.base.clone());
    assert_eq!(base(&app, S).as_deref(), Some("two"));
    assert_eq!(base(&app, "other").as_deref(), Some("one"));
}

#[test]
fn a_deleted_session_drops_its_docs() {
    let mut app = app();
    Docs.event(
        "session_deleted",
        &json!({ "sessionId": S }),
        &mut app,
        &mut Tx::default(),
    );
    assert!(docs(&app, S).is_empty());
}

#[test]
fn refresh_is_the_browsers_while_it_fills_the_view() {
    let mut app = app();
    assert!(press(&mut app, Key::Command('r'), false));
    app.nav.view = View::Browser;
    assert!(!press(&mut app, Key::Command('r'), false));
}

#[test]
fn a_dirty_doc_asks_before_closing_and_the_question_goes_with_its_session() {
    let mut app = app();
    ui_docs::edit(&mut app, S, "/C.md").expect("read").replace_text("two");
    panel::close(&mut app, S, "/B.md");
    panel::close(&mut app, S, "/C.md");
    assert!(find(&app, S, "/B.md").is_none());
    assert!(find(&app, S, "/C.md").is_some());
    assert!(panel::asking(&app));
    let gone = json!({ "sessionId": S });
    Docs.event("session_deleted", &gone, &mut app, &mut Tx::default());
    assert!(!panel::asking(&app));
}
