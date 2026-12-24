use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::store::files::{FileBody, FileState};
use ui_base::{Action, App, FileAsk, Nav, Page, PanelTab, Part, Place, TabFacts, View, json};
use ui_docs::{Mode, active, docs, file_close_question, files_key, find, put};

use crate::{Docs, file, panel, steps};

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

#[test]
fn a_task_with_no_docs_leaves_save_and_refresh_alone() {
    let mut app = app();
    for path in ["/A.md", "/B.md", "/C.md"] {
        ui_docs::close_doc(&mut app, S, path);
    }
    assert_eq!(app.nav.panel, Some(PanelTab::Docs), "the tab picked outlives its docs");
    assert!(!press(&mut app, Key::Command('s'), false));
    assert!(!press(&mut app, Key::Command('r'), false));
    assert_eq!(Docs.panel_tab(PanelTab::Docs, S, &app), None);
}

#[test]
fn the_panel_hears_of_the_tab_while_something_is_open() {
    let mut app = app();
    let facts = |reading| {
        Some(TabFacts {
            refreshing: Some(reading),
            ..TabFacts::default()
        })
    };
    assert_eq!(Docs.panel_tab(PanelTab::Docs, S, &app), facts(false));
    assert_eq!(Docs.panel_tab(PanelTab::Changes, S, &app), None);
    let mut held = find(&app, S, "/C.md").expect("open").clone();
    held.body = ui_docs::Body::Loading;
    put(&mut app, S, held);
    assert_eq!(Docs.panel_tab(PanelTab::Docs, S, &app), facts(true));
}

#[test]
fn the_panels_refresh_reads_the_doc_on_screen_again() {
    let mut app = app();
    app.answers(&[("read_doc", json!("two"))]);
    app.act(Action::RefreshPanel(PanelTab::Docs), &mut Tx::default());
    let draft = |path| {
        find(&app, S, path)
            .and_then(|d| d.ready())
            .map(|r| r.draft().into_owned())
    };
    assert_eq!(
        (draft("/C.md"), draft("/A.md")),
        (Some("two".into()), Some("one".into()))
    );
}

mod in_files {
    use super::*;

    const PATH: &str = "/r/NOTES.md";
    const PICK: &str = "pick:1:working";

    /// What the `files` part says is on the main sheet.
    struct Front;

    impl Part for Front {
        fn id(&self) -> &'static str {
            "files"
        }

