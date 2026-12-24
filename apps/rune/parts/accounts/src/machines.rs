//! The machines this tab can be about. Only this one until the `machines` job
//! lands: it fills [`crate::state::State::machines`] and sends [`call_on`] to
//! the right server, and nothing else here has to change.

use ui_base::{App, Reply, Value, json};

use crate::data::MACHINE;
use crate::state::State;

/// The app's own server (`LOCAL`).
pub const LOCAL: &str = "local";

/// A remote server as the picker lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// One of Dray Cloud's, which sleeps when idle and is woken by looking.
    pub cloud: bool,
    pub asleep: bool,
}

pub fn name(app: &App, id: &str) -> String {
    if id == LOCAL {
        return format!("This {MACHINE}");
    }
    let found = app.part::<State>().and_then(|s| s.machines.iter().find(|m| m.id == id));
    found.map_or_else(|| id.into(), |m| m.name.clone())
}

/// Whether `id` is a cloud machine that answers nothing until it is woken.
pub fn asleep(app: &App, id: &str) -> bool {
    let state = app.part::<State>();
    state.is_some_and(|s| s.machines.iter().any(|m| m.id == id && m.cloud && m.asleep))
}

type Land = Box<dyn FnOnce(&mut App, Reply) + Send>;

/// A call kept back from the wire: see [`State::hold`].
pub struct Held {
    pub server: String,
    pub cmd: String,
    pub args: Value,
    pub land: Land,
}

/// [`App::call`], on one server.
pub fn call_on(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply) + Send + 'static,
) {
    let state = app.part_mut::<State>();
    if state.hold.is_some_and(|hold| hold(cmd)) {
        state.held.push(Held {
            server: server.into(),
            cmd: cmd.into(),
            args,
            land: Box::new(land),
        });
        return;
    }
    if server != LOCAL && app.handle().is_some() {
        return land(app, Err(json!(format!("{} is not connected", name(app, server)))));
    }
    app.call(cmd, args, move |app, reply, _| land(app, reply));
}
