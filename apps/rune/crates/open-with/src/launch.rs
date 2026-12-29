use std::future::Future;
use std::sync::LazyLock;

use rune::Tx;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use ui_base::App;

use crate::{ExternalApp, FILE_OPENER, Kind, Opener, line_url, load, pick_file_opener};

/// Kept for the app's life: the core waits on a launch only a moment, and what
/// reaps an editor closed hours later is this runtime.
static NATIVE: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("open-with")
        .enable_all()
        .build()
        .expect("could not start the thread that opens apps")
});

#[cfg(test)]
thread_local! {
    /// What was selected in the file manager: a fixture's reply lands on a `Tx` nobody reads.
    pub(crate) static REVEALED: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Runs `work` off the UI thread and `land` back on it. Does nothing in a
/// snapshot, which has no window to come back to.
pub(crate) fn native<T: Send + 'static>(
    app: &App,
    work: impl Future<Output = T> + Send + 'static,
    land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
) {
    let Some(handle) = app.handle() else { return };
    NATIVE.spawn(async move {
        let done = work.await;
        handle.update(move |app, tx| land(app, done, tx));
    });
}

/// Hands `path` to `to` as `opener` means it, then `land`s with why it failed, if it did.
pub(crate) fn open_with(
    app: &mut App,
    opener: &Opener,
    to: &ExternalApp,
    path: &str,
    line: Option<u32>,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    if opener.file && to.kind == Kind::Files {
        return reveal(app, path, tx, land);
    }
    let url = opener.file.then(|| line_url(to, path, line)).flatten();
    let target = url.unwrap_or_else(|| path.into());
    let fallback = format!("Could not open {}.", to.name);
    let app_path = to.path.clone();
    if app.handle().is_some() {
        native(app, ui_base::dray_core::apps::open_in_app(app_path, target), land);
    } else {
        let args = json!({ "appPath": app_path, "path": target });
        app.call("open_in_app", args, move |app, reply, tx| {
            let failure = |e: Value| e.as_str().map_or(fallback, str::to_string);
            land(app, reply.map(drop).map_err(failure), tx);
        });
    }
}

/// Selects `path` in the file manager. Only a path that is not there is an error
/// anyone hears of: what the file manager makes of it, Rune logs.
fn reveal(
    app: &mut App,
    path: &str,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Result<(), String>, &mut Tx) + Send + 'static,
) {
    let path = path.to_string();
    let given = path.clone();
    let show = move |found: std::io::Result<std::path::PathBuf>, tx: &mut Tx| {
        let found = found.map_err(|e| e.to_string())?;
        // Windows resolves a path to its `\\?\` form, which Explorer does not take.
        let shown = if cfg!(windows) { given.into() } else { found };
        #[cfg(test)]
        REVEALED.with_borrow_mut(|all| all.push(shown.clone()));
        tx.reveal_path(shown).map_err(|e| e.to_string())
    };
    if app.handle().is_some() {
        native(
            app,
            async move { tokio::fs::canonicalize(path).await },
            move |app, found, tx| {
                let done = show(found, tx);
                land(app, done, tx);
            },
        );
    } else {
        let done = show(std::fs::canonicalize(path), tx);
        land(app, done, tx);
    }
}

/// Opens one file the way the reader asked for in Settings, at `line` where the
/// app takes one. A click on a filename has nowhere to put an error, so every
/// failure selects the file in the file manager instead.
pub fn open_file(app: &mut App, path: &str, line: Option<u32>) {
    let path = path.to_string();
    load(app, move |app, tx| {
        let stored = app.prefs.str(FILE_OPENER.key);
        let to = pick_file_opener(crate::apps(app).unwrap_or_default(), stored).cloned();
        let Some(to) = to else {
            return reveal(app, &path, tx, |_, _, _| {});
        };
        let again = path.clone();
        open_with(app, &FILE_OPENER, &to, &path, line, tx, move |app, done, tx| {
            if let Err(e) = done {
                log::warn!("could not open {again}: {e}");
                reveal(app, &again, tx, |_, _, _| {});
            }
        });
    });
}
