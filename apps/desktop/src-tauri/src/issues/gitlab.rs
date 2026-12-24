//! GitLab issues and work items, read through `glab` (#2007).
//!
//! Listed, searched, filed and commented on (#1885). No status is written
//! here: the detail carries no states, so the pane draws the glyph without a
//! menu.
//!
//! **An identifier is GitLab's own cross-project reference**,
//! `group/subgroup/project#12`, nested groups and all. Three segments or more
//! cannot be GitHub, whose repos are `owner/name`; a project sitting straight
//! under a group or user has two, and takes its host in front to stay apart
//! from GitHub's shape: `gitlab.example.com/group/project#12`. A GitHub owner
//! has no dot or colon in it, so a first segment holding one is a host, its port
//! kept: `localhost:8929/group/project#12`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{
    Issue, IssueComment, IssueDetail, IssueFilters, IssueGroup, IssueLabel, IssuePage, IssuePerson, IssuePriority, IssueQuery, IssueScope, IssueState,
    IssueStateKind, IssueTracker, IssueUnavailable, Kept, NewIssue, optional, text,
};
use crate::gitlab::{self, Project};

/// Whether `repo`, the part before a `#`, is GitLab's by shape: three
/// segments or more, a host in front counting as one.
pub fn is_gitlab_repo(repo: &str) -> bool {
    repo.split('/').count() >= 3
}

/// `repo` with a leading GitLab host lowercased and its path as written: a
/// first segment holding a dot or a port, three segments or more. An
/// identifier names its host so on every side — the tag parsers here and in
/// the frontend, and the issue a read answers with — or a tag on
/// `Git.Corp:8443` never matches the issue it names. A GitHub owner never
/// holds a dot, and two segments are GitHub's.
pub fn lower_host(repo: &str) -> String {
    match repo.split_once('/') {
        Some((first, rest)) if is_gitlab_repo(repo) && first.contains(['.', ':']) => format!("{}/{rest}", first.to_lowercase()),
        _ => repo.to_string(),
    }
}

/// `group/sub/project#12` → the project's path, the host where one leads it,
/// and the number.
pub fn split_identifier(identifier: &str) -> Option<(Option<String>, String, u64)> {
    let (repo, number) = identifier.trim().rsplit_once('#')?;
    let number = number.parse().ok()?;
    if !is_gitlab_repo(repo) || repo.split('/').any(str::is_empty) {
        return None;
    }
    let (first, rest) = repo.split_once('/')?;
    Some(match first.contains(['.', ':']) {
        true => (Some(first.to_lowercase()), rest.to_string(), number),
        false => (None, repo.to_string(), number),
    })
}

/// The repo as an identifier names it: the path alone where it has three
/// segments or more, the host in front where it has two. The host is
/// lowercased, as [`split_identifier`] reads a typed one, or a tag naming
/// `Git.Corp:8443` never matches the issue it names.
pub fn repo_name(project: &Project) -> String {
    if project.path.split('/').count() >= 3 {
        project.path.clone()
    } else {
        format!("{}/{}", project.host.to_lowercase(), project.path)
    }
}

/// The repo an issue read by `host` and `path` answers to: as it was asked
/// for, host lowercased. [`repo_name`] drops the host off a three-segment
/// path, so `git.corp/a/b/c#5` opened by a tag came back as `a/b/c#5` and the
/// tag never matched it.
fn asked_repo(host: Option<&str>, path: &str) -> String {
    match host {
        Some(host) => format!("{host}/{path}"),
        None => path.to_string(),
    }
}

/// Which host each host-less path was last found on.
static FOUND_ON: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Where to look for a project: the host it names, else the host it was found
/// on last, then each host glab is signed in to — gitlab.com last, since a
/// reader with a self-hosted GitLab names its projects far more often.
async fn places(host: Option<String>, path: &str) -> Vec<Project> {
    let signed_in = gitlab::signed_in_hosts().await;
    let found = FOUND_ON.lock().unwrap().clone();
    order_places(host, path, signed_in, &found)
}

