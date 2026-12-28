//! The window's frame: the titlebar, the sidebar's column, the sheet the main
//! column is drawn on, and the panel beside it (`AppShell.tsx`, and the header
//! and `AppShell` props in `App.tsx`).
//!
//! It knows no part by name. Each piece is a [`Place`] it asks the app for, laid
//! out by `ui_kit::frame`, which Settings and split cards draw with too.

mod branch;
mod titlebar;

use std::time::Duration;

use rune::{Anim, El, KeyEvent, Tx, col, el};
use ui_base::kit::frame::{AppShell, CONTROLS_TRAIL, Panel};
use ui_base::resize::{Edge, handle};
use ui_base::store::terminals::NEW_TASK_ROW;
use ui_base::{App, Page, Part, Place, SIDEBAR_WIDTH, Shortcut, View, over_backdrop, pressed};
use ui_splits::groups;

pub struct Shell;

#[derive(Default)]
struct State {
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
        app.part_mut::<branch::State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Frame => Some(frame(app)),
            Place::Branch(session) => branch::of(app, session),
            _ => None,
        }
    }

    fn frame(&self, clock: f64, app: &mut App, tx: &mut Tx) -> bool {
        remember(app);
        size_panes(app, clock, tx)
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

/// Whether a view stays mounted once it is left. A terminal rests its shell when
/// it goes, and Files starts and stops its reads on mounting, as a bot's pick of
/// Files does. Issues and Pulls are left out alike: they poll while mounted.
fn keeps(view: View) -> bool {
    !matches!(view, View::Terminal | View::Files | View::Pick)
}

/// Notes what is up, for [`main_column`] to keep once it is not.
fn remember(app: &mut App) {
    let (up, view, row) = (!paged(app.nav.main()), view(app), row(app).to_string());
    let run = app.runs.lit(&row).is_some();
    let state = app.part_mut::<State>();
    if state.row != row {
        (state.row, state.views) = (row, Vec::new());
    }
    // A subagent's view with none lit draws the chat, under the real one's own keys.
    state.views.retain(|v| *v != View::Run || run);
    if up && keeps(view) && !state.views.contains(&view) {
        state.views.push(view);
    }
}

fn size_panes(app: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let facts = app.window.get();
    let key = match task(app) {
        Some(id) => format!("ade.rightPanelWidth.{id}"),
        None => "ade.rightPanelWidth".into(),
    };
    let sidebar = app.sidebar_width().is_some();
    let panel = app.nav.panel.is_some();
    app.panes.sidebar.widen = app.unfolded;
    app.panes.panel.edge = if panel_left(app) { Edge::Right } else { Edge::Left };
    // The new task has none, so the next task's comes up at its own width.
    let mounted = app.nav.main() != Page::NewTask;
    let on_screen = ((SIDEBAR_WIDTH, sidebar), mounted.then_some((key.as_str(), panel)));
    let rail = app.rail();
    let moved = app.panes.tick(&app.prefs, facts, on_screen, clock, tx);
    let turned = rail != app.rail();
    if turned {
        // The rail's foot slides in and out on its own.
        tx.animated();
    } else if moved {
        // The spring here is the motion; the layout's own would chase it.
        tx.instant();
    }
    moved || turned
}

fn frame(app: &App) -> El {
    let look = app.look();
    let page = app.nav.main();
    let facts = app.window.get();
    let sidebar = app.sidebar_width();
    let session = task(app);
    let header = titlebar::titlebar(app, sidebar);

    let composing = page == Page::NewTask && view(app) == View::Chat;
    let welcome = composing.then(|| app.draw(Place::Welcome)).flatten();
    let welcomes = welcome.is_some();
    let centered = composing && !welcomes;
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
    shell.corner = app.sheet_corner();
    if centered {
        shell.backdrop = app.draw(Place::Backdrop(page));
    }
    if shell.backdrop.is_some() {
        shell.main = over_backdrop(shell.main);
    }
    // Each of a grid's panes has its own.
    let grid = session.is_some_and(|id| groups::active(app).is_some_and(|grid| grid.holds(id)));
    if !centered && !paged(page) && view(app) == View::Chat && !grid {
        shell.backdrop = app.draw(Place::ChatBackdrop(session));
    }
    if let Some(id) = session {
        shell.share = app.panes.share;
        let cards = |left| (0..).map_while(move |n| app.draw(Place::SplitCards(id, left, n)));
        shell.beside = [true, false].map(|left| cards(left).collect());
    }
    let content = match session {
        Some(id) => app.draw(Place::RightPanel(id)),
        None => app.draw(Place::PagePanel(page)),
    };
    let open = match session {
        Some(_) => app.nav.panel.is_some(),
        None => content.is_some(),
    };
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
    shell
        .build(look, facts.size.0, sidebar.unwrap_or(0.0))
        .key("frame")
        // A pane's bounds are a share of the window, so it gives ground with it.
        .on_layout_any(|_, tx| tx.wake_after(Duration::ZERO))
}

/// The page or view on screen, over the row's other views the reader has been
/// on, hidden and not gone: each keeps its scroll place for the way back.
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
    // A page of its own, or what stands in for the new task's chat, which has no
    // transcript to draw.
    let whole = if centered || paged(page) {
        Some((format!("page/{page:?}"), app.draw(Place::Page(page))))
    } else {
        welcome.map(|welcome| ("welcome".into(), Some(welcome)))
    };
    let chat = !centered && !paged(page) && view == View::Chat;
    let here = whole.is_none().then_some(view);
    let mut layers = Vec::new();
    let views = kept.views.iter().filter(|_| kept.row == row).copied();
    let views = views.filter(|v| Some(*v) != here && !(row == NEW_TASK_ROW && *v == View::Chat));
    for each in views.chain(here) {
        // What a session has open in these goes with it. The rest key what they hold themselves.
        let key = match each {
            View::Changes | View::Files | View::Run | View::Pick => format!("view/{each:?}/{row}"),
            _ => format!("view/{each:?}"),
        };
        let on = Some(each) == here;
        layers.push(layer(key, on).children(draw(Place::View(each, row), on)));
    }
    layers.extend(whole.map(|(key, page)| layer(key, true).children(page)));
    // Straight in the column, as React's are: a card over the composer takes at
    // most a share of its height, which a wrapper as tall as they are has not got.
    let foot = chat.then(|| {
        let above = app.draw_all(Place::AboveComposer(task(app)));
        above.into_iter().chain(app.draw(Place::Composer(task(app))))
    });
    let over = centered.then(|| app.draw(Place::Over(page))).flatten();
    // Rune fades what leaves; a page gives way at once.
    col()
        .child_exit_motion(Anim::INSTANT)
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
                .child_exit_motion(Anim::INSTANT)
                .children(layers),
        )
        .children(foot.into_iter().flatten())
        .children(over.map(|over| {
            let all = Some(0.0);
            el().key("over").pin(all, all, all, all).child(over)
        }))
}

#[cfg(test)]
mod tests;
