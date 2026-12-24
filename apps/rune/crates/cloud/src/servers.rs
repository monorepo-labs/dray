//! What placement needs to know of the other servers. A stand-in for
//! `crates/machines`, which will hold the list itself: until then nothing calls
//! [`Cloud::set_servers`] in the running app, so there is This Mac alone.

use serde::Deserialize;

use crate::Cloud;

/// This Mac's own server. Every other id is one the server list names.
pub const LOCAL: &str = "local";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Connecting,
    Connected,
    #[default]
    #[serde(other)]
    Disconnected,
}

/// Where a sandbox is, as far as the reader is concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoatPhase {
    #[default]
    Running,
    Stopped,
    /// Resuming, or a phase this build cannot spell: not running either way.
    #[serde(other)]
    Resuming,
}

/// What a sandbox says of itself. Absent on a machine that is none.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoatStatus {
    pub phase: BoatPhase,
    /// When it stops itself. `None` with that off.
    pub stops_at: Option<String>,
    /// It stops within [`crate::WARN_MINUTES`].
    pub warning: bool,
    /// Why the last resume did not take.
    pub note: Option<String>,
}

/// One remote server, as much of `ServerInfo` as placement reads.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub status: ServerStatus,
    pub release: Option<String>,
    /// An update landed on it, and it restarts onto it once idle.
    pub restarting: bool,
    pub boat: Option<BoatStatus>,
    /// A task's machine, or a bot's: made for it, and never one the reader added.
    pub cloud: bool,
    pub cloud_bot: bool,
    /// The server this one is reached through, and its id there.
    pub via: Option<String>,
    pub via_machine: Option<String>,
    pub kind: String,
    /// The sandbox provider it is on, where that is the reader's own account.
    pub provider: Option<String>,
}

/// The server a path lives on: `dray://<server>/abs/path`, else this one.
pub fn server_of_path(path: &str) -> &str {
    match path.strip_prefix("dray://") {
        Some(rest) => rest.split('/').next().unwrap_or(rest),
        None => LOCAL,
    }
}

impl Cloud {
    /// The remote servers as last listed. Whatever waits on one looks again.
    pub fn set_servers(&self, servers: Vec<Server>) {
        self.state().servers = servers;
        self.0.servers_moved.send_modify(|n| *n += 1);
        self.changed();
        self.ask_moved_servers();
    }

    pub fn servers(&self) -> Vec<Server> {
        self.state().servers.clone()
    }

    pub fn server(&self, id: &str) -> Option<Server> {
        self.state().servers.iter().find(|s| s.id == id).cloned()
    }

    /// Whether `id` can be asked anything now. This Mac always can: a call to
    /// it waits for its server to come back.
    pub fn server_connected(&self, id: &str) -> bool {
        id == LOCAL || self.server(id).is_some_and(|s| s.status == ServerStatus::Connected)
    }

    /// A machine of Dray's making. It never reads as offline: a send wakes it.
    pub fn is_cloud(&self, id: &str) -> bool {
        self.server(id).is_some_and(|s| s.cloud)
    }

    /// What the reader calls a server. A task's machine is one of many and goes
    /// by where it runs; a bot's is its own, named for its bot.
    pub fn server_name(&self, id: &str) -> String {
        if id == LOCAL {
            return format!("This {}", if cfg!(target_os = "macos") { "Mac" } else { "machine" });
        }
        let Some(server) = self.server(id) else {
            return id.into();
        };
        match (server.cloud && !server.cloud_bot, &server.provider) {
            (false, _) => server.name,
            (true, Some(provider)) => self.provider_label(provider),
            (true, None) if server.kind == "boat" => "Boat".into(),
            (true, None) => "Cloud".into(),
        }
    }
}
