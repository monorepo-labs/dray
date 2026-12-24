//! The window's frame: the titlebar, the sidebar's column, the sheet the main
//! column is drawn on, and the panel beside it (`AppShell.tsx`, and the header
//! and `AppShell` props in `App.tsx`).
//!
//! It knows no part by name. Each piece is a [`Place`] it asks the app for, laid
//! out by `ui_kit::frame`, which Settings and split cards draw with too.

mod branch;
mod titlebar;

use std::time::Duration;

use rune::{El, KeyEvent, ScrollSpec, Tx, col, el};
use ui_base::kit::frame::{AppShell, Panel};
use ui_base::resize::{Edge, handle};
use ui_base::{App, Page, Part, Place, Shortcut, View, pressed, radius};

pub struct Shell;

/// Where the new task's composer starts, as a share of the window's height. Held
/// there rather than centred, so nothing above it moves as it grows.
const CENTERED: f32 = 0.13;

impl Part for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<branch::Copied>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Frame => Some(frame(app)),
            Place::WindowButtons { padded } => titlebar::window_buttons(app, padded),
            Place::BranchButton { branch, cwd } => Some(branch::button(app, branch, cwd)),
            _ => None,
        }
    }

    fn tick(&self, app: &mut App, now: f64, tx: &mut Tx) -> bool {
        let copied = branch::expire(app, now);
        size_panes(app, now, tx) | copied
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        // Settings covers the window, and takes no chord that moves what is under it.
        if app.nav.page != Page::Settings && pressed(app, Shortcut::SidebarToggle, key, tx) {
            titlebar::toggle_sidebar(app, tx);
        } else if pressed(app, Shortcut::Settings, key, tx) {
            app.nav.page = Page::Settings;
        } else {
            return false;
        }
        true
    }
}

/// The task on screen.
fn task(app: &App) -> Option<&str> {
    app.nav.session.as_deref().filter(|_| app.nav.main() == Page::Task)
}

fn panel_left(app: &App) -> bool {
    app.prefs.str("ade.panelSide") == Some("left")
}

/// Whether the right panel is on screen: a task's by its own switch, a page's
/// while something on it is picked.
fn panel_open(app: &App) -> bool {
    match task(app) {
        Some(_) => app.nav.panel.is_some(),
        None => app.draw(Place::PagePanel(app.nav.main())).is_some(),
    }
}

fn size_panes(app: &mut App, now: f64, tx: &mut Tx) -> bool {
    let facts = app.window.get();
    let key = match task(app) {
        Some(id) => format!("ade.rightPanelWidth.{id}"),
        None => "ade.rightPanelWidth".into(),
    };
    let sidebar = app.sidebar_width().is_some();
    let panel = panel_open(app);
    app.panes.panel.edge = if panel_left(app) { Edge::Right } else { Edge::Left };
    // The new task has none, so the next task's comes up at its own width.
    let mounted = app.nav.main() != Page::NewTask;
    let on_screen = (("ade.sidebarWidth", sidebar), mounted.then_some((key.as_str(), panel)));
    let moved = app.panes.tick(&app.prefs, facts, on_screen, now, tx);
    if moved {
        // The spring here is the motion; the layout's own would chase it.
        tx.instant();
    }
    moved
}

