//! What each server answers of itself, as the page reads it. Every field is
//! defaulted, so an older server's answer costs a detail and never a row.

use serde::Deserialize;
use serde_json::Value;
pub use ui_base::dray_core::org_link::LinkedOrg;
pub use ui_base::servers::{BoatPhase, Fix, LOCAL, ServerInfo, ServerKind as Kind, ServerStatus as Status, Stage};

/// What the reader's machine is called: "This Mac", or "This machine".
pub const MACHINE: &str = if cfg!(target_os = "macos") { "Mac" } else { "machine" };

/// What the page asks of a server the app lists.
pub trait Listed {
    fn connected(&self) -> bool;
    /// `boatAsleep`: a sandbox with nothing to send to.
    fn asleep(&self) -> bool;
    /// A task's Cloud machine is no row of its own, though a bot's is a server
    /// it lives on. A relayed machine is its own server's to add and remove.
    fn listed(&self) -> bool;
}

impl Listed for ServerInfo {
    fn connected(&self) -> bool {
        self.status == Status::Connected
    }

    fn asleep(&self) -> bool {
        self.boat.as_ref().is_some_and(|b| b.phase != BoatPhase::Running)
    }

    fn listed(&self) -> bool {
        (!self.cloud || self.cloud_bot) && self.via.is_none()
    }
}

/// The dot on a server's tile.
pub const fn dot(status: Status) -> ui_settings_rows::Status {
    match status {
        Status::Connected => ui_settings_rows::Status::Connected,
        Status::Connecting => ui_settings_rows::Status::Connecting,
        Status::Disconnected => ui_settings_rows::Status::Disconnected,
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
