//! What the server answers about issues, for the types the core only writes.
//! The rest are the core's own.

use std::collections::HashMap;
use std::sync::Arc;

use dray_core::byo_boat::plugin::{Field, Maker, intern};
use dray_core::issues::{
    Issue, IssueLabel, IssuePriority, IssueRef, IssueScope, IssueState, IssueTracker, TrackerAccount,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use ui_base::error_text;

/// A row of a list. Shared, since a list is copied whenever a pick lies over it.
pub type Row = Arc<Issue>;

/// A tracker's id, as the wire and the stored pick spell it.
pub fn tracker_id(tracker: IssueTracker) -> &'static str {
    match tracker {
        IssueTracker::Linear => "linear",
        IssueTracker::Github => "github",
        IssueTracker::Gitlab => "gitlab",
        IssueTracker::Plugin(id) => id,
    }
}

/// The tracker an id names, installed or not.
pub fn tracker_of_id(id: &str) -> IssueTracker {
    match id {
        "linear" => IssueTracker::Linear,
        "github" => IssueTracker::Github,
        "gitlab" => IssueTracker::Gitlab,
        id => IssueTracker::Plugin(intern(id)),
    }
}

/// One question asked of a tracker, and the key its answer is kept under.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueQuery {
    pub tracker: IssueTracker,
    pub text: Option<String>,
    pub scope: IssueScope,
    /// The repository under GitHub and GitLab, a team under Linear.
    pub team_id: Option<String>,
    pub project_id: Option<String>,
    pub label: Option<String>,
    pub issue_type: Option<String>,
    pub settled: bool,
}

impl IssueQuery {
    /// An empty choice asks what a missing one does, so both keep one answer.
    pub(crate) fn key(&self) -> IssueQuery {
        let some = |v: &Option<String>| v.clone().filter(|v| !v.is_empty());
        IssueQuery {
            text: some(&self.text),
            team_id: some(&self.team_id),
            project_id: some(&self.project_id),
            label: some(&self.label),
            issue_type: some(&self.issue_type),
            ..*self
        }
    }

    pub(crate) fn typed(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.is_empty())
    }
}

/// What a list goes on from, and what it says is missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tail {
    pub next: Option<String>,
    pub missing: Vec<String>,
}

/// A list as far as it has been read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(from = "WirePage")]
pub struct IssuePage {
    pub issues: Vec<Row>,
    pub tail: Tail,
}

#[derive(Deserialize)]
struct WirePage {
    #[serde(deserialize_with = "each")]
    issues: Vec<Issue>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    missing: Vec<String>,
}

impl From<WirePage> for IssuePage {
    fn from(page: WirePage) -> IssuePage {
        IssuePage {
            issues: page.issues.into_iter().map(Arc::new).collect(),
            tail: Tail {
                next: page.next,
                missing: page.missing,
            },
        }
    }
}

/// The plain list a server from before pages answers with.
pub(crate) fn plain_list(list: Value) -> Result<IssuePage, IssueUnavailable> {
    let issues = each(list).map_err(IssueUnavailable::other)?;
    Ok(IssuePage {
        issues: issues.into_iter().map(Arc::new).collect(),
        tail: Tail::default(),
    })
}

/// Each on its own, so one this build can't spell costs itself and not the list.
fn each<'de, T: DeserializeOwned, D: Deserializer<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Value>::deserialize(from)?
        .into_iter()
        .filter_map(|v| {
            serde_json::from_value(v)
                .map_err(|e| log::warn!("skipped an unreadable entry: {e}"))
                .ok()
        })
        .collect())
}

/// What a tracker's menus narrow by, and the statuses each team offers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IssueFilters {
    pub teams: Vec<IssueGroup>,
    pub projects: Vec<IssueGroup>,
    pub labels: Vec<IssueLabel>,
    pub issue_types: Vec<IssueLabel>,
    pub team_states: HashMap<String, Vec<IssueState>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IssueGroup {
    pub id: String,
    pub name: String,
}

/// An issue to file.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewIssue {
    pub title: String,
    pub body: Option<String>,
    pub team: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub priority: Option<String>,
    pub labels: Vec<String>,
}

/// What a write needs to name an issue. `id` is the stable half: an issue
/// moved to another team is given a new identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueName {
    pub tracker: IssueTracker,
    pub identifier: String,
    pub id: String,
}

impl IssueName {
    /// Its key across every tracker: an id is unique only within its own.
    pub fn key(&self) -> String {
        issue_key(self.tracker, &self.id)
    }
}

pub(crate) fn issue_key(tracker: IssueTracker, id: &str) -> String {
    format!("{}:{id}", tracker_id(tracker))
}

impl From<&Issue> for IssueName {
    fn from(i: &Issue) -> IssueName {
        IssueName {
            tracker: i.tracker,
            identifier: i.identifier.clone(),
            id: i.id.clone(),
        }
    }
}

impl From<&IssueRef> for IssueName {
    fn from(i: &IssueRef) -> IssueName {
        IssueName {
            tracker: i.tracker,
            identifier: i.identifier.clone(),
            id: i.id.clone(),
        }
    }
}

/// What a menu picked: the whole status, so the row can draw it with nothing read back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IssuePatch {
    pub state: Option<IssueState>,
    pub priority: Option<IssuePriority>,
}

/// Why a tracker could not be read or written.
#[derive(Clone, Debug, PartialEq)]
pub enum IssueUnavailable {
    NotConnected,
    Unauthorized,
    Offline(String),
    Other(String),
}

impl IssueUnavailable {
    pub(crate) fn other(e: impl std::fmt::Display) -> IssueUnavailable {
        IssueUnavailable::Other(e.to_string())
    }
}

/// What a call failed with, as the server meant it. A dropped connection
/// arrives as a sentence with no kind of its own.
pub fn as_unavailable(e: &Value) -> IssueUnavailable {
    let detail = || e["detail"].as_str().unwrap_or_default().to_string();
    match e["kind"].as_str() {
        Some("not_connected") => IssueUnavailable::NotConnected,
        Some("unauthorized") => IssueUnavailable::Unauthorized,
        Some("offline") => IssueUnavailable::Offline(detail()),
        Some(_) => IssueUnavailable::Other(detail()),
        None => IssueUnavailable::Other(error_text(e)),
    }
}

/// The trackers on this server. What a server from before a field leaves out
/// is `None`, which is not the same as nobody signed in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegrationsView {
    pub linear: Option<TrackerAccount>,
    pub github: Option<TrackerAccount>,
    #[serde(deserialize_with = "said")]
    pub gitlab: Option<Option<TrackerAccount>>,
    /// `glab`'s sign-ins are still being read, so none is not an answer yet.
    pub gitlab_reading: bool,
    pub off: Option<Vec<IssueTracker>>,
    pub on: Option<Vec<IssueTracker>>,
    #[serde(deserialize_with = "each")]
    pub plugins: Vec<TrackerPlugin>,
}

fn said<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// An installed tracker plugin (#1885).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TrackerPlugin {
    pub id: String,
    pub name: String,
    /// Its mark, as a `data:` address.
    pub icon: Option<String>,
    /// Where the marketplace lists it.
    pub listed: Option<String>,
    pub maker: Option<Maker>,
    pub account: Option<TrackerAccount>,
    pub fields: Vec<Field>,
    pub scopes: Vec<IssueScope>,
    pub commands: Vec<String>,
}

pub(crate) fn read<T: DeserializeOwned>(v: Value) -> Result<T, IssueUnavailable> {
    serde_json::from_value(v).map_err(IssueUnavailable::other)
}
