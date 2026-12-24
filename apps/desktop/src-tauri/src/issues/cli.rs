//! `dray issue`'s tracker verbs (#1885): the issues page's own reads and
//! writes for an agent, on any tracker connected here.

use dray_proto::{IssueCreate, IssueList, Response, TrackerRequest};
use serde_json::{json, Value};

use super::{plugin, Issue, IssueDetail, IssuePriority, IssueQuery, IssueScope, IssueStateKind, IssueTracker, IssueUnavailable, NewIssue};
use crate::byo_boat::plugin as envelope;

const LIMIT: usize = 50;
const MOST: usize = 1000;
/// Rows asked for at once: every tracker here takes this many.
const PAGE: usize = 100;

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
                    "gitlab" => "GitLab isn't a plugin. Its sign-in is glab's own: `glab auth logout`.".into(),
                    "linear" | "github" => format!("{id} isn't a plugin. Its sign-in is in Dray's Settings, under Integrations."),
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
            let tracker = IssueTracker::of(&identifier);
            super::comment_issue(identifier.clone(), None, body).await.map_err(|e| unmade(tracker, e, "posted"))?;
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
            let priority = match priority {
                Some(p) => Some(super::priority_named(&p)?),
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

/// The tracker a verb asks: the one named, or the only one on Issues.
async fn pick(named: Option<&str>) -> Result<IssueTracker, String> {
    if let Some(name) = named.map(str::trim).filter(|n| !n.is_empty()) {
        let lower = name.to_ascii_lowercase();
        let by_name = envelope::trackers().into_iter().find(|a| a.id == lower || a.label.eq_ignore_ascii_case(name));
        return match (lower.as_str(), by_name) {
            ("linear", _) => Ok(IssueTracker::Linear),
            ("github", _) => Ok(IssueTracker::Github),
            ("gitlab", _) => Ok(IssueTracker::Gitlab),
            (_, Some(a)) => Ok(IssueTracker::Plugin(a.id)),
            _ => Err(format!("No tracker {name} here. `dray issue trackers` lists them.")),
        };
    }
    let view = super::get_integrations().await;
    let mut held: Vec<IssueTracker> = view.linear.iter().chain(&view.github).chain(&view.gitlab).map(|a| a.tracker).filter(|t| !view.off.contains(t)).collect();
    held.extend(view.plugins.iter().filter_map(|p| p.account.as_ref()).map(|a| a.tracker));
    // A sign-in nobody put on Issues is asked only where nothing else is there.
    let picked: Vec<_> = held.iter().copied().filter(|t| view.on.contains(t) || !super::OFFABLE.contains(t)).collect();
    let held = if picked.is_empty() { held } else { picked };
    match held.as_slice() {
        [] => Err("No issue tracker is connected. `dray issue trackers` says what can be.".into()),
        [one] => Ok(*one),
        many => {
            let ids: Vec<String> = many.iter().map(|t| t.spelled()).collect();
            Err(format!("Several trackers are connected: {}. Name one with --tracker.", ids.join(", ")))
        }
    }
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

/// [`said`] for a write a second try would do twice. `unanswered` in the app's
/// newIssue.ts says the same.
fn unmade(tracker: IssueTracker, e: IssueUnavailable, done: &str) -> String {
    match e {
        IssueUnavailable::Offline(_) => format!("{} didn't answer, so this may have been {done}. Look there before you try again.", name(tracker)),
        e => said(tracker, e),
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
        (IssueTracker::Github | IssueTracker::Gitlab, project) => query.team_id = project,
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
    let rows = gather(&query, limit, |after, size| super::list_issues_page(query.clone(), after, size)).await;
    rows.map(|rows| data(&rows)).map_err(|e| said(tracker, e))
}

/// The first `limit` rows, a page at a time. One GitLab page is a page from
/// each host and scope, so enough rows is not enough read: one of them may
/// hold newer ones still, until `limit` have been asked of each.
async fn gather<F, Page>(query: &IssueQuery, limit: usize, read: F) -> Result<Vec<Issue>, super::IssueUnavailable>
where
    F: Fn(Option<String>, usize) -> Page,
    Page: std::future::Future<Output = Result<super::IssuePage, super::IssueUnavailable>>,
{
    let size = PAGE.min(limit);
    let (mut rows, mut after, mut asked) = (Vec::<Issue>::new(), None, 0);
    loop {
        let page = read(after, size).await?;
        asked += size;
        for issue in page.issues {
            // An issue filed between two reads moves the rest down a row.
            if !rows.iter().any(|r| r.identifier == issue.identifier) {
                rows.push(issue);
            }
        }
        after = page.next;
        if after.is_none() || (rows.len() >= limit && asked >= limit) {
            break;
        }
    }
    match query.tracker {
        IssueTracker::Gitlab => super::newest_first(&mut rows),
        IssueTracker::Linear if !query.settled => rows.sort_by_key(|i| i.priority),
        _ => {}
    }
    rows.truncate(limit);
    Ok(rows)
}

async fn create(new: IssueCreate) -> Result<Value, String> {
    let tracker = pick(new.tracker.as_deref()).await?;
    let new = NewIssue { title: new.title, body: new.body, team: None, project: new.project, kind: new.kind, priority: new.priority, labels: new.labels };
    super::create_issue(tracker, new).await.map(|i| data(&i)).map_err(|e| unmade(tracker, e, "created"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::issues::IssuePage;

    fn row(host: &str, n: usize, day: &str) -> Issue {
        serde_json::from_value(serde_json::json!({
            "tracker": "gitlab", "id": format!("{host}-{n}"), "identifier": format!("{host}/g/p#{n}"), "title": "t", "url": "",
            "state": { "id": "opened", "name": "Open", "kind": "unstarted", "color": "#fff" }, "priority": "none",
            "assignee": null, "author": null, "labels": [], "team": null, "project": null,
            "createdAt": format!("{day}T{:02}:{:02}:00Z", (999 - n) / 60, (999 - n) % 60), "updatedAt": "", "pullRequests": [], "issueType": null,
        }))
        .unwrap()
    }

    /// Two hosts of 180 issues, every one of the first host's the newer.
    async fn two_hosts(after: Option<String>, size: usize) -> Result<IssuePage, crate::issues::IssueUnavailable> {
        let from: usize = after.map_or(0, |a| a.parse().unwrap());
        let till = (from + size).min(180);
        let of = |host, day| (from..till).map(move |n| row(host, n, day));
        Ok(IssuePage { issues: of("a.io", "2026-02-02").chain(of("b.io", "2026-01-01")).collect(), next: (till < 180).then(|| till.to_string()), missing: vec![] })
    }

    #[tokio::test]
    async fn a_list_over_two_hosts_reads_each_as_far_as_its_limit() {
        let query = IssueQuery { tracker: IssueTracker::Gitlab, ..Default::default() };
        for limit in [30, 150] {
            let rows = gather(&query, limit, two_hosts).await.unwrap();
            let expected: Vec<String> = (0..limit).map(|n| format!("a.io/g/p#{n}")).collect();
            assert_eq!(rows.iter().map(|r| r.identifier.clone()).collect::<Vec<_>>(), expected);
        }
        let rows = gather(&query, 200, two_hosts).await.unwrap();
        assert_eq!((rows.len(), rows[179].identifier.as_str(), rows[180].identifier.as_str()), (200, "a.io/g/p#179", "b.io/g/p#0"));
    }
}
