//! Puts the part in states a snapshot's instant server can't leave it in.

use ui_base::App;
use ui_base::rune::TextEdit;

use crate::comment::Comments;
use crate::dialog::{self, Forms};

/// A comment written on an issue (`linear:u1`), on its way or refused.
pub fn comment(app: &mut App, key: &str, text: &str, posting: bool, failed: Option<&str>) {
    let draft = app.part_mut::<Comments>().at(key);
    draft.edit = TextEdit::new(text);
    draft.posting = posting;
    draft.failed = failed.map(str::to_string);
}

/// What is written in the open form.
pub fn write(app: &mut App, title: &str, body: &str) {
    dialog::write(app, title, body);
}

/// The open form, on its way or refused.
pub fn filing(app: &mut App, busy: bool, failed: Option<&str>) {
    if let Some(form) = &mut app.part_mut::<Forms>().open {
        form.busy = busy;
        form.failed = failed.map(str::to_string);
    }
}

/// A picture open over the window.
pub fn picture(app: &mut App, url: &str, name: &str) {
    crate::asset::open(app, url, name);
}

/// The panel's read, still out.
pub fn reading(app: &mut App, session: &str) {
    let links = app.store.session(session).map(|i| i.issues.clone()).unwrap_or_default();
    app.part_mut::<crate::data::Issues>().hold(&links);
}
