use super::*;
use crate::Chord;

fn mods(held: &str) -> Mods {
    Mods {
        meta: held.contains('m'),
        ctrl: held.contains('c'),
        alt: held.contains('a'),
        shift: held.contains('s'),
    }
}

#[test]
fn maps_1_to_9_to_slots_0_to_8_and_0_to_the_tenth() {
    assert_eq!(digit_slot("Digit1"), Some(0));
    assert_eq!(digit_slot("Digit9"), Some(8));
    assert_eq!(digit_slot("Digit0"), Some(9));
    assert_eq!((digit_of(0), digit_of(8), digit_of(9)), ('1', '9', '0'));
}

#[test]
fn ignores_keypad_and_letters() {
    assert_eq!(digit_slot("Numpad1"), None);
    assert_eq!(digit_slot("KeyA"), None);
}

/// ⌘0 is "Actual size". The same chord's ⌃0 alias is left to a digit row.
#[test]
fn hands_a_digit_to_the_shortcut_bound_on_the_exact_accelerator() {
    let app = App::bare();
    let (accel, other) = if MAC { ("m", "c") } else { ("c", "m") };
    assert_eq!(app.digit_holder(mods(accel), 9), Some(Shortcut::ZoomReset));
    assert_eq!(app.digit_holder(mods(other), 9), None);
    assert_eq!(app.digit_holder(mods("a"), 9), None);
}

/// ⌘⇧1 records as `!`; only its `code` still says which digit it is.
#[test]
fn finds_a_shifted_digit_by_its_physical_key() {
    let mut app = App::bare();
    app.set_chord(
        Shortcut::Search,
        Chord {
            key: "!".into(),
            meta: true,
            shift: true,
            alt: false,
            code: Some("Digit1".into()),
        },
    );
    let held = mods(if MAC { "ms" } else { "cs" });
    assert_eq!(app.digit_holder(held, 0), Some(Shortcut::Search));
}

#[test]
fn refuses_shift_alone_and_nothing_at_all() {
    assert!(!mods("s").usable());
    assert!(!mods("").usable());
    assert!(mods("cs").usable());
}

#[test]
fn no_two_rows_share_their_default() {
    let mut held: Vec<_> = DigitRow::ALL.iter().map(|r| r.default_mods()).collect();
    held.dedup();
    assert_eq!(held.len(), DigitRow::ALL.len());
    assert!(held.iter().all(|m| m.usable()));
}

#[test]
fn a_rebinding_is_kept_and_its_default_is_not() {
    let mut app = App::bare();
    app.set_digit_mods(DigitRow::SessionJump, Some(mods("cs")));
    assert_eq!(app.digit_mods(DigitRow::SessionJump), mods("cs"));
    assert_eq!(
        app.prefs.get(STORED),
        Some(&json!({ "session.jump": { "meta": false, "ctrl": true, "alt": false, "shift": true } }))
    );
    app.set_digit_mods(DigitRow::SessionJump, Some(mods("a")));
    assert!(!app.any_digit_rebound());
    app.set_digit_mods(DigitRow::TabPick, Some(mods("cs")));
    assert!(app.any_digit_rebound());
    app.reset_digit_mods();
    assert_eq!(app.digit_mods(DigitRow::TabPick), ACCEL);
}
