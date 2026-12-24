//! Holding the jump modifier numbers the first ten rows; a digit under it opens
//! one (`lib/digitChords.ts`, and the hold in `App.tsx`).

use std::time::Duration;

use ui_base::rune::{ChordKey, ChordMod, Key, KeyEvent, Mods, PhysicalKeyCode, Tx};
use ui_base::{App, SHORTCUTS, Shortcut, chord};

use crate::{State, list, state};

/// Long enough that a quick chord never flashes the numbers.
const HOLD: u64 = 300;
const MAC: bool = cfg!(target_os = "macos");

/// A modifier set bound once over a run of digits, as `ade.digitChords` spells it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Held {
    fn read(m: Mods) -> Held {
        Held {
            meta: m.logo,
            ctrl: m.ctrl,
            alt: m.alt,
            shift: m.shift,
        }
    }

    fn count(self) -> usize {
        [self.meta, self.ctrl, self.alt, self.shift]
            .into_iter()
            .filter(|on| *on)
            .count()
    }
}

#[derive(Default)]
pub struct Jump {
    held: Held,
    /// Moves whenever a hold ends, so a timer from an earlier one says nothing.
    hold: u64,
}

fn hide(app: &mut App) {
    app.part_mut::<State>().jump.hold += 1;
    app.jumps.clear();
}

/// Numbers the first ten rows, bots' chats included.
pub fn show(app: &mut App) {
    app.jumps = first(app);
}

/// ⌥, not ⌃: off a Mac that is the accelerator the tabs hold.
fn bound(app: &App) -> Held {
    let own = app.prefs.get("ade.digitChords").and_then(|all| all.get("session.jump"));
    let Some(own) = own else {
        return Held {
            alt: true,
            ..Held::default()
        };
    };
    let on = |name: &str| own[name] == true;
    Held {
        meta: on("meta"),
        ctrl: on("ctrl"),
        alt: on("alt"),
        shift: on("shift"),
    }
}

/// The caps of the whole run of digits, for the hint under the list.
pub fn caps(app: &App) -> Vec<String> {
    let m = bound(app);
    let named = [
        (m.meta, if MAC { "⌘" } else { "Win" }),
        (m.ctrl, if MAC { "⌃" } else { "Ctrl" }),
        (m.alt, if MAC { "⌥" } else { "Alt" }),
        (m.shift, "Shift"),
        (true, "1–0"),
    ];
    named
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, cap)| cap.to_string())
        .collect()
}

/// Off where the key sits: ⌥ and ⇧ both change what a digit types.
fn slot(code: PhysicalKeyCode) -> Option<usize> {
    use PhysicalKeyCode::*;
    let row = [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ];
    row.iter().position(|c| *c == code)
}

/// The ordinary shortcut bound on exactly these and this digit, which keeps it.
fn holder(app: &App, m: Held, slot: usize) -> Option<Shortcut> {
    let accel = if MAC { m.meta && !m.ctrl } else { m.ctrl && !m.meta };
    let digit = char::from(b'0' + ((slot + 1) % 10) as u8);
    let on = |s: &Shortcut| {
        chord(app, *s).is_some_and(|c| {
            c.has(ChordMod::Primary)
                && c.has(ChordMod::Shift) == m.shift
                && c.has(ChordMod::Alt) == m.alt
                && c.key() == ChordKey::Char(digit)
        })
    };
    accel.then(|| SHORTCUTS.iter().map(|s| s.0).find(on)).flatten()
}

impl Held {
    /// A hold starts as the last of the modifiers goes down, never as another comes up.
    fn starts(self, was: Held, bound: Held) -> bool {
        self == bound && self.count() > was.count()
    }
}

pub fn modifiers(app: &mut App, held: Mods) {
    let held = Held::read(held);
    let starts = held.starts(state(app).jump.held, bound(app));
    app.part_mut::<State>().jump.held = held;
    hide(app);
    if !starts || app.nav.settings_open() {
        return;
    }
    let hold = state(app).jump.hold;
    app.after(Duration::from_millis(HOLD), move |app, _| {
        if state(app).jump.hold == hold {
            show(app);
        }
    });
}

fn first(app: &App) -> Vec<String> {
    let mut ids = match crate::runs::drafts_shown(app) {
        true => Vec::new(),
        false => list::ordered(app),
    };
    ids.truncate(10);
    ids
}

