//! Open files as tabs. The `files` part keeps them in `store.files` and takes
//! orders as `Action::File`; this says both in the row's terms. A row here is a
//! files key: a session, or a pick's `pick:<tab>:<session>`.

use rune::{Tx, icon};
use ui_base::icons::lucide;
use ui_base::store::files::tab_labels;
use ui_base::{Action, App, FileAsk, Tab, TabAct, Value};

/// What a file's key in the row starts with, before its path.
pub const FILE: &str = "file:";

pub fn tabs(app: &App, files: &str) -> Vec<Tab> {
    let held = app.store.files.of(files);
    let labels = tab_labels(held.open.iter().map(|f| f.path.as_str()));
    let ink = app.look().c.muted_foreground;
    let tab = |(file, label): (&ui_base::store::files::OpenFile, String)| {
        let glyph = if file.is_folder() {
            &lucide::FOLDER
        } else {
            &lucide::FILE
        };
        // The Files view's own glyph for one, at the row's size.
        let mark = icon(glyph, 14.0).icon_stroke_scale(0.75).color(ink);
        Tab {
            active: held.active.as_ref() == Some(&file.path),
            ..Tab::new(format!("{FILE}{}", file.path), mark, label)
        }
    };
    held.open.iter().zip(labels).map(tab).collect()
}

/// `None` for a key that is no file's.
pub fn act(app: &mut App, files: &str, act: TabAct, tx: &mut Tx) -> Option<Value> {
    let (key, ask) = match act {
        TabAct::Pick(key) => (key, FileAsk::Activate),
        TabAct::Close(key) => (key, FileAsk::Close),
        TabAct::Reopen(key, _) => (key, FileAsk::Reopen),
        TabAct::Duplicate(_) | TabAct::NewPage => return None,
    };
    let (files, path) = (files.to_string(), key.strip_prefix(FILE)?.to_string());
    app.act(Action::File { files, path, ask }, tx);
    Some(Value::Null)
}
