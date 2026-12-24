//! What these tabs know beyond the store: the machines, the sandbox providers,
//! and the browser's profiles. Here until `ui-machines` and the browser have them.

use std::collections::{BTreeSet, HashMap};

use rune::Tx;
use serde_json::{Value, json};
use ui_base::{App, error_text};

use crate::space::split_path;
use crate::{State, state};

/// This machine's own id. No path names it.
pub const LOCAL: &str = "local";
/// A task's own fresh browser profile, which is no profile anyone made.
pub const OWN_PROFILE: &str = "task";
/// The release bot tasks on another machine first shipped in.
const BOT_TASKS: &str = "0.24.0";
/// The built-in providers, in the order every list draws them.
const PROVIDERS: [(&str, &str); 4] = [
    ("boat", "Boat"),
    ("instabox", "Instabox"),
    ("agent37", "Agent37"),
    ("e2b", "E2B"),
];

#[derive(Default)]
pub struct Known {
    pub machines: Vec<Machine>,
    /// Installed sandbox plugins, id and name.
    plugins: Vec<(String, String)>,
    /// The providers each server holds a key for.
    keys: HashMap<String, BTreeSet<String>>,
    /// `None` where there is no browser to have any.
    pub profiles: Option<Profiles>,
    /// A project's move is still being written.
    pub moving: bool,
}

/// One machine of the reader's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub release: Option<String>,
    pub connected: bool,
    pub restarting: bool,
    /// A task's or a bot's own machine, or one reached through another.
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profiles {
    all: Vec<(String, String)>,
    spaces: HashMap<String, String>,
}

impl Profiles {
    fn read(v: &Value) -> Option<Profiles> {
        let named = |p: &Value| Some((p["id"].as_str()?.into(), p["name"].as_str()?.into()));
        let spaces = v["spaces"].as_object().into_iter().flatten();
        Some(Profiles {
            all: v["profiles"].as_array()?.iter().filter_map(named).collect(),
            spaces: spaces
                .filter_map(|(space, id)| Some((space.clone(), id.as_str()?.into())))
                .collect(),
        })
    }

    /// The space's pick, or `None` where it follows Settings › Browser: it
    /// picked none, or one since deleted.
    pub fn of(&self, space: &str) -> Option<&str> {
        let id = self.spaces.get(space)?.as_str();
        (id == OWN_PROFILE || self.name(id).is_some()).then_some(id)
    }

    pub fn name(&self, id: &str) -> Option<String> {
        self.all.iter().find(|p| p.0 == id).map(|p| p.1.clone())
    }

    pub fn ids(&self) -> Vec<String> {
        self.all.iter().map(|p| p.0.clone()).collect()
    }
}

fn machines(v: &Value) -> Vec<Machine> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let on = |v: &Value| v.as_bool().unwrap_or(false);
    let read = |s: &Value| Machine {
        id: text(&s["id"]),
        name: text(&s["name"]),
        kind: text(&s["kind"]),
        release: s["release"].as_str().map(Into::into),
        connected: s["status"] == "connected",
        restarting: on(&s["restarting"]),
        hidden: on(&s["cloud"]) || s["via"].is_string(),
    };
    v.as_array().into_iter().flatten().map(read).collect()
}

fn known(app: &mut App) -> &mut Known {
    &mut app.part_mut::<State>().known
}

/// Reads all of it. A server that knows a command not answers nothing to draw.
pub fn read(app: &mut App) {
    app.call("list_servers", json!({}), |app, reply, _| {
        if let Ok(list) = reply {
            known(app).machines = machines(&list);
        }
    });
    app.call("browser_profiles", json!({}), |app, reply, _| {
        known(app).profiles = reply.ok().and_then(|v| Profiles::read(&v));
    });
    read_plugins(app);
}

/// Folds in a change the server tells of.
pub fn event(name: &str, payload: &Value, app: &mut App) {
    match name {
        "servers_changed" => known(app).machines = machines(payload),
        "browser_profiles" => known(app).profiles = Profiles::read(payload),
        "plugins_changed" => read_plugins(app),
        _ => {}
    }
}

