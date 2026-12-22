//! `dray issue`'s tracker verbs (#1885): the issues page's own reads and
//! writes for an agent, on any tracker connected here.

use dray_proto::{IssueCreate, IssueList, Response, TrackerRequest};
use serde_json::{json, Value};

use super::{plugin, Issue, IssueDetail, IssuePriority, IssueQuery, IssueScope, IssueStateKind, IssueTracker, IssueUnavailable};
use crate::byo_boat::plugin as envelope;

const LIMIT: usize = 50;
const MOST: usize = 200;

/// Answers one verb, in the page's own JSON.
pub async fn answer(request: TrackerRequest) -> Response {
    envelope::ensure_loaded().await;
    match run(request).await {
        Ok(data) => Response::Tracker { data },
        Err(message) => Response::error(message),
    }
}

async fn run(request: TrackerRequest) -> Result<Value, String> {
    match request {
        TrackerRequest::Trackers => Ok(data(&super::get_integrations().await)),
        TrackerRequest::Connect { id, fields } => {
            let view = super::connect_tracker(id.trim().to_ascii_lowercase(), fields).await?;
            Ok(data(&view.plugins))
        }
        TrackerRequest::Disconnect { id } => {
            let id = id.trim().to_ascii_lowercase();
            if envelope::find_tracker(&id).is_none() {
                return Err(match id.as_str() {
                    "linear" | "github" => format!("{id} isn't a plugin. Its sign-in is in Dray's settings, under Issue trackers."),
                    _ => format!("No tracker plugin {id} is installed here."),
                });
            }
            super::disconnect_tracker(id.clone()).await?;
            Ok(json!({ "id": id }))
        }
        TrackerRequest::Projects { tracker } => {
            let tracker = pick(tracker.as_deref()).await?;
            let filters = super::list_issue_filters(tracker, None).await.map_err(|e| said(tracker, e))?;
            let groups = if filters.projects.is_empty() { filters.teams } else { filters.projects };
            Ok(data(&groups))
        }
        TrackerRequest::List(list) => list_rows(list).await,
        TrackerRequest::View { issue } => Ok(data(&read(&issue).await?.1)),
        TrackerRequest::Create(new) => create(new).await,
        TrackerRequest::Comment { issue, body } => {
            if body.trim().is_empty() {
                return Err("The comment is empty.".into());
            }
            let identifier = named(&issue).await?;
            let (id, key) = plugin_issue(&identifier, "comment on")?;
            plugin::comment(id, key, &body).await.map_err(|f| f.message)?;
            Ok(json!({ "identifier": identifier }))
        }
        TrackerRequest::Update { issue, status, priority } => {
            if status.is_none() && priority.is_none() {
                return Err("Name a status or a priority.".into());
            }
            let (_, detail) = read(&issue).await?;
            let state = match &status {
                Some(name) => Some(state_named(&detail, name)?),
                None => None,
            };
            let priority = match priority.as_deref().map(|p| p.trim().to_ascii_lowercase()) {
                Some(p) => Some(serde_json::from_value::<IssuePriority>(p.as_str().into()).map_err(|_| format!("{p:?} isn't urgent, high, medium, low or none"))?),
                None => None,
            };
            write(detail, state, priority).await
        }
        TrackerRequest::Close { issue } => {
            let (_, detail) = read(&issue).await?;
            if matches!(detail.issue.state.kind, IssueStateKind::Completed | IssueStateKind::Canceled) {
                return Ok(data(&detail));
            }
            let done = detail.states.iter().find(|s| s.kind == IssueStateKind::Completed).map(|s| s.id.clone());
            let done = done.ok_or_else(|| format!("{} offers no finished status to move to.", detail.issue.identifier))?;
            write(detail, Some(done), None).await
        }
    }
}

fn data<T: serde::Serialize>(answer: &T) -> Value {
    serde_json::to_value(answer).unwrap_or_default()
}

/// The tracker a verb asks: the one named, or the only one connected.
async fn pick(named: Option<&str>) -> Result<IssueTracker, String> {
    if let Some(name) = named.map(str::trim).filter(|n| !n.is_empty()) {
        let lower = name.to_ascii_lowercase();
        let by_name = envelope::trackers().into_iter().find(|a| a.id == lower || a.label.eq_ignore_ascii_case(name));
        return match (lower.as_str(), by_name) {
            ("linear", _) => Ok(IssueTracker::Linear),
            ("github", _) => Ok(IssueTracker::Github),
            ("gitlab", _) => Err("Dray doesn't list GitLab issues. `glab issue list` does.".into()),
            (_, Some(a)) => Ok(IssueTracker::Plugin(a.id)),
            _ => Err(format!("No tracker {name} here. `dray issue trackers` lists them.")),
        };
    }
    let view = super::get_integrations().await;
    let mut held: Vec<IssueTracker> = view.linear.iter().chain(&view.github).map(|a| a.tracker).collect();
    held.extend(view.plugins.iter().filter_map(|p| p.account.as_ref()).map(|a| a.tracker));
    match held.as_slice() {
        [] => Err("No issue tracker is connected. `dray issue trackers` says what can be.".into()),
        [one] => Ok(*one),
        many => {
            let ids: Vec<String> = many.iter().map(|t| spelled(*t)).collect();
            Err(format!("Several trackers are connected: {}. Name one with --tracker.", ids.join(", ")))
        }
    }
}

fn spelled(tracker: IssueTracker) -> String {
    data(&tracker).as_str().unwrap_or_default().to_string()
}

fn name(tracker: IssueTracker) -> String {
    match tracker {
        IssueTracker::Linear => "Linear".into(),
        IssueTracker::Github => "GitHub".into(),
        IssueTracker::Gitlab => "GitLab".into(),
        IssueTracker::Plugin(id) => envelope::find_tracker(id).map_or(id, |a| a.label).into(),
    }
}