/// [`places`], given what it reads. Only a host glab is signed in to is ever
/// asked: the identifier is the prompt's, so its host is anyone's, and glab
/// would hand that host the reader's token (see `gitlab::trusted`). A leading
/// segment with a dot that names no such host is a group whose name holds
/// one, and goes back on the path.
fn order_places(host: Option<String>, path: &str, signed_in: Vec<String>, found_on: &HashMap<String, String>) -> Vec<Project> {
    if let Some(host) = host {
        // The tag's host is lowercased; glab's keeps its case, and is the
        // spelling glab is handed.
        if let Some(name) = signed_in.iter().find(|h| h.eq_ignore_ascii_case(&host)) {
            return vec![Project { host: name.clone(), path: path.to_string() }];
        }
        return order_places(None, &format!("{host}/{path}"), signed_in, found_on);
    }
    let mut hosts = signed_in;
    hosts.sort_by_key(|h| h.eq_ignore_ascii_case("gitlab.com"));
    if let Some(found) = found_on.get(path) {
        if let Some(at) = hosts.iter().position(|h| h.eq_ignore_ascii_case(found)) {
            let host = hosts.remove(at);
            hosts.insert(0, host);
        }
    }
    hosts.into_iter().map(|host| Project { host, path: path.to_string() }).collect()
}

/// Reads issue `number` of `path`, trying hosts as [`places`] orders them.
async fn read(host: Option<String>, path: &str, number: u64) -> Result<(Project, Value), IssueUnavailable> {
    find(host, path, &format!("issues/{number}")).await
}

/// Reads `rest` of the project at `path` on the first host that has it, as
/// [`places`] orders them. An empty `rest` is the project itself.
async fn find(host: Option<String>, path: &str, rest: &str) -> Result<(Project, Value), IssueUnavailable> {
    let places = places(host.clone(), path).await;
    let mut last = no_host(host.as_deref()).await;
    for project in places {
        let route = format!("projects/{}/{rest}", project_id(&project));
        match gitlab::api(&project.host, &[route.trim_end_matches('/')]).await {
            Ok(out) => {
                let node: Value = serde_json::from_str(&out).map_err(IssueUnavailable::other)?;
                FOUND_ON.lock().unwrap().insert(project.path.clone(), project.host.clone());
                return Ok((project, node));
            }
            Err(e) => last = failed(&project.host, e),
        }
    }
    Err(last)
}

async fn no_host(host: Option<&str>) -> IssueUnavailable {
    IssueUnavailable::Other(not_signed_in(host, crate::binpath::glab().await.is_some()))
}

fn failed(host: &str, e: String) -> IssueUnavailable {
    if e == gitlab::UNANSWERED {
        return IssueUnavailable::Offline(e);
    }
    IssueUnavailable::Other(if e.starts_with(gitlab::NO_CLI) {
        not_signed_in(Some(host), false)
    } else if e.starts_with(gitlab::LOGGED_OUT) {
        not_signed_in(Some(host), true)
    } else {
        e
    })
}

/// A project as a person or a filter names it: `group/sub/project`, or
/// `host/group/project`.
fn split_repo(repo: &str) -> Result<(Option<String>, String), IssueUnavailable> {
    split_identifier(&format!("{}#1", repo.trim()))
        .map(|(host, path, _)| (host, path))
        .ok_or_else(|| IssueUnavailable::Other(format!("{repo:?} isn't a GitLab project. Write group/subgroup/project, or host/group/project.")))
}

// ── lists ────────────────────────────────────────────────────────────────────

/// One list being read a page at a time: a project's, or the reader's own on
/// one host. A page's cursor is the lanes with more to give, as JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Lane {
    host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    page: u32,
    /// Rows a page, held here since a later page asked for in another size
    /// would start somewhere else.
    size: usize,
}

/// The scopes a query reads. GitLab has no `involves`, and `scope=all` past
/// one project is every issue on the host, so those read as assigned to the
/// reader or filed by them.
fn lane_scopes(query: &IssueQuery, in_project: bool) -> Vec<Option<String>> {
    let (mine, filed) = (Some("assigned_to_me".to_string()), Some("created_by_me".to_string()));
    match query.scope {
        IssueScope::Assigned => vec![mine],
        IssueScope::Created => vec![filed],
        IssueScope::All if in_project => vec![Some("all".into())],
        IssueScope::All | IssueScope::Involved => vec![mine, filed],
    }
}

fn lane_route(lane: &Lane, query: &IssueQuery) -> String {
    let base = lane.path.as_deref().map(|p| format!("projects/{}/", gitlab::encode(p))).unwrap_or_default();
    let state = if query.settled { "closed" } else { "opened" };
    let mut route = format!("{base}issues?state={state}&order_by=created_at&sort=desc&with_labels_details=true&per_page={}&page={}", lane.size, lane.page);
    for (name, value) in [("scope", &lane.scope), ("search", &query.text), ("labels", &query.label)] {
        if let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            route.push_str(&format!("&{name}={}", gitlab::encode(value)));
        }
    }
    route
}

/// How long one read waits where it is the only one. Several hosts asked at
/// once get [`gitlab::SEARCH_WAIT`] each, so one behind a VPN that is off
/// never holds the others' rows.
const LIST_WAIT: Duration = Duration::from_secs(30);

