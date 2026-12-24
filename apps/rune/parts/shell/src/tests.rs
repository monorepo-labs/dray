use rune::Tx;
use ui_base::fixture;

use super::*;

/// The world on a 1200px window, after one frame.
fn app() -> App {
    let mut app = App::with_parts(&[&Shell]);
    fixture::world(&mut app);
    resize(&mut app, 1200.0);
    app
}

fn resize(app: &mut App, width: f32) {
    let mut facts = app.window.get();
    facts.size = (width, 800.0);
    facts.reduced_motion = true;
    app.window.set(facts);
    size_panes(app, 0.0, &mut Tx::default());
}

fn width(app: &App) -> f32 {
    app.panes.panel.shown()
}

#[test]
fn the_panels_width_is_its_sessions_own() {
    let mut app = app();
    app.prefs.set("ade.rightPanelWidth.idle", 400.0);
    app.nav.panel = Some(Default::default());
    app.open("done");
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 512.0);
    app.open("idle");
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 400.0);
}

#[test]
fn the_sidebar_outranks_the_panel_and_the_chat_keeps_its_floor() {
    let mut app = app();
    app.open("idle");
    app.nav.panel = Some(Default::default());
    resize(&mut app, 1000.0);
    assert_eq!((app.sidebar_width(), width(&app)), (Some(240.0), 400.0));
    // The width asked for comes back with the room.
    resize(&mut app, 1200.0);
    assert_eq!(width(&app), 512.0);
    // A shut sidebar holds nothing.
    app.prefs.set("ade.sidebarCollapsed", true);
    resize(&mut app, 1000.0);
    assert_eq!(width(&app), 512.0);
}

#[test]
fn the_panel_drags_from_the_edge_facing_the_chat() {
    let mut app = app();
    assert_eq!(app.panes.panel.edge, Edge::Left);
    app.prefs.set("ade.panelSide", "left");
    resize(&mut app, 1200.0);
    assert_eq!(app.panes.panel.edge, Edge::Right);
}

#[test]
fn the_tab_row_starts_at_the_sheet_or_after_the_toggle() {
    let app = app();
    let lead = titlebar::lead(&app);
    assert_eq!(titlebar::row_start(&app, Some(240.0), false), 240.0);
    assert_eq!(titlebar::row_start(&app, None, false), lead);
    // The way back to a hidden task's parent sits between them.
    assert_eq!(titlebar::row_start(&app, Some(240.0), true), lead);
}

/// The panel's width on each of the first frames after `to`, with motion on.
fn frames(app: &mut App, to: Page) -> Vec<f32> {
    app.nav.page = to;
    let mut facts = app.window.get();
    facts.reduced_motion = false;
    app.window.set(facts);
    (1..5)
        .map(|n| {
            app.tick(n as f64 / 60.0, &mut Tx::default());
            width(app)
        })
        .collect()
}

#[test]
fn a_task_come_back_to_has_its_own_panel_width_at_once() {
    let mut app = app();
    app.prefs.set("ade.rightPanelWidth.idle", 460.0);
    app.nav.panel = Some(Default::default());
    app.open("idle");
    assert_eq!(frames(&mut app, Page::Task), [460.0; 4]);
    for away in [Page::Settings, Page::NewBot, Page::NewTask] {
        frames(&mut app, away);
        assert_eq!(frames(&mut app, Page::Task), [460.0; 4], "from {away:?}");
    }
    // The issues page keeps a panel of its own, so its width runs to the task's.
    frames(&mut app, Page::Issues);
    assert!(frames(&mut app, Page::Task)[0] > 460.0);
}

#[test]
fn settings_and_new_bot_lie_over_the_page_they_opened_on() {
    let mut app = app();
    app.open("idle");
    app.tick(0.0, &mut Tx::default());
    app.nav.page = Page::Settings;
    app.tick(0.1, &mut Tx::default());
    app.nav.page = Page::NewBot;
    app.tick(0.2, &mut Tx::default());
    assert_eq!(app.nav.main(), Page::Task);
    assert_eq!(task(&app), Some("idle"));
}
