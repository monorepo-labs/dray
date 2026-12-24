//! `useHoverMenu`: a menu that resting on its trigger opens, where the
//! trigger's own click does something else. A pass-by must not open it, so both
//! edges wait a beat.

use std::collections::HashMap;
use std::time::Duration;

use rune::{Side, Tx};
use ui_base::App;
use ui_base::kit::At;

const OPEN: Duration = Duration::from_millis(600);
const SHUT: Duration = Duration::from_millis(200);

/// The two menus that open so, by the id they float under.
pub const PROJECTS: &str = "projects";
pub const SPACES: &str = "spaces";

#[derive(Default)]
struct Hover {
    /// Moves with every edge, so a timer can tell it was overtaken.
    turn: u64,
    /// Somebody clicking through picks is not asking for the list, so a click
    /// holds it shut until the pointer leaves and comes back.
    clicked: bool,
    /// Resting opened it, so it takes no focus from a draft being typed.
    rested: bool,
}

#[derive(Default)]
struct Hovers(HashMap<&'static str, Hover>);

fn hover<'a>(app: &'a mut App, menu: &'static str) -> &'a mut Hover {
    app.part_mut::<Hovers>().0.entry(menu).or_default()
}

fn turned(app: &mut App, menu: &'static str) -> u64 {
    let hover = hover(app, menu);
    hover.turn += 1;
    hover.turn
}

/// Whether the open menu was opened by resting on it.
pub fn rested(app: &App, menu: &str) -> bool {
    app.part::<Hovers>()
        .and_then(|h| h.0.get(menu))
        .is_some_and(|h| h.rested)
}

/// Where a menu's trigger is, and the side it opens on.
pub fn at(trigger: &str, side: Side) -> At {
    At::Key(trigger.into(), side)
}

/// The pointer came onto the trigger, or left it.
pub fn over_trigger(app: &mut App, menu: &'static str, at: At, on: bool) {
    let turn = turned(app, menu);
    if !on {
        hover(app, menu).clicked = false;
        return shut_later(app, menu, turn);
    }
    if hover(app, menu).clicked {
        return;
    }
    app.after(OPEN, move |app, _| {
        if hover(app, menu).turn == turn && app.menu(menu).is_none() {
            hover(app, menu).rested = true;
            app.open_menu(menu, at);
        }
    });
}

/// The pointer came onto the open menu, or left it.
pub fn over_menu(app: &mut App, menu: &'static str, on: bool) {
    let turn = turned(app, menu);
    if !on {
        shut_later(app, menu, turn);
    }
}

fn shut_later(app: &mut App, menu: &'static str, turn: u64) {
    app.after(SHUT, move |app, _| {
        // One the keyboard opened stays for the keyboard to shut.
        if hover(app, menu).turn == turn && hover(app, menu).rested {
            shut(app, menu);
        }
    });
}

/// The trigger was clicked, which is the caller's to answer.
pub fn clicked(app: &mut App, menu: &'static str) {
    turned(app, menu);
    hover(app, menu).clicked = true;
    shut(app, menu);
}

/// Opened from the keyboard, so it takes the focus.
pub fn open_by_key(app: &mut App, menu: &'static str, at: At, _tx: &mut Tx) {
    turned(app, menu);
    hover(app, menu).rested = false;
    app.open_menu(menu, at);
}

pub fn shut(app: &mut App, menu: &str) {
    if app.menu(menu).is_some() {
        app.menu = None;
    }
}
