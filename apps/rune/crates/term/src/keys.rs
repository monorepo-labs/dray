//! What a key sends, as xterm.js's `evaluateKeyboardEvent` and its keypress
//! path decide it. Ported from xterm.js (MIT).

use rune::{Key, KeyEvent, KeyPlatform, Tx};

/// A key press as the browser would report it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    pub key: Named,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub meta: bool,
    /// AltGr was held to type this character, which is no modifier of its own.
    pub alt_graph: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Named {
    /// The text typed, and the character its key types alone.
    Text(String, Option<char>),
    Enter,
    Backspace,
    Delete,
    Insert,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    Tab,
    Function(u8),
    #[default]
    Other,
}

/// What the terminal does with a press.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Send(String),
    PageUp,
    PageDown,
    SelectAll,
    Copy,
    Paste,
    /// Not the terminal's: the app's shortcuts may have it.
    Pass,
}

impl Press {
    /// Reads Rune's event, undoing its merge of Ctrl into the primary modifier.
    pub fn read(event: &KeyEvent, tx: &Tx) -> Press {
        let mac = tx.key_platform() == KeyPlatform::Mac;
        let base = tx.key_base();
        let key = match &event.key {
            Key::Text(t) => Named::Text(t.clone(), base),
            Key::Command(c) => Named::Text(c.to_string(), base.filter(char::is_ascii).or(Some(*c))),
            Key::Enter => Named::Enter,
            Key::Backspace => Named::Backspace,
            Key::Delete => Named::Delete,
            Key::Insert => Named::Insert,
            Key::Left => Named::Left,
            Key::Right => Named::Right,
            Key::Up => Named::Up,
            Key::Down => Named::Down,
            Key::Home => Named::Home,
            Key::End => Named::End,
            Key::PageUp => Named::PageUp,
            Key::PageDown => Named::PageDown,
            Key::Escape => Named::Escape,
            Key::Tab => Named::Tab,
            Key::Function(n) => Named::Function(*n),
            _ => Named::Other,
        };
        let m = event.mods;
        Press {
            key,
            shift: m.shift,
            alt: m.alt,
            ctrl: m.ctrl || (!mac && m.cmd && !m.logo),
            meta: m.logo || (mac && m.cmd && !m.ctrl),
            alt_graph: tx.key_modifier_state().alt_graph(),
        }
    }
}

/// A US key's own character and the one Shift types, by the characters xterm maps.
const KEYS: [(char, char); 21] = [
    ('0', ')'),
    ('1', '!'),
    ('2', '@'),
    ('3', '#'),
    ('4', '$'),
    ('5', '%'),
    ('6', '^'),
    ('7', '&'),
    ('8', '*'),
    ('9', '('),
    (';', ':'),
    ('=', '+'),
    (',', '<'),
    ('-', '_'),
    ('.', '>'),
    ('/', '?'),
    ('`', '~'),
    ('[', '{'),
    ('\\', '|'),
    (']', '}'),
    ('\'', '"'),
];

/// The unshifted character of the key that typed `c`, which is what a browser's `keyCode` names.
fn unshifted(c: char) -> char {
    KEYS.iter()
        .find(|(_, s)| *s == c)
        .map_or(c.to_ascii_lowercase(), |(k, _)| *k)
}

/// Whether `press` is on a digit row the window takes before the terminal hears
/// it: ⌥1–0 for sessions, ⌘1–9 (Ctrl off a Mac) for tabs. The defaults, until
/// base holds the reader's own.
pub fn digit_row(press: &Press, platform: KeyPlatform) -> bool {
    let Named::Text(text, base) = &press.key else {
        return false;
    };
    let digit = base.or(text.chars().next()).map(unshifted);
    let (own, other) = match platform {
        KeyPlatform::Mac => (press.meta, press.ctrl),
        _ => (press.ctrl, press.meta),
    };
    match (own, press.alt) {
        _ if other || press.shift || press.alt_graph => false,
        (true, false) => matches!(digit, Some('1'..='9')),
        (false, true) => matches!(digit, Some('0'..='9')),
        _ => false,
    }
}

