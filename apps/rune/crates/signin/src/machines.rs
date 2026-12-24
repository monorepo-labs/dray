use rune::Tx;
use ui_base::{App, Reply, Value};

/// This Mac's own server.
pub const LOCAL: &str = "local";

/// Runs on the UI thread with a call's reply.
pub type Land = Box<dyn FnOnce(&mut App, Reply, &mut Tx) + Send>;

/// How a server's connection stands, for knowing when an update has landed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub connected: bool,
    pub restarting: bool,
    /// The release it says it runs. None from a local build.
    pub version: Option<String>,
}

/// What a sign-in asks of the machine it runs on. The `machines` and `cloud`
/// crates answer these once they are in: whoever wires them up puts theirs on
/// the app with `app.part_mut::<Machines>()`. Until then there is This Mac.
#[derive(Clone, Copy)]
pub struct Machines {
    pub name: fn(&App, &str) -> String,
    /// Asleep as a send reads it (`asleepById`).
    pub asleep: fn(&App, &str) -> bool,
    /// Wakes one to look at it (`resumeToLook`), told whether only briefly.
    pub wake: fn(&mut App, &str, bool, Land),
    pub call: fn(&mut App, &str, &str, Value, Land),
    pub release: fn(&App, &str) -> Release,
    /// Asks one to update itself: `restarting`, or `current`.
    pub update: fn(&mut App, &str, Land),
}

impl Default for Machines {
    fn default() -> Machines {
        Machines {
            name: |_, server| match server {
                LOCAL if cfg!(target_os = "macos") => "This Mac".into(),
                LOCAL => "This machine".into(),
                other => other.into(),
            },
            asleep: |_, _| false,
            wake: |app, _, _, land| land(app, Ok(Value::Null), &mut Tx::default()),
            call: |app, server, cmd, args, land| match server {
                LOCAL => app.call(cmd, args, land),
                _ => land(app, away(), &mut Tx::default()),
            },
            release: |_, _| Release::default(),
            update: |app, _, land| land(app, away(), &mut Tx::default()),
        }
    }
}

fn away() -> Reply {
    Err(Value::String("That server isn't connected.".into()))
}

/// The app's machines, or This Mac alone.
pub(crate) fn machines(app: &App) -> Machines {
    app.part::<Machines>().copied().unwrap_or_default()
}

pub(crate) fn name(app: &App, server: &str) -> String {
    (machines(app).name)(app, server)
}

/// Sends `cmd` to `server`.
pub(crate) fn call(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    (machines(app).call)(app, server, cmd, args, Box::new(land));
}