        fn files_shown(&self, app: &App) -> Option<(String, String)> {
            let key = match app.nav.view {
                View::Files => S,
                View::Pick => PICK,
                _ => return None,
            };
            Some((key.into(), "/r".into()))
        }
    }

    /// A task whose Files view has [`PATH`] in front, read as `text`.
    fn viewing(text: &str) -> App {
        let mut app = App::with_parts(&[&Docs, &Front]);
        app.answers(&[
            ("save_doc", json!("saved")),
            ("read_doc", json!("one")),
            ("watch_docs", json!(null)),
        ]);
        app.nav = Nav {
            page: Page::Task,
            view: View::Files,
            session: Some(S.into()),
            ..Nav::default()
        };
        app.store.files.open(S, PATH, None);
        read(&mut app, Some(text));
        app
    }

    /// Files' own read of [`PATH`] landing, or failing for `None`.
    fn read(app: &mut App, text: Option<&str>) {
        let state = match text {
            Some(text) => FileState::Ready(FileBody::Text { text: text.into() }),
            None => FileState::Error("No file at this path.".into()),
        };
        let seq = app.store.files.issue(S, PATH);
        assert!(app.store.files.land(S, PATH, seq, state));
        let (files, path) = (S.into(), PATH.into());
        app.act(Action::FileRead { files, path }, &mut Tx::default());
    }

    fn draws(app: &App) -> bool {
        file::draw(app, S, PATH).is_some()
    }

    fn draft(app: &mut App) -> &mut rune::TextEdit {
        ui_docs::edit(app, &files_key(S), PATH).expect("read already")
    }

    fn close(app: &mut App) -> bool {
        let (files, path, ask) = (S.into(), PATH.into(), FileAsk::Close);
        Docs.act(&Action::File { files, path, ask }, app, &mut Tx::default())
    }

    #[test]
    fn a_read_makes_the_draft_and_it_draws_no_chip() {
        let app = viewing("one");
        assert!(draws(&app));
        assert!(docs(&app, S).is_empty());
        assert!(app.draw(Place::FileDoc(S, PATH)).is_some());
        assert!(app.draw(Place::FileDoc(S, "/r/OTHER.md")).is_none());
    }

    #[test]
    fn edits_outlive_a_file_that_went_or_grew_and_a_clean_draft_does_not() {
        let huge = "x".repeat((1 << 20) + 1);
        let mut app = viewing("one");
        draft(&mut app).replace_text("mine");
        read(&mut app, None);
        assert!(draws(&app));
        read(&mut app, Some(&huge));
        assert!(draws(&app));
        assert!(find(&app, &files_key(S), PATH).expect("kept").stale());

        let mut app = viewing("one");
        read(&mut app, None);
        assert!(!draws(&app), "files says why");
        assert!(find(&app, &files_key(S), PATH).is_some());
        read(&mut app, Some(&huge));
        assert!(!draws(&app), "files draws its source");
        assert!(find(&app, &files_key(S), PATH).is_none());
    }

    #[test]
    fn a_close_with_edits_is_held_and_a_clean_one_takes_the_draft() {
        let mut app = viewing("one");
        draft(&mut app).replace_text("mine");
        assert!(close(&mut app));
        assert_eq!(file_close_question(&app), Some((S, PATH)));
        let asked = ui_docs::answer_file_close(&mut app, true);
        assert_eq!(asked, Some((S.into(), PATH.into())));
        assert!(!close(&mut app));

        let mut app = viewing("one");
        assert!(!close(&mut app));
        assert!(!draws(&app));
    }

    #[test]
    fn save_writes_the_file_in_front_unless_the_docs_tab_has_the_chord() {
        let mut app = viewing("one");
        assert!(press(&mut app, Key::Command('s'), false), "claimed though clean");
        assert!(!press(&mut app, Key::Command('r'), false));
        draft(&mut app).replace_text("mine");
        let dirty = |app: &App| find(app, &files_key(S), PATH).expect("open").dirty();

        app.nav.view = View::Chat;
        open(&mut app, "/A.md");
        app.nav.view = View::Files;
        press(&mut app, Key::Command('s'), false);
        assert!(dirty(&app));

        app.nav.panel = None;
        assert!(press(&mut app, Key::Command('s'), false));
        assert!(!dirty(&app));
    }

    #[test]
    fn save_writes_the_file_of_a_pick_lit_in_a_bots_row() {
        let mut app = viewing("one");
        app.store.files.open(PICK, PATH, None);
        ui_docs::sync_doc(&mut app, &files_key(PICK), PATH, "one");
        let mine = ui_docs::edit(&mut app, &files_key(PICK), PATH);
        mine.expect("read").replace_text("mine");
        app.nav.view = View::Pick;
        assert!(press(&mut app, Key::Command('s'), false));
        assert!(!find(&app, &files_key(PICK), PATH).expect("open").dirty());
    }

    /// React's box goes with its file, and is only hidden with the view.
    #[test]
    fn a_document_starts_at_its_top_unless_only_the_view_was_left() {
        let long = "line\n\n".repeat(200);
        let mut app = viewing(&long);
        app.store.files.open(S, "/r/main.rs", None);
        app.store.files.activate(S, PATH);
        app.stage((600.0, 400.0), |app| {
            let path = app.store.files.of(S).current().map(|f| f.path.clone());
            let up = app.nav.view == View::Files;
            let page = path.filter(|_| up).and_then(|path| file::draw(app, S, &path));
            rune::col().w_full().h_full().children(page).children(file::front(app))
        });
        let mut rt = ui_base::snapshot::runtime(app, (600.0, 400.0));
        let settle = |rt: &mut rune::Runtime<App>| (0..5).for_each(|_| drop(rt.frame(0.1)));
        // How far up the page is drawn.
        let at = |rt: &rune::Runtime<App>| {
            let of = |e: &rune::ElementInfo| e.key.as_deref() == Some("sheet");
            rt.elements().iter().find(|e| of(e)).map(|e| e.rect[1])
        };
        settle(&mut rt);
        rt.wheel(300.0, 200.0, -300.0);
        settle(&mut rt);
        assert_eq!(at(&rt), Some(-300.0));
        rt.update(|app, _| app.nav.view = View::Chat);
        settle(&mut rt);
        rt.update(|app, _| app.nav.view = View::Files);
        settle(&mut rt);
        assert_eq!(at(&rt), Some(-300.0), "the view was left and is back");
        rt.update(|app, _| app.store.files.activate(S, "/r/main.rs"));
        settle(&mut rt);
        rt.update(|app, _| app.store.files.activate(S, PATH));
        settle(&mut rt);
        assert_eq!(at(&rt), Some(0.0), "another file was in front");
    }

    #[test]
    fn save_writes_the_file_being_typed_in_over_the_docs_tab() {
        let mut app = viewing("one");
        app.nav.view = View::Chat;
        open(&mut app, "/A.md");
        app.nav.view = View::Files;
        let files = files_key(S);
        for (store, path) in [(files.as_str(), PATH), (S, "/A.md")] {
            ui_docs::set_mode(&mut app, store, path, Mode::Edit);
            ui_docs::edit(&mut app, store, path).expect("read").replace_text("mine");
        }
        app.stage((600.0, 400.0), |app| {
            let file = app.draw(Place::FileDoc(S, PATH)).expect("a draft");
            rune::col().w_full().h_full().child(file)
        });
        let mut rt = ui_base::snapshot::runtime(app, (600.0, 400.0));
        rt.frame(0.0);
        let save = |rt: &mut rune::Runtime<App>| {
            let mods = Mods {
                cmd: true,
                ctrl: !cfg!(target_os = "macos"),
                ..Mods::default()
            };
            rt.key(KeyEvent {
                key: Key::Command('s'),
                mods,
            });
            rt.frame(0.1);
            let dirty = |store: &str, path| find(&rt.state, store, path).expect("open").dirty();
            (dirty(&files, PATH), dirty(S, "/A.md"))
        };
        let field = format!("doc/text/{files}/{PATH}");
        rt.update(move |_, tx| tx.focus(field, true));
        rt.frame(0.1);
        assert_eq!(save(&mut rt), (false, true), "the caret's own file");
        rt.update(|_, tx| tx.blur());
        rt.frame(0.1);
        assert_eq!(save(&mut rt), (false, false), "then the tab's");
    }

    #[test]
    fn its_tree_and_its_documents_links_stay_there() {
        let mut app = viewing("one");
        open(&mut app, "/r/OTHER.md");
        assert!(docs(&app, S).is_empty());
        app.nav.view = View::Chat;
        open(&mut app, "/r/OTHER.md");
        assert_eq!(docs(&app, S).len(), 1);
        let pick = Action::OpenFile {
            session: format!("pick:1:{S}"),
            path: PATH.into(),
            line: None,
        };
        assert!(!Docs.act(&pick, &mut app, &mut Tx::default()));
    }

    #[test]
    fn a_link_opens_on_the_documents_machine() {
        let to = |path, to| match file::opened(S, path, to, None) {
            Action::OpenFile { path, .. } => path,
            other => format!("{other:?}"),
        };
        assert_eq!(to("/r/docs/A.md", "/r/docs/../README.md"), "/r/README.md");
        assert_eq!(to("dray://vps/r/A.md", "/r/B.md"), "dray://vps/r/B.md");
        assert_eq!(to("dray://vps/r/A.md", "dray://vps/r/../B.md"), "dray://vps/B.md");
    }
}