fn read_plugins(app: &mut App) {
    app.call("sandbox_plugins", json!({}), |app, reply, _| {
        let list = reply.unwrap_or_default();
        let named = |p: &Value| Some((p["id"].as_str()?.to_string(), p["name"].as_str()?.to_string()));
        let mut plugins: Vec<_> = list.as_array().into_iter().flatten().filter_map(named).collect();
        plugins.sort();
        known(app).plugins = plugins;
        read_accounts(app);
    });
}

/// Asks this server which providers it holds a key for: the ones a bot here
/// can start a task on.
pub fn read_accounts(app: &mut App) {
    for (id, _) in providers(app) {
        // An older server takes no `provider` and knows Boat alone.
        let args = if id == "boat" {
            json!({})
        } else {
            json!({ "provider": id })
        };
        app.call("boat_account", args, move |app, reply, _| {
            let held = reply.is_ok_and(|a| a["connected"] == true);
            let keys = known(app).keys.entry(LOCAL.into()).or_default();
            if held {
                keys.insert(id);
            } else {
                keys.remove(&id);
            }
        });
    }
}

/// Every provider a server here can connect: the built-in ones, then plugins.
pub fn providers(app: &App) -> Vec<(String, String)> {
    let built_in = PROVIDERS.iter().map(|(id, name)| (id.to_string(), name.to_string()));
    built_in.chain(state(app).known.plugins.iter().cloned()).collect()
}

/// Whether `server`, or this machine for `None`, holds a key for `provider`.
pub fn holds(app: &App, server: Option<&str>, provider: &str) -> bool {
    let keys = state(app).known.keys.get(server.unwrap_or(LOCAL));
    keys.is_some_and(|k| k.contains(provider))
}

pub fn machine<'a>(app: &'a App, id: &str) -> Option<&'a Machine> {
    state(app).known.machines.iter().find(|m| m.id == id)
}

/// Whether `id` can be asked anything right now.
pub fn connected(app: &App, id: &str) -> bool {
    machine(app, id).is_some_and(|m| m.connected)
}

/// What copy calls the machine the app runs on.
pub fn here() -> &'static str {
    if cfg!(target_os = "macos") {
        "This Mac"
    } else {
        "This machine"
    }
}

/// A server's name, or its id where the list has none.
pub fn name(app: &App, id: &str) -> String {
    if id == LOCAL {
        return here().into();
    }
    machine(app, id).map_or_else(|| id.into(), |m| m.name.clone())
}

/// The server a project is on, `None` for this one.
pub fn of(path: &str) -> Option<&str> {
    split_path(path).0
}

/// Whether a machine says it runs a release from before bot tasks. One that
/// has said none never does.
pub fn too_old(app: &App, id: &str) -> bool {
    let release = machine(app, id).and_then(|m| m.release.as_deref());
    release.is_some_and(|r| older(r, BOT_TASKS))
}

/// `compareVersions` for a floor that is always a full release: a beta of the
/// same version comes before it.
fn older(release: &str, floor: &str) -> bool {
    let numbers = |v: &str| -> Vec<u32> { v.split('.').map(|n| n.parse().unwrap_or(0)).collect() };
    let (core, beta) = release
        .split_once('-')
        .map_or((release, false), |(core, _)| (core, true));
    let (have, want) = (numbers(core), numbers(floor));
    have < want || (have == want && beta)
}

/// Where a machine's update stands, from the press on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    /// The release it ran when Update was pressed. Another one back is done.
    from: Option<Option<String>>,
    /// What came of the last press, where it was nothing.
    pub said: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Behind,
    Updating,
    Done,
}

/// How far `id`'s update has got.
pub fn stage(app: &App, id: &str) -> Stage {
    let Some(from) = state(app).updates.get(id).and_then(|u| u.from.as_ref()) else {
        return Stage::Behind;
    };
    match machine(app, id) {
        Some(m) if m.connected && !m.restarting && m.release != *from => Stage::Done,
        _ => Stage::Updating,
    }
}

