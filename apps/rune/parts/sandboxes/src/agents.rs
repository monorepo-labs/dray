//! The agents an account is signed in to, and what the sign-ins sandbox runs.

use std::collections::BTreeMap;

use base64::prelude::{BASE64_STANDARD, Engine};
use rune::OwnedIcon;
use serde::Deserialize;
use ui_base::App;
use ui_base::cloud::{SignInAgent, SignIns, SignedIn, since};

/// The agents Add agent offers beyond the three always listed, in the picker's order.
const MORE_AGENTS: [SignInAgent; 6] = [
    SignInAgent::Pi,
    SignInAgent::Omp,
    SignInAgent::Fx,
    SignInAgent::Grok,
    SignInAgent::Opencode,
    SignInAgent::Antigravity,
];

/// [`MORE_AGENTS`] a server can sign in: one older than omp's release refuses
/// it as no agent, which reads as a failure, not an update to take.
pub fn more_agents_on(app: &App, server: &str) -> impl Iterator<Item = SignInAgent> {
    let no_omp = app.cloud.server_older_than(server, since::OMP);
    MORE_AGENTS
        .into_iter()
        .filter(move |a| !(no_omp && *a == SignInAgent::Omp))
}

pub fn agent_label(agent: SignInAgent) -> &'static str {
    match agent {
        SignInAgent::Claude => "Claude",
        agent => agent.label(),
    }
}

/// `login.sh`'s name for it, which its server's answers use.
pub fn wire_name(agent: SignInAgent) -> &'static str {
    match agent {
        SignInAgent::Claude => "claude",
        SignInAgent::Codex => "codex",
        SignInAgent::Gh => "gh",
        SignInAgent::Grok => "grok",
        SignInAgent::Fx => "fx",
        SignInAgent::Pi => "pi",
        SignInAgent::Omp => "omp",
        SignInAgent::Opencode => "opencode",
        SignInAgent::Antigravity => "antigravity",
    }
}

/// Who `agent` is signed in as.
pub fn signed(all: &SignIns, agent: SignInAgent) -> Option<&SignedIn> {
    let of = match agent {
        SignInAgent::Claude => &all.claude,
        SignInAgent::Codex => &all.codex,
        SignInAgent::Gh => &all.github,
        SignInAgent::Grok => &all.grok,
        SignInAgent::Fx => &all.fx,
        SignInAgent::Pi => &all.pi,
        SignInAgent::Omp => &all.omp,
        SignInAgent::Opencode => &all.opencode,
        SignInAgent::Antigravity => &all.antigravity,
    };
    of.as_ref()
}

/// The added agents there is a row for, in the order added.
pub fn added(all: &SignIns) -> Vec<SignInAgent> {
    let known = |id: &String| MORE_AGENTS.into_iter().find(|a| wire_name(*a) == id);
    all.added.iter().filter_map(known).collect()
}

/// An agent the reader added over ACP.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgent {
    pub id: String,
    pub label: String,
    /// The registry's icon, a `data:` URL.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(skip)]
    pub drawn: Option<OwnedIcon>,
    #[serde(default)]
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    from_registry: bool,
}

impl AcpAgent {
    /// Reads the icon once, so drawing never does.
    pub fn with_icon(mut self) -> Self {
        self.drawn = self.icon.as_deref().and_then(|url| {
            let coded = url.strip_prefix("data:image/svg+xml;base64,")?;
            let svg = String::from_utf8(BASE64_STANDARD.decode(coded).ok()?).ok()?;
            rune::Icon::from_restricted_svg(format!("acp-{}", self.id), &svg).ok()
        });
        self
    }

    /// One registry entry, or one command (by file name, its folder being the
    /// machine's) with the same arguments and env.
    pub fn same(&self, other: &AcpAgent) -> bool {
        if self.from_registry || other.from_registry {
            return self.from_registry == other.from_registry;
        }
        let name = |command: &str| command.rsplit(['\\', '/']).next().map(str::to_string);
        name(&self.command) == name(&other.command) && self.args == other.args && self.env == other.env
    }
}

#[cfg(test)]
mod tests {
    use ui_base::{Value, json};

    use super::*;

    #[test]
    fn added_agents_keep_the_order_they_were_added_in() {
        let read: SignIns = serde_json::from_value(json!({ "added": ["grok", "someday", "pi"] })).unwrap();
        assert_eq!(added(&read), [SignInAgent::Grok, SignInAgent::Pi]);
    }

    #[test]
    fn an_agents_name_on_the_wire_is_the_one_it_is_sent_by() {
        for agent in SignInAgent::ALL {
            assert_eq!(json!(agent), wire_name(agent));
        }
    }

    #[test]
    fn omp_is_offered_only_by_a_server_that_can_sign_it_in() {
        let app = App::bare();
        let on = |release: Option<&str>| {
            let vps = json!([{ "id": "vps", "name": "vps", "release": release }]);
            app.cloud.set_servers(serde_json::from_value(vps).unwrap());
            more_agents_on(&app, "vps").any(|a| a == SignInAgent::Omp)
        };
        assert!(!on(Some("0.34.0")));
        assert!(on(Some("0.35.0")));
        assert!(on(None));
    }

    #[test]
    fn an_added_agent_is_the_same_one_by_its_command_not_its_folder() {
        let agent = |v: Value| -> AcpAgent {
            let mut all = json!({ "id": "omp", "label": "omp", "args": ["acp"], "env": {}, "fromRegistry": false });
            all.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
            serde_json::from_value(all).unwrap()
        };
        let omp = agent(json!({ "command": "omp" }));
        assert!(omp.same(&agent(json!({ "command": "/usr/local/bin/omp" }))));
        assert!(omp.same(&agent(json!({ "command": "C:\\bin\\omp" }))));
        assert!(!omp.same(&agent(json!({ "command": "omp", "args": ["--acp"] }))));
        assert!(!omp.same(&agent(json!({ "command": "omp", "fromRegistry": true }))));
    }
}
