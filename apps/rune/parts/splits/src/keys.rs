//! "Focus pane" on a digit, and ⌘W on the focused one.

use rune::{Key, KeyEvent, Tx};
use ui_base::kit::{Caps, digit_caps};
use ui_base::{Action, App, SHORTCUTS, Shortcut, Value, chord, pressed};
use ui_splits::groups;

/// The modifiers "Focus pane" is on, held over any digit (`digitChords.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mods {
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

const MAC: bool = cfg!(target_os = "macos");

/// `None` where the reader unbound the row.
fn mods(app: &App) -> Option<Mods> {
    let own = app.prefs.get("ade.digitChords").and_then(|all| all.get("pane.focus"));
    if own.is_some_and(Value::is_null) {
        return None;
    }
    let on = |name: &str, or: bool| own.map_or(or, |m| m.get(name).and_then(Value::as_bool).unwrap_or(false));
    Some(Mods {
        meta: on("meta", MAC),
        ctrl: on("ctrl", !MAC),
        alt: on("alt", true),
        shift: on("shift", false),
    })
}

fn held(key: &KeyEvent) -> Mods {
    let m = key.mods;
    Mods {
        meta: if MAC { m.cmd } else { m.logo },
        ctrl: if MAC { m.ctrl } else { m.cmd || m.ctrl },
        alt: m.alt,
        shift: m.shift,
    }
}

/// The caps that reach pane `digit`. `None` where nothing does.
pub fn caps(app: &App, digit: u8) -> Option<Caps> {
    let m = mods(app)?;
    let names = [
        (m.meta, if MAC { "⌘" } else { "Win" }),
        (m.ctrl, if MAC { "⌃" } else { "Ctrl" }),
        (m.alt, if MAC { "⌥" } else { "Alt" }),
        (m.shift, "Shift"),
    ];
    let names: Vec<String> = names.iter().filter(|n| n.0).map(|n| n.1.into()).collect();
    Some(digit_caps(&names, 9, Some(digit)))
}

fn digit(key: &KeyEvent) -> Option<usize> {
    let typed = match &key.key {
        Key::Command(c) => *c,
        Key::Text(t) => t.chars().next().filter(|_| t.chars().count() == 1)?,
        _ => return None,
    };
    // With Shift a digit arrives as what it types; React reads the key itself.
    let shifted = || "!@#$%^&*(".find(typed).filter(|_| key.mods.shift).map(|i| i as u32 + 1);
    let digit = typed.to_digit(10).or_else(shifted)?;
    (1..=9).contains(&digit).then_some(digit as usize)
}

/// Whether an ordinary shortcut is bound to this very key, which then wins its digit.
fn bound(app: &App, key: &KeyEvent, tx: &Tx) -> bool {
    let all = SHORTCUTS.iter();
    all.map(|(s, ..)| *s)
        .any(|s| chord(app, s).is_some_and(|c| c.matches_tx(key, tx)))
}

pub fn key(key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
    let Some(grid) = groups::shown(app).filter(|_| !app.nav.settings_open()) else {
        return false;
    };
    if pressed(app, Shortcut::TabClose, key, tx) {
        if let Some(focused) = app.nav.session.clone() {
            groups::close(app, &focused, tx);
        }
        return true;
    }
    let at = digit(key).filter(|_| mods(app) == Some(held(key)) && !bound(app, key, tx));
    let Some(at) = at else { return false };
    // A digit past the last pane reaches nothing, and types nothing either.
    let Some(pane) = grid.pane_order().get(at - 1).cloned() else {
        return true;
    };
    groups::focus(app, pane, tx);
    app.act(Action::FocusComposer, tx);
    true
}
