//! Settings › Shortcuts (`ShortcutsSettings.tsx`): every chord, rebound in
//! place. Press the caps and the next chord is the binding; Esc backs out, and
//! a bare Backspace leaves the action with none.

use std::collections::HashMap;
use std::time::Duration;

use rune::{El, Key, KeyEvent, PhysicalInput, Side, TextEdit, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, digit_caps, input};
use ui_base::{
    Action, App, Chord, DigitRow, Mods, Press, Shortcut, ShortcutGroup, chord, digit_slot, keycaps, label, radius,
    type_,
};

use ui_settings_rows::{Section, card, header_action, note, notes};

use crate::{State, rows, state};

const MAC: bool = cfg!(target_os = "macos");
const SEARCH: &str = "shortcuts/search";
/// How long the window has to say it lost the focus, in seconds.
const LEAVES: f64 = 0.03;

#[derive(Default)]
pub struct Shortcuts {
    query: TextEdit,
    /// The row hearing keys, by its id.
    recording: Option<&'static str>,
    refused: Option<(Shortcut, String)>,
    refused_digits: HashMap<&'static str, String>,
    held: Mods,
    /// Every modifier held so far in one press of a digit row's.
    peak: Option<Mods>,
    /// Everything came up, first seen by a frame at this time.
    up: Option<Option<f64>>,
}

#[cfg(test)]
impl Shortcuts {
    pub fn row(&self) -> Option<&'static str> {
        self.recording
    }
}

fn mine(app: &mut App) -> &mut Shortcuts {
    &mut app.part_mut::<State>().shortcuts
}

/// "Reset all to defaults", in the page's heading once anything has moved.
fn action(app: &App) -> Option<El> {
    let moved = Shortcut::ALL.iter().any(|s| app.rebound(*s)) || app.any_digit_rebound();
    moved.then(|| {
        rows::quiet_button(
            app.look(),
            "shortcuts/reset-all",
            &lucide::ROTATE_CCW,
            "Reset all to defaults",
        )
        .on_press(|app: &mut App| {
            app.reset_chords();
            app.reset_digit_mods();
        })
    })
}

/// The tab's body.
pub fn tab(app: &App) -> El {
    let look = app.look();
    if let Some(e) = action(app) {
        header_action(e);
    }
    let query = state(app).shortcuts.query.text.trim().to_lowercase();
    let matches =
        |label: &str, group: &str| query.is_empty() || [label, group].iter().any(|s| s.to_lowercase().contains(&query));
    let mut blocks = vec![search(app)];
    for group in ShortcutGroup::ALL {
        let title = group.label();
        let shortcuts = Shortcut::ALL
            .iter()
            .filter(|s| app.offers(**s) && s.group() == group && matches(s.label(), title))
            .map(|s| shortcut_row(app, *s));
        let digits = DigitRow::ALL
            .into_iter()
            .filter(|r| r.group() == group && matches(r.label(), title))
            .map(|r| digit_row(app, r));
        let found: Vec<El> = shortcuts.chain(digits).collect();
        if !found.is_empty() {
            blocks.push(Section::new(title).child(card(look, found)).build(look).key(title));
        }
    }
    let island = matches("Open Dray Island", "Dray Island");
    if blocks.len() == 1 && !island {
        let none = text("No shortcut matches.")
            .font(type_::UI)
            .color(look.c.muted_foreground);
        blocks.push(row().px(4.0).child(none));
    }
    if island {
        blocks.push(island_note(app));
    }
    rows::page("tab/shortcuts", blocks)
}

fn search(app: &App) -> El {
    let look = app.look();
    let field = input(look, SEARCH, &state(app).shortcuts.query, "Search shortcuts", |e| {
        e.on_edit(|app: &mut App| &mut mine(app).query)
            // Escape empties the field first; leaving the page takes a second press.
            .on_input_key(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
                let query = &mut mine(app).query;
                let clears = key.key == Key::Escape && !query.text.is_empty();
                if clears {
                    *query = TextEdit::new("");
                }
                clears
            })
    });
    let glass = icon(&lucide::SEARCH, 14.0).color(look.c.muted_foreground);
    col().child(field.pl(33.0)).child(glass.absolute(12.0, 9.0))
}