/// A page of issues from `after`, newest filed first: one project's, or the
/// reader's own on every host glab is signed in to.
pub async fn list_issues(query: &IssueQuery, after: Option<&str>, limit: usize) -> Result<IssuePage, IssueUnavailable> {
    let size = limit.clamp(1, 100);
    let several = gitlab::signed_in_hosts().await.len() > 1;
    let lanes: Vec<Lane> = match (after, query.team_id.as_deref().filter(|p| !p.is_empty())) {
        (Some(after), _) => serde_json::from_str(after).map_err(IssueUnavailable::other)?,
        (None, Some(repo)) => {
            let (host, path) = split_repo(repo)?;
            let (project, _) = find(host, &path, "").await?;
            let lane = |scope| Lane { host: project.host.clone(), path: Some(project.path.clone()), scope, page: 1, size };
            lane_scopes(query, true).into_iter().map(lane).collect()
        }
        (None, None) => {
            let hosts = gitlab::signed_in_hosts().await;
            if hosts.is_empty() {
                return Err(no_host(None).await);
            }
            let lane = |host: &String| lane_scopes(query, false).into_iter().map(|scope| Lane { host: host.clone(), path: None, scope, page: 1, size }).collect::<Vec<_>>();
            hosts.iter().flat_map(lane).collect()
        }
    };

    let wait = if lanes.len() > 1 { gitlab::SEARCH_WAIT } else { LIST_WAIT };
    let reads = futures_util::future::join_all(lanes.iter().map(|lane| async move {
        let route = lane_route(lane, query);
        match tokio::time::timeout(wait, gitlab::api(&lane.host, &[&route])).await {
            Ok(Ok(out)) => serde_json::from_str::<Vec<Value>>(&out).map_err(IssueUnavailable::other),
            Ok(Err(e)) => Err(failed(&lane.host, e)),
            Err(_) => Err(IssueUnavailable::Other(format!("GitLab at {} took longer than {} seconds to answer.", lane.host, wait.as_secs()))),
        }
    }))
    .await;
    page_of(lanes, reads, several)
}

/// The lanes' answers as one page. A lane that failed beside one that answered
/// is named in `missing`; every lane failing is the first one's failure.
fn page_of(lanes: Vec<Lane>, reads: Vec<Result<Vec<Value>, IssueUnavailable>>, several: bool) -> Result<IssuePage, IssueUnavailable> {
    let mut page = IssuePage { issues: Vec::new(), next: None, missing: Vec::new() };
    let (mut more, mut first, mut answered) = (Vec::new(), None, false);
    for (lane, read) in lanes.into_iter().zip(reads) {
        match read {
            Ok(rows) => {
                answered = true;
                page.issues.extend(rows.iter().filter_map(|node| map_row(&lane, node, several)));
                if rows.len() >= lane.size {
                    more.push(Lane { page: lane.page + 1, ..lane });
                }
            }
            Err(e) => {
                let said = e.to_string();
                if !page.missing.contains(&said) {
                    page.missing.push(said);
                }
                first.get_or_insert(e);
            }
        }
    }
    if let (false, Some(e)) = (answered, first) {
        return Err(e);
    }
    let mut seen = std::collections::HashSet::new();
    page.issues.retain(|i| seen.insert(i.identifier.clone()));
    super::newest_first(&mut page.issues);
    page.next = (!more.is_empty()).then(|| serde_json::to_string(&more).unwrap_or_default());
    Ok(page)
}

/// One row, its project read off the reference it answers with where the
/// list spans several.
fn map_row(lane: &Lane, node: &Value, several: bool) -> Option<Issue> {
    let path = match &lane.path {
        Some(path) => path.clone(),
        None => node.pointer("/references/full").and_then(Value::as_str)?.rsplit_once('#')?.0.to_string(),
    };
    let project = Project { host: lane.host.clone(), path };
    map_issue(&project, &name_among(&project, several), node)
}

/// A project's name in a list: its host in front wherever glab is signed in to
/// several, since a mirror has the same path on two of them and the name alone
/// is what opening or commenting on a row goes by.
fn name_among(project: &Project, several: bool) -> String {
    if several {
        asked_repo(Some(&project.host.to_lowercase()), &project.path)
    } else {
        repo_name(project)
    }
}

/// How long the reader's projects are held: several pages on each host, asked
/// for again on every project pick.
const PROJECTS_FOR: Duration = Duration::from_secs(600);
static PROJECTS: Kept<(Instant, Vec<Project>)> = Kept::new();

/// Drops the held projects, another sign-in having others.
pub fn forget_projects() {
    PROJECTS.forget();
}

