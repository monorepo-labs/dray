//! The left column: the four ways in, the bots' inbox, and the task list
//! (`Sidebar.tsx`). The order of the rows is `ui_store::order`'s.
//!
//! Still to do: the icon rail, drafts, the project filter and spaces, pull
//! request marks, dragging bots, jump badges (PARTS.md, "sidebar").

mod bots;
mod list;
mod menu;
mod row;

use rune::{El, KeyEvent, TextEdit, Tx, col, icon, row as hrow, text};
use ui_base::icons::dray;
use ui_base::kit::{focus_ring, grow, kbd, list_row};
use ui_base::{App, Page, Part, Place, Shortcut, fade, keycaps, pressed, type_};

pub struct Sidebar;

/// What only the sidebar remembers.
#[derive(Default)]
struct State {
    /// The settled list is up in place of the live one.
    settled: bool,
    search: Option<TextEdit>,
    /// The row under the pointer, which draws its buttons.
    hovered: Option<String>,
    /// Delete was pressed once, on this session's menu.
    armed: Option<String>,
}

impl Part for Sidebar {
    fn id(&self) -> &'static str {
        "sidebar"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<State>();
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Sidebar => Some(sidebar(app)),
            Place::Overlay => {
                menu::float(app);
                None
            }
            _ => None,
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        let step = is(Shortcut::SessionNext) as isize - is(Shortcut::SessionPrev) as isize;
        if step != 0 {
            list::walk(app, step, tx);
        } else if is(Shortcut::Search) {
            list::open_search(app, tx);
        } else if is(Shortcut::SessionNew) {
            app.nav.page = Page::NewTask;
        } else if is(Shortcut::IssuesOpen) {
            app.nav.page = Page::Issues;
        } else if is(Shortcut::PullsOpen) {
            app.nav.page = Page::Pulls;
        } else {
            return false;
        }
        true
    }
}

fn state(app: &App) -> &State {
    app.part::<State>().expect("made in init")
}

fn sidebar(app: &App) -> El {
    let strip = col().px(8.0).pt(12.0).gap(1.0).children([
        way_in(
            app,
            "New Task",
            &dray::NEW_TASK,
            Some(Shortcut::SessionNew),
            Page::NewTask,
        ),
        way_in(app, "Issues", &dray::ISSUES, Some(Shortcut::IssuesOpen), Page::Issues),
        way_in(
            app,
            "Pull requests",
            &dray::PULLS,
            Some(Shortcut::PullsOpen),
            Page::Pulls,
        ),
        way_in(app, "New bot", &dray::NEW_BOT, None, Page::NewBot),
    ]);
    col()
        .key("sidebar")
        .role("navigation")
        .label("Tasks")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(strip)
        .children(bots::bots(app))
        .child(list::header(app))
        .children(list::search(app))
        .child(list::list(app))
        .children(app.draw(Place::SidebarFoot))
}

/// One of the four rows at the top, drawn as an unselected session row is.
fn way_in(app: &App, name: &'static str, glyph: &'static rune::Icon, shortcut: Option<Shortcut>, page: Page) -> El {
    let look = app.look();
    // New Task is a verb rather than a place, so it is never lit.
    let on = app.nav.page == page && matches!(page, Page::Issues | Page::Pulls);
    let ink = if on {
        look.c.foreground
    } else {
        fade(look.c.foreground, 0.8)
    };
    let caps = shortcut.map(|s| keycaps(app, s)).unwrap_or_default();
    list_row(look, format!("way/{name}"), on)
        .label(name)
        .px(6.0)
        .gap(4.0)
        .child(icon(glyph, 16.0).color(ink).dim(0.8))
        .child(text(name).font(type_::medium(type_::UI)).color(ink))
        .child(grow())
        .child(hrow().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))))
        .on_press(move |app: &mut App| app.nav.page = page)
}

/// A focusable list row whose child buttons do not press it.
fn pressable(app: &App, e: El) -> El {
    focus_ring(app.look(), e)
}