/// Off a Mac the Island's screenshot key is fixed, so only its open key is a pick.
fn island_note(app: &App) -> El {
    let look = app.look();
    let line = if MAC {
        "Dray Island's open and screenshot keys are under"
    } else {
        "Dray Island's open key is under"
    };
    let link = rows::bare_button(look, "shortcuts/island".into(), "Island".into())
        .hover_group()
        .child(text("Island").font(type_::XS).color(look.c.foreground))
        // `underline-offset-4`, on hover alone.
        .child(
            el().h(1.0)
                .fill(look.c.foreground)
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .group_opacity(0.0, 1.0),
        )
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::OpenSettings("island"), tx));
    let line = row().gap(3.0).child(rows::detail(look, line)).child(link);
    notes([note(look, &lucide::RECTANGLE_HORIZONTAL, line)])
}

/// One row: its name, a way back where it has moved, its keys, and a refusal under it.
fn line(app: &App, label: &str, reset: Option<El>, recorder: El, under: Vec<El>) -> El {
    let look = app.look();
    let end = row().gap(2.0).items_center().children(reset).child(recorder);
    let main = row()
        .min_h(28.0)
        .gap(16.0)
        .items_center()
        .child(
            text(label.to_string())
                .font(type_::UI)
                .color(look.c.foreground)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(end);
    col().gap(4.0).py(4.0).pr(8.0).pl(12.0).child(main).children(under)
}

fn refusal(app: &App, why: &str) -> El {
    text(why.to_string())
        .font(type_::XS)
        .color(app.look().c.destructive)
        .wrap()
}

fn reset_button(app: &App, id: &str) -> El {
    Button::new(format!("shortcut/{id}/reset"))
        .name("Reset to default")
        .icon(&lucide::ROTATE_CCW)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .build(app.look())
        .help("Reset to default")
        .help_side(Side::Left)
}

/// The button that hears the next chord, through [`key_first`].
fn recorder(app: &App, id: &'static str, name: String, caps: El) -> El {
    let look = app.look();
    let on = state(app).shortcuts.recording == Some(id);
    let key = format!("shortcut/{id}");
    let focus = key.clone();
    let e = rows::bare_button(look, key, name)
        .h(24.0)
        .px(4.0)
        .items_center()
        .radius(radius::MD)
        .child(caps)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            tx.focus(focus.clone(), tx.by_keys());
            let s = mine(app);
            s.recording = Some(id);
            s.peak = None;
            // A digit row's refusal is its own; the others share one.
            if digits(id).is_some() {
                s.refused_digits.remove(id);
            } else {
                s.refused = None;
            }
        })
        .on_focus_lost(move |app: &mut App, _| {
            let s = mine(app);
            if s.recording == Some(id) {
                s.recording = None;
                s.peak = None;
            }
        });
    if on { e.fill(look.c.muted) } else { e }
}

fn digits(id: &str) -> Option<DigitRow> {
    DigitRow::ALL.into_iter().find(|d| d.id() == id)
}

/// A key while a row records. The row keeps every one, or the chord being
/// recorded would also do whatever it does now.
pub fn key_first(app: &mut App, key: &KeyEvent, tx: &Tx) -> bool {
    let Some(id) = state(app).shortcuts.recording else {
        return false;
    };
    if digits(id).is_some() {
        if key.key == Key::Escape {
            stop(app);
        } else {
            hold(app, Mods::of(key.mods));
        }
        return true;
    }
    if let Some(shortcut) = Shortcut::ALL.iter().find(|s| s.id() == id) {
        hear(app, *shortcut, &Press::of(key, tx));
    }
    true
}

fn prompt(app: &App, words: &str) -> El {
    text(words.to_string())
        .font(type_::UI)
        .color(app.look().c.muted_foreground)
}