/// A failed read as a sentence naming its tracker.
fn said(tracker: IssueTracker, e: IssueUnavailable) -> String {
    let who = name(tracker);
    match e {
        IssueUnavailable::NotConnected => match tracker {
            IssueTracker::Plugin(id) => format!("{who} isn't connected. `dray issue connect {id}` signs in."),
            IssueTracker::Github => "GitHub isn't signed in. `gh auth login` signs in.".into(),
            _ => format!("{who} isn't connected. Connect it in Dray's settings."),
        },
        IssueUnavailable::Unauthorized => format!("{who} no longer accepts the saved sign-in. Connect it again."),
        IssueUnavailable::Offline(detail) | IssueUnavailable::Other(detail) => detail,
    }
}

async fn named(issue: &str) -> Result<String, String> {
    super::address(issue).await.ok_or_else(|| {
        let ids: Vec<&str> = envelope::trackers().iter().map(|a| a.id).collect();
        let more = ids.first().map(|id| format!(", {id}:KEY")).unwrap_or_default();
        format!("{issue:?} doesn't name an issue. Write DRA-53, owner/repo#12{more}.")
    })
}

async fn read(issue: &str) -> Result<(IssueTracker, IssueDetail), String> {
    let identifier = named(issue).await?;
    let tracker = IssueTracker::of(&identifier);
    let detail = super::get_issue(identifier, None).await.map_err(|e| said(tracker, e))?;
    Ok((tracker, detail))
}

async fn write(detail: IssueDetail, state: Option<String>, priority: Option<IssuePriority>) -> Result<Value, String> {
    let tracker = detail.issue.tracker;
    let moved = super::update_issue(detail.issue.identifier, detail.issue.id, state, priority).await;
    moved.map(|d| data(&d)).map_err(|e| said(tracker, e))
}

/// A plugin tracker's issue as its tracker and key, or where else to go.
fn plugin_issue<'a>(identifier: &'a str, what: &str) -> Result<(&'static str, &'a str), String> {
    match (IssueTracker::of(identifier), plugin::split_address(identifier)) {
        (IssueTracker::Plugin(id), Some((_, key))) => Ok((id, key)),
        (IssueTracker::Github, _) => Err(format!("Dray doesn't {what} GitHub issues. Use `gh issue`.")),
        (IssueTracker::Gitlab, _) => Err(format!("Dray doesn't {what} GitLab issues. Use `glab issue`.")),
        _ => Err(format!("Dray doesn't {what} Linear issues. Use Linear's own MCP server.")),
    }
}

fn state_named(detail: &IssueDetail, said: &str) -> Result<String, String> {
    let said = said.trim();
    let state = detail.states.iter().find(|s| s.name.eq_ignore_ascii_case(said)).or_else(|| detail.states.iter().find(|s| s.id == said));
    state.map(|s| s.id.clone()).ok_or_else(|| {
        let names: Vec<&str> = detail.states.iter().map(|s| s.name.as_str()).collect();
        match names.is_empty() {
            true => format!("{}'s status can't be changed.", detail.issue.identifier),
            false => format!("{} has no status {said:?}. It has: {}.", detail.issue.identifier, names.join(", ")),
        }
    })
}

async fn list_rows(list: IssueList) -> Result<Value, String> {
    let tracker = pick(list.tracker.as_deref()).await?;
    let scope = match list.scope.as_deref().map(str::trim) {
        None | Some("") => IssueScope::Assigned,
        Some(s) => serde_json::from_value(s.to_ascii_lowercase().into()).map_err(|_| format!("{s:?} isn't assigned, created or all"))?,
    };
    let mut query = IssueQuery { tracker, text: list.text, scope, label: list.label, settled: list.closed, ..Default::default() };
    match (tracker, list.project.filter(|p| !p.trim().is_empty())) {
        (_, None) => {}
        (IssueTracker::Github, project) => query.team_id = project,
        (_, Some(wanted)) => {
            let filters = super::list_issue_filters(tracker, None).await.map_err(|e| said(tracker, e))?;
            // A project's key is only on the plugin's own answer.
            let by_key = match tracker {
                IssueTracker::Plugin(id) => plugin::project_named(id, &wanted).await.map_err(|f| f.message)?,
                _ => None,
            };
            let find = |of: &[super::IssueGroup]| of.iter().find(|p| p.id == wanted || p.name.eq_ignore_ascii_case(&wanted)).map(|p| p.id.clone());
            query.project_id = by_key.or_else(|| find(&filters.projects));
            if query.project_id.is_none() {
                query.team_id = find(&filters.teams);
            }
            if query.project_id.is_none() && query.team_id.is_none() {
                return Err(format!("{} has no project {wanted:?}. `dray issue projects` lists them.", name(tracker)));
            }
        }
    }
    let limit = list.limit.unwrap_or(LIMIT).clamp(1, MOST);
    let rows: Vec<Issue> = super::list_issues(query, limit).await.map_err(|e| said(tracker, e))?;
    Ok(data(&rows))
}

async fn create(new: IssueCreate) -> Result<Value, String> {
    let tracker = pick(new.tracker.as_deref()).await?;
    let IssueTracker::Plugin(id) = tracker else {
        return Err(match tracker {
            IssueTracker::Github => "Dray doesn't make GitHub issues. Use `gh issue create`.".into(),
            _ => "Dray doesn't make Linear issues. Use Linear's own MCP server.".into(),
        });
    };
    let new = plugin::NewIssue { title: new.title, body: new.body, project: new.project, kind: new.kind, priority: new.priority, labels: new.labels };
    plugin::create(id, new).await.map(|i| data(&i)).map_err(|f| f.message)
}
