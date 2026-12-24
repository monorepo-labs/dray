//! What the servers say, as the page reads it. Every field is defaulted, so an
//! older server's answer costs a detail and never a row.

use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use ui_base::dray_core::org_link::LinkedOrg;

/// This machine's own server, as `lib/transport.ts` names it.
pub const LOCAL: &str = "local";

/// What the reader's machine is called: "This Mac", or "This machine".
pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Connecting,
    Connected,
    #[default]
    #[serde(other)]
    Disconnected,
}

impl From<Status> for ui_settings_rows::Status {
    fn from(status: Status) -> Self {
        match status {
            Status::Connected => Self::Connected,
            Status::Connecting => Self::Connecting,
            Status::Disconnected => Self::Disconnected,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Mac,
    Linux,
    Windows,
    Boat,
    Cloud,
    /// A machine that never said what it runs.
    #[default]
    #[serde(other)]
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Finding,
    Starting,
    #[serde(other)]
    Connecting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoatPhase {
    Stopped,
    Resuming,
    #[default]
    #[serde(other)]
    Running,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Boat {
    pub phase: BoatPhase,
    pub stops_at: Option<String>,
    pub warning: bool,
    pub note: Option<String>,
}

/// What the reader can do about a failed connect.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    Copy {
        command: String,
    },
    #[serde(rename_all = "camelCase")]
    TrustHost {
        host: String,
        key_type: String,
        fingerprint: String,
    },
    Install,
    NewAddress,
    #[serde(other)]
    Unknown,
}

/// A remote server, as `list_servers` and `servers_changed` give it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub named: bool,
    pub url: String,
    pub ssh: Option<String>,
    pub on: bool,
    pub status: Status,
    pub stage: Option<Stage>,
    pub error: Option<String>,
    pub fix: Option<Fix>,
    pub release: Option<String>,
    pub beta: bool,
    pub latest: Option<String>,
    pub app: bool,
    pub restarting: bool,
    pub boat: Option<Boat>,
    pub cloud: bool,
    pub cloud_bot: bool,
    pub via: Option<String>,
    pub kind: Kind,
}

impl ServerInfo {
    pub fn connected(&self) -> bool {
        self.status == Status::Connected
    }

    /// `boatAsleep`: a sandbox with nothing to send to.
    pub fn asleep(&self) -> bool {
        self.boat.as_ref().is_some_and(|b| b.phase != BoatPhase::Running)
    }

    /// A task's Cloud machine is no row of its own, though a bot's is a server
    /// it lives on. A relayed machine is its own server's to add and remove.
    pub fn listed(&self) -> bool {
        (!self.cloud || self.cloud_bot) && self.via.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Linked {
    pub org: LinkedOrg,
    #[serde(default)]
    pub site: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Pending {
    pub url: String,
    pub code: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LinkState {
    pub linked: Option<Linked>,
    pub pending: Option<Pending>,
    pub error: Option<String>,
}

/// `tailscale` and `used` are absent from a server too old to say, which reads
/// as one that speaks the relay alone and has been used.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Remote {
    pub on: bool,
    pub tailscale: Option<bool>,
    pub address: Option<String>,
    pub error: Option<String>,
    /// What Tailscale still wants there, for `add-server` to draw.
    pub need: Option<Value>,
    pub used: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Sharing {
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Updated,
    Waiting,
    Failed,
    /// One this build cannot spell, which costs its own words and not the rest.
    #[serde(other)]
    Unknown,
}

/// What Update agents did to one agent.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AgentRun {
    pub label: String,
    #[serde(default)]
    pub latest: String,
    pub outcome: Outcome,
    pub error: Option<String>,
}
