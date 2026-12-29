//! `lib/islandCapture.ts`: the island's screenshot chord, as it rides
//! `island.captureKey`. A Carbon key code and modifier mask, since the island
//! registers it with `RegisterEventHotKey`, which speaks nothing else.

use crate::Os;

/// The modifiers a chord holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// A physical key, by its `KeyboardEvent.code`, and what is held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub code: &'static str,
    pub mods: Mods,
}

pub const DEFAULT: Chord = Chord {
    code: "Digit2",
    mods: Mods {
        meta: true,
        ctrl: false,
        alt: false,
        shift: true,
    },
};

/// Each code's Carbon `kVK_*` and the cap it draws. Read off the physical key,
/// since ⌥ and ⇧ both rewrite what it types.
#[rustfmt::skip]
const KEYS: [(&str, u32, &str); 60] = [
    ("KeyA", 0, "A"), ("KeyS", 1, "S"), ("KeyD", 2, "D"), ("KeyF", 3, "F"), ("KeyH", 4, "H"), ("KeyG", 5, "G"),
    ("KeyZ", 6, "Z"), ("KeyX", 7, "X"), ("KeyC", 8, "C"), ("KeyV", 9, "V"), ("KeyB", 11, "B"), ("KeyQ", 12, "Q"),
    ("KeyW", 13, "W"), ("KeyE", 14, "E"), ("KeyR", 15, "R"), ("KeyY", 16, "Y"), ("KeyT", 17, "T"), ("KeyO", 31, "O"),
    ("KeyU", 32, "U"), ("KeyI", 34, "I"), ("KeyP", 35, "P"), ("KeyL", 37, "L"), ("KeyJ", 38, "J"), ("KeyK", 40, "K"),
    ("KeyN", 45, "N"), ("KeyM", 46, "M"),
    ("Digit1", 18, "1"), ("Digit2", 19, "2"), ("Digit3", 20, "3"), ("Digit4", 21, "4"), ("Digit5", 23, "5"),
    ("Digit6", 22, "6"), ("Digit7", 26, "7"), ("Digit8", 28, "8"), ("Digit9", 25, "9"), ("Digit0", 29, "0"),
    ("Equal", 24, "="), ("Minus", 27, "-"), ("BracketRight", 30, "]"), ("BracketLeft", 33, "["), ("Quote", 39, "'"),
    ("Semicolon", 41, ";"), ("Backslash", 42, "\\"), ("Comma", 43, ","), ("Slash", 44, "/"), ("Period", 47, "."),
    ("Backquote", 50, "`"), ("Space", 49, "Space"),
    ("F1", 122, "F1"), ("F2", 120, "F2"), ("F3", 99, "F3"), ("F4", 118, "F4"), ("F5", 96, "F5"), ("F6", 97, "F6"),
    ("F7", 98, "F7"), ("F8", 100, "F8"), ("F9", 101, "F9"), ("F10", 109, "F10"), ("F11", 103, "F11"), ("F12", 111, "F12"),
];

/// Carbon's `cmdKey`, `shiftKey`, `optionKey` and `controlKey`.
const META: u32 = 256;
const SHIFT: u32 = 512;
const ALT: u32 = 2048;
const CTRL: u32 = 4096;

fn key(code: &str) -> Option<&'static (&'static str, u32, &'static str)> {
    KEYS.iter().find(|k| k.0 == code)
}

/// The chord as the island stores it. `None` is no chord at all.
pub fn encode(chord: Option<Chord>) -> String {
    let Some(Chord { code, mods }) = chord else {
        return "none".into();
    };
    let held = [
        (mods.meta, META),
        (mods.shift, SHIFT),
        (mods.alt, ALT),
        (mods.ctrl, CTRL),
    ];
    let mask: u32 = held.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
    format!("{} {mask}", key(code).map_or(0, |k| k.1))
}

/// An absent or unreadable value is the default, which is what the island does with it.
pub fn decode(value: Option<&str>) -> Option<Chord> {
    let value = value.unwrap_or_default();
    if value == "none" {
        return None;
    }
    let mut parts = value.split(' ').map(|n| n.parse::<u32>().ok());
    let (code, mask) = (parts.next().flatten(), parts.next().flatten());
    let found = code.and_then(|n| KEYS.iter().find(|k| k.1 == n)).zip(mask);
    let Some((key, mask)) = found else {
        return Some(DEFAULT);
    };
    let held = |bit| mask & bit != 0;
    Some(Chord {
        code: key.0,
        mods: Mods {
            meta: held(META),
            ctrl: held(CTRL),
            alt: held(ALT),
            shift: held(SHIFT),
        },
    })
}

/// The caps a chord draws, modifiers first.
pub fn caps(chord: Chord, os: Os) -> Vec<&'static str> {
    let Mods { meta, ctrl, alt, shift } = chord.mods;
    let mac = os == Os::Mac;
    [
        (meta, if mac { "⌘" } else { "Win" }),
        (ctrl, if mac { "⌃" } else { "Ctrl" }),
        (alt, if mac { "⌥" } else { "Alt" }),
        (shift, "Shift"),
    ]
    .into_iter()
    .filter_map(|(on, cap)| on.then_some(cap))
    .chain(key(chord.code).map(|k| k.2))
    .collect()
}

/// The chord a keystroke spells, or why it cannot be one. It fires in every
/// app, so it must hold ⌘, ⌃ or ⌥: Shift alone would take a letter from
/// whatever is being typed.
pub fn from_press(code: &str, mods: Mods) -> Result<Chord, &'static str> {
    let Some((code, ..)) = key(code) else {
        return Err("That key can't be a shortcut.");
    };
    let Mods { meta, ctrl, alt, shift } = mods;
    if !meta && !ctrl && !alt {
        return Err("Hold ⌘, ⌃ or ⌥.");
    }
    if meta && shift && !ctrl && !alt && ["Digit3", "Digit4", "Digit5"].contains(code) {
        return Err("macOS keeps ⌘ Shift 3, 4 and 5 for screenshots.");
    }
    Ok(Chord { code, mods })
}

#[cfg(test)]
mod tests {
    use super::*;

    const META_SHIFT: Mods = DEFAULT.mods;

    #[test]
    fn spells_the_default_the_way_the_island_registered_it() {
        // kVK_ANSI_2, cmdKey | shiftKey.
        assert_eq!(encode(Some(DEFAULT)), "19 768");
    }

    #[test]
    fn round_trips_through_the_stored_string() {
        let mods = Mods {
            ctrl: true,
            alt: true,
            ..Mods::default()
        };
        let chord = Chord { code: "KeyS", mods };
        assert_eq!(decode(Some(&encode(Some(chord)))), Some(chord));
        assert_eq!(decode(Some("none")), None);
        assert_eq!(decode(None), Some(DEFAULT));
        assert_eq!(decode(Some("garbage")), Some(DEFAULT));
    }

    #[test]
    fn refuses_a_chord_with_no_modifier_and_macos_own() {
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        let meta = Mods {
            meta: true,
            ..Mods::default()
        };
        assert!(from_press("KeyA", shift).is_err());
        assert!(from_press("Digit4", META_SHIFT).is_err());
        assert!(from_press("Enter", meta).is_err());
        assert_eq!(from_press("Digit2", META_SHIFT), Ok(DEFAULT));
    }

    #[test]
    fn draws_a_chord_in_its_own_computers_caps() {
        assert_eq!(caps(DEFAULT, Os::Mac), ["⌘", "Shift", "2"]);
        assert_eq!(caps(DEFAULT, Os::Windows), ["Win", "Shift", "2"]);
    }
}
