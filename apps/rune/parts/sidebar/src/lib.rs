//! The left column: the four ways in, the bots' inbox, and the task list
//! (`Sidebar.tsx`). The order of the rows is `ui_store::order`'s.
//!
//! Still to do: drafts, pull request marks, jump badges on the task rows
//! (PARTS.md, "sidebar-list").

mod bots;
mod dots;
mod filter;
mod hover;
mod list;
mod menu;
mod rail;
mod row;
mod scope;
mod spaces;
mod swipe;

use rune::{El, KeyEvent, Side, TextEdit, Tx, col, icon, row as hrow, text};
use serde_json::Value;
use ui_base::icons::dray;
use ui_base::kit::{focus_ring, grow, kbd, list_row};
use ui_base::store::Read;
use ui_base::{Action, App, Page, Part, Place, Shortcut, fade, keycaps, pressed, type_};

use crate::scope::Scope;
use crate::swipe::{HAS_SWIPE, swipeable};

pub struct Sidebar;

/// What only the sidebar remembers.
#[derive(Default)]
struct State {
    /// The settled list is up in place of the live one.
    settled: bool,
    search: Option<TextEdit>,
    /// The empty search lost its focus, and closes once the pointer is let go.
    fold: bool,
    /// The row under the pointer, which draws its buttons.
    hovered: Option<String>,
    /// Delete was pressed once, on this session's menu.
    armed: Option<String>,
    /// A bot's row being dragged.
    held: Option<bots::Held>,
    /// That drag was let go, so the press it ends in opens nothing.
    dropped: bool,
    /// The bots' order is on its way to their servers.
    placing: bool,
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
                bots::float(app);
                filter::float(app);
                None
            }
            Place::SpaceSwitcher => spaces::switcher(app),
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
        } else if is(Shortcut::FilterPrev) || is(Shortcut::FilterNext) {
            if Scope::of(app).first().is_none() {
                return false;
            }
            let delta = is(Shortcut::FilterNext) as isize * 2 - 1;
            filter::step(app, delta, tx);
        } else if is(Shortcut::SessionNew) {
            app.act(Action::Go(Page::NewTask), tx);
        } else if is(Shortcut::IssuesOpen) {
            app.nav.page = Page::Issues;
        } else if is(Shortcut::PullsOpen) {
            app.nav.page = Page::Pulls;
        } else {
            return false;
        }
        true
    }

    fn jump_rows(&self, app: &App) -> Option<Vec<String>> {
        Some(list::ordered(app))
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        if name == "session_changed" && payload["archived"] == true {
            filter::forget(app, payload["sessionId"].as_str().unwrap_or_default());
        }
        // The stream moves none of what follows, and never stops.
        if name == "agent_event" {
            return;
        }
        // Whatever moved a session, a project or the reader, what is on screen
        // must be in the space.
        filter::keep_in_space(app, tx);
    }

    fn landed(&self, _read: &Read, app: &mut App, tx: &mut Tx) {
        filter::keep_in_space(app, tx);
    }

    fn released(&self, app: &mut App, _tx: &mut Tx) {
        list::fold_search(app);
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::Follow(path) => filter::follow(app, path),
            Action::Open(id) if !filter::may_show(app, id) => app.act(Action::Go(Page::NewTask), tx),
            // The settled list has no bots' chats, so opening one leaves it.
            Action::OpenBot(_) => {
                app.part_mut::<State>().settled = false;
                return false;
            }
            Action::Open(id) => {
                tx.scroll_into_view(row::row_key(id));
                return false;
            }
            _ => return false,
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
    let column = col()
        .key("sidebar")
        .role("navigation")
        .label("Tasks")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(strip)
        .children(bots::bots(app));
    let column = if app.rail() {
        column.children(rail::below(app))
    } else {
        column
            .children(list::header(app))
            .children(list::search(app))
            .child(list::list(app))
            .children(app.draw(Place::SidebarFoot))
    };
    if HAS_SWIPE { swipeable(column) } else { column }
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
    let e = list_row(look, format!("way/{name}"), on)
        .label(name)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::Go(page), tx));
    // The filled icons sit at 80% beside a label and at full strength alone.
    if app.rail() {
        return e
            .px(12.0)
            .child(icon(glyph, 16.0).color(ink))
            .help(name)
            .help_keys(caps)
            .help_side(Side::Right);
    }
    e.px(6.0)
        .gap(4.0)
        .child(icon(glyph, 16.0).color(ink).dim(0.8))
        .child(text(name).font(type_::medium(type_::UI)).color(ink))
        .child(grow())
        .child(hrow().gap(4.0).children(caps.iter().map(|cap| kbd(look, cap))))
}

/// A focusable list row whose child buttons do not press it.
fn pressable(app: &App, e: El) -> El {
    focus_ring(app.look(), e)
}
