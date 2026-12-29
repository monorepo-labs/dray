//! What these tabs know beyond the store: the sandbox providers, who holds a key
//! for one, and the browser's profiles. Here until the browser has those.

use std::collections::{BTreeSet, HashMap};

use rune::Tx;
use serde_json::{Value, json};
use ui_base::cloud::since;
use ui_base::servers::{LOCAL, ServerInfo, ServerStatus};
use ui_base::{App, error_text};

use crate::space::split_path;
use crate::{State, state};

/// A task's own fresh browser profile, which is no profile anyone made.
pub const OWN_PROFILE: &str = "task";
#[derive(Default)]
pub struct Known {
    /// The providers each server holds a key for.
    keys: HashMap<String, BTreeSet<String>>,
    /// What this round of asking has found and has left to hear, and which it is.
    found: HashMap<String, BTreeSet<String>>,
    left: usize,
    asked: usize,
    /// The servers and providers that round was about.
    about: (BTreeSet<String>, Vec<String>),
    /// `None` where there is no browser to have any.
    pub profiles: Option<Profiles>,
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

fn known(app: &mut App) -> &mut Known {
    &mut app.part_mut::<State>().known
}

/// Reads all of it. A server that doesn't know a command answers nothing to draw.
pub fn read(app: &mut App) {
    app.call("browser_profiles", json!({}), |app, reply, _| {
        known(app).profiles = reply.ok().and_then(|v| Profiles::read(&v));
    });
    app.cloud.want_sandboxes();
}

/// Folds in a change the server tells of.
pub fn event(name: &str, payload: &Value, app: &mut App) {
    if name == "browser_profiles" {
        known(app).profiles = Profiles::read(payload);
    }
}

/// Asks each project's own server which providers it holds a key for: the ones
/// its bots can start a task on. All of them land together, once the last has
/// answered.
pub fn read_accounts(app: &mut App) {
    let (servers, all) = asked_about(app);
    known(app).about = (servers.clone(), all.clone());
    let mut asks = Vec::new();
    for server in servers {
        // An older server takes no `provider` and answers for Boat alone.
        let old = app.cloud.server_older_than(&server, since::SANDBOXES);
        let ids = all.iter().cloned();
        asks.extend(ids.filter(|id| id == "boat" || !old).map(|id| (server.clone(), id)));
    }
    let round = known(app);
    round.asked += 1;
    round.found.clear();
    round.left = asks.len();
    let asked = round.asked;
    for (server, id) in asks {
        let args = if id == "boat" {
            json!({})
        } else {
            json!({ "provider": id })
        };
        let from = server.clone();
        app.call_to(Some(&server), "boat_account", args, move |app, reply, _| {
            let known = known(app);
            if known.asked != asked {
                return;
            }
            if reply.is_ok_and(|a| a["connected"] == true) {
                known.found.entry(from).or_default().insert(id);
            }
            known.left -= 1;
            if known.left == 0 {
                known.keys = std::mem::take(&mut known.found);
            }
        });
    }
}

/// The servers the projects are on, and the providers one could hold a key for.
fn asked_about(app: &App) -> (BTreeSet<String>, Vec<String>) {
    let on = |path: &str| of(path).unwrap_or(LOCAL).to_string();
    let servers = app.store.projects.iter().map(|p| on(&p.path)).collect();
    (servers, app.cloud.sandbox_providers())
}

/// Asks again where a project or a plugin came or went while the tab is up.
pub fn follow(app: &mut App) {
    if state(app).known.about != asked_about(app) {
        read_accounts(app);
    }
}

/// Every provider a server here can connect: the built-in ones, then plugins.
pub fn providers(app: &App) -> Vec<(String, String)> {
    let ids = app.cloud.sandbox_providers().into_iter();
    ids.map(|id| (id.clone(), app.cloud.provider_label(&id))).collect()
}

/// Whether `server`, or this machine for `None`, holds a key for `provider`.
pub fn holds(app: &App, server: Option<&str>, provider: &str) -> bool {
    let keys = state(app).known.keys.get(server.unwrap_or(LOCAL));
    keys.is_some_and(|k| k.contains(provider))
}

pub fn machine<'a>(app: &'a App, id: &str) -> Option<&'a ServerInfo> {
    app.machines.servers.get(id)
}

/// The machines a project here can send its bots' tasks to: never a task's or
/// a bot's own, nor one reached through another.
pub fn pickable(app: &App) -> impl Iterator<Item = &ServerInfo> {
    app.machines.servers.list.iter().filter(|m| !m.cloud && m.via.is_none())
}

/// What the reader calls a server.
pub fn name(app: &App, id: &str) -> String {
    app.machines.servers.name(id)
}

/// The server a project is on, `None` for this one.
pub fn of(path: &str) -> Option<&str> {
    split_path(path).0
}