/// `press` as a terminal takes it. `app_cursor` is DECCKM.
pub fn evaluate(press: &Press, app_cursor: bool, platform: KeyPlatform) -> Outcome {
    let mac = platform == KeyPlatform::Mac;
    let &Press {
        shift, alt, ctrl, meta, ..
    } = press;
    let mods = shift as u8 | (alt as u8) << 1 | (ctrl as u8) << 2 | (meta as u8) << 3;
    let send = |s: String| Outcome::Send(s);
    let cursor = |end: char| {
        send(match (mods, app_cursor) {
            (0, true) => format!("\x1bO{end}"),
            (0, false) => format!("\x1b[{end}"),
            _ => format!("\x1b[1;{}{end}", mods + 1),
        })
    };
    let arrow = |end| if meta { Outcome::Pass } else { cursor(end) };
    let tilde = |n: u8| {
        send(match mods {
            0 => format!("\x1b[{n}~"),
            _ => format!("\x1b[{n};{}~", mods + 1),
        })
    };
    let page = |n: u8, scroll| match (shift, ctrl) {
        (true, _) => scroll,
        (_, true) => send(format!("\x1b[{n};{}~", mods + 1)),
        _ => send(format!("\x1b[{n}~")),
    };
    let escaped = |s: &str| send(if alt { format!("\x1b{s}") } else { s.into() });
    match &press.key {
        Named::Backspace => escaped(if ctrl { "\x08" } else { "\x7f" }),
        Named::Tab if shift => send("\x1b[Z".into()),
        Named::Tab => send("\t".into()),
        Named::Enter => escaped("\r"),
        Named::Escape => escaped("\x1b"),
        Named::Left => arrow('D'),
        Named::Right => arrow('C'),
        Named::Up => arrow('A'),
        Named::Down => arrow('B'),
        // The two halves the browser itself does off a Mac, and xterm leaves to it.
        Named::Insert if !mac && shift && !ctrl => Outcome::Paste,
        Named::Insert if !mac && ctrl && !shift => Outcome::Copy,
        Named::Insert if shift || ctrl => Outcome::Pass,
        Named::Insert => send("\x1b[2~".into()),
        Named::Delete => tilde(3),
        Named::Home => cursor('H'),
        Named::End => cursor('F'),
        Named::PageUp => page(5, Outcome::PageUp),
        Named::PageDown => page(6, Outcome::PageDown),
        // Third-level shift, which the browser would type with.
        Named::Function(_)
            if alt
                && !meta
                && (if mac {
                    !ctrl
                } else {
                    ctrl && platform == KeyPlatform::Windows
                }) =>
        {
            Outcome::Pass
        }
        Named::Function(n @ 1..=4) => {
            let end = (b'P' + n - 1) as char;
            send(match mods {
                0 => format!("\x1bO{end}"),
                _ => format!("\x1b[1;{}{end}", mods + 1),
            })
        }
        Named::Function(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][*n as usize - 5]),
        Named::Function(_) | Named::Other => Outcome::Pass,
        Named::Text(text, base) => typed(press, text, *base, platform),
    }
}

