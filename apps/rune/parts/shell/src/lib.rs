//! The window's frame: the titlebar, the sidebar's column, the sheet the main
//! column is drawn on, and the panel beside it (`AppShell.tsx`, and the header
//! and `AppShell` props in `App.tsx`).
//!
//! It knows no part by name. Each piece is a [`Place`] it asks the app for, laid
//! out by `ui_kit::frame`, which Settings and split cards draw with too.

mod branch;
mod titlebar;

use std::cell::Cell;
use std::time::Duration;

use rune::{El, KeyEvent, ScrollSpec, Tx, col, el};
use ui_base::kit::frame::{AppShell, CONTROLS_TRAIL, Panel};
use ui_base::resize::{Edge, handle};
use ui_base::store::terminals::NEW_TASK_ROW;
use ui_base::{App, Page, Part, Place, SIDEBAR_WIDTH, Shortcut, View, over_backdrop, pressed, radius};

pub struct Shell;

/// Where the new task's composer starts, as a share of the window's height. Held
/// there rather than centred, so nothing above it moves as it grows.
const CENTERED: f32 = 0.13;

#[derive(Default)]
struct State {
    /// Whether the last frame had a panel beside a page. Asking draws the panel,
    /// so [`size_panes`] reads what the frame found.
    page_panel: Cell<bool>,
    /// The pages opened so far.
    pages: Vec<Page>,
    /// The titlebar row on screen, and the views opened in it.
    row: String,
    views: Vec<View>,
}

