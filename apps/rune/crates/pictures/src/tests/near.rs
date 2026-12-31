//! `lib/pictureRoot.test.ts`. Its `rowShift` and `carriedHeight` cases are what
//! Rune's own scroll anchoring does, proven in the last two tests here.

use rune::{Env, GrowthSpec, Runtime, ScrollSpec, col, el};
use ui_base::App;

use super::*;
use crate::load::tests::{fixture, frames, on_screen};
use crate::{MediaSet, Picture, proof_image};

#[test]
fn gap_is_0_for_a_box_overlapping_the_view_edges_included() {
    assert_eq!(gap((50.0, 150.0), (100.0, 900.0)), 0.0);
    assert_eq!(gap((900.0, 1200.0), (100.0, 900.0)), 0.0);
}

#[test]
fn gap_measures_from_the_nearer_edge_above_and_below() {
    assert_eq!(gap((-400.0, -100.0), (100.0, 900.0)), 200.0);
    assert_eq!(gap((1300.0, 1600.0), (100.0, 900.0)), 400.0);
}

#[test]
fn near_reaches_two_of_the_scrollers_heights_never_its_width() {
    let root = [0.0, 0.0, 960.0, 646.0];
    let at = |y| place([0.0, y, 100.0, 50.0], root, View::Unreported).0;
    assert_eq!(at(0.0), View::Visible);
    assert_eq!(at(646.0 + 1292.0), View::Near);
    assert_eq!(at(646.0 + 1293.0), View::Far);
    assert_eq!(at(-50.0 - 1292.0), View::Near);
    assert_eq!(at(-50.0 - 1293.0), View::Far);
}

#[test]
fn a_pane_of_no_height_freezes_what_was_seen_or_near() {
    let shut = [0.0, 0.0, 960.0, 0.0];
    let now = |was| place([0.0, 0.0, 100.0, 50.0], shut, was).0;
    assert_eq!(now(View::Visible), View::Hidden);
    assert_eq!(now(View::Near), View::Hidden);
    assert_eq!(now(View::Hidden), View::Hidden);
    assert_eq!(now(View::Far), View::Far);
    assert_eq!(now(View::Unreported), View::Unreported);
}

/// Thirty rows of 100, the third holding a picture whose size nobody knows.
fn chat(app: &App) -> El {
    let root = Root::new("chat");
    let list = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        30,
        100.0,
        |_: &App, i| format!("row-{i}").into(),
        |app: &App, i| {
            let row = col().w_full().child(el().key(format!("mark-{i}")).h(100.0));
            if i != 2 {
                return row;
            }
            let picture = Picture::file(fixture("wide.png"));
            row.child(proof_image(
                app,
                "p",
                Some(&Root::new("chat")),
                &picture,
                &MediaSet::default(),
                || None,
            ))
        },
    );
    let _ = app;
    let scroller = col()
        .key("chat")
        .scroll(ScrollSpec::default())
        .size(600.0, 300.0)
        .child(list);
    watch_scroller(scroller, &root)
}

/// The same, in one row taller than the window.
fn tall_row(app: &App) -> El {
    let root = Root::new("chat");
    let mark = |i: usize| el().key(format!("mark-{i}")).h(100.0);
    let picture = Picture::file(fixture("wide.png"));
    let drawn = proof_image(app, "p", Some(&root), &picture, &MediaSet::default(), || None);
    let row = col()
        .w_full()
        .children((0..3).map(mark))
        .child(drawn)
        .children((3..30).map(mark));
    let scroller = col()
        .key("chat")
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .size(600.0, 300.0)
        .child(row);
    watch_scroller(scroller, &root)
}

