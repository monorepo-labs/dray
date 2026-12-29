use rune::{El, Icon, icon, row, text};
use ui_icons::lucide;
use ui_theme::{radius, type_};

use crate::Look;

/// The caps of one hint: a group per chord, a slash between groups.
pub type Caps = Vec<Vec<String>>;

/// Parts the keys that share one cap, so `[]` doesn't read as one rectangle.
const FOLD: char = '\u{2009}';

/// `formatChords`: chords that share their modifiers fold into one group whose
/// last cap holds every key, `⌘ Shift ↑↓`. A chord's own key is its last cap.
pub fn fold(chords: &[Vec<String>]) -> Caps {
    let chords: Vec<_> = chords.iter().filter_map(|c| c.split_last()).collect();
    let Some((_, mods)) = chords.first().copied() else {
        return Vec::new();
    };
    if chords.iter().any(|(_, m)| *m != mods) {
        return chords
            .iter()
            .map(|(key, mods)| [mods.to_vec(), vec![key.to_string()]].concat())
            .collect();
    }
    let keys: Vec<&str> = chords.iter().map(|(key, _)| key.as_str()).collect();
    vec![[mods.to_vec(), vec![keys.join(&FOLD.to_string())]].concat()]
}

/// `kbd.tsx`: one keycap.
pub fn kbd(look: &Look, cap: &str) -> El {
    keycap(look, cap, look.c.muted_foreground)
}

/// [`kbd`] whose label turns `lit` with the hover group it sits in, as a menu's lit row does.
pub(crate) fn keycap(look: &Look, cap: &str, lit: rune::Color) -> El {
    let ink = |e: El| e.color(look.c.muted_foreground).group_color(lit);
    // An arrow in the font sits a pixel high beside ⌘ and thins out this small.
    let key = |key: &str| match arrow(key) {
        Some(arrow) => ink(icon(arrow, 12.0)),
        None => ink(text(key).font(type_::medium(type_::XS))),
    };
    row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .gap(4.0)
        .center()
        .radius(radius::SM)
        .fill(look.c.muted)
        .children(cap.split(FOLD).map(key))
}

pub(crate) fn arrow(cap: &str) -> Option<&'static Icon> {
    match cap {
        "←" => Some(&lucide::ARROW_LEFT),
        "↑" => Some(&lucide::ARROW_UP),
        "→" => Some(&lucide::ARROW_RIGHT),
        "↓" => Some(&lucide::ARROW_DOWN),
        _ => None,
    }
}

/// `ShortcutKeys.tsx`: a hint's caps. `None` where nothing is bound, which must
/// leave no gap behind it.
pub fn shortcut_keys(look: &Look, caps: &Caps) -> Option<El> {
    shortcut_keys_lit(look, caps, look.c.muted_foreground)
}

/// [`shortcut_keys`] whose keys turn `lit` with the hover group they sit in.
pub fn shortcut_keys_lit(look: &Look, caps: &Caps, lit: rune::Color) -> Option<El> {
    if caps.is_empty() {
        return None;
    }
    let mut e = row().gap(4.0).items_center();
    for (i, group) in caps.iter().enumerate() {
        if i > 0 {
            e = e.child(text("/").font(type_::XS).color(look.c.muted_foreground));
        }
        e = e.children(group.iter().map(|cap| keycap(look, cap, lit)));
    }
    Some(e)
}

/// `DigitKeys`: modifiers, then `digit`, or the run of `slots` digits they
/// reach. Ten of them end on 0.
pub fn digit_caps(mods: &[String], slots: u8, digit: Option<u8>) -> Caps {
    let run = match (digit, slots) {
        (Some(digit), _) => digit.to_string(),
        (None, 10) => "1–0".into(),
        (None, slots) => format!("1–{slots}"),
    };
    vec![[mods.to_vec(), vec![run]].concat()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(caps: &str) -> Vec<String> {
        caps.split(' ').map(String::from).collect()
    }

    // `formatChords`, from `lib/shortcuts.test.ts`.

    #[test]
    fn folds_keys_under_shared_modifiers_into_one_cap() {
        let caps = fold(&[chord("Ctrl Shift ↑"), chord("Ctrl Shift ↓")]);
        assert_eq!(caps, [["Ctrl", "Shift", "↑\u{2009}↓"]]);
    }

    #[test]
    fn keeps_folded_brackets_apart_so_the_cap_can_split_them() {
        let caps = fold(&[chord("Ctrl Shift ["), chord("Ctrl Shift ]")]);
        let last = caps[0].last().unwrap();
        assert_eq!(last.split(FOLD).collect::<Vec<_>>(), ["[", "]"]);
    }

    #[test]
    fn a_chord_alone_is_its_own_caps() {
        assert_eq!(fold(&[chord("Ctrl Shift [")]), [["Ctrl", "Shift", "["]]);
    }

    #[test]
    fn chords_with_other_modifiers_stay_apart() {
        let caps = fold(&[chord("Shift Tab"), chord("Ctrl E")]);
        assert_eq!(caps, [["Shift", "Tab"], ["Ctrl", "E"]]);
    }

    #[test]
    fn nothing_bound_draws_nothing() {
        assert!(fold(&[]).is_empty() && fold(&[Vec::new()]).is_empty());
        let look = Look::new(ui_theme::Palette::Default, true, false);
        assert!(shortcut_keys(&look, &Vec::new()).is_none());
    }

    #[test]
    fn digits_say_their_run() {
        let mods = chord("Alt");
        assert_eq!(digit_caps(&mods, 10, None), [["Alt", "1–0"]]);
        assert_eq!(digit_caps(&mods, 9, None), [["Alt", "1–9"]]);
        assert_eq!(digit_caps(&mods, 9, Some(3)), [["Alt", "3"]]);
    }
}