fn typed(press: &Press, text: &str, base: Option<char>, platform: KeyPlatform) -> Outcome {
    let mac = platform == KeyPlatform::Mac;
    let &Press {
        shift,
        alt,
        ctrl,
        meta,
        alt_graph,
        ..
    } = press;
    let Some(first) = text.chars().next() else {
        return Outcome::Pass;
    };
    let plain = || Outcome::Send(text.into());
    if alt_graph && !meta {
        return plain();
    }
    let key = unshifted(base.unwrap_or(first));
    let one = |c: char| Outcome::Send(c.into());
    match (ctrl, alt, meta) {
        (false, false, false) => plain(),
        (true, false, false) if !shift => match key {
            'a'..='z' => one((key as u8 - b'a' + 1) as char),
            ' ' => one('\0'),
            '3'..='7' => one((key as u8 - b'3' + 27) as char),
            '8' => one('\x7f'),
            '[' => one('\x1b'),
            '\\' => one('\x1c'),
            ']' => one('\x1d'),
            _ => Outcome::Pass,
        },
        // Paste as plain text, which every webview but a Mac's gives this chord.
        (true, false, false) if key == 'v' && !mac => Outcome::Paste,
        (true, false, _) if first == '_' || (shift && key == '-') => one('\x1f'),
        (true, false, _) if first == '@' || (shift && key == '2') => one('\0'),
        // Windows types a third level with Ctrl+Alt, a Mac with Option.
        (true, true, false) if platform == KeyPlatform::Windows && first != key => plain(),
        (false, true, false) if mac => plain(),
        (_, true, false) if !mac => {
            let shifted = KEYS.iter().find(|(k, _)| *k == key);
            let sent = match (shifted, key) {
                (Some(&(plain, up)), _) => {
                    if shift {
                        up
                    } else {
                        plain
                    }
                }
                (_, 'a'..='z') if ctrl => (key as u8 - b'a' + 1) as char,
                (_, 'a'..='z') if shift => key.to_ascii_uppercase(),
                (_, 'a'..='z') => key,
                (_, ' ') if ctrl => '\0',
                (_, ' ') => ' ',
                _ => return Outcome::Pass,
            };
            Outcome::Send(format!("\x1b{sent}"))
        }
        (false, false, true) if mac && !shift => match key {
            'a' => Outcome::SelectAll,
            'c' => Outcome::Copy,
            'v' => Outcome::Paste,
            _ => Outcome::Pass,
        },
        _ => Outcome::Pass,
    }
}

/// Text on its way in from the clipboard: a terminal's line ends, bracketed where asked for.
pub fn pasted(text: &str, bracketed: bool) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    match bracketed {
        true => format!("\x1b[200~{text}\x1b[201~"),
        false => text,
    }
}

