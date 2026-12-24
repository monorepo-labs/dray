//! Commands the app answers itself, which the React app sends to Tauri and no
//! server knows.

use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use rune::Tx;
use serde_json::Value;
use tokio::runtime::Runtime;
use ui_base::{App, Reply};

/// One runtime for the crate, since a pooled HTTP connection dies with its own.
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("updates")
        .enable_all()
        .build()
        .expect("could not start the updates runtime")
});

/// Runs `cmd` in this process and lands its reply as [`App::call`] does. A
/// snapshot answers it from its fixtures and never runs `live`.
pub(crate) fn host(
    app: &mut App,
    cmd: &'static str,
    args: Value,
    live: impl Future<Output = Reply> + Send + 'static,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if app.handle().is_some() {
        run_async(app, live, land);
    } else {
        app.call(cmd, args, land);
    }
}

/// Runs `work` off the UI thread and `land` back on it. Nothing in a snapshot.
pub fn run_async<T: Send + 'static>(
    app: &App,
    work: impl Future<Output = T> + Send + 'static,
    land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
) {
    let Some(handle) = app.handle() else { return };
    RUNTIME.spawn(async move {
        let done = work.await;
        handle.update(move |app, tx| land(app, done, tx));
    });
}

/// Runs `then` once `wait` has passed. Never in a snapshot, whose clock stands still.
pub fn after(app: &App, wait: Duration, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    // Made inside the future: a timer needs the runtime around it from the start.
    let wait = async move { tokio::time::sleep(wait).await };
    run_async(app, wait, move |app, (), tx| then(app, tx));
}
