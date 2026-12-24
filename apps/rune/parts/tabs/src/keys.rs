//! The strip's chords: by position, a step along, close, reopen, a new page.

use rune::{Key, KeyEvent, Tx};
use ui_base::{App, Page, SHORTCUTS, Shortcut, Value, View, chord, pressed};

use crate::row::{Item, row};
use crate::{acts, new_task};

/// The modifiers "Go to tab" is on, held over any digit (`digitChords.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mods {
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

fn tab_mods(app: &App) -> Mods {
    let mac = cfg!(target_os = "macos");
    let own = app.prefs.get("ade.digitChords").and_then(|all| all.get("tab.pick"));
    let on = |name: &str, or: bool| own.map_or(or, |m| m.get(name).and_then(Value::as_bool).unwrap_or(false));
    Mods {
        meta: on("meta", mac),
        ctrl: on("ctrl", !mac),
        alt: on("alt", false),
        shift: on("shift", false),
    }
}

/// The slot a digit names, 0 to 8.
fn slot(key: &KeyEvent) -> Option<usize> {
    let typed = match &key.key {
        Key::Command(c) => *c,
        Key::Text(t) => t.chars().next().filter(|_| t.len() == 1)?,
        _ => return None,
    };
    // With Shift a digit arrives as what it types; React reads the key itself.
    let shifted = || "!@#$%^&*(".find(typed).filter(|_| key.mods.shift).map(|i| i as u32 + 1);
    let digit = typed.to_digit(10).or_else(shifted)?;
    (1..=9).contains(&digit).then(|| digit as usize - 1)
}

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

/// Whether an ordinary shortcut is bound to this very key, which then wins its digit.
fn bound(app: &App, key: &KeyEvent, tx: &Tx) -> bool {
    SHORTCUTS
        .iter()
        .any(|(s, ..)| chord(app, *s).is_some_and(|c| c.matches_tx(key, tx)))
}

/// Whether this is "Go to tab" on some digit.
pub fn picks(app: &App, key: &KeyEvent) -> bool {
    slot(key).is_some() && tab_mods(app) == held(key)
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
    } else if let Some(slot) = slot(key).filter(|_| !app.nav.settings_open() && picks(app, key) && !bound(app, key, tx))
    {
        acts::press_at(app, |items| at(slot, items), tx);
    } else {
        return false;
    }
    true
}

fn held(key: &KeyEvent) -> Mods {
    let mac = cfg!(target_os = "macos");
    let m = key.mods;
    // `cmd` is the platform's accelerator: ⌘ on a Mac, Ctrl elsewhere.
    Mods {
        meta: if mac { m.cmd } else { m.logo },
        ctrl: if mac { m.ctrl } else { m.cmd || m.ctrl },
        alt: m.alt,
        shift: m.shift,
    }
}
