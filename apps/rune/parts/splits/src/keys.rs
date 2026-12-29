//! "Focus pane" on a digit, and ⌘W on the focused one.

use rune::{KeyEvent, Tx};
use ui_base::kit::{Caps, digit_caps};
use ui_base::{Action, App, DigitRow, Shortcut, pressed};
use ui_splits::groups;

/// The caps that reach pane `digit`.
pub fn caps(app: &App, digit: u8) -> Caps {
    let mods = app.digit_mods(DigitRow::PaneFocus).caps();
    let mods: Vec<String> = mods.into_iter().map(String::from).collect();
    digit_caps(&mods, DigitRow::PaneFocus.slots() as u8, Some(digit))
}

/// Focuses the pane at `slot`. One past the last reaches nothing, and types nothing either.
pub fn focus(slot: usize, app: &mut App, tx: &mut Tx) -> bool {
    let Some(grid) = groups::shown(app) else { return false };
    if let Some(pane) = grid.pane_order().get(slot).cloned() {
        groups::focus(app, pane, tx);
        app.act(Action::FocusComposer, tx);
    }
    true
}

pub fn key(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    if groups::shown(app).is_none() || app.nav.settings_open() || !pressed(app, Shortcut::TabClose, key, tx) {
        return false;
    }
    if let Some(focused) = app.nav.session.clone() {
        groups::close(app, &focused, tx);
    }
    true
}
