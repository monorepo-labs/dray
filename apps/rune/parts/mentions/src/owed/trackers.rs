//! For `ui-issues` (`issueTracker.ts`, `trackerPlugins.ts`): which trackers are
//! signed in, and the one being listed.

use std::time::Duration;

use dray_core::issues::{IssueTracker, TrackerAccount};
use serde::Deserialize;
use ui_base::{App, json};

use crate::{Held, later, listing};

const PICK: &str = "ade.issueTracker";

/// What this app reads of `get_integrations`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Integrations {
    linear: Option<TrackerAccount>,
    github: Option<TrackerAccount>,
    gitlab: Option<TrackerAccount>,
    gitlab_reading: bool,
    off: Vec<String>,
    on: Vec<String>,
    pub plugins: Vec<Plugin>,
    /// Whether this is the server's answer yet.
    #[serde(skip)]
    landed: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    /// A `data:` URL.
    pub icon: Option<String>,
    account: Option<TrackerAccount>,
    scopes: Vec<String>,
    commands: Vec<String>,
}

impl Integrations {
    /// The trackers signed in, in the order their chips stand.
    pub fn connected(&self) -> Vec<&str> {
        let has = |list: &[String], id: &str| list.iter().any(|t| t == id);
        let built_in = [
            ("linear", self.linear.is_some()),
            ("github", self.github.is_some() && !has(&self.off, "github")),
            ("gitlab", self.gitlab.is_some() && has(&self.on, "gitlab")),
        ];
        let built_in = built_in.into_iter().filter(|(_, on)| *on).map(|(id, _)| id);
        let plugins = self.plugins.iter().filter(|p| p.account.is_some());
        built_in.chain(plugins.map(|p| p.id.as_str())).collect()
    }

    /// The pick where it is signed in, else the first that is.
    pub fn effective(&self, pick: &str) -> String {
        // Kept until the plugins are read, or a launch would flip away and back.
        let built_in = matches!(pick, "linear" | "github" | "gitlab");
        let gone = self.landed && !built_in && self.plugin(pick).is_none();
        let pick = if gone { "linear" } else { pick };
        let connected = self.connected();
        let first = connected.first().copied().unwrap_or(pick);
        if connected.contains(&pick) { pick } else { first }.into()
    }

    pub fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|p| p.id == id)
    }

    pub fn name(&self, id: &str) -> String {
        match id {
            "linear" => "Linear".into(),
            "github" => "GitHub".into(),
            "gitlab" => "GitLab".into(),
            _ => self.plugin(id).map_or(id, |p| &p.name).into(),
        }
    }

    pub fn has_priority(&self, id: &str) -> bool {
        id == "linear"
            || self
                .plugin(id)
                .is_some_and(|p| p.commands.iter().any(|c| c == "priority"))
    }

    /// Whose issues a bare `#` lists.
    pub fn scope(&self, id: &str) -> &str {
        match id {
            "github" => "all",
            "linear" | "gitlab" => "assigned",
            _ => self
                .plugin(id)
                .and_then(|p| p.scopes.first())
                .map_or("assigned", String::as_str),
        }
    }
}

/// A tracker as it is spelled on the wire.
pub fn id_of(tracker: &IssueTracker) -> &'static str {
    match tracker {
        IssueTracker::Linear => "linear",
        IssueTracker::Github => "github",
        IssueTracker::Gitlab => "gitlab",
        IssueTracker::Plugin(id) => id,
    }
}

/// The tracker the reader last picked, wherever they picked it.
pub fn pick(app: &App) -> &str {
    app.prefs.str(PICK).unwrap_or("linear")
}

pub fn set_pick(app: &mut App, id: &str) {
    app.prefs.set(PICK, id);
}

/// Reads who is signed in, and again while GitLab is still finding out.
pub fn read(app: &mut App) {
    app.call("get_integrations", json!({}), |app, reply, tx| {
        let Ok(reply) = reply else { return };
        match serde_json::from_value::<Integrations>(reply) {
            Ok(mut next) => {
                next.landed = true;
                let again = next.gitlab_reading && app.handle().is_some();
                app.part_mut::<Held>().trackers = next;
                listing::sync_all(app, tx);
                if again {
                    later(app, Duration::from_secs(5), |app, _| read(app));
                }
            }
            Err(e) => log::warn!("the integrations: {e}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::Value;

    fn of(more: Value) -> Integrations {
        serde_json::from_value(more).unwrap()
    }

    fn account(tracker: &str) -> Value {
        json!({ "tracker": tracker, "userId": "u", "userName": "Ada", "orgName": "" })
    }

    #[test]
    fn honours_the_pick_where_there_is_something_behind_it() {
        let both = of(json!({ "linear": account("linear"), "github": account("github") }));
        assert_eq!(both.effective("github"), "github");
        assert_eq!(both.effective("linear"), "linear");
        assert_eq!(both.connected().len(), 2);
    }

    #[test]
    fn falls_to_whichever_tracker_is_connected_and_keeps_the_pick_where_none_is() {
        assert_eq!(of(json!({ "linear": account("linear") })).effective("github"), "linear");
        assert_eq!(of(json!({ "github": account("github") })).effective("linear"), "github");
        assert_eq!(of(json!({})).effective("github"), "github");
        assert!(of(json!({})).connected().is_empty());
    }

    #[test]
    fn a_plugin_is_connected_only_with_an_account() {
        let plugin = |id: &str, account: Value| json!({ "id": id, "name": id, "account": account, "scopes": ["created"], "commands": ["priority"] });
        let held = of(json!({ "plugins": [plugin("jira", account("jira")), plugin("plane", Value::Null)] }));
        assert_eq!(held.connected(), ["jira"]);
        assert_eq!(held.effective("linear"), "jira");
        assert_eq!(held.scope("jira"), "created");
        assert!(held.has_priority("jira") && !held.has_priority("github"));
    }

    #[test]
    fn github_can_be_off_and_gitlab_must_be_on() {
        let accounts = |more: Value| {
            let mut all = json!({ "github": account("github"), "gitlab": account("gitlab") });
            all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            of(all).connected().into_iter().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(accounts(json!({})), ["github"]);
        assert_eq!(accounts(json!({ "off": ["github"], "on": ["gitlab"] })), ["gitlab"]);
    }
}