fn frame(app: &App) -> El {
    let look = app.look();
    let page = app.nav.main();
    let facts = app.window.get();
    let sidebar = app.sidebar_width();
    let session = task(app);
    app.sheet_corner.set(radius::SHEET);
    let crumb = session.and_then(|id| app.draw(Place::Crumb(id)));
    let start = titlebar::row_start(app, sidebar, crumb.is_some());
    let header = titlebar::titlebar(app, sidebar, crumb);

    let welcome = (page == Page::NewTask).then(|| app.draw(Place::Welcome)).flatten();
    let welcomes = welcome.is_some();
    let centered = page == Page::NewTask && !welcomes && app.nav.view == View::Chat;
    let mut shell = AppShell::new(header, main_column(app, centered, welcome));
    shell.sidebar = sidebar.map(|_| {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            // Clipped apart from the handle, half of which lies outside.
            .children(
                app.draw(Place::Sidebar)
                    .map(|list| col().w_full().grow(1.0).min_h(0.0).clip_soft(0.0).child(list)),
            )
            .child(handle(app, &app.panes.sidebar, |app| &mut app.panes.sidebar))
    });
    shell.tall = welcomes || matches!(page, Page::Issues | Page::Pulls);
    shell.lead = Some(titlebar::lead(app));
    shell.trail = titlebar::TRAIL;
    // Only a row lined up with the sheet has a tab on its edge.
    if start == sidebar.unwrap_or(0.0) {
        shell.corner = app.sheet_corner.get();
    }
    if centered {
        shell.backdrop = app.draw(Place::Behind(page));
    }
    if let Some(id) = session {
        shell.share = app.panes.share;
        shell.beside = [true, false].map(|left| app.draw_all(Place::SplitCards(id, left)));
    }
    let content = match session {
        Some(id) => app.draw(Place::RightPanel(id)),
        None => app.draw(Place::PagePanel(page)),
    };
    shell.panel = content.map(|content| Panel {
        content: col()
            .w_full()
            .h_full()
            .child(content)
            .child(handle(app, &app.panes.panel, |app| &mut app.panes.panel)),
        width: app.panes.panel.shown(),
        left: panel_left(app),
        open: panel_open(app),
    });
    let shell = shell
        .build(look, facts.size.0, sidebar.unwrap_or(0.0))
        .key("frame")
        // A pane's bounds are a share of the window, so it gives ground with it.
        .on_layout_any(|_, tx| tx.wake_after(Duration::ZERO));
    let over = |key: &'static str| {
        let page = app.draw(Place::Page(app.nav.page)).unwrap_or_else(el);
        el().key(key)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(page)
    };
    let window = col().w_full().h_full();
    match app.nav.page {
        // A window of its own, header and list and all. Ours is hidden, not gone:
        // transcripts, scroll places and drafts wait in it.
        Page::Settings => window.child(shell.hidden(true)).child(over("settings")),
        Page::NewBot => window.child(shell).child(over("new-bot")),
        _ => window.child(shell),
    }
}

/// The terminals a new task's tab row holds are kept under this (`NEW_TASK_ROW`).
const NEW_TASK_ROW: &str = "new-task";

fn main_column(app: &App, centered: bool, welcome: Option<El>) -> El {
    let page = app.nav.main();
    if centered {
        let scroller = col()
            .key("centered")
            .w_full()
            .h_full()
            .min_h(0.0)
            // Only ever scrolls in a window too short for the composer at its tallest.
            .scroll(ScrollSpec::default())
            .child(el().w_full().h(app.window.get().size.1 * CENTERED))
            .children(app.draw(Place::Page(page)))
            .children(app.draw(Place::Foot(page)));
        let over = app.draw(Place::Over(page));
        return col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(scroller)
            .children(over.map(|o| {
                el().key("over")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .child(o)
            }));
    }
    let column = col().w_full().h_full().min_h(0.0).min_w(0.0);
    let body = |view: El| col().grow(1.0).min_h(0.0).w_full().clip_soft(0.0).child(view);
    if let Some(welcome) = welcome {
        return column.child(body(welcome)).children(app.draw(Place::Composer(None)));
    }
    let id = match (task(app), page) {
        (Some(id), _) => id,
        (None, Page::NewTask) => NEW_TASK_ROW,
        _ => return app.draw(Place::Page(page)).unwrap_or_else(el),
    };
    let view = app.draw(Place::View(app.nav.view, id)).unwrap_or_else(el);
    if app.nav.view != View::Chat {
        return column.child(view);
    }
    column
        .child(body(view))
        .children(app.draw_all(Place::AboveComposer(Some(id))))
        .children(app.draw(Place::Composer(Some(id))))
}

#[cfg(test)]
mod tests;
