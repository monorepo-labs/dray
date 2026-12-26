//! The strip's chords: by position, a step along, close, reopen, a new page.

use rune::{KeyEvent, Tx};
use ui_base::{App, Page, Shortcut, View, pressed};

use crate::row::{Item, row};
use crate::{acts, new_task};

/// By position, and 9 the last: every browser's numbering.
fn at(slot: usize, items: &[Item]) -> Option<usize> {
    if slot == 8 {
        items.len().checked_sub(1)
    } else {
        Some(slot)
    }
}

/// A step along, wrapping at the ends the way a browser's does.
fn step(items: &[Item], by: i64) -> Option<usize> {
    let lit = items.iter().position(|i| i.active).map_or(-1, |i| i as i64);
    (!items.is_empty()).then(|| (lit + by).rem_euclid(items.len() as i64) as usize)
}

/// "Go to tab" on the digit at `slot`. Past the row's end it is taken all the same.
pub fn pick(slot: usize, app: &mut App, tx: &mut Tx) -> bool {
    let on = app.nav.page != Page::NewTask && row(app).is_some();
    if on {
        acts::press_at(app, |items| at(slot, items), tx);
    }
    on
}

pub fn key(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    let is = |app: &App, s| pressed(app, s, key, tx);
    if app.nav.page == Page::NewTask {
        if !new_task::up(app) {
            return false;
        }
        if is(app, Shortcut::TabClose) {
            return new_task::close_lit(app, tx);
        }
        if is(app, Shortcut::BrowserNewTab) {
            new_task::new_page(app, tx);
            return true;
        }
        return false;
    }
    let Some(row) = row(app) else { return false };
    if is(app, Shortcut::BrowserNewTab) {
        acts::new_page(app, tx);
    } else if is(app, Shortcut::TabPrev) {
        acts::press_at(app, |items| step(items, -1), tx);
    } else if is(app, Shortcut::TabNext) {
        acts::press_at(app, |items| step(items, 1), tx);
    } else if is(app, Shortcut::TabReopen) {
        acts::reopen(app, tx);
    } else if is(app, Shortcut::TabClose) {
        // On Chat there is nothing to close, so the chord is left to a pane.
        let on_chat = row.lit_task().is_none() && app.view_of(&row.id) == View::Chat;
        return acts::close_lit(app, tx) || !on_chat;
    } else {
        return false;
    }
    true
}
