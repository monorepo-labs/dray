//! Which repository an issue names, where a task for it runs, and what it is
//! told (`lib/issueStart.ts`).

use dray_core::issues::{IssueRef, IssueTracker};
use dray_core::projects::Project;
use dray_core::store::SessionIndexItem;
use ui_base::dray_core;
use ui_issues::Plugins;

/// The server a path names, or `None` for the one this app is attached to.
fn server_of(path: &str) -> Option<&str> {
    path.strip_prefix("dray://")?.split('/').next()
}

/// A GitHub issue's repository as `owner/repo`. A Linear issue names none.
pub fn issue_repo(tracker: IssueTracker, identifier: &str) -> Option<&str> {
    // Off the identifier too: a stored GitLab ref says "github" so older builds can read it.
    if tracker == IssueTracker::Linear || IssueTracker::of(identifier) != IssueTracker::Github {
        return None;
    }
    let at = identifier.rfind('#').filter(|at| *at > 0)?;
    Some(&identifier[..at])
}

/// The slug a clone of the issue's repository takes: `owner/repo`, or
/// `gitlab:host/path` off its address, since its identifier can leave the host out.
pub fn issue_slug(issue: &IssueRef) -> Option<String> {
    if IssueTracker::of(&issue.identifier) != IssueTracker::Gitlab {
        return issue_repo(issue.tracker, &issue.identifier).map(str::to_string);
    }
    let rest = issue
        .url
        .strip_prefix("https://")
        .or_else(|| issue.url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    let (project, tail) = path.split_once("/-/")?;
    let number = tail
        .strip_prefix("issues/")
        .or_else(|| tail.strip_prefix("work_items/"))?;
    let real = !host.is_empty() && !project.is_empty() && number.starts_with(|c: char| c.is_ascii_digit());
    real.then(|| format!("gitlab:{}/{project}", host.to_lowercase()))
}

/// That repository as `Project::remote` spells it: host and path, lowercased, no port.
pub fn issue_remote(issue: &IssueRef) -> Option<String> {
    let slug = issue_slug(issue)?;
    let Some(rest) = slug.strip_prefix("gitlab:") else {
        return Some(format!("github.com/{slug}").to_lowercase());
    };
    let (host, path) = rest.split_once('/')?;
    let host = host.split(':').next().unwrap_or(host);
    Some(format!("{host}/{path}").to_lowercase())
}

/// The repository as a sentence names it (`failedReadRepo`).
pub fn repo_name(issue: &IssueRef) -> String {
    let slug = issue_slug(issue).unwrap_or_default();
    match slug.strip_prefix("gitlab:") {
        Some(rest) => rest.split_once('/').map_or(rest, |(_, path)| path).to_string(),
        None => slug,
    }
}

/// The attached checkout a task for `issue` runs in: this machine's first, then
/// the project last picked.
pub fn project_for<'a>(projects: &'a [Project], issue: &IssueRef) -> Option<&'a Project> {
    let key = issue_remote(issue)?;
    let rank = |p: &Project| server_of(&p.path).is_some();
    projects
        .iter()
        .filter(|p| p.remote.as_deref() == Some(&key))
        .min_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| b.last_selected.cmp(&a.last_selected))
        })
}

