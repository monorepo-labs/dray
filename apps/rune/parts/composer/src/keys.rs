//! What each key does in the composer, and the ones pressed elsewhere that are
//! still its own.

use rune::{Key, KeyEvent, Mods, Tx};
use ui_base::kit::continue_list;
use ui_base::store::place::LOCAL;
use ui_base::{App, QUESTION_FORM};
use ui_editor::{hands_over, take_key};

use crate::state::{self, Key as Of, current};
use crate::{send, suggest};

/// The agent's guess, where the box is empty for it to fill.
pub fn ghost<'a>(app: &'a App, key: &Of) -> Option<&'a str> {
    let id = key.as_deref().filter(|id| app.store.session(id).is_some())?;
    let empty = state::text(app, key).is_empty() && ui_splits::groups::composer_target(app).is_none();
    suggest::of(app, id).filter(|_| empty)
}

/// A key in the box, before its editor reads it.
pub fn typed(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(of) = current(app) else { return false };
    let Some(editor) = state::editor(app, &of) else {
        return false;
    };
    // Return and the arrows are the input method's own while it composes.
    if editor.composing() {
        return false;
    }
    if app.typing_key(of.as_deref(), key, tx) {
        return true;
    }
    match key.key {
        // The box would keep it to itself, so the page behind is asked here.
        Key::Escape => app.tip_escaped(key, tx) || escape(app, key) || app.last_key(key, tx),
        // Bare alone: ⇧Tab is the next model.
        Key::Tab | Key::Right if key.mods == Mods::NONE => {
            let Some(ghost) = ghost(app, &of).map(String::from) else {
                return false;
            };
            state::write(app, &of, ghost, tx);
            state::note(app);
            true
        }
        // One with a modifier belongs to whichever shortcut claims it.
        Key::Enter if !(key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.logo) => {
            if key.mods.shift {
                newline(app, &of, tx);
            } else {
                send::submit(app, tx);
            }
            true
        }
        _ => false,
    }
}

/// A new line, which carries a list's marker with it. Over a selection it takes
/// the selection's place, as typing does.
fn newline(app: &mut App, of: &Of, tx: &mut Tx) {
    let Some(editor) = state::editor(app, of) else { return };
    let (start, end) = editor.selection();
    let listed = continue_list(editor.value(), start).filter(|_| start == end);
    match listed {
        Some((text, caret)) => editor.set(text, caret),
        None => editor.insert("\n"),
    }
    editor.reveal(&state::field(of), tx);
    state::tell(app, tx);
}

/// Takes back the newest prompt still waiting on a turn. Dictation and an open
/// menu have had the key by now.
fn escape(app: &mut App, key: &KeyEvent) -> bool {
    let waits = |id: &String| app.store.queued.get(id).is_some_and(|q| !q.is_empty());
    let id = current(app).flatten().filter(waits);
    match id.filter(|_| key.mods == Mods::NONE) {
        Some(id) => {
            app.chats(|store| store.cancel_queued(&id));
            true
        }
        None => false,
    }
}

/// A key no focused field took.
pub fn elsewhere(app: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !state::visible(app) || app.menu.is_some() || ui_base::kit::in_dialog(tx) {
        return false;
    }
    let Some(of) = current(app) else { return false };
    if key.key == Key::Escape {
        // A recording has it first, as it does in the box.
        return app.typing_key(of.as_deref(), key, tx) || escape(app, key);
    }
    // An open question's choices answer to keys of their own, while it has the focus.
    if !hands_over(key) || tx.focus_within(QUESTION_FORM) || crate::view::archived(app, &of) {
        return false;
    }
    let Some(editor) = state::editor(app, &of) else {
        return false;
    };
    if !take_key(editor, &state::field(&of), key, tx) {
        return false;
    }
    state::typed(app, tx);
    true
}

/// The machine a composer sends to.
pub fn server(app: &App, of: &Of) -> String {
    let cwd = state::aimed(app, of);
    cwd.map_or(LOCAL.into(), |cwd| ui_base::store::place::server_of(&cwd).into())
}
