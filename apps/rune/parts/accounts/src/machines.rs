//! The machines this tab can be about, reached through `ui_signin`'s [`Machines`].

use ui_base::{App, Reply, Value};
pub use ui_signin::LOCAL;
use ui_signin::Machines;

fn machines(app: &App) -> Machines {
    app.part::<Machines>().copied().unwrap_or_default()
}

pub fn name(app: &App, id: &str) -> String {
    (machines(app).name)(app, id)
}

/// Whether `id` is a cloud machine that answers nothing until it is woken.
pub fn asleep(app: &App, id: &str) -> bool {
    app.machines.servers.cloud(id) && (machines(app).asleep)(app, id)
}

/// Wakes `id`, only to look at it, so briefly.
pub fn wake(app: &mut App, id: &str, land: impl FnOnce(&mut App, Reply) + Send + 'static) {
    (machines(app).wake)(app, id, true, Box::new(move |app, reply, _| land(app, reply)));
}

/// [`App::call`], on one server.
pub fn call_on(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply) + Send + 'static,
) {
    (machines(app).call)(app, server, cmd, args, Box::new(move |app, reply, _| land(app, reply)));
}