pub fn key(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    // The hold itself, which `modifiers` hears.
    if matches!(key.key, Key::Modifier { .. }) {
        return false;
    }
    let m = bound(app);
    let slot = tx.physical_key().and_then(slot).filter(|_| Held::read(key.mods) == m);
    let claimed = slot.filter(|slot| holder(app, m, *slot).is_none());
    // A digit opens the row wearing it, even if the list has moved underneath.
    let shown = Some(app.jumps.clone()).filter(|ids| !ids.is_empty());
    hide(app);
    let Some(slot) = claimed.filter(|_| !app.nav.settings_open()) else {
        return false;
    };
    if let Some(id) = shown.unwrap_or_else(|| first(app)).get(slot) {
        list::go(app, id, tx);
    }
    true
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime, el};

    use super::*;
    use ui_base::json;

    const fn held(meta: bool, ctrl: bool, alt: bool, shift: bool) -> Held {
        Held { meta, ctrl, alt, shift }
    }
    const ACCEL: Held = held(MAC, !MAC, false, false);

    /// `digitChords.test.ts`.
    #[test]
    fn one_to_nine_are_the_first_slots_and_nought_the_tenth() {
        assert_eq!(slot(PhysicalKeyCode::Digit1), Some(0));
        assert_eq!(slot(PhysicalKeyCode::Digit9), Some(8));
        assert_eq!(slot(PhysicalKeyCode::Digit0), Some(9));
        assert_eq!(slot(PhysicalKeyCode::Numpad1), None);
        assert_eq!(slot(PhysicalKeyCode::KeyA), None);
    }

    #[test]
    fn a_shortcut_on_the_exact_accelerator_keeps_its_digit() {
        let app = App::bare();
        assert_eq!(holder(&app, ACCEL, 9), Some(Shortcut::ZoomReset));
        assert_eq!(holder(&app, held(!MAC, MAC, false, false), 9), None);
        assert_eq!(holder(&app, held(false, false, true, false), 9), None);
    }

    #[test]
    fn a_rebound_digit_is_kept_too() {
        let mut app = App::bare();
        app.prefs.set("ade.shortcuts", json!({ "search": "mod+shift+1" }));
        assert_eq!(holder(&app, Held { shift: true, ..ACCEL }, 0), Some(Shortcut::Search));
        assert_eq!(holder(&app, ACCEL, 0), None);
    }

    #[test]
    fn a_rebound_row_of_digits_is_read_and_said() {
        let mut app = App::bare();
        let alt = if MAC { "⌥" } else { "Alt" };
        assert_eq!(caps(&app), [alt, "1–0"]);
        app.prefs.set(
            "ade.digitChords",
            json!({ "session.jump": { "meta": false, "ctrl": true, "alt": false, "shift": true } }),
        );
        assert_eq!(bound(&app), held(false, true, false, true));
        assert_eq!(caps(&app).last().map(String::as_str), Some("1–0"));
        assert_eq!(caps(&app).len(), 3);
    }

    /// `sameMods`, `heldMods` and `modsAfterUp`, as the hold asks them.
    #[test]
    fn a_hold_is_the_chord_alone_as_its_last_key_goes_down() {
        let (none, alt) = (Held::default(), held(false, false, true, false));
        let both = held(false, false, true, true);
        assert!(alt.starts(none, alt));
        assert!(!both.starts(alt, alt));
        assert!(!alt.starts(both, alt), "a third key let go starts nothing");
        assert!(!none.starts(alt, alt));
        assert!(both.starts(alt, both));
    }

    #[test]
    fn the_first_ten_wear_a_number_until_the_hold_ends() {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        let row = |n: usize| {
            let at = format!("2026-01-01T00:00:{:02}Z", 59 - n);
            ui_base::store::fixture::session(&format!("s{n}"), "Fix it", &at)
        };
        app.store.sessions = (0..12).map(row).collect();
        assert_eq!(app.jump_digit("s0"), None);
        show(&mut app);
        assert_eq!(app.jump_digit("s0").as_deref(), Some("1"));
        assert_eq!(app.jump_digit("s9").as_deref(), Some("0"));
        assert_eq!(app.jump_digit("s10"), None);
        let modifier = ui_base::rune::Modifier::AltLeft;
        let held = KeyEvent {
            key: Key::Modifier {
                modifier,
                pressed: true,
            },
            mods: Mods::ALT,
        };
        key(&mut app, &held, &mut Tx::default());
        assert!(app.jump_digit("s0").is_some(), "the modifier's own key ends no hold");
        modifiers(&mut app, Mods::default());
        assert_eq!(app.jump_digit("s0"), None);
    }

    #[test]
    fn a_digit_leaves_settings_alone() {
        let mut app = App::with_parts(&[&crate::Sidebar]);
        app.replies(&[("get_session_by_id", ui_base::snapshot::WAITING)]);
        app.store.sessions = vec![ui_base::store::fixture::session("a", "One", "2026-01-01T00:00:00Z")];
        app.nav.settings = Some("general");
        let mut rt = Runtime::new(app, |_, _| el(), (100.0, 100.0), Env::new(true, 1.0));
        rt.on_key = Some(key);
        rt.frame(0.0);
        let mut press = || {
            let alt = KeyEvent {
                key: Key::Text("1".into()),
                mods: Mods::ALT,
            };
            rt.key_with(alt, PhysicalKeyCode::Digit1, Some('1'));
            rt.frame(0.0);
            (rt.state.nav.session.clone(), rt.state.nav.settings.take().is_some())
        };
        assert_eq!(press(), (None, true));
        assert_eq!(press().0.as_deref(), Some("a"));
    }
}
