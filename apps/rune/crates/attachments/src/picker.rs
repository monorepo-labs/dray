use rune::{FileDialogOptions, Tx};
use ui_base::App;

/// What to ask the reader for.
#[derive(Clone, Debug, Default)]
pub struct Pick {
    /// A folder rather than files.
    pub directory: bool,
    pub multiple: bool,
    pub title: Option<&'static str>,
}

/// Opens the system's file dialog and hands `done` the paths chosen: none on
/// cancel. One that is not UTF-8 can't be named to a server, so it is dropped.
pub fn pick_paths(tx: &mut Tx, pick: Pick, done: impl FnOnce(&mut App, Vec<String>, &mut Tx) + 'static) {
    let options = FileDialogOptions {
        title: pick.title.unwrap_or_default().into(),
        ..FileDialogOptions::default()
    };
    let answer = move |app: &mut App, paths: rune::FileDialogFilesResult, tx: &mut Tx| {
        let paths = paths.unwrap_or_else(|e| {
            log::warn!("the file dialog did not open: {e}");
            None
        });
        let named = |p: std::path::PathBuf| p.into_os_string().into_string().ok();
        done(
            app,
            paths.unwrap_or_default().into_iter().filter_map(named).collect(),
            tx,
        );
    };
    let one = |path: rune::FileDialogResult| path.map(|p| p.map(|p| vec![p]));
    match (pick.directory, pick.multiple) {
        (false, true) => tx.open_files(options, answer),
        (true, true) => tx.open_folders(options, answer),
        (false, false) => tx.open_file(options, move |app: &mut App, path, tx| answer(app, one(path), tx)),
        (true, false) => tx.open_folder(options, move |app: &mut App, path, tx| answer(app, one(path), tx)),
    }
}