/// The cases of xterm.js's `Keyboard.test.ts`, less the ones for options Dray leaves off.
#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Named, mods: &str) -> Press {
        Press {
            key,
            shift: mods.contains('s'),
            alt: mods.contains('a'),
            ctrl: mods.contains('c'),
            meta: mods.contains('m'),
            alt_graph: false,
        }
    }

    fn sent(key: Named, mods: &str, app_cursor: bool, platform: KeyPlatform) -> Option<String> {
        match evaluate(&press(key, mods), app_cursor, platform) {
            Outcome::Send(s) => Some(s),
            _ => None,
        }
    }

    fn linux(key: Named, mods: &str) -> Option<String> {
        sent(key, mods, false, KeyPlatform::Linux)
    }

    fn text(t: &str) -> Named {
        Named::Text(t.into(), t.chars().next())
    }

    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    #[test]
    fn unmodified_keys_send_their_sequences() {
        for (key, want) in [
            (Named::Backspace, "\x7f"),
            (Named::Tab, "\t"),
            (Named::Enter, "\r"),
            (Named::Escape, "\x1b"),
            (Named::PageUp, "\x1b[5~"),
            (Named::PageDown, "\x1b[6~"),
            (Named::End, "\x1b[F"),
            (Named::Home, "\x1b[H"),
            (Named::Left, "\x1b[D"),
            (Named::Up, "\x1b[A"),
            (Named::Right, "\x1b[C"),
            (Named::Down, "\x1b[B"),
            (Named::Insert, "\x1b[2~"),
            (Named::Delete, "\x1b[3~"),
            (Named::Function(1), "\x1bOP"),
            (Named::Function(2), "\x1bOQ"),
            (Named::Function(3), "\x1bOR"),
            (Named::Function(4), "\x1bOS"),
            (Named::Function(5), "\x1b[15~"),
            (Named::Function(6), "\x1b[17~"),
            (Named::Function(7), "\x1b[18~"),
            (Named::Function(8), "\x1b[19~"),
            (Named::Function(9), "\x1b[20~"),
            (Named::Function(10), "\x1b[21~"),
            (Named::Function(11), "\x1b[23~"),
            (Named::Function(12), "\x1b[24~"),
        ] {
            assert_eq!(linux(key, ""), some(want));
        }
    }

    #[test]
    fn modified_backspace_tab_enter_and_escape() {
        assert_eq!(linux(Named::Backspace, "c"), some("\x08"));
        assert_eq!(linux(Named::Backspace, "a"), some("\x1b\x7f"));
        assert_eq!(linux(Named::Backspace, "ca"), some("\x1b\x08"));
        assert_eq!(linux(Named::Tab, "s"), some("\x1b[Z"));
        assert_eq!(linux(Named::Enter, "a"), some("\x1b\r"));
        assert_eq!(linux(Named::Enter, "s"), some("\r"));
        assert_eq!(linux(Named::Enter, "c"), some("\r"));
        assert_eq!(linux(Named::Escape, "a"), some("\x1b\x1b"));
    }

    #[test]
    fn delete_carries_its_modifiers() {
        for (mods, n) in [
            ("s", 2),
            ("a", 3),
            ("sa", 4),
            ("c", 5),
            ("sc", 6),
            ("ac", 7),
            ("sac", 8),
        ] {
            assert_eq!(linux(Named::Delete, mods), Some(format!("\x1b[3;{n}~")));
        }
    }

    #[test]
    fn arrows_carry_their_modifiers_and_leave_meta_alone() {
        for (key, end) in [
            (Named::Left, 'D'),
            (Named::Right, 'C'),
            (Named::Up, 'A'),
            (Named::Down, 'B'),
        ] {
            assert_eq!(linux(key.clone(), "c"), Some(format!("\x1b[1;5{end}")));
            assert_eq!(linux(key.clone(), "a"), Some(format!("\x1b[1;3{end}")));
            assert_eq!(linux(key.clone(), "s"), Some(format!("\x1b[1;2{end}")));
            assert_eq!(linux(key, "m"), None);
        }
    }

    #[test]
    fn function_keys_carry_their_modifiers() {
        assert_eq!(linux(Named::Function(1), "s"), some("\x1b[1;2P"));
        assert_eq!(linux(Named::Function(4), "a"), some("\x1b[1;3S"));
        assert_eq!(linux(Named::Function(5), "c"), some("\x1b[15;5~"));
        assert_eq!(linux(Named::Function(12), "c"), some("\x1b[24;5~"));
        assert_eq!(linux(Named::Function(13), ""), None);
    }

    #[test]
    fn application_cursor_keys() {
        for (key, want) in [
            (Named::Left, "\x1bOD"),
            (Named::Up, "\x1bOA"),
            (Named::Right, "\x1bOC"),
            (Named::Down, "\x1bOB"),
            (Named::Home, "\x1bOH"),
            (Named::End, "\x1bOF"),
        ] {
            assert_eq!(sent(key, "", true, KeyPlatform::Linux), some(want));
        }
    }

    #[test]
    fn paging_with_shift_scrolls_and_with_ctrl_is_sent() {
        let go = |key, mods| evaluate(&press(key, mods), false, KeyPlatform::Linux);
        assert_eq!(go(Named::PageUp, "s"), Outcome::PageUp);
        assert_eq!(go(Named::PageDown, "s"), Outcome::PageDown);
        assert_eq!(go(Named::PageUp, "c"), Outcome::Send("\x1b[5;5~".into()));
        assert_eq!(go(Named::PageDown, "c"), Outcome::Send("\x1b[6;5~".into()));
    }

    #[test]
    fn control_characters() {
        for (key, want) in [
            ("a", "\x01"),
            ("c", "\x03"),
            ("w", "\x17"),
            ("z", "\x1a"),
            (" ", "\0"),
            ("3", "\x1b"),
            ("7", "\x1f"),
            ("8", "\x7f"),
            ("[", "\x1b"),
            ("\\", "\x1c"),
            ("]", "\x1d"),
        ] {
            assert_eq!(linux(text(key), "c"), some(want), "{key}");
        }
        assert_eq!(linux(Named::Text("_".into(), Some('-')), "cs"), some("\x1f"));
        assert_eq!(linux(Named::Text("@".into(), Some('2')), "cs"), some("\0"));
        assert_eq!(linux(text("k"), "cs"), None);
    }

    #[test]
    fn a_function_key_under_a_third_level_shift_is_not_sent() {
        let f5 = |mods, platform| evaluate(&press(Named::Function(5), mods), false, platform);
        assert_eq!(f5("a", KeyPlatform::Mac), Outcome::Pass);
        assert_eq!(f5("ca", KeyPlatform::Windows), Outcome::Pass);
        assert_eq!(f5("a", KeyPlatform::Linux), Outcome::Send("\x1b[15;3~".into()));
        assert_eq!(f5("ca", KeyPlatform::Mac), Outcome::Send("\x1b[15;7~".into()));
    }

    #[test]
    fn the_app_s_digit_rows_never_arrive() {
        let on = |key, mods, platform| digit_row(&press(key, mods), platform);
        let (mac, linux) = (KeyPlatform::Mac, KeyPlatform::Linux);
        assert!(on(Named::Text("¡".into(), Some('1')), "a", mac));
        assert!(on(text("0"), "a", linux));
        assert!(on(text("9"), "m", mac));
        assert!(on(text("3"), "c", linux));
        assert!(!on(text("0"), "c", linux));
        assert!(!on(text("3"), "c", mac));
        assert!(!on(text("3"), "ca", linux));
        assert!(!on(text("3"), "", linux));
        assert!(!on(text("a"), "a", linux));
    }

    #[test]
    fn alt_is_escape_off_a_mac() {
        assert_eq!(linux(text("a"), "a"), some("\x1ba"));
        assert_eq!(linux(Named::Text("A".into(), Some('a')), "as"), some("\x1bA"));
        assert_eq!(linux(text("a"), "ca"), some("\x1b\x01"));
        assert_eq!(linux(text(" "), "a"), some("\x1b "));
        assert_eq!(linux(text(" "), "ca"), some("\x1b\0"));
        assert_eq!(linux(text("0"), "a"), some("\x1b0"));
        assert_eq!(linux(Named::Text(")".into(), Some('0')), "as"), some("\x1b)"));
        assert_eq!(linux(Named::Text("\"".into(), Some('\'')), "as"), some("\x1b\""));
    }

    #[test]
    fn option_types_its_character_on_a_mac() {
        let mac = |key, mods| sent(key, mods, false, KeyPlatform::Mac);
        assert_eq!(mac(Named::Text("å".into(), Some('a')), "a"), some("å"));
        assert_eq!(mac(text("a"), "ca"), None);
        assert_eq!(mac(Named::Left, "a"), some("\x1b[1;3D"));
    }

    #[test]
    fn a_mac_keeps_command_for_the_app() {
        let go = |t| evaluate(&press(text(t), "m"), false, KeyPlatform::Mac);
        assert_eq!(go("a"), Outcome::SelectAll);
        assert_eq!(go("c"), Outcome::Copy);
        assert_eq!(go("v"), Outcome::Paste);
        assert_eq!(go("w"), Outcome::Pass);
        assert_eq!(go("k"), Outcome::Pass);
    }

    #[test]
    fn printable_keys_send_what_they_type() {
        for t in ["a", "A", "é", "я", "!", " ", "日本"] {
            assert_eq!(linux(text(t), ""), some(t));
        }
        let graph = Press {
            alt_graph: true,
            ..press(text("@"), "ca")
        };
        assert_eq!(evaluate(&graph, false, KeyPlatform::Linux), Outcome::Send("@".into()));
        assert_eq!(
            sent(Named::Text("@".into(), Some('q')), "ca", false, KeyPlatform::Windows),
            some("@")
        );
    }

    #[test]
    fn the_browsers_own_clipboard_keys_off_a_mac() {
        let go = |key, mods| evaluate(&press(key, mods), false, KeyPlatform::Linux);
        assert_eq!(go(Named::Insert, "s"), Outcome::Paste);
        assert_eq!(go(Named::Insert, "c"), Outcome::Copy);
        assert_eq!(go(text("v"), "cs"), Outcome::Paste);
        assert_eq!(go(text("v"), "c"), Outcome::Send("\x16".into()));
    }

    #[test]
    fn a_paste_ends_lines_as_a_terminal_does() {
        assert_eq!(pasted("a\nb\r\nc\r", false), "a\rb\rc\r");
        assert_eq!(pasted("a\nb", true), "\x1b[200~a\rb\x1b[201~");
    }
}
