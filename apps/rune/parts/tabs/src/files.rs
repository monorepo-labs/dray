//! Open files as tabs. The `files` part keeps them in `store.files` and takes
//! orders as `Action::File`; this says both in the row's terms. A row here is a
//! files key: a session, or a pick's `pick:<tab>:<session>`.

use rune::Tx;
use ui_base::icons::file_icon;
use ui_base::store::files::tab_labels;
use ui_base::{Action, App, FileAsk, Tab, TabAct, Value};

/// What a file's key in the row starts with, before its path.
pub const FILE: &str = "file:";

pub fn tabs(app: &App, files: &str) -> Vec<Tab> {
    let held = app.store.files.of(files);
    let labels = tab_labels(held.open.iter().map(|f| f.path.as_str()));
    let tab = |(file, label): (&ui_base::store::files::OpenFile, String)| {
        let mut mark = file_icon(&file.path, file.is_folder(), 14.0);
        // A pick's tabs go without, as in React.
        if !files.starts_with("pick:") {
            mark = ui_docs::tab_icon(app, &ui_docs::files_key(files), &file.path, mark);
        }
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
