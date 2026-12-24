//! The chat tab's title, edited in place of its label (`TitleInput`).

use rune::{El, Key, KeyEvent, TextEdit, Tx, text_input};
use ui_base::{App, error_text, json, type_};

use crate::row::{Rename, Rows, item_of, rows};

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
        .on_edit(|app: &mut App| {
            let rename = app.part_mut::<Rows>().rename.as_mut();
            &mut rename.expect("the field is drawn while a title is edited").edit
        })
        .on_submit(|app: &mut App, _: &mut Tx| finish(app, true))
        .on_focus_change(|app: &mut App, on: bool, _: &mut Tx| {
            if !on {
                finish(app, true);
            }
        })
        .on_input_key(|app: &mut App, key: &KeyEvent, _: &mut Tx| {
            let escaped = key.key == Key::Escape;
            if escaped {
                finish(app, false);
            }
            escaped
        });
    Some(field)
}

/// Opens the field on `row`'s title, the caret at its end: a rename is usually
/// an edit, and one stray key would otherwise erase the lot.
pub fn start(app: &mut App, row: &str, tx: &mut Tx) -> bool {
    let Some(item) = item_of(app, row).filter(|i| app.store.bot_at(&i.cwd).is_none()) else {
        return false;
    };
    let mut edit = TextEdit::new(item.title.clone());
    edit.set_caret(item.title.len());
    app.part_mut::<Rows>().rename = Some(Rename { row: row.into(), edit });
    tx.focus(FIELD, false);
    true
}

/// Closes the field. An empty or unchanged title saves nothing.
pub fn finish(app: &mut App, save: bool) {
    let Some(rename) = app.part_mut::<Rows>().rename.take() else {
        return;
    };
    let title = rename.edit.text.trim().to_string();
    let same = item_of(app, &rename.row).is_none_or(|i| i.title == title);
    if !save || title.is_empty() || same {
        return;
    }
    let args = json!({ "sessionId": rename.row, "title": title });
    app.call("rename_session", args, |_, reply, _| {
        if let Err(e) = reply {
            log::warn!("rename failed: {}", error_text(&e));
        }
    });
}