impl Part for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
        app.part_mut::<branch::Copied>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Frame => Some(frame(app)),
            Place::BranchButton { branch, cwd } => Some(branch::button(app, branch, cwd)),
            _ => None,
        }
    }

    fn tick(&self, app: &mut App, tx: &mut Tx) -> bool {
        remember(app);
        let copied = branch::expire(app, tx.clock());
        size_panes(app, tx) | copied
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let toggles = pressed(app, Shortcut::SidebarToggle, key, tx);
        if toggles {
            titlebar::toggle_sidebar(app, tx);
        }
        toggles
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

/// The task on screen.
fn task(app: &App) -> Option<&str> {
    app.nav.session.as_deref().filter(|_| app.nav.main() == Page::Task)
}

fn panel_left(app: &App) -> bool {
    app.prefs.str("ade.panelSide") == Some("left")
}

/// The titlebar row on screen: a task's, or the new task's own. A page's is the
/// task it was opened over.
fn row(app: &App) -> &str {
    match app.nav.main() {
        Page::NewTask => NEW_TASK_ROW,
        _ => app.nav.session.as_deref().unwrap_or_default(),
    }
}

/// The view lit in that row.
fn view(app: &App) -> View {
    match app.nav.main() {
        Page::NewTask => app.new_task_view(),
        _ => app.nav.view,
    }
}

/// Whether what is up in the main column is a page of its own, over any row.
fn paged(page: Page) -> bool {
    matches!(page, Page::Issues | Page::Pulls)
}

/// Whether a page or view stays mounted once it is left. A terminal rests its
/// shell when it goes, and the other two start and stop their reads on mounting,
/// so hidden they would poll on, or come back stale.
fn keeps(page: Page, view: View) -> bool {
    match page {
        Page::Issues => true,
        Page::Pulls => false,
        _ => !matches!(view, View::Terminal | View::Files),
    }
}

/// Notes what is up, for [`main_column`] to keep once it is not.
fn remember(app: &mut App) {
    let (page, view, row) = (app.nav.main(), view(app), row(app).to_string());
    let state = app.part_mut::<State>();
    if state.row != row {
        (state.row, state.views) = (row, Vec::new());
    }
    if !keeps(page, view) {
        return;
    }
    if paged(page) {
        if !state.pages.contains(&page) {
            state.pages.push(page);
        }
    } else if !state.views.contains(&view) {
        state.views.push(view);
    }
}

fn size_panes(app: &mut App, tx: &mut Tx) -> bool {
    let facts = app.window.get();
    let key = match task(app) {
        Some(id) => format!("ade.rightPanelWidth.{id}"),
        None => "ade.rightPanelWidth".into(),
    };
    let sidebar = app.sidebar_width().is_some();
    let panel = match task(app) {
        Some(_) => app.nav.panel.is_some(),
        None => state(app).page_panel.get(),
    };
    app.panes.sidebar.widen = app.unfolded;
    app.panes.panel.edge = if panel_left(app) { Edge::Right } else { Edge::Left };
    // The new task has none, so the next task's comes up at its own width.
    let mounted = app.nav.main() != Page::NewTask;
    let on_screen = ((SIDEBAR_WIDTH, sidebar), mounted.then_some((key.as_str(), panel)));
    let moved = app.panes.tick(&app.prefs, facts, on_screen, tx.clock(), tx);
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
    let centered = page == Page::NewTask && !welcomes && view(app) == View::Chat;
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
    shell.tall = welcomes || paged(page);
    shell.lead = Some(titlebar::lead(app));
    shell.trail = CONTROLS_TRAIL;
    // Only a row lined up with the sheet has a tab on its edge.
    if start == sidebar.unwrap_or(0.0) {
        shell.corner = app.sheet_corner.get();
    }
    if centered {
        shell.backdrop = app.draw(Place::Backdrop(page));
    }
    if shell.backdrop.is_some() {
        shell.main = over_backdrop(shell.main);
    }
    if let Some(id) = session {
        shell.share = app.panes.share;
        shell.beside = [true, false].map(|left| app.draw_all(Place::SplitCards(id, left)));
    }
    let content = match session {
        Some(id) => app.draw(Place::RightPanel(id)),
        None => app.draw(Place::PagePanel(page)),
    };
    let open = match session {
        Some(_) => app.nav.panel.is_some(),
        None => content.is_some(),
    };
    state(app).page_panel.set(open && session.is_none());
    shell.panel = content.map(|content| Panel {
        content: col()
            .w_full()
            .h_full()
            .child(content)
            .child(handle(app, &app.panes.panel, |app| &mut app.panes.panel)),
        width: app.panes.panel.shown(),
        left: panel_left(app),
        open,
    });
    let shell = shell
        .build(look, facts.size.0, sidebar.unwrap_or(0.0))
        .key("frame")
        // A pane's bounds are a share of the window, so it gives ground with it.
        .on_layout_any(|_, tx| tx.wake_after(Duration::ZERO));
    let new_bot =
        (app.nav.page == Page::NewBot).then(|| fill().key("new-bot").children(app.draw(Place::Page(Page::NewBot))));
    col().w_full().h_full().child(shell).children(new_bot)
}

/// Over all of what holds it.
fn fill() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// The page or view on screen, over every other the reader has been on, which
/// are hidden and not gone: each keeps its scroll place for the way back.
fn main_column(app: &App, centered: bool, welcome: Option<El>) -> El {
    let (page, view, row) = (app.nav.main(), view(app), row(app));
    let kept = state(app);
    let layer = |key: String, on: bool| col().key(key).w_full().grow(1.0).min_h(0.0).min_w(0.0).hidden(!on);
    let draw = |place: Place, on: bool| {
        if on {
            return app.draw(place);
        }
        // A menu left open in one off screen would float over the one that is on.
        let floated = app.take_layer();
        let drawn = app.draw(place);
        app.take_layer();
        app.float(|layer| *layer = floated);
        drawn
    };
    let mut layers = Vec::new();
    for each in [Page::Issues, Page::Pulls] {
        if page == each || kept.pages.contains(&each) {
            let on = page == each;
            layers.push(layer(format!("page/{each:?}"), on).children(draw(Place::Page(each), on)));
        }
    }
    let chat = welcome.is_some() || !paged(page) && view == View::Chat;
    // What stands in for the new task's chat, which has no transcript to draw.
    let stand_in = if centered {
        Some(("centered", centered_page(app, page)))
    } else {
        welcome.map(|welcome| ("welcome", welcome))
    };
    let here = (!paged(page) && stand_in.is_none()).then_some(view);
    let views = kept.views.iter().filter(|_| kept.row == row).copied();
    let views = views.filter(|v| Some(*v) != here && !(row == NEW_TASK_ROW && *v == View::Chat));
    for each in views.chain(here) {
        // What a session has open in these goes with it. The rest key what they hold themselves.
        let key = match each {
            View::Changes | View::Files | View::Run => format!("view/{each:?}/{row}"),
            _ => format!("view/{each:?}"),
        };
        let on = Some(each) == here;
        layers.push(layer(key, on).children(draw(Place::View(each, row), on)));
    }
    layers.extend(stand_in.map(|(key, page)| layer(key.into(), true).child(page)));
    let foot = col().key("composer").w_full();
    let foot = match task(app) {
        _ if !chat || centered => None,
        Some(id) => Some(
            foot.children(app.draw_all(Place::AboveComposer(Some(id))))
                .children(app.draw(Place::Composer(Some(id)))),
        ),
        None => Some(foot.children(app.draw(Place::Composer(None)))),
    };
    let over = centered.then(|| app.draw(Place::Over(page))).flatten();
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(
            col()
                .key("layers")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .clip_soft(0.0)
                .children(layers),
        )
        .children(foot)
        .children(over.map(|over| fill().key("over").child(over)))
}

fn centered_page(app: &App, page: Page) -> El {
    col()
        .key("scroll")
        .w_full()
        .h_full()
        .min_h(0.0)
        // Only ever scrolls in a window too short for the composer at its tallest.
        .scroll(ScrollSpec::default())
        .child(el().w_full().h(app.window.get().size.1 * CENTERED))
        .children(app.draw(Place::Page(page)))
        .children(app.draw_all(Place::Foot(page)))
}

#[cfg(test)]
mod tests;
