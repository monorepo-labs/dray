//! The servers this app holds a connection to, as the connection last said,
//! and the words a screen says about one.

use std::collections::HashMap;

use dray_core::byo_boat::sandbox::Provider;
use dray_core::servers::{BoatPhase, LOCAL, ServerInfo, ServerKind, ServerStatus};

use ui_wire::server_of_path as server_of;

/// This computer, as its rows name it.
pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

#[derive(Default)]
pub struct Servers {
    /// Every remote, in the order they were added. This Mac is not on it.
    pub list: Vec<ServerInfo>,
    /// This Mac's own server. Its Settings row alone reads it: a call to it
    /// waits out a restart rather than failing, so nothing else dims for one.
    pub local: Option<ServerInfo>,
    /// This machine has no network, as the connection's probe last found.
    pub offline: bool,
    /// Sandbox plugins' names, by provider id.
    pub plugins: HashMap<String, String>,
    /// `list` has been read or told. Until then nobody can say a server is not there.
    pub listed: bool,
}

impl Servers {
    pub fn get(&self, id: &str) -> Option<&ServerInfo> {
        self.list.iter().find(|s| s.id == id)
    }

    /// What the reader calls a server: its name, "This Mac" for the machine the
    /// app runs on, or its provider for a task's machine, which the reader never
    /// picks one by one. A bot's machine is its own, named for its bot.
    pub fn name(&self, id: &str) -> String {
        if id == LOCAL {
            return format!("This {MACHINE}");
        }
        let Some(server) = self.get(id) else {
            return id.into();
        };
        if !server.cloud || server.cloud_bot {
            return server.name.clone();
        }
        match server.provider {
            Some(provider) => self.provider_name(provider),
            None if server.kind == ServerKind::Boat => "Boat".into(),
            None => "Cloud".into(),
        }
    }

    fn provider_name(&self, provider: Provider) -> String {
        match provider {
            Provider::Boat => "Boat".into(),
            Provider::Instabox => "Instabox".into(),
            Provider::Agent37 => "Agent37".into(),
            Provider::E2b => "E2B".into(),
            Provider::Plugin(id) => self.plugins.get(id).cloned().unwrap_or_else(|| id.into()),
        }
    }

    /// A project's name where only text fits, with its machine after it where
    /// that is one remote server. `None` is a project spanning several.
    pub fn project_label(&self, name: &str, server: Option<&str>) -> String {
        match server {
            None | Some(LOCAL) => name.into(),
            Some(server) => format!("{name}-{}", self.name(server)),
        }
    }

    /// Whether `id` can be asked anything right now. This Mac always can.
    pub fn connected(&self, id: &str) -> bool {
        id == LOCAL || self.status(id) == Some(ServerStatus::Connected)
    }

    /// A task's machine, Dray Cloud's or a sandbox's. Never drawn as stopped or
    /// offline: a send wakes it.
    pub fn cloud(&self, id: &str) -> bool {
        self.get(id).is_some_and(|s| s.cloud)
    }

    /// The Cloud machine the reader's bots share.
    pub fn cloud_bot(&self, id: &str) -> bool {
        self.get(id).is_some_and(|s| s.cloud_bot)
    }

    /// Whether `id` reads as unreachable: not connected, and no cloud machine.
    pub fn shown_offline(&self, id: &str) -> bool {
        !self.connected(id) && !self.cloud(id)
    }

    /// How to reach `id` through the server the app follows it by: that server,
    /// and the machine's id in its list. `None` for a server added here.
    pub fn relay_of(&self, id: &str) -> Option<(&str, &str)> {
        let server = self.get(id)?;
        Some((server.via.as_deref()?, server.via_machine.as_deref()?))
            .filter(|(via, machine)| !via.is_empty() && !machine.is_empty())
    }

    /// A remote's connection, `None` for This Mac and one no longer listed.
    pub fn status(&self, id: &str) -> Option<ServerStatus> {
        self.get(id).map(|s| s.status)
    }

    /// Whether a remote not connected is down because this machine is offline,
    /// which no server is to blame for. One turned off is its own reason.
    fn away_from(&self, server: &ServerInfo) -> bool {
        server.on && self.offline
    }

