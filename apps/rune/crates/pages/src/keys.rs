//! Whose a key is while a page holds the keyboard: the page's, the browser's or the app's. The
//! rules of today's `on_pre_key_event` (`src-tauri/src/cef/cef.rs`).

use browser_pane::PageReload;
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::{Value, json};

const MAC: bool = cfg!(target_os = "macos");

/// Chords the page keeps: editing, find, the location bar.
const PAGE_CHORDS: [char; 7] = ['c', 'v', 'x', 'a', 'z', 'f', 'l'];

/// What a key asks of the browser around the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKey {
    ZoomIn,
    ZoomOut,
    ZoomReset,
    DevTools,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Page,
    Browser(BrowserKey),
    Reload(PageReload),
    App,
}

fn owner(ev: &KeyEvent, mac: bool) -> Owner {
    let m = ev.mods;
    // Off a Mac, Ctrl is the accelerator itself and says nothing more.
    let ctrl = mac && m.ctrl;
    if !m.cmd {
        let digit = matches!(&ev.key, Key::Text(t) if t.len() == 1 && t.as_bytes()[0].is_ascii_digit());
        // Alt+digit jumps between sessions with no accelerator held, bar on a Mac.
        return if !mac && m.alt && !m.shift && digit {
            Owner::App
        } else {
            Owner::Page
        };
    }
    let ch = match &ev.key {
        Key::Command(c) => c.to_ascii_lowercase(),
        // A word at a time, in a Linux or Windows text field.
        Key::Left | Key::Right if !mac && !m.shift && !m.alt => return Owner::Page,
        Key::Left | Key::Up | Key::Right | Key::Down | Key::Enter | Key::Escape => return Owner::App,
        // Text typed with the accelerator is AltGr's.
        _ => return Owner::Page,
    };
    // Redo is the page's, in both of its spellings off a Mac.
    if !mac && !m.alt && ((m.shift && ch == 'z') || (!m.shift && ch == 'y')) {
        return Owner::Page;
    }
    let plain = !m.shift && !m.alt && !ctrl;
    match ch {
        '=' | '+' if plain => Owner::Browser(BrowserKey::ZoomIn),
        '-' if plain => Owner::Browser(BrowserKey::ZoomOut),
        '0' if plain => Owner::Browser(BrowserKey::ZoomReset),
        'r' if plain => Owner::Reload(PageReload::Normal),
        'r' if m.shift && !m.alt && !ctrl => Owner::Reload(PageReload::IgnoreCache),
        'i' if m.alt && !m.shift && !ctrl => Owner::Browser(BrowserKey::DevTools),
        c if plain && PAGE_CHORDS.contains(&c) => Owner::Page,
        c if c.is_ascii_alphanumeric() => Owner::App,
        '[' | '{' | ']' | '}' | ',' | '.' | '/' => Owner::App,
        // Rune names no key, only what it types: these are a US keyboard's digits, `,`, `.` and `/`.
        '!' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '(' | ')' | '<' | '>' | '?' if m.shift => Owner::App,
        _ => Owner::Page,
    }
}

/// Whether a key pressed on a page is the app's to answer.
pub fn goes_to_app(ev: &KeyEvent) -> bool {
    owner(ev, MAC) == Owner::App
}

/// What a key pressed on a page asks of the browser.
pub fn browser_key(ev: &KeyEvent) -> Option<BrowserKey> {
    match owner(ev, MAC) {
        Owner::Browser(key) => Some(key),
        _ => None,
    }
}

/// Keys the page's element passes up, to its own handler for the browser's and on for the app's.
pub(crate) fn leaves_page(ev: &KeyEvent, tx: &Tx) -> bool {
    // An extension's popup has nothing above it to send its edits, so the client does.
    let popup = tx.focused() == Some(crate::pages::POPUP_KEY);
    matches!(owner(ev, MAC), Owner::App | Owner::Browser(_)) || !popup && edit(ev).is_some()
}

/// [`leaves_page`] where the client carries the clipboard between Wayland and Chromium itself.
pub(crate) fn leaves_page_bar_clipboard(ev: &KeyEvent, tx: &Tx) -> bool {
    leaves_page(ev, tx) && !edit(ev).is_some_and(|(what, ..)| ["copy", "cut", "paste"].contains(&what))
}

/// An edit a page's chord makes: Chromium's name for it, then the key as [`press`] takes it. The
/// client sends the edit alone, and a page then never hears the key it could have answered.
pub(crate) fn edit(ev: &KeyEvent) -> Option<(&'static str, &'static str, &'static str, u32)> {
    if owner(ev, MAC) != Owner::Page {
        return None;
    }
    let m = ev.mods;
    let c = match &ev.key {
        Key::Insert if !MAC && !m.alt && !m.logo => {
            let what = match (m.ctrl || m.cmd, m.shift) {
                (true, false) => "copy",
                (false, true) => "paste",
                _ => return None,
            };
            return Some((what, "Insert", "Insert", 45));
        }
        Key::Command(c) if !m.alt => c.to_ascii_lowercase(),
        _ => return None,
    };
    Some(match (c, m.shift) {
        ('a', false) => ("selectAll", "a", "KeyA", 65),
        ('c', false) => ("copy", "c", "KeyC", 67),
        ('v', false) => ("paste", "v", "KeyV", 86),
        ('x', false) => ("cut", "x", "KeyX", 88),
        ('z', false) => ("undo", "z", "KeyZ", 90),
        ('z', true) => ("redo", "Z", "KeyZ", 90),
        _ => return None,
    })
}