fn shortcut_row(app: &App, shortcut: Shortcut) -> El {
    let look = app.look();
    let id = shortcut.id();
    let s = &state(app).shortcuts;
    let bound = chord(app, shortcut).is_some();
    let name = label(shortcut);
    let recording = s.recording == Some(id);
    let caps = match (recording, bound) {
        (true, false) => prompt(app, "Press keys…"),
        (true, true) if MAC => prompt(app, "Press keys, ⌫ to remove"),
        (true, true) => prompt(app, "Press keys, Backspace to remove"),
        (false, false) => prompt(app, "Not set"),
        (false, true) => rows::keycaps(look, &keycaps(app, shortcut)),
    };
    let says = if recording {
        "Press keys for"
    } else {
        "Change shortcut for"
    };
    let recorder = recorder(app, id, format!("{says} {name}"), caps).on_physical_input(
        move |app: &mut App, input: &PhysicalInput, _: &mut Tx| {
            let accent = Press::accent(input).filter(|_| state(app).shortcuts.recording == Some(id));
            if let Some(press) = &accent {
                hear(app, shortcut, press);
            }
            accent.is_some()
        },
    );
    let reset = app.rebound(shortcut).then(|| {
        reset_button(app, id).on_press(move |app: &mut App| {
            let by = app.reset_chord(shortcut);
            mine(app).refused = by.map(|by| (shortcut, format!("Default is used by {}.", label(by))));
        })
    });
    let why = s.refused.as_ref().filter(|r| r.0 == shortcut);
    line(
        app,
        name,
        reset,
        recorder,
        why.map(|r| refusal(app, &r.1)).into_iter().collect(),
    )
}

/// One key while a shortcut's row is recording.
fn hear(app: &mut App, shortcut: Shortcut, press: &Press) {
    let settle = |app: &mut App| {
        let s = mine(app);
        s.refused = None;
        s.recording = None;
    };
    let bare = !(press.meta || press.ctrl || press.alt || press.shift);
    match press.key.as_str() {
        "Escape" => return settle(app),
        // Never a chord on its own, so free to mean "no chord at all".
        "Backspace" | "Delete" if bare => {
            app.clear_chord(shortcut);
            return settle(app);
        }
        _ => {}
    }
    let Some(chord) = Chord::from_press(press) else { return };
    match refuses(app, shortcut, press, &chord) {
        Some(why) => mine(app).refused = Some((shortcut, why)),
        None => {
            app.set_chord(shortcut, chord);
            settle(app);
        }
    }
}

fn refuses(app: &App, shortcut: Shortcut, press: &Press, chord: &Chord) -> Option<String> {
    if chord.reserved() {
        return Some("Reserved for a system shortcut.".into());
    }
    let by = app.holder_of(chord, Some(shortcut)).map(label);
    let by = by.or_else(|| digit_row_for(app, press, chord).map(DigitRow::label));
    by.map(|by| format!("Already used by {by}."))
}

/// Who already answers `mods` with one of the first `slots` digits: another
/// digit row, or the ordinary shortcut the key would go to.
fn digit_clash(app: &App, mods: Mods, slots: usize, except: DigitRow) -> Option<&'static str> {
    let row = DigitRow::ALL
        .into_iter()
        .find(|r| *r != except && app.digit_mods(*r) == mods);
    row.map(DigitRow::label)
        .or_else(|| (0..slots).find_map(|slot| app.digit_holder(mods, slot)).map(label))
}

/// The digit row an ordinary chord would land on. A recorded accelerator is ⌘
/// or ⌃ alike, so the keys really held are checked beside the one it is stored as.
fn digit_row_for(app: &App, press: &Press, chord: &Chord) -> Option<DigitRow> {
    let slot = digit_slot(press.code?)?;
    let stored = Mods {
        meta: MAC && chord.meta,
        ctrl: !MAC && chord.meta,
        alt: chord.alt,
        shift: chord.shift,
    };
    let held = Mods {
        meta: press.meta,
        ctrl: press.ctrl,
        alt: press.alt,
        shift: press.shift,
    };
    DigitRow::ALL
        .into_iter()
        .find(|r| slot < r.slots() && [stored, held].contains(&app.digit_mods(*r)))
}