/// Pages of a hundred projects read per host, most recently active first.
const PROJECT_PAGES: u32 = 5;

/// The projects the reader belongs to, on every host.
async fn member_projects() -> Vec<Project> {
    let (read, held) = PROJECTS.get();
    if let Some((_, held)) = held.filter(|(at, _)| at.elapsed() < PROJECTS_FOR) {
        return held;
    }
    let hosts = gitlab::signed_in_hosts().await;
    let reads = futures_util::future::join_all(hosts.iter().map(|host| async move {
        let mut found = Vec::new();
        for page in 1..=PROJECT_PAGES {
            let route = format!("projects?membership=true&simple=true&order_by=last_activity_at&per_page=100&page={page}");
            let rows = match tokio::time::timeout(gitlab::SEARCH_WAIT, gitlab::api(host, &[&route])).await {
                Ok(Ok(out)) => serde_json::from_str::<Vec<Value>>(&out).unwrap_or_default(),
                Ok(Err(e)) => {
                    eprintln!("[gitlab projects {host}] {e}");
                    return (found, false);
                }
                Err(_) => return (found, false),
            };
            found.extend(rows.iter().filter_map(|p| Some(Project { host: host.clone(), path: optional(p, "path_with_namespace")? })));
            if rows.len() < 100 {
                break;
            }
        }
        (found, true)
    }))
    .await;
    let whole = reads.iter().all(|(_, whole)| *whole);
    let found: Vec<Project> = reads.into_iter().flat_map(|(found, _)| found).collect();
    // One that failed part way is shown and asked for again next time.
    if whole {
        PROJECTS.keep(read, (Instant::now(), found.clone()));
    }
    found
}

/// The projects a list can be narrowed to, attached ones first, and the
/// labels of the one being read. No statuses: none is written here.
pub async fn list_filters(repo: Option<&str>) -> Result<IssueFilters, IssueUnavailable> {
    if gitlab::signed_in_hosts().await.is_empty() {
        return Err(no_host(None).await);
    }
    let attached = async {
        let projects = crate::projects::read_projects().await.unwrap_or_default();
        let found = futures_util::future::join_all(projects.iter().map(|p| gitlab::project_of(&p.path))).await;
        found.into_iter().flatten().collect::<Vec<_>>()
    };
    let labels = async {
        let Some((host, path)) = repo.filter(|r| !r.is_empty()).and_then(|r| split_repo(r).ok()) else { return Vec::new() };
        // Best effort: a project whose labels cannot be read still lists.
        find(host, &path, "labels?per_page=100").await.map(|(_, found)| map_labels(found.as_array())).unwrap_or_default()
    };
    let (attached, member, labels, hosts) = tokio::join!(attached, member_projects(), labels, gitlab::signed_in_hosts());

    let mut teams: Vec<IssueGroup> = Vec::new();
    for project in attached.iter().chain(&member) {
        let name = name_among(project, hosts.len() > 1);
        if !teams.iter().any(|t| t.name.eq_ignore_ascii_case(&name)) {
            teams.push(IssueGroup { id: name.clone(), name });
        }
    }
    Ok(IssueFilters { teams, projects: Vec::new(), labels, issue_types: Vec::new(), team_states: HashMap::new() })
}

// ── writes ───────────────────────────────────────────────────────────────────

/// Files an issue and answers with it. The project's host is found by a read
/// first, so the issue is sent once and to one host.
pub async fn create_issue(new: &NewIssue) -> Result<Issue, IssueUnavailable> {
    let repo = new.team().or(new.project()).ok_or_else(|| IssueUnavailable::Other("Name the project, as group/subgroup/project.".into()))?;
    if new.level()?.is_some() {
        return Err(IssueUnavailable::Other("GitLab issues have no priority".into()));
    }
    let (host, path) = split_repo(repo)?;
    let asked = asked_repo(host.as_deref(), &path);
    let (project, _) = find(host, &path, "").await?;

    // GitLab makes a label it has never heard of, so a typo would add one.
    let known = futures_util::future::join_all(new.labels.iter().map(|label| {
        let (project, asked) = (&project, &asked);
        async move {
            let route = format!("projects/{}/labels/{}", project_id(project), gitlab::encode(label));
            gitlab::api(&project.host, &[&route]).await.map_err(|e| match e.contains("404") {
                true => IssueUnavailable::Other(format!("{asked} has no label {label:?}.")),
                false => failed(&project.host, e),
            })
        }
    }))
    .await;
    known.into_iter().collect::<Result<Vec<_>, _>>()?;

    let mut body = json!({ "title": new.title.trim() });
    let kind = new.kind().map(str::to_lowercase);
    let labels = new.labels.join(",");
    for (field, value) in [("description", new.body()), ("issue_type", kind.as_deref()), ("labels", Some(labels.as_str()).filter(|l| !l.is_empty()))] {
        if let Some(value) = value {
            body[field] = value.into();
        }
    }
    let out = gitlab::post(&project.host, &format!("projects/{}/issues", project_id(&project)), &body).await.map_err(|e| failed(&project.host, e))?;
    let node: Value = serde_json::from_str(&out).unwrap_or_default();
    map_issue(&project, &asked, &node).ok_or_else(|| super::made_unread("GitLab"))
}

