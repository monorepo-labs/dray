//! What the commands here answer with, read leniently: a shape not known costs
//! its own field, never the reply.

use serde::Deserialize;
use ui_base::{Value, error_text};

/// What the reader can do about a failed connect.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    /// A line to run in the reader's own terminal.
    Copy {
        command: String,
    },
    TrustHost(HostKey),
    Install,
    #[serde(other)]
    Other,
}

/// The key a server shows the first time SSH meets it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HostKey {
    pub host: String,
    pub key_type: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    pub fix: Option<Fix>,
}

impl Failure {
    /// `add_ssh_server` refuses with a sentence and its fix; anything else with a string.
    pub fn read(err: &Value) -> Failure {
        Failure {
            message: error_text(err),
            fix: fix(&err["fix"]),
        }
    }
}

pub fn fix(value: &Value) -> Option<Fix> {
    Fix::deserialize(value).ok()
}

/// How far an add over SSH has got.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Connecting,
    Finding,
    Starting,
}

impl Stage {
    pub const fn label(self) -> &'static str {
        match self {
            Stage::Connecting => "Connecting…",
            Stage::Finding => "Finding the server…",
            Stage::Starting => "Starting the server…",
        }
    }
}

/// What a machine has before Dray is on it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Survey {
    pub os: String,
    pub tools: Vec<Tool>,
    /// The line that installs git as root, where this login can't.
    pub git_command: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub found: bool,
}

/// The little of a server's row the setup follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub status: String,
    pub error: Option<String>,
    pub fix: Option<Fix>,
}

/// `servers_changed`'s list, and `list_servers`'.
pub fn rows(list: &Value) -> Vec<Row> {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let row = |s: &Value| Row {
        id: text(&s["id"]).unwrap_or_default(),
        status: text(&s["status"]).unwrap_or_default(),
        error: text(&s["error"]),
        fix: fix(&s["fix"]),
    };
    list.as_array().into_iter().flatten().map(row).collect()
}

/// What Tailscale still wants on a server.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Need {
    Install {
        #[serde(default)]
        fix: bool,
    },
    Start {
        #[serde(default)]
        fix: bool,
    },
    SignIn {
        #[serde(default)]
        fix: bool,
        #[serde(default)]
        url: Option<String>,
    },
    Https {
        #[serde(default)]
        url: Option<String>,
    },
    Operator {
        #[serde(default)]
        user: String,
    },
    Taken {
        #[serde(default)]
        target: String,
    },
}

#[cfg(test)]
mod tests {
    use ui_base::json;

    use super::*;

    #[test]
    fn a_failure_is_a_sentence_with_its_fix_or_a_bare_string() {
        let failed = Failure::read(&json!({
            "message": "This Mac has never connected to vps.",
            "fix": { "kind": "trust_host", "host": "vps", "keyType": "ED25519", "fingerprint": "SHA256:x" },
        }));
        assert_eq!(failed.message, "This Mac has never connected to vps.");
        let Some(Fix::TrustHost(key)) = failed.fix else {
            panic!("no key")
        };
        assert_eq!((key.host.as_str(), key.key_type.as_str()), ("vps", "ED25519"));

        let bare = Failure::read(&json!("a token is required"));
        assert_eq!((bare.message.as_str(), bare.fix), ("a token is required", None));
    }

    #[test]
    fn a_fix_not_known_here_costs_only_itself() {
        let failed = Failure::read(&json!({ "message": "gone", "fix": { "kind": "new_address" } }));
        assert_eq!(failed.fix, Some(Fix::Other));
        assert_eq!(fix(&json!(null)), None);
    }
}
