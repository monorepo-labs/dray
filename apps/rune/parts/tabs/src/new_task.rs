//! The New task page's row (`NewTaskTabs`): the page itself, then the coming
//! task's browser pages, and terminals at a machine's home folder. Diff and
//! Files have no task to belong to yet.

use rune::{El, Tx};
use ui_base::kit::Entry;
use ui_base::{Action, App, Engine, NEW_TASK_ROW as ROW, Page, TabAct, TermAct, TerminalPlace, View};

use crate::marks::Mark;
use crate::row::{Item, machines, rows};
use crate::strip::{float_plus, plus, settled, tabs, terminal_entry};
use crate::tab::Wiring;
use crate::terminals;

type MenuItem = ui_base::kit::Item<App>;

const PAGE: &str = "new-task";

/// Whether the page is up. A new bot that greets has its own instead, with no row.
pub fn up(app: &App) -> bool {
    let bot = |id: &String| app.store.bots.iter().find(|b| b.id == *id);
    let greets = |b: &ui_base::dray_core::bots::Bot| !b.greeting.is_empty() || b.welcome.is_some();
    app.nav.page == Page::NewTask && !app.nav.new_bot.as_ref().and_then(bot).is_some_and(greets)
}

/// What the page shows. A lit terminal wins, as its part draws over the page
/// while there is one, and one closed from elsewhere gives the page back.
fn on(app: &App) -> View {
    match app.view_of(ROW) {
        _ if app.store.terminals.lit(ROW).is_some() => View::Terminal,
        View::Browser => View::Browser,
        _ => View::Chat,
    }
}

/// Puts the page or its browser on screen, which takes the lit terminal off it.
fn show(app: &mut App, view: View, tx: &mut Tx) {
    app.set_view(ROW, view);
    if view != View::Terminal {
        app.act(Action::Terminal(TermAct::Unlight(ROW.into())), tx);
    }
}

pub fn items(app: &App) -> Vec<Item> {
    let on = on(app);
    let mut items = vec![Item {
        closes: false,
        ..Item::new(PAGE, Mark::NewTask, "New task", on == View::Chat)
    }];
    for view in [View::Browser, View::Terminal] {
        let kept = app.tabs(view, ROW).unwrap_or_default();
        items.extend(kept.into_iter().map(|t| Item::theirs(t, view, on == view)));
    }
    items
}

pub fn strip(app: &App) -> El {
    menu(app);
    let wiring = Wiring {
        pick,
        close,
        arranged: false,
    };
    let items = items(app);
    let lit = items.iter().find(|i| i.active).map(|i| i.key.clone());
    rows(app).remember(ROW, |m| m.saw(&lit));
    let eases = rows(app).easing(ROW);
    tabs(app, ROW, items, wiring, eases).child(settled(plus(app), eases))
}

/// The last page closed takes the browser off screen, back to the page.
pub fn tick(app: &mut App) -> bool {
    let up = up(app) && on(app) == View::Browser;
    let gone = up && app.tabs(View::Browser, ROW).is_some_and(|t| t.is_empty());
    if gone {
        app.set_view(ROW, View::Chat);
    }
    gone
}

fn pick(app: &mut App, key: &str, tx: &mut Tx) {
    let view = items(app).into_iter().find(|i| i.key == key).and_then(|i| i.view);
    show(app, view.unwrap_or(View::Chat), tx);
    if view.is_some() {
        app.tab(ROW, TabAct::Pick(key), tx);
    }
}

fn close(app: &mut App, key: &str, tx: &mut Tx) {
    let items = items(app);
    let Some(item) = items.iter().find(|i| i.key == key && i.closes) else {
        return;
    };
    app.tab(ROW, TabAct::Close(key), tx);
    // Closing the lit shell goes back to the page; the browser's own last page is `tick`'s.
    if item.view == Some(View::Terminal) && item.active {
        app.set_view(ROW, View::Chat);
    }
}

/// Closes the terminal or page on screen. False on the page itself.
pub fn close_lit(app: &mut App, tx: &mut Tx) -> bool {
    if on(app) == View::Chat {
        return false;
    }
    if let Some(item) = items(app).into_iter().find(|i| i.active && i.closes) {
        close(app, &item.key, tx);
    }
    true
}

pub fn new_page(app: &mut App, tx: &mut Tx) {
    show(app, View::Browser, tx);
    app.tab(ROW, TabAct::NewPage, tx);
}

fn open(app: &mut App, place: &TerminalPlace, tx: &mut Tx) {
    show(app, View::Terminal, tx);
    terminals::open(app, ROW, place, tx);
}

fn menu(app: &App) {
    let list = machines(app)
        .into_iter()
        .map(|server| terminal_entry(app, &TerminalPlace::Machine { server }, open))
        .collect();
    let browser = Engine::here(app).then(|| {
        let item = MenuItem::new("Browser").lead(Mark::Globe.in_menu(app));
        Entry::from(item.on_select(new_page))
    });
    let terminal = MenuItem::new("Terminal")
        .lead(Mark::Terminal.in_menu(app))
        .submenu(list)
        .submenu_min_width(160.0);
    float_plus(app, browser.into_iter().chain([Entry::from(terminal)]).collect(), false);
}