/// A row for a modifier set bound over a run of digits. It records modifiers
/// alone: all that were held, taken as the last comes up, since no other key
/// could say "done".
fn digit_row(app: &App, digits: DigitRow) -> El {
    let look = app.look();
    let s = &state(app).shortcuts;
    let (id, name) = (digits.id(), digits.label());
    let recording = s.recording == Some(id);
    let mods = app.digit_mods(digits);
    let caps = if recording {
        prompt(app, "Hold modifiers, then let go…")
    } else {
        let held: Vec<_> = mods.caps().into_iter().map(str::to_string).collect();
        let caps = digit_caps(&held, digits.slots() as u8, None).concat();
        rows::keycaps(look, &caps)
    };
    let says = if recording {
        "Press modifiers for"
    } else {
        "Change shortcut for"
    };
    let recorder = recorder(app, id, format!("{says} {name}"), caps)
        // Any key coming up with nothing held is an answer, so a plain letter is told what to hold.
        .on_key_up(move |app: &mut App, _: &KeyEvent, _: &mut Tx| {
            let on = state(app).shortcuts.recording == Some(id);
            if on && !state(app).shortcuts.held.any() {
                let_go(app, digits);
            }
            on
        });
    let fallback = digits.default_mods();
    let reset = (mods != fallback).then(|| {
        reset_button(app, id).on_press(move |app: &mut App| {
            let by = digit_clash(app, fallback, digits.slots(), digits);
            if by.is_none() {
                app.set_digit_mods(digits, None);
            }
            refuse_digits(app, id, by.map(|by| format!("Default is used by {by}.")));
        })
    });
    let mut under: Vec<El> = s
        .refused_digits
        .get(id)
        .map(|why| refusal(app, why))
        .into_iter()
        .collect();
    // ⌘⇧3/4/5 never reach the app.
    if MAC && mods.meta && mods.shift && !mods.ctrl && !mods.alt {
        under.push(rows::detail(look, "macOS keeps ⌘ Shift 3, 4 and 5 for screenshots."));
    }
    line(app, name, reset, recorder, under)
}

fn refuse_digits(app: &mut App, id: &'static str, why: Option<String>) {
    let refused = &mut mine(app).refused_digits;
    match why {
        Some(why) => drop(refused.insert(id, why)),
        None => drop(refused.remove(id)),
    }
}

fn stop(app: &mut App) {
    let s = mine(app);
    s.peak = None;
    s.recording = None;
}

fn hold(app: &mut App, held: Mods) {
    let s = mine(app);
    let peak = s.peak.unwrap_or_default();
    s.peak = Some(Mods {
        meta: peak.meta || held.meta,
        ctrl: peak.ctrl || held.ctrl,
        alt: peak.alt || held.alt,
        shift: peak.shift || held.shift,
    });
}

/// The modifiers held moved, wherever the keyboard is.
pub fn modifiers(app: &mut App, held: Mods) {
    let before = std::mem::replace(&mut mine(app).held, held);
    mine(app).up = None;
    if state(app).shortcuts.recording.and_then(digits).is_none() {
        return;
    }
    if held.any() {
        // One coming up adds nothing to what was held.
        hold(app, held);
    } else if before.any() {
        mine(app).up = Some(None);
    }
}

/// Ends a digit row's recording a moment after the last modifier came up.
/// Alt+Tab reads as letting go too, and the window says it lost the focus,
/// which stops the row, only after.
pub fn frame(clock: f64, app: &mut App, tx: &mut Tx) -> bool {
    let Some(up) = state(app).shortcuts.up else {
        return false;
    };
    let since = up.unwrap_or(clock);
    if clock - since < LEAVES {
        mine(app).up = Some(Some(since));
        tx.wake_after(Duration::from_secs_f64(LEAVES));
        return false;
    }
    mine(app).up = None;
    let row = state(app).shortcuts.recording.and_then(digits);
    row.inspect(|row| let_go(app, *row)).is_some()
}