/// Comments on an issue, on the host a read found it on.
pub async fn comment_issue(identifier: &str, body: &str) -> Result<(), IssueUnavailable> {
    let (host, path, number) = split_identifier(identifier)
        .ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not a GitLab issue")))?;
    let (project, _) = read(host, &path, number).await?;
    let route = format!("projects/{}/issues/{number}/notes", project_id(&project));
    gitlab::post(&project.host, &route, &json!({ "body": body })).await.map(drop).map_err(|e| failed(&project.host, e))
}

/// What to say when no host glab is signed in to could be asked. Never
/// `NotConnected`, whose sentence sends the reader to Linear and `gh`: GitLab
/// is read through glab alone, so the cure is glab's own login, on the
/// issue's host where it names one and gitlab.com otherwise.
fn not_signed_in(host: Option<&str>, have_glab: bool) -> String {
    let host = host.unwrap_or("gitlab.com");
    let login = format!("`glab auth login -h {host}`");
    if have_glab {
        format!("GitLab's CLI, glab, is not logged in to {host}. Run {login} to read GitLab issues.")
    } else {
        format!("GitLab issues are read through GitLab's CLI, glab, which is not installed here. Install it, then run {login}.")
    }
}

/// One issue, opened: description and comments, no states.
pub async fn get_issue(identifier: &str) -> Result<IssueDetail, IssueUnavailable> {
    let (host, path, number) = split_identifier(identifier)
        .ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not a GitLab issue")))?;
    let repo = asked_repo(host.as_deref(), &path);
    let (project, node) = read(host, &path, number).await?;
    let issue = map_issue(&project, &repo, &node).ok_or_else(|| IssueUnavailable::Other(format!("Could not read {identifier}")))?;
    let route = format!("projects/{}/issues/{number}/notes?sort=asc&order_by=created_at&per_page=50", project_id(&project));
    // Best effort: an issue whose notes cannot be read still opens.
    let comments = match gitlab::api(&project.host, &[&route]).await {
        Ok(out) => serde_json::from_str::<Value>(&out).map(|n| map_comments(&project, &issue.url, &n)).unwrap_or_default(),
        Err(e) => {
            eprintln!("[gitlab notes {identifier}] {e}");
            Vec::new()
        }
    };
    Ok(IssueDetail { issue, description: optional(&node, "description").map(|d| d.trim().to_string()), comments, states: Vec::new() })
}

fn project_id(project: &Project) -> String {
    gitlab::encode(&project.path)
}

/// One issue as an issue card's row reads it, with its description.
pub async fn get_row(repo: &str, number: u64) -> Result<(Issue, Option<String>), IssueUnavailable> {
    let (host, path, _) = split_identifier(&format!("{repo}#{number}"))
        .ok_or_else(|| IssueUnavailable::Other(format!("{repo} is not a GitLab project")))?;
    let asked = asked_repo(host.as_deref(), &path);
    let (project, node) = read(host, &path, number).await?;
    let issue = map_issue(&project, &asked, &node).ok_or_else(|| IssueUnavailable::Other(format!("Could not read {repo}#{number}")))?;
    Ok((issue, optional(&node, "description")))
}

/// GitLab's two states, coloured as GitLab draws them.
fn map_state(node: &Value) -> IssueState {
    let closed = node.get("state").and_then(Value::as_str) == Some("closed");
    let (id, name, kind, color) = match closed {
        true => ("closed", "Closed", IssueStateKind::Completed, "#1f75cb"),
        false => ("opened", "Open", IssueStateKind::Unstarted, "#108548"),
    };
    IssueState { id: id.into(), name: name.into(), kind, color: color.into() }
}

fn map_person(project: &Project, node: &Value) -> Option<IssuePerson> {
    let name = optional(node, "username")?;
    let avatar = optional(node, "avatar_url").map(|a| project.absolute(&a));
    Some(IssuePerson { name, avatar })
}