/// The modifiers as DevTools counts them. Off a Mac, `cmd` is Rune's word for Ctrl.
fn bits(m: Mods) -> u32 {
    let (ctrl, meta) = if MAC {
        (m.ctrl, m.cmd || m.logo)
    } else {
        (m.ctrl || m.cmd, m.logo)
    };
    [(m.alt, 1), (ctrl, 2), (meta, 4), (m.shift, 8)]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |bits, (_, bit)| bits | bit)
}

/// `Input.dispatchKeyEvent`'s params. The edit is done after the page heard the key, unless the
/// page refused it.
fn press(key: &str, code: &str, vk: u32, modifiers: u32, down: bool, edit: Option<&str>) -> Value {
    let mut params = json!({
        "type": if down { "rawKeyDown" } else { "keyUp" },
        "key": key,
        "code": code,
        "windowsVirtualKeyCode": vk,
        "nativeVirtualKeyCode": vk,
        "modifiers": modifiers,
    });
    if let Some(edit) = edit.filter(|_| down) {
        params["commands"] = json!([edit]);
    }
    params
}

/// The key event of an editing chord. `None` for any other key.
pub(crate) fn edit_press(ev: &KeyEvent, down: bool) -> Option<Value> {
    let (what, key, code, vk) = edit(ev)?;
    Some(press(key, code, vk, bits(ev.mods), down, Some(what)))
}

/// The key events of modifiers going down or up by themselves, which the client never sends.
pub(crate) fn modifier_presses(before: Mods, held: Mods) -> Vec<Value> {
    let (before, now) = (bits(before), bits(held));
    let keys = [
        (2, "Control", "ControlLeft", 17),
        (8, "Shift", "ShiftLeft", 16),
        (1, "Alt", "AltLeft", 18),
        (4, "Meta", "MetaLeft", 91),
    ];
    let moved = keys.into_iter().filter(|(bit, ..)| (before ^ now) & bit != 0);
    moved
        .map(|(bit, key, code, vk)| press(key, code, vk, now, now & bit != 0, None))
        .collect()
}

pub(crate) fn reload(ev: &KeyEvent, _: &Tx) -> Option<PageReload> {
    match owner(ev, MAC) {
        Owner::Reload(kind) => Some(kind),
        _ => None,
    }
}

