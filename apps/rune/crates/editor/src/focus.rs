//! Typing that starts elsewhere in the app and belongs in the editor
//! (`lib/composerFocus.ts`).

use rune::{Key, KeyEvent, Tx};

use crate::Editor;

/// Whether a key is one the editor takes when nothing else has it: something
/// printable with no modifier but Shift, or paste. Space presses the focused
/// row or button, so it stays where it was pressed.
pub fn hands_over(key: &KeyEvent) -> bool {
    let mods = key.mods;
    match &key.key {
        // `cmd` is the platform's own: ⌘ on a Mac, Ctrl elsewhere.
        Key::Command('v') => mods.cmd && !mods.shift && !mods.alt,
        Key::Text(text) => {
            let printable = text.encode_utf16().count() == 1 && text != " ";
            printable && !mods.cmd && !mods.ctrl && !mods.alt && !mods.logo
        }
        _ => false,
    }
}

/// Moves to the end of the draft and types `key` there, or answers false.
///
/// For an app-wide key handler, which only hears what no focused field took. The caller
/// still says no while a menu, a dialog or a question card is up, or while the
/// editor, drawn under `field`, is not on screen, and tells whoever
/// [`Field::on_change`] tells.
///
/// [`Field::on_change`]: crate::Field::on_change
pub fn take_key(editor: &mut Editor, field: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.text_focused() || !hands_over(key) {
        return false;
    }
    editor.focus(field, tx);
    editor.go_to_end();
    match &key.key {
        Key::Text(text) => editor.insert(text),
        _ => editor.paste_on_focus = true,
    }
    true
}