/// Label rows, or names alone as a single-issue read carries them: a neutral
/// colour costs the swatch, not the label.
fn map_labels(labels: Option<&Vec<Value>>) -> Vec<IssueLabel> {
    let one = |l: &Value| match l {
        Value::String(name) => Some(IssueLabel { name: name.clone(), color: "#737278".into() }),
        other => Some(IssueLabel { name: optional(other, "name")?, color: optional(other, "color").unwrap_or_else(|| "#737278".into()) }),
    };
    labels.map(Vec::as_slice).unwrap_or_default().iter().filter_map(one).collect()
}

fn map_issue(project: &Project, repo: &str, node: &Value) -> Option<Issue> {
    let number = node.get("iid").and_then(Value::as_u64)?;
    Some(Issue {
        tracker: IssueTracker::Gitlab,
        id: node.get("id").map(|id| id.to_string()).unwrap_or_default(),
        identifier: format!("{repo}#{number}"),
        title: text(node, "title"),
        url: text(node, "web_url"),
        state: map_state(node),
        priority: IssuePriority::None,
        assignee: node.get("assignees").and_then(Value::as_array).and_then(|a| a.first()).and_then(|p| map_person(project, p)),
        author: node.get("author").and_then(|p| map_person(project, p)),
        labels: map_labels(node.get("labels").and_then(Value::as_array)),
        team: Some(repo.to_string()),
        project: None,
        updated_at: text(node, "updated_at"),
        created_at: text(node, "created_at"),
        pull_requests: Vec::new(),
        issue_type: None,
    })
}