/// Whether a machine says it runs a release from before bot tasks. One that
/// has said none never does.
pub fn too_old(app: &App, id: &str) -> bool {
    pickable(app).any(|m| m.id == id) && app.cloud.server_older_than(id, since::BOT_TASKS)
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

/// What an update is kept under: a row may move to another machine mid-update.
pub fn pressed(at: &str, id: &str) -> String {
    format!("{at}\n{id}")
}

/// How far `id`'s update has got, as pressed on the row `at`.
pub fn stage(app: &App, at: &str, id: &str) -> Stage {
    let Some(from) = state(app).updates.get(&pressed(at, id)).and_then(|u| u.from.as_ref()) else {
        return Stage::Behind;
    };
    match machine(app, id) {
        Some(m) if m.status == ServerStatus::Connected && !m.restarting && m.release != *from => Stage::Done,
        _ => Stage::Updating,
    }
}

/// Has a machine update itself. It restarts once idle and comes back on the new release.
pub fn update(app: &mut App, at: &str, id: &str) {
    let from = machine(app, id).and_then(|m| m.release.clone());
    let update = Update {
        from: Some(from),
        said: None,
    };
    app.part_mut::<State>().updates.insert(pressed(at, id), update);
    let at = pressed(at, id);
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
            if let Some(update) = app.part_mut::<State>().updates.get_mut(&at) {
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
    use ui_base::servers::fixture::server_json;

    fn app(answers: &[(&str, Value)]) -> App {
        let mut app = App::with_parts(&[&SettingsSpaces]);
        let cmds: Vec<&str> = answers.iter().map(|(cmd, _)| *cmd).collect();
        let all: HashMap<_, _> = answers.iter().map(|(cmd, v)| (cmd.to_string(), v.clone())).collect();
        app.answer_everywhere(&cmds, move |cmd, _| Ok(all[cmd].clone()));
        app
    }

    fn mini(app: &mut App, release: Value, restarting: bool) {
        let more = json!({ "name": "Mini", "release": release, "restarting": restarting });
        listed(app, json!([server_json("mini", more)]));
    }

    fn listed(app: &mut App, servers: Value) {
        app.heard_from(LOCAL, "servers_changed", servers, &mut Tx::default());
    }

    #[test]
    fn an_older_release_reads_older_and_a_beta_before_its_own() {
        let mut app = app(&[]);
        for (release, is) in [
            ("0.23.9", true),
            ("0.24.0-beta.2", true),
            ("0.24.0", false),
            ("1.0.0-beta.1", false),
        ] {
            mini(&mut app, json!(release), false);
            assert_eq!(too_old(&app, "mini"), is, "{release}");
        }
    }

    #[test]
    fn a_machine_that_named_no_release_is_never_behind() {
        let mut app = app(&[]);
        mini(&mut app, Value::Null, false);
        assert!(!too_old(&app, "mini"));
        assert!(!too_old(&app, "gone"));
    }

    #[test]
    fn an_update_is_done_once_another_release_is_back_up() {
        let mut app = app(&[("update_server", json!("restarting"))]);
        mini(&mut app, json!("0.20.0"), false);
        assert_eq!(stage(&app, "row", "mini"), Stage::Behind);
        update(&mut app, "row", "mini");
        assert_eq!(stage(&app, "row", "mini"), Stage::Updating);
        mini(&mut app, json!("0.30.0"), true);
        assert_eq!(stage(&app, "row", "mini"), Stage::Updating);
        mini(&mut app, json!("0.30.0"), false);
        assert_eq!(stage(&app, "row", "mini"), Stage::Done);
    }

    #[test]
    fn an_update_shows_on_the_row_that_asked_and_no_other() {
        let mut app = app(&[("update_server", json!("restarting"))]);
        mini(&mut app, json!("0.20.0"), false);
        update(&mut app, "row", "mini");
        assert_eq!(stage(&app, "other", "mini"), Stage::Behind);
    }

    #[test]
    fn a_tasks_own_machine_is_never_behind_nor_picked() {
        let mut app = app(&[]);
        let old = |id: &str, more: Value| {
            let mut s = server_json(id, more);
            s["release"] = json!("0.1.0");
            s
        };
        let machines = json!([
            old("task", json!({ "cloud": true, "kind": "boat" })),
            old("far", json!({ "via": "mini", "viaMachine": "a" })),
            old("mini", json!({})),
        ]);
        listed(&mut app, machines);
        assert_eq!(
            ["task", "far", "mini"].map(|id| too_old(&app, id)),
            [false, false, true]
        );
        assert_eq!(pickable(&app).map(|m| m.id.as_str()).collect::<Vec<_>>(), ["mini"]);
    }

    #[test]
    fn a_project_elsewhere_reads_the_keys_its_own_server_holds() {
        let mut app = app(&[("boat_account", json!({ "connected": true }))]);
        listed(&mut app, json!([server_json("mini", json!({ "release": "0.29.0" }))]));
        app.store.projects = vec![ui_base::store::fixture::project("dray://mini/dray")];
        read_accounts(&mut app);
        assert!(holds(&app, Some("mini"), "boat"));
        assert!(!holds(&app, Some("mini"), "e2b"), "too old for any but Boat");
        assert!(!holds(&app, None, "boat"), "no project here to ask for");
    }

    #[test]
    fn a_channel_with_nothing_newer_says_so() {
        let mut app = app(&[("update_server", json!("current"))]);
        mini(&mut app, json!("0.20.0"), false);
        update(&mut app, "row", "mini");
        assert_eq!(stage(&app, "row", "mini"), Stage::Behind);
        let said = state(&app).updates[&pressed("row", "mini")].said.as_deref();
        assert_eq!(said, Some("No newer release yet"));
    }

    #[test]
    fn providers_are_the_built_in_ones_then_plugins_and_only_keys_held_count() {
        let mut app = app(&[
            ("sandbox_plugins", json!([{ "id": "cubicle", "name": "Cubicle" }])),
            ("boat_account", json!({ "connected": true })),
        ]);
        app.store.projects = vec![ui_base::store::fixture::project("/dray")];
        read(&mut app);
        follow(&mut app);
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