    /// The first half of an unconnected server's line: the server, or this
    /// machine when it is the one without a network.
    pub fn offline_subject(&self, server: &ServerInfo) -> String {
        if self.away_from(server) {
            "You're offline".into()
        } else {
            format!("{} is offline", server.name)
        }
    }

    /// Why an unconnected remote is not connected: its own words where it gave
    /// any, a stopped sandbox's note before them.
    pub fn offline_reason(&self, server: &ServerInfo) -> Option<String> {
        if !server.on {
            return Some("turned off".into());
        }
        if server.status == ServerStatus::Connecting {
            return Some("Reconnecting…".into());
        }
        // Its words are only the network failing.
        if self.away_from(server) {
            return None;
        }
        let note = server.boat.as_ref().and_then(|b| b.note.clone());
        note.or_else(|| server.error.clone())
    }

    /// One line naming a server that is not connected and why. `None` for one
    /// that is, and for This Mac.
    pub fn offline_line(&self, id: &str) -> Option<String> {
        let server = self
            .get(id)
            .filter(|s| s.status != ServerStatus::Connected && !s.cloud)?;
        let subject = self.offline_subject(server);
        Some(match self.offline_reason(server).filter(|r| !r.is_empty()) {
            Some(reason) => format!("{subject} · {reason}"),
            None => subject,
        })
    }

    /// Whether `server`'s rows belong on screen: This Mac's always, a remote's
    /// while it is listed and turned on, whether or not it answers. Off or
    /// removed is the reader saying they don't want it.
    pub fn shown(&self, server: &str) -> bool {
        server == LOCAL || self.get(server).is_some_and(|s| s.on)
    }

    /// The servers whose kept rows stand in for an answer: on, and not connected.
    pub fn unreachable(&self) -> Vec<String> {
        let down = |s: &&ServerInfo| s.on && s.status != ServerStatus::Connected;
        self.list.iter().filter(down).map(|s| s.id.clone()).collect()
    }

    /// Asleep as a send reads it: a sandbox stopped or on its way back, or a
    /// cloud machine with no connection, since the listing that would say
    /// stopped can be 30s behind.
    pub fn asleep(&self, id: &str) -> bool {
        let boat = self.get(id).and_then(|s| s.boat.as_ref());
        boat.is_some_and(|b| b.phase != BoatPhase::Running) || (self.cloud(id) && !self.connected(id))
    }
}