/// Everything came up: what was held is the answer.
fn let_go(app: &mut App, row: DigitRow) {
    let Some(next) = mine(app).peak.take() else { return };
    let why = if next.usable() {
        digit_clash(app, next, row.slots(), row).map(|by| format!("Already used by {by}."))
    } else if MAC {
        Some("Hold ⌘, ⌃ or ⌥.".into())
    } else {
        // The system owns Win or Super plus a digit, so those go unsuggested.
        Some("Hold Ctrl or Alt.".into())
    };
    if why.is_none() {
        app.set_digit_mods(row, Some(next));
        mine(app).recording = None;
    }
    refuse_digits(app, row.id(), why);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsSpaces;

    const NONE: Mods = Mods {
        meta: false,
        ctrl: false,
        alt: false,
        shift: false,
    };
    const ACCEL: Mods = Mods {
        meta: MAC,
        ctrl: !MAC,
        ..NONE
    };
    const ALT: Mods = Mods { alt: true, ..NONE };

    fn app() -> App {
        App::with_parts(&[&SettingsSpaces])
    }

    fn key(key: &str, code: &'static str, mods: Mods) -> Press {
        Press {
            key: key.into(),
            code: Some(code),
            meta: mods.meta,
            ctrl: mods.ctrl,
            alt: mods.alt,
            shift: mods.shift,
        }
    }

    fn press(app: &mut App, shortcut: Shortcut, press: Press) {
        mine(app).recording = Some(shortcut.id());
        hear(app, shortcut, &press);
    }

    fn refused(app: &App) -> Option<&str> {
        state(app).shortcuts.refused.as_ref().map(|r| r.1.as_str())
    }

    #[test]
    fn a_free_chord_is_taken_and_a_held_one_refused_by_name() {
        let mut app = app();
        press(&mut app, Shortcut::Search, key("n", "KeyN", ACCEL));
        assert_eq!(refused(&app), Some("Already used by New task."));
        assert!(mine(&mut app).recording.is_some(), "still listening");
        press(&mut app, Shortcut::Search, key("c", "KeyC", ACCEL));
        assert_eq!(refused(&app), Some("Reserved for a system shortcut."));
        press(&mut app, Shortcut::Search, key("5", "Digit5", ACCEL));
        assert_eq!(refused(&app), Some("Already used by Go to tab (9 is the last)."));
        press(&mut app, Shortcut::Search, key("y", "KeyY", ACCEL));
        assert_eq!((refused(&app), state(&app).shortcuts.recording), (None, None));
        assert_eq!(keycaps(&app, Shortcut::Search).last().unwrap(), "Y");
    }

    #[test]
    fn a_bare_backspace_unbinds_and_escape_changes_nothing() {
        let mut app = app();
        press(&mut app, Shortcut::Search, key("Escape", "Escape", NONE));
        assert!(chord(&app, Shortcut::Search).is_some());
        press(&mut app, Shortcut::Search, key("Backspace", "Backspace", NONE));
        assert!(chord(&app, Shortcut::Search).is_none());
    }

    #[test]
    fn a_chord_landing_on_a_digit_row_is_found() {
        let app = app();
        let row = |k, code, mods| {
            let press = key(k, code, mods);
            digit_row_for(&app, &press, &Chord::from_press(&press).unwrap())
        };
        assert_eq!(row("5", "Digit5", ACCEL), Some(DigitRow::TabPick));
        assert_eq!(row("¡", "Digit1", ALT), Some(DigitRow::SessionJump));
        // Tabs are 1–9; the tenth is free there.
        assert_eq!(row("0", "Digit0", ACCEL), None);
        assert_eq!(row("j", "KeyJ", ACCEL), None);
    }

    fn hold_all(app: &mut App, steps: &[Mods]) {
        mine(app).recording = Some(DigitRow::SessionJump.id());
        steps.iter().for_each(|held| modifiers(app, *held));
        for clock in [0.0, LEAVES] {
            frame(clock, app, &mut Tx::default());
        }
    }

    #[test]
    fn a_digit_row_takes_all_that_was_held_as_the_last_comes_up() {
        let mut app = app();
        let both = Mods { shift: true, ..ALT };
        let jump = DigitRow::SessionJump;
        hold_all(&mut app, &[ALT, both, Mods { alt: false, ..both }]);
        assert_eq!(app.digit_mods(jump), jump.default_mods(), "Shift is still down");
        hold_all(&mut app, &[NONE]);
        assert_eq!(app.digit_mods(jump), both);
        assert_eq!(mine(&mut app).recording, None);
    }

    #[test]
    fn a_digit_row_refuses_shift_alone_and_anothers_set() {
        let mut app = app();
        let jump = DigitRow::SessionJump;
        let why = |app: &App| state(app).shortcuts.refused_digits.get(jump.id()).cloned();
        hold_all(&mut app, &[Mods { shift: true, ..NONE }, NONE]);
        assert!(why(&app).is_some_and(|w| w.starts_with("Hold ")));
        hold_all(&mut app, &[ACCEL, NONE]);
        assert_eq!(why(&app).as_deref(), Some("Already used by Go to tab (9 is the last)."));
        assert_eq!(app.digit_mods(jump), jump.default_mods());
        assert_eq!(digit_clash(&app, jump.default_mods(), 10, jump), None);
    }
}