/// OpenCode steps through Chrome's zoom presets on its own; Dray steps a level (`Pages::zoom`).
pub(crate) fn no_zoom(_: &KeyEvent) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, held: &str) -> KeyEvent {
        let held: Vec<&str> = held.split('+').collect();
        let has = |name| held.contains(&name);
        KeyEvent {
            key,
            mods: Mods {
                shift: has("shift"),
                cmd: has("cmd"),
                alt: has("alt"),
                ctrl: has("ctrl"),
                ..Mods::default()
            },
        }
    }

    fn chord(c: char, held: &str) -> KeyEvent {
        key(Key::Command(c), held)
    }

    /// The accelerator as Rune reports it: ⌘ alone on a Mac, Ctrl and `cmd` together elsewhere.
    fn both(check: impl Fn(bool, &str)) {
        check(true, "cmd");
        check(false, "cmd+ctrl");
    }

    #[test]
    fn the_page_keeps_editing_find_and_the_location_bar() {
        both(|mac, accel| {
            for c in PAGE_CHORDS {
                assert_eq!(owner(&chord(c, accel), mac), Owner::Page, "{c}");
            }
        });
    }

    #[test]
    fn a_page_chord_with_more_held_is_the_apps() {
        both(|mac, accel| {
            for c in ['c', 'f', 'l'] {
                assert_eq!(owner(&chord(c, &format!("{accel}+shift")), mac), Owner::App);
                assert_eq!(owner(&chord(c, &format!("{accel}+alt")), mac), Owner::App);
            }
        });
    }

    #[test]
    fn zoom_reload_and_devtools_are_the_browsers() {
        both(|mac, accel| {
            for (c, want) in [
                ('=', BrowserKey::ZoomIn),
                ('+', BrowserKey::ZoomIn),
                ('-', BrowserKey::ZoomOut),
                ('0', BrowserKey::ZoomReset),
            ] {
                assert_eq!(owner(&chord(c, accel), mac), Owner::Browser(want));
            }
            assert_eq!(
                owner(&chord('i', &format!("{accel}+alt")), mac),
                Owner::Browser(BrowserKey::DevTools)
            );
            assert_eq!(owner(&chord('r', accel), mac), Owner::Reload(PageReload::Normal));
            assert_eq!(
                owner(&chord('r', &format!("{accel}+shift")), mac),
                Owner::Reload(PageReload::IgnoreCache)
            );
        });
    }

    #[test]
    fn the_app_gets_its_own_chords() {
        both(|mac, accel| {
            for c in ['1', '9', 'b', 'e', 'n', 'k', '[', ']', ',', '.', '/'] {
                assert_eq!(owner(&chord(c, accel), mac), Owner::App, "{c}");
            }
            for c in "{}!@#$%^&*()<>?".chars() {
                assert_eq!(owner(&chord(c, &format!("{accel}+shift")), mac), Owner::App, "{c}");
            }
            for k in [Key::Up, Key::Down, Key::Enter, Key::Escape] {
                assert_eq!(owner(&key(k, accel), mac), Owner::App);
            }
        });
    }

    #[test]
    fn a_word_at_a_time_is_the_pages_off_a_mac() {
        assert_eq!(owner(&key(Key::Left, "cmd+ctrl"), false), Owner::Page);
        assert_eq!(owner(&key(Key::Right, "cmd+ctrl"), false), Owner::Page);
        assert_eq!(owner(&key(Key::Left, "cmd+ctrl+shift"), false), Owner::App);
        assert_eq!(owner(&key(Key::Left, "cmd"), true), Owner::App);
    }

    #[test]
    fn redo_is_the_pages_off_a_mac() {
        assert_eq!(owner(&chord('z', "cmd+ctrl+shift"), false), Owner::Page);
        assert_eq!(owner(&chord('y', "cmd+ctrl"), false), Owner::Page);
        assert_eq!(owner(&chord('z', "cmd+shift"), true), Owner::App);
        assert_eq!(owner(&chord('y', "cmd"), true), Owner::App);
    }

    #[test]
    fn plain_typing_is_the_pages_and_alt_digit_the_apps_off_a_mac() {
        both(|mac, _| {
            assert_eq!(owner(&key(Key::Text("a".into()), ""), mac), Owner::Page);
            assert_eq!(owner(&key(Key::Escape, ""), mac), Owner::Page);
            assert_eq!(owner(&key(Key::Text("1".into()), ""), mac), Owner::Page);
        });
        assert_eq!(owner(&key(Key::Text("1".into()), "alt"), false), Owner::App);
        assert_eq!(owner(&key(Key::Text("1".into()), "alt+shift"), false), Owner::Page);
        assert_eq!(owner(&key(Key::Text("1".into()), "alt"), true), Owner::Page);
    }

    #[test]
    fn altgr_types() {
        assert_eq!(owner(&key(Key::Text("@".into()), "cmd+ctrl+alt"), false), Owner::Page);
    }

    #[test]
    fn a_page_hears_the_key_of_an_edit_and_the_edit_goes_with_it() {
        let accel = if MAC { "cmd" } else { "cmd+ctrl" };
        let held = if MAC { 4 } else { 2 };
        let down = edit_press(&chord('v', accel), true).unwrap();
        assert_eq!(
            (&down["key"], &down["code"], &down["commands"], &down["modifiers"]),
            (&json!("v"), &json!("KeyV"), &json!(["paste"]), &json!(held))
        );
        let up = edit_press(&chord('v', accel), false).unwrap();
        assert_eq!((&up["type"], &up["commands"]), (&json!("keyUp"), &Value::Null));
        for (c, edits) in [
            ('a', true),
            ('c', true),
            ('x', true),
            ('z', true),
            ('f', false),
            ('k', false),
        ] {
            assert_eq!(edit(&chord(c, accel)).is_some(), edits, "{c}");
            assert_eq!(leaves_page(&chord(c, accel), &Tx::default()), edits || c == 'k', "{c}");
        }
        assert!(!leaves_page_bar_clipboard(&chord('v', accel), &Tx::default()));
        assert!(leaves_page_bar_clipboard(&chord('a', accel), &Tx::default()));
        assert_eq!(edit(&key(Key::Text("a".into()), "")), None);
        assert_eq!(edit(&key(Key::Insert, "shift")).map(|e| e.0), (!MAC).then_some("paste"));
    }

    #[test]
    fn a_modifier_is_a_key_of_its_own() {
        let (none, shift) = (Mods::default(), key(Key::Tab, "shift").mods);
        let both = Mods { alt: true, ..shift };
        let said = |before, held| {
            let of = |p: Value| (p["type"].clone(), p["key"].clone(), p["modifiers"].clone());
            modifier_presses(before, held).into_iter().map(of).collect::<Vec<_>>()
        };
        assert_eq!(said(none, shift), [(json!("rawKeyDown"), json!("Shift"), json!(8))]);
        assert_eq!(said(shift, both), [(json!("rawKeyDown"), json!("Alt"), json!(9))]);
        assert_eq!(said(both, shift), [(json!("keyUp"), json!("Alt"), json!(8))]);
        assert!(said(both, both).is_empty());
    }
}