/// Scrolls past the picture before its size is known, learns it, and checks the
/// row being read has not moved.
fn holds_still(view: fn(&App, &mut rune::Cx<App>) -> El, mark: &str) {
    let mut app = App::bare();
    // Its size comes from the server, which answers only later.
    app.part_mut::<Pictures>().hold_reads(true);
    let mut rt = Runtime::new(app, view, (600.0, 300.0), Env::new(true, 1.0));
    frames(&mut rt, 3);
    rt.wheel(300.0, 150.0, -800.0);
    frames(&mut rt, 90);
    let before = rt.presented(mark).expect("the row being read is drawn").0;
    assert!(before[1] < 300.0 && before[1] > -100.0, "{before:?}");
    on_screen(&mut rt, |app| {
        app.part_mut::<Pictures>().sizes.note(&fixture("wide.png"), 1600, 1000);
        app.part_mut::<Pictures>().touch();
    });
    frames(&mut rt, 30);
    let after = rt.presented(mark).expect("and still is").0;
    assert!((after[1] - before[1]).abs() < 1.0, "moved from {before:?} to {after:?}");
}

#[test]
fn a_picture_growing_in_a_row_above_the_view_moves_nothing() {
    holds_still(|app, _| chat(app), "mark-9");
}

#[test]
fn a_picture_growing_above_the_view_inside_a_tall_row_moves_nothing() {
    holds_still(|app, _| tall_row(app), "mark-9");
}

/// As the window over a running turn draws its rows: laid out under all that came before,
/// and moved `up` by as much.
fn moved_up(app: &App, up: f32) -> El {
    let root = Root::new("chat");
    let picture = Picture::file(fixture("wide.png"));
    let drawn = proof_image(app, "p", Some(&root), &picture, &MediaSet::default(), || None);
    let rows = col().absolute(0.0, 0.0).w_full().pt(3000.0).offset(0.0, -up);
    let window = el().w_full().h(300.0).clip_rounded(0.0).child(rows.child(drawn));
    let scroller = col().key("chat").scroll(ScrollSpec::default()).size(600.0, 300.0);
    watch_scroller(scroller.child(window), &root)
}

#[test]
fn a_picture_is_where_it_is_drawn_not_where_it_is_laid_out() {
    let drawn = |view: fn(&App, &mut rune::Cx<App>) -> El| {
        let mut rt = Runtime::new(App::bare(), view, (600.0, 300.0), Env::new(true, 1.0));
        frames(&mut rt, 10);
        load::shown(&rt.state, &fixture("wide.png")).image.is_some()
    };
    assert!(drawn(|app, _| moved_up(app, 3000.0)), "in view");
    assert!(!drawn(|app, _| moved_up(app, 0.0)), "far under it");
}

#[test]
fn a_subagents_picture_has_no_scroller_to_wait_for() {
    let event = |subagent: ui_base::Value| {
        let event = ui_base::json!({
            "id": "e", "seq": 0, "sessionId": "of-the-log", "harness": "claude_code", "ts": "2026-01-01T00:00:00Z",
            "subagent": subagent, "payload": { "type": "user_message", "text": "" },
        });
        serde_json::from_value::<AgentEvent>(event).unwrap()
    };
    assert_eq!(Root::of("s", &event(ui_base::Value::Null)), Some(Root::chat("s")));
    assert_eq!(Root::of("s", &event(ui_base::json!({ "id": "a" }))), None);
}

/// The first copy laid out in a taller window says so for those that did not move.
#[test]
fn a_taller_window_judges_what_stayed_where_it_was() {
    let mut app = App::bare();
    app.window.set(ui_base::WindowFacts {
        size: (600.0, 100.0),
        ..app.window.get()
    });
    frame(&mut app);
    let window = Root::window();
    let picture = crate::Picture::file(crate::load::tests::fixture("wide.png"));
    load::mount(&mut app, &picture, "stays", Some(&window), View::Unreported, false);
    load::laid_out(&mut app, "stays", [0.0, 700.0, 100.0, 100.0]);
    let drawn = |app: &App| load::shown(app, &picture.key).image.is_some();
    assert!(!drawn(&app));
    app.window.set(ui_base::WindowFacts {
        size: (600.0, 800.0),
        ..app.window.get()
    });
    assert!(frame(&mut app));
    assert!(drawn(&app));
}
