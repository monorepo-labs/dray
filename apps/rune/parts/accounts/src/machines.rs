//! The machines this tab can be about, through `ui_signin`'s [`Machines`]: the
//! `machines` job fills that, and lists the others in [`crate::state::State`].

use ui_base::{App, Reply, Value};
pub use ui_signin::LOCAL;
use ui_signin::Machines;

use crate::state::State;

/// A remote server as the picker lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub id: String,
    /// One of Dray Cloud's, which sleeps when idle and is woken by looking.
    pub cloud: bool,
}

fn machines(app: &App) -> Machines {
    app.part::<Machines>().copied().unwrap_or_default()
}

pub fn name(app: &App, id: &str) -> String {
    (machines(app).name)(app, id)
}

/// Whether `id` is a cloud machine that answers nothing until it is woken.
pub fn asleep(app: &App, id: &str) -> bool {
    let listed = app.part::<State>().map_or(&[][..], |s| &s.machines);
    listed.iter().any(|m| m.id == id && m.cloud) && (machines(app).asleep)(app, id)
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