/// The notes people wrote, oldest first; system notes ("changed the
/// description") are GitLab's own and left out.
fn map_comments(project: &Project, issue_url: &str, notes: &Value) -> Vec<IssueComment> {
    notes
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|n| n.get("system").and_then(Value::as_bool) != Some(true))
        .filter_map(|n| {
            Some(IssueComment {
                author: n.get("author").and_then(|p| map_person(project, p))?,
                body: text(n, "body"),
                created_at: text(n, "created_at"),
                url: n.get("id").and_then(Value::as_u64).map(|id| format!("{issue_url}#note_{id}")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen in the app as "Connect Linear… or sign in to GitHub" over a
    /// GitLab issue: the cure has to name glab and the host.
    #[test]
    fn a_gitlab_read_with_no_login_names_glab_and_its_host() {
        let logged_out = not_signed_in(Some("gitlab.example.com"), true);
        assert!(logged_out.contains("`glab auth login -h gitlab.example.com`"), "{logged_out}");
        assert!(!logged_out.contains("Linear") && !logged_out.contains("gh auth"));
        let missing = not_signed_in(None, false);
        assert!(missing.contains("not installed") && missing.contains("`glab auth login -h gitlab.com`"), "{missing}");
    }

    #[test]
    fn an_identifier_names_its_path_and_maybe_its_host() {
        assert_eq!(split_identifier("acme/platform/app#307"), Some((None, "acme/platform/app".into(), 307)));
        assert_eq!(
            split_identifier("gitlab.example.com/someone/app#3"),
            Some((Some("gitlab.example.com".into()), "someone/app".into(), 3))
        );
        assert_eq!(split_identifier("owner/repo#12"), None, "two segments are GitHub's");
        assert_eq!(split_identifier("a//b#1"), None);
        assert_eq!(split_identifier("acme/platform/app#x"), None);
        assert!(is_gitlab_repo("a/b/c") && is_gitlab_repo("gitlab.com/a/b") && !is_gitlab_repo("o/r"));
    }

    #[test]
    fn a_repo_name_keeps_its_host_only_where_it_needs_it() {
        let p = |host: &str, path: &str| Project { host: host.into(), path: path.into() };
        assert_eq!(repo_name(&p("gitlab.example.com", "acme/platform/app")), "acme/platform/app");
        assert_eq!(repo_name(&p("gitlab.example.com", "someone/app")), "gitlab.example.com/someone/app");
        assert_eq!(repo_name(&p("Git.Corp:8443", "g/p")), "git.corp:8443/g/p");
        assert_eq!(split_identifier("Git.Corp:8443/g/p#5").map(|(host, _, _)| host), Some(Some("git.corp:8443".into())));
    }

    /// The name an issue answers with is the tag's, lowercased host and all,
    /// from the identifier typed to the issue read back.
    #[test]
    fn an_issue_answers_to_the_name_it_was_asked_by() {
        let node: Value = serde_json::from_str(include_str!("../fixtures/gitlab_issue.json")).unwrap();
        let named = |identifier: &str| {
            let (host, path, _) = split_identifier(identifier).unwrap();
            let project = Project { host: host.clone().unwrap_or_else(|| "gitlab.com".into()), path: path.clone() };
            map_issue(&project, &asked_repo(host.as_deref(), &path), &node).unwrap().identifier
        };
        assert_eq!(named("Git.Corp:8443/g/p#307"), "git.corp:8443/g/p#307");
        assert_eq!(named("Git.Corp/a/b/c#307"), "git.corp/a/b/c#307", "a host before a long path is kept");
        assert_eq!(named("My.Group/Sub/App#307"), "my.group/Sub/App#307");
        assert_eq!(named("acme/platform/app#307"), "acme/platform/app#307");
    }

    #[test]
    fn only_a_leading_gitlab_host_is_lowercased() {
        assert_eq!(lower_host("Git.Corp:8443/g/P"), "git.corp:8443/g/P");
        assert_eq!(lower_host("My.Group/Sub/App"), "my.group/Sub/App");
        assert_eq!(lower_host("My.Org/Repo"), "My.Org/Repo", "two segments are GitHub's");
        assert_eq!(lower_host("Acme/Platform/App"), "Acme/Platform/App");
    }

    #[test]
    fn reads_an_issue_and_its_notes() {
        let project = Project { host: "gitlab.example.com".into(), path: "acme/platform/app".into() };
        let node: Value = serde_json::from_str(include_str!("../fixtures/gitlab_issue.json")).unwrap();
        let issue = map_issue(&project, "acme/platform/app", &node).unwrap();
        assert_eq!(issue.tracker, IssueTracker::Gitlab);
        assert_eq!(issue.identifier, "acme/platform/app#307");
        assert_eq!(issue.url, "https://gitlab.example.com/acme/platform/app/-/work_items/307");
        assert_eq!(issue.state.kind, IssueStateKind::Unstarted);
        assert_eq!(issue.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["feat", "to do"]);
        let author = issue.author.unwrap();
        assert_eq!(author.avatar.as_deref(), Some("https://gitlab.example.com/uploads/-/system/user/avatar/14/avatar.png"));
        let notes: Value = serde_json::from_str(include_str!("../fixtures/gitlab_issue_notes.json")).unwrap();
        let comments = map_comments(&project, &issue.url, &notes);
        assert_eq!(comments.len(), 1, "the system note is left out");
        assert_eq!(comments[0].url.as_deref(), Some("https://gitlab.example.com/acme/platform/app/-/work_items/307#note_9002"));
    }

    fn lane(host: &str, path: Option<&str>, scope: &str) -> Lane {
        Lane { host: host.into(), path: path.map(Into::into), scope: Some(scope.into()), page: 1, size: 2 }
    }

    fn found(n: u64, path: &str, created: &str) -> Value {
        json!({ "id": n, "iid": n, "title": "t", "state": "opened", "created_at": created, "references": { "full": format!("{path}#{n}") }, "labels": [{ "name": "bug", "color": "#ff0000" }] })
    }

    #[test]
    fn a_list_asks_one_project_or_the_readers_own() {
        let query = IssueQuery { text: Some("two words".into()), label: Some("a&b".into()), ..Default::default() };
        assert_eq!(
            lane_route(&lane("gitlab.com", Some("g/s/p"), "all"), &query),
            "projects/g%2Fs%2Fp/issues?state=opened&order_by=created_at&sort=desc&with_labels_details=true&per_page=2&page=1&scope=all&search=two%20words&labels=a%26b"
        );
        let scopes = |scope, in_project| lane_scopes(&IssueQuery { scope, ..Default::default() }, in_project).into_iter().flatten().collect::<Vec<_>>();
        assert_eq!(scopes(IssueScope::All, true), ["all"]);
        // Past one project, "all" is every public issue on the host.
        assert_eq!(scopes(IssueScope::All, false), ["assigned_to_me", "created_by_me"]);
        assert_eq!(scopes(IssueScope::Created, false), ["created_by_me"]);
        assert!(lane_route(&lane("h", None, "all"), &IssueQuery { settled: true, ..Default::default() }).starts_with("issues?state=closed&"));
    }

    #[test]
    fn a_page_goes_on_with_the_lists_that_were_full() {
        let lanes = vec![lane("gitlab.com", None, "assigned_to_me"), lane("gitlab.com", None, "created_by_me"), lane("git.corp", None, "assigned_to_me")];
        let reads = vec![
            Ok(vec![found(1, "a/b/c", "2026-01-01T00:00:00Z"), found(2, "a/b/c", "2026-01-03T00:00:00Z")]),
            Ok(vec![found(2, "a/b/c", "2026-01-03T00:00:00Z")]),
            Ok(vec![found(1, "a/b/c", "2026-01-02T00:00:00Z"), found(9, "x/y", "2025-01-01T00:00:00Z")]),
        ];
        let page = page_of(lanes, reads, true).unwrap();
        // One path on two hosts is two projects, and an issue both assigned to
        // the reader and filed by them is one row.
        let named: Vec<&str> = page.issues.iter().map(|i| i.identifier.as_str()).collect();
        assert_eq!(named, ["gitlab.com/a/b/c#2", "git.corp/a/b/c#1", "gitlab.com/a/b/c#1", "git.corp/x/y#9"]);
        assert!(named.iter().all(|n| super::super::parse_identifier(n).as_deref() == Some(n)), "each names itself as a tag does");
        assert_eq!(page.issues[0].labels[0].color, "#ff0000");

        let next: Vec<Lane> = serde_json::from_str(&page.next.unwrap()).unwrap();
        assert_eq!(next.iter().map(|l| (l.host.as_str(), l.page, l.size)).collect::<Vec<_>>(), [("gitlab.com", 2, 2), ("git.corp", 2, 2)]);
        assert_eq!(next[0].scope.as_deref(), Some("assigned_to_me"));
    }

    #[test]
    fn a_host_out_of_reach_costs_its_own_rows_and_is_named() {
        let lanes = || vec![lane("git.corp", None, "assigned_to_me"), lane("gitlab.com", None, "assigned_to_me")];
        let down = || Err(IssueUnavailable::Other("git.corp is down".into()));
        let page = page_of(lanes(), vec![down(), Ok(vec![found(3, "a/b/c", "2026-01-01T00:00:00Z")])], false).unwrap();
        assert_eq!((page.issues[0].identifier.as_str(), page.next, page.missing), ("a/b/c#3", None, vec!["git.corp is down".to_string()]));
        assert!(page_of(lanes(), vec![down(), down()], false).is_err(), "nothing answered, so it is a failure");
    }

    #[test]
    fn a_project_is_named_with_its_host_where_it_needs_one() {
        assert_eq!(split_repo("acme/platform/app").unwrap(), (None, "acme/platform/app".to_string()));
        assert_eq!(split_repo("Git.Corp:8443/g/p").unwrap(), (Some("git.corp:8443".into()), "g/p".to_string()));
        assert!(split_repo("g/p").unwrap_err().to_string().contains("host/group/project"));
    }

    #[test]
    fn only_a_signed_in_host_is_ever_asked() {
        let signed_in = || vec!["gitlab.com".to_string(), "code.corp.dev".to_string()];
        let none = HashMap::new();
        let hosts = |places: Vec<Project>| places.into_iter().map(|p| format!("{}|{}", p.host, p.path)).collect::<Vec<_>>();
        assert_eq!(hosts(order_places(Some("code.corp.dev".into()), "a/b", signed_in(), &none)), ["code.corp.dev|a/b"]);
        // Named like GitLab but not signed in: never asked, read as a group.
        assert_eq!(
            hosts(order_places(Some("gitlab.evil.io".into()), "a/b", signed_in(), &none)),
            ["code.corp.dev|gitlab.evil.io/a/b", "gitlab.com|gitlab.evil.io/a/b"]
        );
        assert_eq!(hosts(order_places(None, "a/b/c", signed_in(), &none)), ["code.corp.dev|a/b/c", "gitlab.com|a/b/c"]);
        let found = HashMap::from([("a/b/c".to_string(), "gitlab.com".to_string())]);
        assert_eq!(hosts(order_places(None, "a/b/c", signed_in(), &found)), ["gitlab.com|a/b/c", "code.corp.dev|a/b/c"]);
        assert!(order_places(Some("gitlab.com".into()), "a/b", Vec::new(), &none).is_empty());
        // glab keeps a host's capitals; a tag's host is lowercased. Matched
        // case aside, and glab handed its own spelling.
        let mixed = vec!["GitLab.com".to_string(), "Git.Corp:8443".to_string()];
        assert_eq!(hosts(order_places(Some("git.corp:8443".into()), "group/proj", mixed.clone(), &none)), ["Git.Corp:8443|group/proj"]);
        assert_eq!(hosts(order_places(None, "a/b/c", mixed.clone(), &none)), ["Git.Corp:8443|a/b/c", "GitLab.com|a/b/c"], "gitlab.com last, case aside");
        let found_mixed = HashMap::from([("a/b/c".to_string(), "gitlab.com".to_string())]);
        assert_eq!(hosts(order_places(None, "a/b/c", mixed, &found_mixed)), ["GitLab.com|a/b/c", "Git.Corp:8443|a/b/c"]);
    }
}