/// Has a machine update itself. It restarts once idle and comes back on the new release.
pub fn update(app: &mut App, id: &str) {
    let from = machine(app, id).and_then(|m| m.release.clone());
    let update = Update {
        from: Some(from),
        said: None,
    };
    app.part_mut::<State>().updates.insert(id.into(), update);
    let id = id.to_string();
    app.call(
        "update_server",
        json!({ "server": id }),
        move |app, reply, _: &mut Tx| {
            let said = match reply {
                Ok(answer) if answer != "current" => return,
                Ok(_) => "No newer release yet".into(),
                Err(e) => error_text(&e),
            };
            // The tab may have closed since, and forgotten the press with it.
            if let Some(update) = app.part_mut::<State>().updates.get_mut(&id) {
                *update = Update {
                    from: None,
                    said: Some(said),
                };
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsSpaces;

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = App::with_parts(&[&SettingsSpaces]);
        app.answers(answers);
        app
    }

    fn mini(release: &str, more: Value) -> Value {
        let mut m = json!({ "id": "mini", "name": "Mini", "kind": "mac", "status": "connected", "release": release });
        m.as_object_mut()
            .unwrap()
            .extend(more.as_object().cloned().unwrap_or_default());
        json!([m])
    }

    #[test]
    fn an_older_release_reads_older_and_a_beta_before_its_own() {
        for (release, is) in [
            ("0.23.9", true),
            ("0.24.0-beta.2", true),
            ("0.24.0", false),
            ("1.0.0-beta.1", false),
        ] {
            assert_eq!(older(release, BOT_TASKS), is, "{release}");
        }
    }

    #[test]
    fn a_machine_that_named_no_release_is_never_behind() {
        let mut app = app(&[]);
        event(
            "servers_changed",
            &json!([{ "id": "mini", "name": "Mini", "release": null }]),
            &mut app,
        );
        assert!(!too_old(&app, "mini"));
        assert!(!too_old(&app, "gone"));
    }

    #[test]
    fn an_update_is_done_once_another_release_is_back_up() {
        let mut app = app(&[("update_server", json!("restarting"))]);
        event("servers_changed", &mini("0.20.0", json!({})), &mut app);
        assert_eq!(stage(&app, "mini"), Stage::Behind);
        update(&mut app, "mini");
        assert_eq!(stage(&app, "mini"), Stage::Updating);
        event(
            "servers_changed",
            &mini("0.30.0", json!({ "restarting": true })),
            &mut app,
        );
        assert_eq!(stage(&app, "mini"), Stage::Updating);
        event("servers_changed", &mini("0.30.0", json!({})), &mut app);
        assert_eq!(stage(&app, "mini"), Stage::Done);
    }

    #[test]
    fn a_channel_with_nothing_newer_says_so() {
        let mut app = app(&[("update_server", json!("current"))]);
        event("servers_changed", &mini("0.20.0", json!({})), &mut app);
        update(&mut app, "mini");
        assert_eq!(stage(&app, "mini"), Stage::Behind);
        let said = state(&app).updates["mini"].said.as_deref();
        assert_eq!(said, Some("No newer release yet"));
    }

    #[test]
    fn providers_are_the_built_in_ones_then_plugins_and_only_keys_held_count() {
        let mut app = app(&[
            ("sandbox_plugins", json!([{ "id": "cubicle", "name": "Cubicle" }])),
            ("boat_account", json!({ "connected": true })),
        ]);
        read(&mut app);
        let ids: Vec<_> = providers(&app).into_iter().map(|p| p.0).collect();
        assert_eq!(ids, ["boat", "instabox", "agent37", "e2b", "cubicle"]);
        assert!(holds(&app, None, "cubicle"));
        assert!(!holds(&app, Some("mini"), "boat"));
        assert!(state(&app).known.profiles.is_none(), "no browser answered");
    }

    #[test]
    fn a_space_on_a_deleted_profile_follows_the_browsers_setting() {
        let p = Profiles::read(&json!({
            "profiles": [{ "id": "default", "name": "Default" }],
            "spaces": { "Work": "default", "Side": "gone", "Own": "task" },
        }))
        .unwrap();
        assert_eq!(
            (p.of("Work"), p.of("Side"), p.of("Own"), p.of("None")),
            (Some("default"), None, Some("task"), None)
        );
    }
}