/// `prev` with `server`'s share replaced by `next`, which is how a list merged
/// from several servers takes one's fresh answer. This Mac stays first.
pub fn merge_from<T>(prev: Vec<T>, server: &str, next: Vec<T>, path_of: impl Fn(&T) -> &str) -> Vec<T> {
    let others = prev.into_iter().filter(|item| server_of(path_of(item)) != server);
    if server == LOCAL {
        next.into_iter().chain(others).collect()
    } else {
        others.chain(next).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::server;
    use serde_json::json;

    fn servers(list: Vec<ServerInfo>) -> Servers {
        Servers {
            list,
            ..Servers::default()
        }
    }

    #[test]
    fn names_a_machine_as_the_reader_would() {
        let mut all = servers(vec![
            server("vps", json!({ "name": "hetzner" })),
            server("c", json!({ "cloud": true, "kind": "cloud" })),
            server("b", json!({ "cloud": true, "kind": "boat" })),
            server("e", json!({ "cloud": true, "provider": "e2b" })),
            server("p", json!({ "cloud": true, "provider": "cubicle" })),
            server("bot", json!({ "cloud": true, "cloudBot": true, "name": "Scout" })),
        ]);
        let names: Vec<_> = ["vps", "c", "b", "e", "p", "bot", "gone"].map(|id| all.name(id)).into();
        assert_eq!(names, ["hetzner", "Cloud", "Boat", "E2B", "cubicle", "Scout", "gone"]);
        all.plugins.insert("cubicle".into(), "Cubicle".into());
        assert_eq!(all.name("p"), "Cubicle");
        assert!(["This Mac", "This machine"].contains(&all.name(LOCAL).as_str()));
        assert_eq!(all.project_label("dray", Some("vps")), "dray-hetzner");
        assert_eq!(all.project_label("dray", Some(LOCAL)), "dray");
        assert_eq!(all.project_label("dray", None), "dray");
    }

    #[test]
    fn says_why_a_server_is_down() {
        let down = |more| server("vps", more);
        let line = |more, offline| {
            let mut all = servers(vec![down(more)]);
            all.offline = offline;
            all.offline_line("vps")
        };
        let error = "connection lost";
        let lost = json!({ "status": "disconnected", "error": error });
        assert_eq!(line(lost.clone(), false).unwrap(), "vps is offline · connection lost");
        assert_eq!(line(lost, true).unwrap(), "You're offline");
        let trying = json!({ "status": "connecting", "error": error });
        assert_eq!(line(trying.clone(), false).unwrap(), "vps is offline · Reconnecting…");
        assert_eq!(line(trying, true).unwrap(), "You're offline · Reconnecting…");
        let off = json!({ "status": "disconnected", "on": false });
        assert_eq!(line(off, true).unwrap(), "vps is offline · turned off");
        assert_eq!(
            line(json!({ "status": "disconnected" }), false).unwrap(),
            "vps is offline"
        );
        let boat = json!({ "phase": "stopped", "stopsAt": null, "warning": false, "note": "It would not start" });
        let asleep = json!({ "status": "disconnected", "error": error, "boat": boat });
        assert_eq!(line(asleep, false).unwrap(), "vps is offline · It would not start");
        assert_eq!(line(json!({}), false), None);
        assert_eq!(line(json!({ "status": "disconnected", "cloud": true }), false), None);
    }

    #[test]
    fn a_cloud_machine_and_this_mac_never_read_as_offline() {
        let all = servers(vec![
            server("c", json!({ "status": "disconnected", "cloud": true })),
            server("vps", json!({ "status": "disconnected" })),
        ]);
        assert!(all.connected(LOCAL) && !all.shown_offline(LOCAL));
        assert!(!all.connected("c") && !all.shown_offline("c"));
        assert!(all.shown_offline("vps") && all.shown_offline("gone"));
    }

    #[test]
    fn shows_this_mac_and_a_remote_while_listed_and_on() {
        let on = servers(vec![server("box", json!({ "status": "disconnected" }))]);
        assert!(on.shown(LOCAL) && on.shown("box"));
        assert!(!servers(vec![server("box", json!({ "on": false }))]).shown("box"));
        assert!(!servers(Vec::new()).shown("box"));
    }

    #[test]
    fn names_servers_that_are_on_and_not_connected() {
        let all = servers(vec![
            server("up", json!({})),
            server("down", json!({ "status": "disconnected" })),
            server("trying", json!({ "status": "connecting" })),
            server("off", json!({ "on": false, "status": "disconnected" })),
        ]);
        assert_eq!(all.unreachable(), ["down", "trying"]);
    }

    #[test]
    fn a_sandbox_not_running_and_a_cloud_machine_not_connected_are_asleep() {
        let boat = |phase| json!({ "boat": { "phase": phase, "stopsAt": null, "warning": false, "note": null } });
        let all = servers(vec![
            server("up", boat("running")),
            server("down", boat("stopped")),
            server("back", boat("resuming")),
            server("cloud", json!({ "cloud": true, "status": "disconnected" })),
            server("vps", json!({ "status": "disconnected" })),
        ]);
        let asleep: Vec<_> = all
            .list
            .iter()
            .filter(|s| all.asleep(&s.id))
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(asleep, ["down", "back", "cloud"]);
    }

    #[test]
    fn a_followed_machine_says_how_to_reach_it() {
        let all = servers(vec![
            server("vps", json!({})),
            server("far", json!({ "via": "vps", "viaMachine": "m1" })),
        ]);
        assert_eq!(all.relay_of("far"), Some(("vps", "m1")));
        assert_eq!(all.relay_of("vps"), None);
    }

    #[test]
    fn one_servers_answer_replaces_its_share_alone() {
        let prev = vec!["/a", "dray://vps/b", "dray://nas/c"];
        assert_eq!(
            merge_from(prev.clone(), LOCAL, vec!["/z"], |p| p),
            ["/z", "dray://vps/b", "dray://nas/c"]
        );
        assert_eq!(
            merge_from(prev, "vps", vec!["dray://vps/z"], |p| p),
            ["/a", "dray://nas/c", "dray://vps/z"]
        );
    }
}
