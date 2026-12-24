//! Settings › Shortcuts (`ShortcutsSettings.tsx`): every chord, rebound in
//! place. Press the caps and the next chord is the binding; Esc backs out, and
//! a bare Backspace leaves the action with none.

use std::collections::HashMap;

use rune::{Chord, El, Key, KeyEvent, Mods, Side, TextEdit, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant, input};
use ui_base::{Action, App, SHORTCUTS, Shortcut, chord, keycaps, label, radius, type_};

use ui_settings_rows::{Section, card, header_action, note, notes};

use crate::chords::{self, DIGIT_ROWS, DigitRow, Group, Held};
use crate::{State, rows, state};

const MAC: bool = cfg!(target_os = "macos");
const SEARCH: &str = "shortcuts/search";

#[derive(Default)]
pub struct Shortcuts {
    query: TextEdit,
    /// The row hearing keys, by its id.
    recording: Option<&'static str>,
    refused: Option<(Shortcut, String)>,
    refused_digits: HashMap<&'static str, String>,
    /// Every modifier held so far in one press of a digit row's.
    peak: Option<Held>,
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
    chords::any_own(app).then(|| {
        rows::quiet_button(
            app.look(),
            "shortcuts/reset-all",
            &lucide::ROTATE_CCW,
            "Reset all to defaults",
        )
        .on_press(chords::reset_all)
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
    for group in Group::ALL {
        let title = group.title();
        let shortcuts = SHORTCUTS
            .iter()
            .filter(|s| chords::group(s.0) == group && matches(s.2, title))
            .map(|s| shortcut_row(app, s.0, s.1));
        let digits = DIGIT_ROWS
            .iter()
            .filter(|r| r.group == group && matches(r.label, title))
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

/// The button that hears the next chord. It keeps every key it hears, or the
/// chord being recorded would also do whatever it does now.
fn recorder(
    app: &App,
    id: &'static str,
    name: String,
    caps: El,
    hear: impl Fn(&mut App, &KeyEvent, &mut Tx) + 'static,
) -> El {
    let look = app.look();
    let on = state(app).shortcuts.recording == Some(id);
    let key = format!("shortcut/{id}");
    let focus = key.clone();
    let mut e = rows::bare_button(look, key, name)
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
            if DIGIT_ROWS.iter().any(|d| d.id == id) {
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
    if on {
        e = e
            .fill(look.c.muted)
            .on_key(move |app: &mut App, key: &KeyEvent, tx: &mut Tx| {
                hear(app, key, tx);
                true
            });
    }
    e
}

fn prompt(app: &App, words: &str) -> El {
    text(words.to_string())
        .font(type_::UI)
        .color(app.look().c.muted_foreground)
}

fn shortcut_row(app: &App, shortcut: Shortcut, id: &'static str) -> El {
    let look = app.look();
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
    let recorder = recorder(app, id, format!("{says} {name}"), caps, move |app, key, tx| {
        hear(app, shortcut, key, tx)
    });
    let reset = chords::is_own(app, shortcut).then(|| {
        reset_button(app, id).on_press(move |app: &mut App| {
            let by = chords::reset_chord(app, shortcut).err();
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
fn hear(app: &mut App, shortcut: Shortcut, key: &KeyEvent, tx: &Tx) {
    let settle = |app: &mut App| {
        let s = mine(app);
        s.refused = None;
        s.recording = None;
    };
    match key.key {
        Key::Escape => return settle(app),
        // Never a chord on its own, so free to mean "no chord at all".
        Key::Backspace | Key::Delete if key.mods == Mods::NONE => {
            chords::clear_chord(app, shortcut);
            return settle(app);
        }
        _ => {}
    }
    let Some(chord) = chords::chord_from_key(key, tx.key_base(), tx.physical_key()) else {
        return;
    };
    match refuses(app, shortcut, key, chord, tx) {
        Some(why) => mine(app).refused = Some((shortcut, why)),
        None => {
            chords::set_chord(app, shortcut, chord);
            settle(app);
        }
    }
}

fn refuses(app: &App, shortcut: Shortcut, key: &KeyEvent, chord: Chord, tx: &Tx) -> Option<String> {
    if chords::is_reserved(chord) {
        return Some("Reserved for a system shortcut.".into());
    }
    let by = chords::holder_of(app, chord, Some(shortcut)).map(label);
    let by = by.or_else(|| chords::digit_row_for(app, key, tx.physical_key(), chord).map(|r| r.label));
    by.map(|by| format!("Already used by {by}."))
}

/// A row for a modifier set bound over a run of digits. It records modifiers
/// alone: all that were held, taken as the last comes up, since no other key
/// could say "done".
fn digit_row(app: &App, digits: &'static DigitRow) -> El {
    let look = app.look();
    let s = &state(app).shortcuts;
    let id = digits.id;
    let recording = s.recording == Some(id);
    let caps = if recording {
        prompt(app, "Hold modifiers, then let go…")
    } else {
        rows::keycaps(look, &digits.caps(app))
    };
    let says = if recording {
        "Press modifiers for"
    } else {
        "Change shortcut for"
    };
    let recorder = recorder(app, id, format!("{says} {}", digits.label), caps, move |app, key, _| {
        hear_mods(app, digits, key, false)
    })
    // Any key coming up with nothing held is an answer, so a plain letter is told what to hold.
    .on_key_up(move |app: &mut App, key: &KeyEvent, _: &mut Tx| {
        let on = state(app).shortcuts.recording == Some(id);
        if on {
            hear_mods(app, digits, key, true);
        }
        on
    });
    let held = digits.held(app);
    let reset = (held != digits.default).then(|| {
        reset_button(app, id).on_press(move |app: &mut App| {
            let by = chords::digit_clash(app, digits.default, digits.slots, digits);
            if by.is_none() {
                digits.set(app, None);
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
    let shot = Held {
        shift: true,
        ..Held::ACCEL
    };
    // ⌘⇧3/4/5 never reach the app.
    if MAC && held == shot && digits.slots >= 3 {
        under.push(rows::detail(look, "macOS keeps ⌘ Shift 3, 4 and 5 for screenshots."));
    }
    line(app, digits.label, reset, recorder, under)
}

fn refuse_digits(app: &mut App, id: &'static str, why: Option<String>) {
    let refused = &mut mine(app).refused_digits;
    match why {
        Some(why) => drop(refused.insert(id, why)),
        None => drop(refused.remove(id)),
    }
}

/// A modifier going down or up. Rune gives the press to the app alone, never to
/// the control with focus, so the part hands both on. True where a row took it.
pub fn modifier(app: &mut App, key: &KeyEvent, tx: &Tx) -> bool {
    let recording = state(app).shortcuts.recording;
    let Some(digits) = DIGIT_ROWS.iter().find(|d| recording == Some(d.id)) else {
        return false;
    };
    if !matches!(key.key, Key::Modifier { .. }) {
        return false;
    }
    // The window went away with the key still down: nobody let go of it.
    if tx.key_inferred() {
        let s = mine(app);
        s.peak = None;
        s.recording = None;
        return true;
    }
    hear_mods(
        app,
        digits,
        key,
        matches!(key.key, Key::Modifier { pressed: false, .. }),
    );
    true
}

fn hear_mods(app: &mut App, digits: &'static DigitRow, key: &KeyEvent, released: bool) {
    if key.key == Key::Escape {
        let s = mine(app);
        s.peak = None;
        s.recording = None;
        return;
    }
    let held = Held::of(key.mods);
    if !released {
        let s = mine(app);
        s.peak = Some(s.peak.unwrap_or_default().and(held));
        return;
    }
    if held.any() {
        return;
    }
    let Some(next) = mine(app).peak.take() else { return };
    let why = if next.usable() {
        chords::digit_clash(app, next, digits.slots, digits).map(|by| format!("Already used by {by}."))
    } else if MAC {
        Some("Hold ⌘, ⌃ or ⌥.".into())
    } else {
        // The system owns Win or Super plus a digit, so those go unsuggested.
        Some("Hold Ctrl or Alt.".into())
    };
    if why.is_none() {
        digits.set(app, Some(next));
        mine(app).recording = None;
    }
    refuse_digits(app, digits.id, why);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsSpaces;
    use rune::Modifier;

    fn app() -> App {
        App::with_parts(&[&SettingsSpaces])
    }

    fn press(app: &mut App, shortcut: Shortcut, key: Key, mods: Mods) {
        mine(app).recording = Some("row");
        hear(app, shortcut, &KeyEvent { key, mods }, &Tx::default());
    }

    const ACCEL: Mods = Mods {
        ctrl: !MAC,
        ..Mods::CMD
    };

    fn refused(app: &App) -> Option<&str> {
        state(app).shortcuts.refused.as_ref().map(|r| r.1.as_str())
    }

    #[test]
    fn a_free_chord_is_taken_and_a_held_one_refused_by_name() {
        let mut app = app();
        press(&mut app, Shortcut::Search, Key::Command('n'), ACCEL);
        assert_eq!(refused(&app), Some("Already used by New task."));
        assert!(mine(&mut app).recording.is_some(), "still listening");
        press(&mut app, Shortcut::Search, Key::Command('c'), ACCEL);
        assert_eq!(refused(&app), Some("Reserved for a system shortcut."));
        press(&mut app, Shortcut::Search, Key::Command('5'), ACCEL);
        assert_eq!(refused(&app), Some("Already used by Go to tab (9 is the last)."));
        press(&mut app, Shortcut::Search, Key::Command('j'), ACCEL);
        assert_eq!((refused(&app), state(&app).shortcuts.recording), (None, None));
        assert_eq!(chord(&app, Shortcut::Search), Chord::parse("mod+j").ok());
    }

    #[test]
    fn a_bare_backspace_unbinds_and_escape_changes_nothing() {
        let mut app = app();
        press(&mut app, Shortcut::Search, Key::Escape, Mods::NONE);
        assert!(chord(&app, Shortcut::Search).is_some());
        press(&mut app, Shortcut::Search, Key::Backspace, Mods::NONE);
        assert!(chord(&app, Shortcut::Search).is_none());
    }

    fn hold(app: &mut App, digits: &'static DigitRow, steps: &[(Modifier, bool, Mods)]) {
        mine(app).recording = Some(digits.id);
        for &(modifier, pressed, mods) in steps {
            let key = Key::Modifier { modifier, pressed };
            hear_mods(app, digits, &KeyEvent { key, mods }, !pressed);
        }
    }

    #[test]
    fn a_digit_row_takes_all_that_was_held_as_the_last_comes_up() {
        let mut app = app();
        let both = Mods {
            shift: true,
            ..Mods::ALT
        };
        let jump = &DIGIT_ROWS[0];
        hold(
            &mut app,
            jump,
            &[
                (Modifier::AltLeft, true, Mods::ALT),
                (Modifier::ShiftLeft, true, both),
                (Modifier::AltLeft, false, Mods::SHIFT),
            ],
        );
        assert_eq!(jump.held(&app), jump.default, "Shift is still down");
        hold(&mut app, jump, &[(Modifier::ShiftLeft, false, Mods::NONE)]);
        assert_eq!(jump.held(&app), Held::of(both));
        assert_eq!(mine(&mut app).recording, None);
    }

    #[test]
    fn a_digit_row_refuses_shift_alone_and_anothers_set() {
        let mut app = app();
        let jump = &DIGIT_ROWS[0];
        let shift = Modifier::ShiftLeft;
        hold(
            &mut app,
            jump,
            &[(shift, true, Mods::SHIFT), (shift, false, Mods::NONE)],
        );
        let why = |app: &App| state(app).shortcuts.refused_digits.get(jump.id).cloned();
        assert!(why(&app).is_some_and(|w| w.starts_with("Hold ")));
        let ctrl = Modifier::ControlLeft;
        hold(&mut app, jump, &[(ctrl, true, ACCEL), (ctrl, false, Mods::NONE)]);
        assert_eq!(why(&app).as_deref(), Some("Already used by Go to tab (9 is the last)."));
        assert_eq!(jump.held(&app), jump.default);
    }
}
