use rune::{Key, KeyEvent};

/// `cancelsWindow` in lib/escape.ts: whether macOS would read `key`, left
/// unhandled, as "leave full screen". Escape, and ⌘. beside it.
pub fn cancels_window(key: &KeyEvent) -> bool {
    let command = key.mods.logo || (key.mods.cmd && !key.mods.ctrl);
    let stop = match &key.key {
        Key::Command(c) => *c == '.',
        Key::Text(t) => t == ".",
        _ => false,
    };
    key.key == Key::Escape || (command && stop)
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    #[test]
    fn flags_the_keys_appkit_reads_as_cancel_operation() {
        let key = |key, mods| KeyEvent { key, mods };
        let stop = |mods| key(Key::Text(".".into()), mods);
        let command = Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        };
        let ctrl = Mods {
            cmd: true,
            ctrl: true,
            ..Mods::NONE
        };
        assert!(cancels_window(&key(Key::Escape, Mods::NONE)));
        assert!(cancels_window(&stop(command)));
        assert!(!cancels_window(&stop(Mods::NONE)));
        assert!(!cancels_window(&stop(ctrl)));
        assert!(!cancels_window(&key(Key::Enter, Mods::NONE)));
    }
}
