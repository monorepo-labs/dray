//! What only other machines can say: a server gone, a sandbox asleep, a cloud
//! machine starting.
//!
//! The app speaks to one server so far, so nothing fills [`Away`] yet. The
//! `machines` and `cloud` crates hold these facts once they are in.

use serde::Deserialize;

/// This machine's own server, as `transport.ts` names it.
pub const LOCAL: &str = "local";

pub struct Away {
    pub servers: Vec<Server>,
    /// The server the open composer sends to.
    pub active: String,
    /// This machine has no network, so no server is to blame.
    pub offline: bool,
    pub placing: Option<Step>,
    pub failure: Option<Failure>,
    /// The new task goes to the reader's own sandbox account, named so.
    pub provider: Option<String>,
    /// The new task goes to a cloud machine.
    pub cloud_task: bool,
    /// That task's `owner/repo`, while it has no base built.
    pub unbuilt: Option<String>,
}

impl Default for Away {
    fn default() -> Away {
        Away {
            servers: Vec::new(),
            active: LOCAL.into(),
            offline: false,
            placing: None,
            failure: None,
            provider: None,
            cloud_task: false,
            unbuilt: None,
        }
    }
}

/// How far a new task's machine has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Starting,
    Cloning,
}

/// The last cloud step that failed. `session` is `None` for a new task's.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub session: Option<String>,
    pub message: String,
}

/// What a notice reads of a `ServerInfo`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub status: Status,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub boat: Option<Boat>,
    #[serde(default)]
    pub cloud: bool,
    #[serde(default)]
    pub cloud_bot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Connected,
    Connecting,
    Disconnected,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Boat {
    pub phase: Phase,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Running,
    Stopped,
    Resuming,
}

impl Server {
    /// A sandbox with nothing to send to: stopped, or on its way back.
    pub fn asleep(&self) -> bool {
        self.boat.as_ref().is_some_and(|b| b.phase != Phase::Running)
    }

    pub fn waking(&self) -> bool {
        self.boat.as_ref().is_some_and(|b| b.phase == Phase::Resuming)
    }

    pub fn connecting(&self) -> bool {
        self.on && self.status == Status::Connecting
    }

    /// The server, or this machine when it is the one with no network.
    pub fn subject(&self, offline: bool) -> String {
        if self.on && offline {
            "You're offline".into()
        } else {
            format!("{} is offline", self.name)
        }
    }

    /// Why it can't be reached. `None` where nothing was said, and while this
    /// machine is offline, when its words are only the network failing.
    pub fn reason(&self, offline: bool) -> Option<&str> {
        if !self.on {
            return Some("turned off");
        }
        if self.status == Status::Connecting {
            return Some("Reconnecting…");
        }
        if offline {
            return None;
        }
        let note = self.boat.as_ref().and_then(|b| b.note.as_deref());
        note.or(self.error.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn server(more: Value) -> Server {
        let mut server = json!({
            "id": "vps", "name": "vps", "on": true, "status": "disconnected",
            "error": "could not reach ws://vps: IO error",
        });
        server
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(server).expect("a server")
    }

    fn line(server: &Server, offline: bool) -> String {
        let subject = server.subject(offline);
        match server.reason(offline) {
            Some(reason) => format!("{subject} · {reason}"),
            None => subject,
        }
    }

    #[test]
    fn names_the_server_and_its_error_while_the_network_is_fine() {
        let vps = server(json!({}));
        assert_eq!(line(&vps, false), "vps is offline · could not reach ws://vps: IO error");
    }

    #[test]
    fn says_this_machine_is_offline_instead_the_same_for_every_server_with_no_error() {
        assert_eq!(line(&server(json!({})), true), "You're offline");
        assert_eq!(
            line(&server(json!({ "id": "box", "name": "box" })), true),
            "You're offline"
        );
    }

    #[test]
    fn keeps_reconnecting_only_while_a_connect_is_under_way() {
        let vps = server(json!({ "status": "connecting" }));
        assert_eq!(line(&vps, true), "You're offline · Reconnecting…");
        assert_eq!(line(&vps, false), "vps is offline · Reconnecting…");
    }

    #[test]
    fn leaves_a_server_turned_off_as_its_own_reason() {
        let off = server(json!({ "on": false }));
        assert_eq!(line(&off, true), "vps is offline · turned off");
    }

    #[test]
    fn a_sandboxs_note_goes_before_the_error() {
        let boat = server(
            json!({ "boat": { "phase": "stopped", "stopsAt": null, "warning": false, "note": "Out of credit" } }),
        );
        assert!(boat.asleep());
        assert_eq!(boat.reason(false), Some("Out of credit"));
    }
}