/// The prompt a task starts from: tag, link, body, and the reader's note last.
pub fn issue_prompt(issue: &IssueRef, body: Option<&str>, note: &str) -> String {
    let tag = match issue.title.as_str() {
        "" => format!("#{}", issue.identifier),
        title => format!("#{} {title}", issue.identifier),
    };
    let head = match issue.url.as_str() {
        "" => tag,
        url => format!("{tag}\n{url}"),
    };
    [head.as_str(), body.unwrap_or_default().trim(), note.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Tasks linked to `issue`, newest first.
pub fn tasks_for<'a>(
    plugins: &Plugins,
    items: impl IntoIterator<Item = &'a SessionIndexItem>,
    issue: &IssueRef,
) -> Vec<&'a SessionIndexItem> {
    let linked = |i: &&SessionIndexItem| i.issues.iter().any(|r| plugins.same_ref(r, issue));
    let mut tasks: Vec<_> = items.into_iter().filter(linked).collect();
    tasks.sort_by(|a, b| b.created.cmp(&a.created));
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui_base::json;
    use ui_base::store::fixture::session_json;

    fn issue(tracker: IssueTracker, identifier: &str, url: &str) -> IssueRef {
        IssueRef {
            tracker,
            id: String::new(),
            identifier: identifier.into(),
            title: String::new(),
            url: url.into(),
        }
    }

    fn gh() -> IssueRef {
        issue(
            IssueTracker::Github,
            "Acme/App#12",
            "https://github.com/Acme/App/issues/12",
        )
    }

    fn gl(identifier: &str, url: &str) -> IssueRef {
        issue(IssueTracker::Gitlab, identifier, url)
    }

    fn project(path: &str, remote: Option<&str>, last_selected: &str) -> Project {
        serde_json::from_value(json!({
            "path": path, "name": path.rsplit('/').next(), "remote": remote, "lastSelected": last_selected,
        }))
        .unwrap()
    }

    fn slug_and_remote(issue: &IssueRef) -> (Option<String>, Option<String>) {
        (issue_slug(issue), issue_remote(issue))
    }

    fn both(slug: &str, remote: &str) -> (Option<String>, Option<String>) {
        (Some(slug.into()), Some(remote.into()))
    }

    #[test]
    fn repo_reads_owner_and_repo_off_a_github_identifier() {
        assert_eq!(issue_repo(IssueTracker::Github, "Acme/App#12"), Some("Acme/App"));
    }

    #[test]
    fn repo_answers_none_for_linear() {
        assert_eq!(issue_repo(IssueTracker::Linear, "DRA-53"), None);
    }

    #[test]
    fn repo_answers_none_for_a_gitlab_ref_stored_as_github() {
        assert_eq!(issue_repo(IssueTracker::Github, "group/sub/project#12"), None);
        assert_eq!(issue_repo(IssueTracker::Gitlab, "group/sub/project#12"), None);
    }

    #[test]
    fn slug_names_a_github_repo_as_gh_does() {
        assert_eq!(slug_and_remote(&gh()), both("Acme/App", "github.com/acme/app"));
    }

    #[test]
    fn slug_names_a_gitlab_project_by_its_address() {
        let nested = gl("Acme/platform/app#5", "https://gitlab.com/Acme/platform/app/-/issues/5");
        let want = both("gitlab:gitlab.com/Acme/platform/app", "gitlab.com/acme/platform/app");
        assert_eq!(slug_and_remote(&nested), want);
        let own = gl("git.corp:8443/g/p#5", "https://Git.Corp:8443/g/p/-/work_items/5");
        assert_eq!(slug_and_remote(&own), both("gitlab:git.corp:8443/g/p", "git.corp/g/p"));
    }

    #[test]
    fn slug_names_none_for_linear_or_a_gitlab_ref_with_no_address() {
        let linear = issue(IssueTracker::Linear, "DRA-53", "https://linear.app/x/issue/DRA-53");
        assert_eq!(slug_and_remote(&linear), (None, None));
        assert_eq!(issue_slug(&gl("a/b/c#5", "")), None);
    }

    #[test]
    fn project_finds_a_gitlab_issues_checkout() {
        let list = [
            project("/code/web", Some("github.com/acme/app"), ""),
            project("/code/app", Some("gitlab.com/acme/app"), ""),
        ];
        let issue = gl("gitlab.com/Acme/App#5", "https://gitlab.com/Acme/App/-/issues/5");
        assert_eq!(project_for(&list, &issue).unwrap().path, "/code/app");
    }

    #[test]
    fn project_matches_the_remote_case_aside() {
        let list = [
            project("/code/web", Some("github.com/acme/web"), ""),
            project("/code/app", Some("github.com/acme/app"), ""),
        ];
        assert_eq!(project_for(&list, &gh()).unwrap().path, "/code/app");
    }

    #[test]
    fn project_prefers_this_machine_over_another() {
        let list = [
            project("dray://box/home/app", Some("github.com/acme/app"), "2"),
            project("/code/app", Some("github.com/acme/app"), "1"),
        ];
        assert_eq!(project_for(&list, &gh()).unwrap().path, "/code/app");
    }

    #[test]
    fn project_then_takes_the_one_last_picked() {
        let list = [
            project("/code/app", Some("github.com/acme/app"), "2026-01-01"),
            project("/code/app2", Some("github.com/acme/app"), "2026-06-01"),
        ];
        assert_eq!(project_for(&list, &gh()).unwrap().path, "/code/app2");
    }

    #[test]
    fn project_finds_nothing_for_an_unattached_repo_or_a_linear_issue() {
        let list = [
            project("/code/web", Some("github.com/acme/web"), ""),
            project("/code/none", None, ""),
        ];
        assert!(project_for(&list, &gh()).is_none());
        assert!(project_for(&list, &issue(IssueTracker::Linear, "DRA-1", "")).is_none());
    }

    const HEAD: &str = "#acme/app#12 Fix login\nhttps://github.com/acme/app/issues/12";

    fn login() -> IssueRef {
        IssueRef {
            title: "Fix login".into(),
            ..issue(
                IssueTracker::Github,
                "acme/app#12",
                "https://github.com/acme/app/issues/12",
            )
        }
    }

    #[test]
    fn prompt_puts_tag_link_and_body_in_order() {
        let said = issue_prompt(&login(), Some("  Steps\n1. log in  "), "");
        assert_eq!(said, format!("{HEAD}\n\nSteps\n1. log in"));
    }

    #[test]
    fn prompt_drops_an_empty_body() {
        assert_eq!(issue_prompt(&login(), Some("   "), ""), HEAD);
        assert_eq!(issue_prompt(&login(), None, ""), HEAD);
    }

    #[test]
    fn prompt_puts_the_readers_note_last() {
        let said = issue_prompt(&login(), Some("Body"), " Keep it small ");
        assert_eq!(said, format!("{HEAD}\n\nBody\n\nKeep it small"));
        assert_eq!(issue_prompt(&login(), None, "Note"), format!("{HEAD}\n\nNote"));
    }

    fn task(id: &str, created: &str, identifier: Option<&str>, url: &str) -> SessionIndexItem {
        let issues: Vec<_> = identifier
            .iter()
            .map(|i| json!({ "tracker": "github", "id": "", "identifier": i, "title": "", "url": url }))
            .collect();
        let mut item = session_json(id, id, "2026-01-01T00:00:00Z", json!({}));
        item["created"] = json!(created);
        item["issues"] = json!(issues);
        serde_json::from_value(item).unwrap()
    }

    fn ids(list: &[SessionIndexItem], identifier: &str, url: &str) -> Vec<String> {
        tasks_for(&Plugins::default(), list, &issue(IssueTracker::Gitlab, identifier, url))
            .iter()
            .map(|t| t.session_id.clone())
            .collect()
    }

    #[test]
    fn tasks_are_those_linked_to_the_issue_newest_first() {
        let list = [
            task("a", "1", Some("acme/app#12"), ""),
            task("b", "3", Some("acme/app#12"), ""),
            task("c", "2", Some("acme/app#13"), ""),
            task("e", "5", None, ""),
        ];
        assert_eq!(ids(&list, "acme/app#12", ""), ["b", "a"]);
    }

    #[test]
    fn tasks_find_one_linked_before_its_gitlab_host_was_lowercased() {
        let list = [
            task("a", "1", Some("Git.Corp:8443/g/p#5"), ""),
            task("b", "2", Some("git.corp:8443/g/p#6"), ""),
        ];
        assert_eq!(ids(&list, "git.corp:8443/g/p#5", ""), ["a"]);
    }

    #[test]
    fn tasks_find_a_nested_gitlab_issue_saved_without_its_host_by_its_address() {
        let url = "https://git.corp/a/b/c/-/work_items/5";
        let list = [
            task("a", "1", Some("a/b/c#5"), url),
            task("b", "2", Some("a/b/c#5"), "https://other.host/a/b/c/-/work_items/5"),
            task("c", "3", Some("a/b/c#5"), ""),
        ];
        assert_eq!(ids(&list, "git.corp/a/b/c#5", url), ["a"]);
    }
}
