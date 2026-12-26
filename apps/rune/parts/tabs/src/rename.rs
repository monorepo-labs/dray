//! The chat tab's title, edited in place of its label (`TitleInput`).

use rune::{El, Key, KeyEvent, TextEdit, Tx, text_input};
use ui_base::{App, Shortcut, error_text, json, pressed, type_};

use crate::row::{Rename, Rows, item_of, items, row, rows};

const FIELD: &str = "tabs/rename";

/// The field, while `row`'s title is being edited.
pub fn renaming(app: &App, row: &str) -> Option<El> {
    let rename = rows(app).rename.as_ref().filter(|r| r.row == row)?;
    let c = &app.look().c;
    let field = text_input(&rename.edit, type_::UI)
        .key(FIELD)
        .single_line()
        .label("Session title")
        .color(c.foreground)
        // As wide as the title it replaces, and no wider than the tab.
        .w_fit()
        .min_w(2.0)
        .shrink()
        .on_edit_opt(|app: &mut App| Some(&mut app.part_mut::<Rows>().rename.as_mut()?.edit))
        .on_submit(|app: &mut App, _: &mut Tx| {
            finish(app, true);
        })
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            if !on {
                leave(app);
            }
        })
        .on_input_key(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let escape = key.key == Key::Escape;
            if escape {
                finish(app, false);
            }
            escape
        });
    Some(field)
}

/// Whether a title is being edited.
pub fn open(app: &App) -> bool {
    rows(app).rename.is_some()
}

fn held(key: &KeyEvent) -> bool {
    key.mods.cmd || key.mods.ctrl || key.mods.alt || key.mods.logo
}

/// A bare key is the field's to act on: ⇧Tab leaves it, and is no Next model.
pub fn typed_in(key: &KeyEvent, tx: &Tx) -> bool {
    tx.focused() == Some(FIELD) && !held(key)
}

/// The field keeps the app's chords to itself, as React's does by stopping any
/// key without ⌘: off a Mac that is every one of them, bar the digit rows, which
/// are read first. The caret's own pass.
pub fn kept_from_app(app: &App, key: &KeyEvent, tx: &Tx) -> bool {
    let mac = cfg!(target_os = "macos");
    let command = if mac { key.mods.cmd } else { key.mods.logo };
    let editing = matches!(&key.key, Key::Command('a' | 'c' | 'v' | 'x' | 'y' | 'z'));
    let chord = || Shortcut::ALL.iter().any(|s| pressed(app, *s, key, tx));
    open(app) && held(key) && !command && !editing && chord()
}

/// Losing the keys saves, unless its tab went first: picking another drops
/// what was typed.
pub fn leave(app: &mut App) -> bool {
    let on = rows(app).rename.as_ref().map(|r| r.row.clone());
    let lit = row(app)
        .filter(|r| Some(&r.id) == on.as_ref())
        .is_some_and(|r| items(app, &r).iter().any(|i| i.active && i.renames));
    finish(app, lit)
}

/// A browser's one-line field drops the breaks of what it is given.
fn unbroken(title: &str) -> String {
    title.replace(['\r', '\n'], "")
}

/// Opens the field on `row`'s title, the caret at its end: a rename is usually
/// an edit, and one stray key would otherwise erase the lot.
pub fn start(app: &mut App, row: &str, tx: &mut Tx) -> bool {
    if open(app) {
        return true;
    }
    let Some(item) = item_of(app, row).filter(|i| app.store.bot_at(&i.cwd).is_none()) else {
        return false;
    };
    let title = unbroken(&item.title);
    let mut edit = TextEdit::new(title.clone());
    edit.set_caret(title.len());
    app.part_mut::<Rows>().rename = Some(Rename { row: row.into(), edit });
    tx.focus(FIELD, false);
    true
}

/// Closes the field, and answers whether it saved: an empty or unchanged title does not.
pub fn finish(app: &mut App, save: bool) -> bool {
    let Some(rename) = app.part_mut::<Rows>().rename.take() else {
        return false;
    };
    let title = rename.edit.text.trim().to_string();
    let same = item_of(app, &rename.row).is_none_or(|i| unbroken(&i.title) == title);
    if !save || title.is_empty() || same {
        return false;
    }
    let args = json!({ "sessionId": rename.row, "title": title });
    app.call("rename_session", args, |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("rename failed: {}", error_text(&e));
        }
    });
    true
}
