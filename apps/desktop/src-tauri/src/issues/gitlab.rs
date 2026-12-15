//! GitLab issues and work items, read through `glab` (#2007).
//!
//! Read only: an issue card, a tag's title and the opened issue's pane. The
//! issues page lists Linear and GitHub alone, and no status is written here —
//! the detail carries no states, so the pane draws the glyph without a menu.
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

use serde_json::Value;

use super::{Issue, IssueComment, IssueDetail, IssueLabel, IssuePerson, IssuePriority, IssueState, IssueStateKind, IssueTracker, IssueUnavailable, optional, text};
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
    let places = places(host.clone(), path).await;
    if places.is_empty() {
        let have_glab = crate::binpath::glab().await.is_some();
        return Err(IssueUnavailable::Other(not_signed_in(host.as_deref(), have_glab)));
    }
    let mut last = IssueUnavailable::Other(format!("GitLab has no {path}#{number}"));
    for project in places {
        let host = project.host.clone();
        let route = format!("projects/{}/issues/{number}", project_id(&project));
        match gitlab::api(&host, &[&route]).await {
            Ok(out) => {
                let node: Value = serde_json::from_str(&out).map_err(IssueUnavailable::other)?;
                FOUND_ON.lock().unwrap().insert(project.path.clone(), host);
                return Ok((project, node));
            }
            Err(e) if e.starts_with(gitlab::NO_CLI) => last = IssueUnavailable::Other(not_signed_in(Some(&host), false)),
            Err(e) if e.starts_with(gitlab::LOGGED_OUT) => last = IssueUnavailable::Other(not_signed_in(Some(&host), true)),
            Err(e) => last = IssueUnavailable::Other(e),
        }
    }
    Err(last)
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
        // The single-issue read carries label names alone; a neutral colour
        // costs the swatch, not the label.
        labels: node
            .get("labels")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|l| match l {
                Value::String(name) => Some(IssueLabel { name: name.clone(), color: "#737278".into() }),
                other => Some(IssueLabel { name: optional(other, "name")?, color: optional(other, "color").unwrap_or_else(|| "#737278".into()) }),
            })
            .collect(),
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
