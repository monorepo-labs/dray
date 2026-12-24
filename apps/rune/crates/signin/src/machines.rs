use rune::Tx;
use ui_base::servers::ServerStatus;
use ui_base::{App, Reply, Value, json};

pub use ui_base::servers::LOCAL;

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

/// What a sign-in asks of the machine it runs on. The default is the app's own
/// machines; a test or a snapshot puts its answers on `app.part_mut::<Machines>()`.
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
            name: |app, server| app.machines.servers.name(server),
            asleep: |app, server| app.machines.servers.asleep(server),
            wake: |app, server, brief, land| {
                let up = app.cloud.resume_to_look(server, brief);
                app.wait(up, |app, up, tx| {
                    land(app, up.map(|()| Value::Null).map_err(|e| e.text.into()), tx)
                });
            },
            call: |app, server, cmd, args, land| drop(app.call_to(Some(server), cmd, args, land)),
            release: |app, server| {
                app.machines
                    .servers
                    .get(server)
                    .map_or_else(Release::default, |s| Release {
                        connected: s.status == ServerStatus::Connected,
                        restarting: s.restarting,
                        version: s.release.clone(),
                    })
            },
            update: |app, server, land| app.call("update_server", json!({ "server": server }), land),
        }
    }
}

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
