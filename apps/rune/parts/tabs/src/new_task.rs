//! The New task page's row (`NewTaskTabs`): the page itself, then the coming
//! task's browser pages, and terminals at a machine's home folder. Diff and
//! Files have no task to belong to yet.

use rune::{El, Tx};
use ui_base::kit::Entry;
use ui_base::{App, NEW_TASK_ROW as ROW, TabAct, TerminalPlace, View};

use crate::marks::Mark;
use crate::row::{Item, machines, rows};
use crate::strip::{float_plus, plus, settled, tabs, terminal_entry};
use crate::tab::Wiring;

type MenuItem = ui_base::kit::Item<App>;

const PAGE: &str = "new-task";

pub fn items(app: &App) -> Vec<Item> {
    let on = app.view_of(ROW);
    let mut items = vec![Item {
        closes: false,
        ..Item::new(
            PAGE,
            Mark::NewTask,
            "New task",
            !matches!(on, View::Browser | View::Terminal),
        )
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
    let gone = app.view_of(ROW) == View::Browser && app.tabs(View::Browser, ROW).is_some_and(|t| t.is_empty());
    let items = items(app);
    let lit = items.iter().find(|i| i.active).map(|i| i.key.clone());
    rows(app).remember(ROW, |m| m.saw(&lit));
    let eases = rows(app).easing(ROW);
    let strip = tabs(app, ROW, items, wiring, eases).child(settled(plus(app), eases));
    // The last page closed takes the browser off screen, back to the page.
    strip.children(gone.then(|| {
        rune::el()
            .key("new-task/gone")
            .size(0.0, 0.0)
            .on_layout_tx(|app: &mut App, _: [f32; 4], _: &mut Tx| app.set_view(ROW, View::Chat))
    }))
}

fn pick(app: &mut App, key: &str, tx: &mut Tx) {
    let view = items(app).into_iter().find(|i| i.key == key).and_then(|i| i.view);
    app.set_view(ROW, view.unwrap_or(View::Chat));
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
    // The last shell gone, its view goes with it; the browser's own is kept in `strip`.
    let left = app
        .tabs(View::Terminal, ROW)
        .is_some_and(|t| t.iter().any(|t| t.active));
    if item.view == Some(View::Terminal) && item.active && !left {
        app.set_view(ROW, View::Chat);
    }
}

/// Closes the terminal or page on screen. False on the page itself.
pub fn close_lit(app: &mut App, tx: &mut Tx) -> bool {
    if !matches!(app.view_of(ROW), View::Browser | View::Terminal) {
        return false;
    }
    if let Some(item) = items(app).into_iter().find(|i| i.active && i.closes) {
        close(app, &item.key, tx);
    }
    true
}

pub fn new_page(app: &mut App, tx: &mut Tx) {
    app.set_view(ROW, View::Browser);
    app.tab(ROW, TabAct::NewPage, tx);
}

fn open(app: &mut App, place: &TerminalPlace, tx: &mut Tx) {
    if let TerminalPlace::Machine { server } = place {
        app.set_view(ROW, View::Terminal);
        app.tab(
            ROW,
            TabAct::NewTerminal {
                server,
                home: true,
                task: None,
            },
            tx,
        );
    }
}

fn menu(app: &App) {
    let list = machines(app)
        .map(|m| terminal_entry(app, &TerminalPlace::Machine { server: m.into() }, open))
        .collect();
    let browser = MenuItem::new("Browser")
        .lead(Mark::Globe.in_menu(app))
        .on_select(new_page);
    let terminal = MenuItem::new("Terminal")
        .lead(Mark::Terminal.in_menu(app))
        .submenu(list);
    float_plus(app, vec![Entry::from(browser), Entry::from(terminal)], false);
}
