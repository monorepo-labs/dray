//! GitHub issues, over the `gh` CLI.
//!
//! The mirror image of [`linear`](super::linear) and the difference is the
//! credential. Linear ships no CLI, so the key is ours to hold and the wire is
//! ours to parse; GitHub ships one the reader has almost certainly already
//! signed in to, and the PR panel next door has been shelling out to it since
//! before this file existed. So there is no key, no connect form and nothing in
//! `credentials.json`: **connected means `gh` resolves and `gh api user`
//! answers**, and the cure for a disconnected one is `gh auth login` in the
//! reader's own terminal.
//!
//! Everything it answers is turned into the vocabulary next door before it
//! leaves; nothing above this file knows a `gh` invocation exists.
//!
//! **An identifier here is `owner/repo#123`**, GitHub's own cross-repo
//! spelling, and never a bare `#123`. A number alone is only meaningful
//! relative to a repository, and a prompt is full of them — so the slug is what
//! makes a tag an address, and it is what [`IssueTracker::of`] reads to tell
//! this tracker from Linear.

use std::sync::RwLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{
    Issue, IssueComment, IssueDetail, IssueFilters, IssueGroup, IssueLabel, IssuePage, IssuePerson,
    IssuePriority, IssueQuery, IssueScope, IssueState, IssueStateKind, IssueTracker,
    IssueUnavailable, NewIssue, TrackerAccount, optional, pr_numbers, text,
};
use crate::{git, github, projects, store::get_home_app_dir};

/// The fields a list row is read from. One string, since it is what `gh` takes
/// and what the two callers below must not disagree about.
const LIST_FIELDS: &str =
    "number,title,url,state,assignees,author,labels,closedByPullRequestsReferences,createdAt,updatedAt,id,issueType";

/// The list's fields plus what only an opened issue needs.
const VIEW_FIELDS: &str =
    "number,title,body,url,state,assignees,author,labels,closedByPullRequestsReferences,createdAt,updatedAt,id,issueType,comments";

/// Whose `gh` this is, cached for the process.
///
/// `Some(None)` is "asked, and nobody is signed in" — the same shape
/// [`binpath::gh`](crate::binpath::gh) caches an absence in, and for the same
/// reason: the *failing* answer is the expensive one, and it is the one a
/// settings read makes on every open. An `RwLock` rather than a `OnceLock`
/// because this caches an absence the reader is being asked to fix, and
/// [`forget_account`] is what a sign-in throws it away with.
static ACCOUNT: RwLock<Option<Option<TrackerAccount>>> = RwLock::new(None);

/// Forgets who `gh` answered as. Called by `recheck_gh`, which is the button a
/// reader presses after installing the CLI or signing in.
pub fn forget_account() {
    if let Ok(mut held) = ACCOUNT.write() {
        *held = None;
    }
    if let Ok(mut held) = REFUSED_FIELDS.write() {
        held.clear();
    }
    if let Ok(mut held) = ACCOUNT_REPOS.write() {
        *held = None;
    }
}

/// Where `gh` is run from for a question about no repository in particular.
///
/// `gh api user` does not read the working directory, but [`github::gh`]
/// refuses to spawn into one that is gone — the trap a removed worktree leaves
/// — so this needs a directory that always exists. `~/.dray` is made at launch.
async fn neutral_dir() -> Result<String, IssueUnavailable> {
    get_home_app_dir()
        .await
        .map(|dir| dir.to_string_lossy().into_owned())
        .map_err(IssueUnavailable::other)
}

/// Runs `gh`, with the two failures worth telling apart already read.
///
/// A missing CLI and a logged-out one are both `NotConnected`: the empty state
/// says what to do about either, and neither is an error the reader caused.
/// Everything else keeps `gh`'s own sentence, which is what they would see in
/// their own terminal.
async fn run(cwd: &str, args: &[&str]) -> Result<String, IssueUnavailable> {
    github::gh(cwd, args).await.map_err(unavailable)
}

fn unavailable(message: String) -> IssueUnavailable {
    let lower = message.to_lowercase();
    if message.starts_with(github::NO_CLI) || lower.contains("gh auth login") || lower.contains("authentication token") {
        IssueUnavailable::NotConnected
    } else {
        IssueUnavailable::Other(message)
    }
}

/// Posts `body` to `route`, once.
async fn post(route: &str, body: &Value) -> Result<Value, IssueUnavailable> {
    let dir = neutral_dir().await?;
    let args = ["api", "-X", "POST", route, "--input", "-"];
    parse(&github::gh_with(&dir, &args, &body.to_string()).await.map_err(unavailable)?)
}

/// The `--json` field that lists an issue's linked pull requests. An older
/// `gh` (2.46, Ubuntu's package) does not know it, but GraphQL does, which is
/// where [`backfill_pull_requests`] reads it then.
const PRS_FIELD: &str = "closedByPullRequestsReferences";

/// The `--json` fields this `gh` refused, learned off its first refusal so
/// every later read asks for what it knows and spends one spawn, not two.
/// Cleared by [`forget_account`], which is the recheck a `gh` upgrade gets.
static REFUSED_FIELDS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// `fields` with every name in `refused` left out.
fn fields_without(fields: &str, refused: &[String]) -> String {
    fields
        .split(',')
        .filter(|field| !refused.iter().any(|r| r == field))
        .collect::<Vec<_>>()
        .join(",")
}

/// Which of `asked` an older `gh` cannot answer, read off its refusal.
///
/// `gh` names the first unknown field and then lists every field it does know
/// under `Available fields:`, so the list is what is read: one retry then
/// covers every field it lacks, where the name alone covers one. The name is
/// the fallback where no list follows. `None` for any other failure.
fn refused_fields(message: &str, asked: &str) -> Option<Vec<String>> {
    let named = message
        .split("Unknown JSON field: \"")
        .nth(1)?
        .split('"')
        .next()?
        .to_string();

    let available: Vec<&str> = message
        .split_once("Available fields:")
        .map(|(_, list)| list.split_whitespace().collect())
        .unwrap_or_default();

    let mut refused: Vec<String> = asked
        .split(',')
        .filter(|field| !available.is_empty() && !available.contains(field))
        .map(str::to_string)
        .collect();
    if !refused.contains(&named) {
        refused.push(named);
    }
    Some(refused)
}

/// [`run`] with `--json <fields>`, asking an older `gh` only for what it knows.
///
/// An older `gh` refuses the whole read over one unknown field (2.46 knows
/// neither `issueType` nor [`PRS_FIELD`]), and losing a field costs a chip
/// where refusing costs the list or the issue card. Answers the output and the
/// fields that were left out, so a caller can fetch one some other way.
async fn run_json(
    cwd: &str,
    args: &[&str],
    fields: &str,
) -> Result<(String, Vec<String>), IssueUnavailable> {
    let mut refused = REFUSED_FIELDS.read().map(|held| held.clone()).unwrap_or_default();

    // Each refusal leaves out at least the field it names, so this ends. The
    // list makes it one retry in practice.
    for _ in 0..=fields.split(',').count() {
        let asked = fields_without(fields, &refused);
        let mut argv = args.to_vec();
        argv.extend(["--json", &asked]);

        match run(cwd, &argv).await {
            Err(IssueUnavailable::Other(message)) => {
                let Some(more) = refused_fields(&message, &asked) else {
                    return Err(IssueUnavailable::Other(message));
                };
                if let Ok(mut held) = REFUSED_FIELDS.write() {
                    for field in &more {
                        if !held.contains(field) {
                            held.push(field.clone());
                        }
                    }
                }
                refused.extend(more);
            }
            Ok(out) => {
                let left_out = fields.split(',').filter(|f| refused.iter().any(|r| r == f));
                return Ok((out, left_out.map(str::to_string).collect()));
            }
            Err(other) => return Err(other),
        }
    }

    Err(IssueUnavailable::Other(format!("this gh refuses the --json fields {}", refused.join(", "))))
}

/// Fills in [`PRS_FIELD`] on `rows` through GraphQL, for a `gh` too old to
/// answer it in `--json`. One query for every row, by alias.
///
/// Best effort: a failure costs the linked-PR chips, never the read.
async fn backfill_pull_requests(dir: &str, repo: &str, rows: &mut [Value]) {
    let numbers: Vec<u64> = rows.iter().filter_map(|row| row.get("number")?.as_u64()).collect();
    let (Some((owner, name)), false) = (repo.split_once('/'), numbers.is_empty()) else {
        return;
    };

    let query = format!("query={}", linked_prs_query(&numbers));
    let (owner, name) = (format!("owner={owner}"), format!("name={name}"));
    let out = run(dir, &["api", "graphql", "-f", &query, "-f", &owner, "-f", &name]).await;

    match out.and_then(|out| parse(&out)) {
        // GraphQL fails at exit 0, and one bad alias still answers the rest.
        Ok(body) => {
            if let Some(errors) = body.get("errors") {
                eprintln!("[github linked prs {repo}] {errors}");
            }
            merge_linked_prs(rows, &body);
        }
        Err(e) => eprintln!("[github linked prs {repo}] {e:?}"),
    }
}

/// One GraphQL query asking each issue's closing pull requests, aliased `i<number>`.
fn linked_prs_query(numbers: &[u64]) -> String {
    let issues: String = numbers
        .iter()
        .map(|n| format!(" i{n}: issue(number: {n}) {{ {PRS_FIELD}(first: 10) {{ nodes {{ number }} }} }}"))
        .collect();
    format!("query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{{issues} }} }}")
}

/// Writes the GraphQL answer onto each row in `--json`'s own shape, so
/// [`map_issue`] reads it the same whichever way it came.
fn merge_linked_prs(rows: &mut [Value], body: &Value) {
    for row in rows {
        let Some(number) = row.get("number").and_then(Value::as_u64) else { continue };
        let Some(nodes) = body.pointer(&format!("/data/repository/i{number}/{PRS_FIELD}/nodes")) else {
            continue;
        };
        if let Some(row) = row.as_object_mut() {
            row.insert(PRS_FIELD.to_string(), nodes.clone());
        }
    }
}

fn parse(out: &str) -> Result<Value, IssueUnavailable> {
    serde_json::from_str(out).map_err(IssueUnavailable::other)
}

/// Who `gh` is signed in as.
///
/// Also what "connected" means, and there is no cheaper call: the token is
/// `gh`'s, so the only question left is whether it still works.
pub async fn account() -> Result<TrackerAccount, IssueUnavailable> {
    if let Ok(held) = ACCOUNT.read() {
        if let Some(cached) = held.as_ref() {
            return cached.clone().ok_or(IssueUnavailable::NotConnected);
        }
    }

    let answer = read_account().await;

    // A transient failure is not cached: `gh` answering badly once says nothing
    // about the machine, where "nobody is signed in" is a state the reader has
    // to go and change and is worth not asking about on every settings open.
    match &answer {
        Ok(account) => store_account(Some(account.clone())),
        Err(IssueUnavailable::NotConnected) => store_account(None),
        Err(_) => {}
    }

    answer
}

fn store_account(account: Option<TrackerAccount>) {
    if let Ok(mut held) = ACCOUNT.write() {
        *held = Some(account);
    }
}

/// Holds "nobody is signed in", as a read before a sign-in leaves it.
#[cfg(test)]
pub(crate) fn hold_no_account() {
    store_account(None);
}

/// Whether an answer, "nobody" included, is held.
#[cfg(test)]
pub(crate) fn account_held() -> bool {
    ACCOUNT.read().map(|held| held.is_some()).unwrap_or(false)
}

async fn read_account() -> Result<TrackerAccount, IssueUnavailable> {
    let dir = neutral_dir().await?;
    let out = run(&dir, &["api", "user", "--jq", "{login,name}"]).await?;
    let user = parse(&out)?;

    let login = optional(&user, "login").ok_or(IssueUnavailable::NotConnected)?;

    Ok(TrackerAccount {
        tracker: IssueTracker::Github,
        user_id: login.clone(),
        // An account with no display name set is ordinary, and the login is
        // what that reader is called everywhere else on GitHub anyway.
        user_name: optional(&user, "name").unwrap_or_else(|| login.clone()),
        // No workspace to name: a `gh` token reaches every org the account is
        // in. The host is the honest answer, and it is what the settings row
        // draws where Linear draws an organisation.
        org_name: "github.com".to_string(),
    })
}

/// What the repository picker offers: every repository the account can see,
/// the attached projects' first, in project order, then the rest newest push
/// first (#2048). A machine with no project attached still has a picker.
///
/// The account's list is best effort: a failure leaves the attached ones.
async fn picker_repos() -> Vec<String> {
    let mut repos = repos_of_projects().await;
    for repo in account_repos().await {
        if !repos.iter().any(|held| held.eq_ignore_ascii_case(&repo)) {
            repos.push(repo);
        }
    }
    repos
}

/// Every repository the reader has attached a project for, in project order.
async fn repos_of_projects() -> Vec<String> {
    let Ok(projects) = projects::read_projects().await else {
        return Vec::new();
    };

    let mut repos: Vec<String> = Vec::new();
    for project in projects {
        if let Some(repo) = git::github_slug(&project.path).await {
            if !repos.contains(&repo) {
                repos.push(repo);
            }
        }
    }

    repos
}

/// The account's repositories, held this long: the list is a paginated read
/// of a couple of seconds, and the picker's read moves with every repo pick.
const ACCOUNT_REPOS_LIVE: Duration = Duration::from_secs(10 * 60);

/// When [`account_repos`] last answered, and what. Dropped by
/// [`forget_account`], a sign-in being another account's list.
static ACCOUNT_REPOS: RwLock<Option<(Instant, Vec<String>)>> = RwLock::new(None);

async fn account_repos() -> Vec<String> {
    if let Ok(held) = ACCOUNT_REPOS.read() {
        if let Some((_, repos)) = held.as_ref().filter(|(at, _)| at.elapsed() < ACCOUNT_REPOS_LIVE) {
            return repos.clone();
        }
    }

    match projects::github_repos().await {
        Ok(found) => {
            let repos: Vec<String> = found.into_iter().map(|repo| repo.slug).collect();
            if let Ok(mut held) = ACCOUNT_REPOS.write() {
                *held = Some((Instant::now(), repos.clone()));
            }
            repos
        }
        Err(e) => {
            eprintln!("[github repos] {e:?}");
            Vec::new()
        }
    }
}

/// Issues in one repository, newest **filed** first.
///
/// `gh issue list` has no sort flag, so the order is asked for as a search
/// qualifier — which quietly moves the read onto the search API, still
/// honouring `--assignee`, `--label` and `--state` and still carrying every
/// field above (measured, not assumed). Its own default is `updatedAt`, which
/// is a fact about the conversation rather than about the work and is the wrong
/// ranking beside a column drawing the filed date.
///
/// Nothing is re-sorted afterwards, where Linear's answers are grouped by
/// priority: GitHub issues carry no priority at all.
pub async fn list_issues(
    repo: &str,
    query: &IssueQuery,
    limit: usize,
) -> Result<Vec<Issue>, IssueUnavailable> {
    let dir = neutral_dir().await?;
    let limit = limit.clamp(1, 250).to_string();

    // A reader who wrote their own `sort:` keeps it. Two of them in one query is
    // GitHub's to resolve however it likes, and losing the order somebody asked
    // for outright is worse than the default order they can see.
    let text = query.text.as_deref().map(str::trim).unwrap_or_default();

    let mut search = if names_own_sort(text) {
        text.to_string()
    } else {
        format!("{text} sort:created-desc").trim().to_string()
    };

    // `gh issue list` has no type flag, so it rides the search like the order
    // does. Quoted for names holding a space; `type:` here is the issue type,
    // not issue-vs-PR, since the list already reads issues alone (measured).
    let kind = query.issue_type.as_deref().unwrap_or_default().replace('"', "");
    if !kind.is_empty() {
        search.push_str(&format!(" type:\"{kind}\""));
    }
    // `gh issue list` has no flag for it either.
    if query.scope == IssueScope::Involved {
        search.push_str(" involves:@me");
    }

    let mut args = vec![
        "issue",
        "list",
        "-R",
        repo,
        "--limit",
        &limit,
        "--state",
        // One side or the other, never both — the same split Linear's filter
        // makes, so the page's settled groups cost a read only when opened.
        if query.settled { "closed" } else { "open" },
    ];

    match query.scope {
        IssueScope::Assigned => args.extend(["--assignee", "@me"]),
        IssueScope::Created => args.extend(["--author", "@me"]),
        IssueScope::All | IssueScope::Involved => {}
    }

    if let Some(label) = query.label.as_deref().filter(|label| !label.is_empty()) {
        args.extend(["--label", label]);
    }

    args.extend(["--search", &search]);

    let (out, left_out) = run_json(&dir, &args, LIST_FIELDS).await?;
    let mut rows = parse(&out)?;
    if left_out.iter().any(|f| f == PRS_FIELD) {
        if let Some(rows) = rows.as_array_mut() {
            backfill_pull_requests(&dir, repo, rows).await;
        }
    }

    Ok(rows
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|node| map_issue(node, repo))
        .collect())
}

/// A page of issues, in one repository or across all of them: one GitHub search, the shape
/// `--json` would answer each row in. Measured at 3 points with
/// `rateLimit{cost}` for a hundred rows, one per nested connection.
const QUERY_SEARCH: &str = "query($q: String!, $n: Int!, $after: String) { search(query: $q, type: ISSUE, first: $n, after: $after) { pageInfo { hasNextPage endCursor } nodes { ... on Issue { id number title url state createdAt updatedAt repository { nameWithOwner } author { __typename login ... on User { name } } issueType { name color } assignees(first: 10) { nodes { __typename login name } } labels(first: 20) { nodes { name color } } closedByPullRequestsReferences(first: 10) { nodes { number } } } } } }";

/// A page of issues from `after`, newest filed first: in the query's repository,
/// or across every one the reader can see (#2048).
///
/// GraphQL's search, since `gh issue list` needs a repository and hands out no
/// cursor to go on from. Searching all of GitHub has no "every issue", so `All`
/// reads as [`IssueScope::Involved`] there. GitHub answers a search's first
/// thousand and no further.
pub async fn search_issues(query: &IssueQuery, after: Option<&str>, limit: usize) -> Result<IssuePage, IssueUnavailable> {
    let dir = neutral_dir().await?;
    let q = format!("q={}", search_text(query));
    let n = format!("n={}", limit.clamp(1, 100));
    let query = format!("query={QUERY_SEARCH}");

    let after = after.map(|after| format!("after={after}"));
    let mut args = vec!["api", "graphql", "-f", &query, "-f", &q, "-F", &n];
    if let Some(after) = &after {
        args.extend(["-f", after]);
    }

    let body = parse(&run(&dir, &args).await?)?;
    // GraphQL fails at exit 0. A partial answer still lists what it has.
    if let Some(errors) = body.get("errors") {
        if body.pointer("/data/search").is_none_or(Value::is_null) {
            return Err(IssueUnavailable::Other(format!("GitHub search failed: {errors}")));
        }
        eprintln!("[github issue search] {errors}");
    }

    Ok(searched_page(&body))
}

fn searched_page(body: &Value) -> IssuePage {
    let info = body.pointer("/data/search/pageInfo").unwrap_or(&Value::Null);
    let more = info.get("hasNextPage").and_then(Value::as_bool) == Some(true);
    IssuePage { issues: searched_rows(body), next: more.then(|| optional(info, "endCursor")).flatten(), missing: Vec::new() }
}

/// The search string [`search_issues`] sends.
fn search_text(query: &IssueQuery) -> String {
    let mut words = vec!["is:issue".to_string(), if query.settled { "is:closed" } else { "is:open" }.to_string()];
    let repo = query.team_id.as_deref().filter(|repo| !repo.is_empty());
    if let Some(repo) = repo {
        words.push(format!("repo:{repo}"));
    }
    match query.scope {
        IssueScope::Assigned => words.push("assignee:@me".into()),
        IssueScope::Created => words.push("author:@me".into()),
        IssueScope::All if repo.is_some() => {}
        IssueScope::All | IssueScope::Involved => words.push("involves:@me".into()),
    }
    for (qualifier, value) in [("label", &query.label), ("type", &query.issue_type)] {
        let value = value.as_deref().unwrap_or_default().replace('"', "");
        if !value.is_empty() {
            words.push(format!("{qualifier}:\"{value}\""));
        }
    }
    let text = query.text.as_deref().map(str::trim).unwrap_or_default();
    if !text.is_empty() {
        words.push(text.to_string());
    }
    if !names_own_sort(text) {
        words.push("sort:created-desc".to_string());
    }
    words.join(" ")
}

/// Search nodes as rows. GraphQL wraps each list in `nodes` where `gh --json`
/// answers a bare array, so they are unwrapped first and [`map_issue`] reads
/// both the same; a bot author is marked the way `gh` marks one.
fn searched_rows(body: &Value) -> Vec<Issue> {
    array_at(body, "/data/search/nodes")
        .iter()
        .filter_map(|node| {
            let repo = node.pointer("/repository/nameWithOwner")?.as_str()?.to_string();
            let mut node = node.clone();
            let row = node.as_object_mut()?;
            for field in ["assignees", "labels", PRS_FIELD] {
                if let Some(nodes) = row.get(field).and_then(|list| list.get("nodes")).cloned() {
                    row.insert(field.to_string(), nodes);
                }
            }
            if let Some(people) = row.get_mut("assignees").and_then(Value::as_array_mut) {
                people.iter_mut().for_each(mark_bot);
            }
            if let Some(author) = row.get_mut("author") {
                mark_bot(author);
            }
            map_issue(&node, &repo)
        })
        .collect()
}

/// GraphQL names a bot by its type and drops the `[bot]` suffix, so neither of
/// [`is_bot`]'s readings would catch one.
fn mark_bot(person: &mut Value) {
    if person.get("__typename").and_then(Value::as_str) == Some("Bot") {
        if let Some(person) = person.as_object_mut() {
            person.insert("is_bot".into(), Value::Bool(true));
        }
    }
}

fn array_at<'a>(body: &'a Value, pointer: &str) -> &'a [Value] {
    body.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// One issue, opened — body and comments included.
///
/// Looked up by `owner/repo#123` and never by the node id, which is on
/// [`IssueRef`](super::IssueRef) and deliberately unread. GitHub redirects a
/// transferred issue on its own side, so the identifier keeps working where
/// Linear's renumbers — which is the whole reason the id is tried first there.
///
/// ponytail: the ceiling is an issue transferred to a repository the reader
/// cannot see, which reads as gone rather than as moved. `gh api graphql` with
/// `node(id:)` is the upgrade, and it costs a second query shape.
pub async fn get_issue(identifier: &str) -> Result<IssueDetail, IssueUnavailable> {
    let (repo, number) = split_identifier(identifier)
        .ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not an issue identifier")))?;

    let dir = neutral_dir().await?;
    let number = number.to_string();

    let (out, left_out) = run_json(&dir, &["issue", "view", &number, "-R", &repo], VIEW_FIELDS).await?;
    let mut node = parse(&out)?;
    if left_out.iter().any(|f| f == PRS_FIELD) {
        backfill_pull_requests(&dir, &repo, std::slice::from_mut(&mut node)).await;
    }

    let issue = map_issue(&node, &repo)
        .ok_or_else(|| IssueUnavailable::Other(format!("Could not read {identifier}")))?;

    Ok(IssueDetail {
        issue,
        description: node
            .get("body")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|body| !body.is_empty())
            .map(str::to_string),
        comments: map_comments(&node),
        states: states(),
    })
}

/// Moves an issue's status.
///
/// The only write, and there are two places to move to — see [`states`] for why
/// a closed issue's *reason* is not a third. `gh` spells each as its own
/// subcommand.
///
/// **The current state is read first, always.** Every row in the status menu is
/// pickable, the one the issue is already on included — deliberately, since a
/// greyed row mid-list reads as a state that cannot be reached — so picking
/// Open on an open issue has to be a no-op here rather than a `gh issue reopen`
/// whose refusal the panel would draw as a failed update. **`gh` reports that
/// refusal at exit 0** (measured, v2.86.0: "! Issue owner/repo#12 … is already
/// closed"), so a no-op cannot be told from a write by its result either.
///
/// Read before written rather than acting blind, since reopening notifies
/// everybody watching the issue and the ordinary case needs no such thing.
/// `--reason completed` is named rather than left to the default, so the field
/// is always written and never carries whatever a previous close left there.
pub async fn update_issue(identifier: &str, state_id: &str) -> Result<(), IssueUnavailable> {
    let (repo, number) = split_identifier(identifier)
        .ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not an issue identifier")))?;

    if !matches!(state_id, OPEN_ID | COMPLETED_ID) {
        return Err(IssueUnavailable::Other(format!("No status {state_id}")));
    }

    let dir = neutral_dir().await?;
    let number = number.to_string();

    let now = run(
        &dir,
        &["issue", "view", &number, "-R", &repo, "--json", "state"],
    )
    .await
    .and_then(|out| parse(&out))?;

    // Already there, whichever state that is. Nothing is spawned and nothing is
    // reported: the reader picked the row their issue is already on.
    if map_state(&now).id == state_id {
        return Ok(());
    }

    if state_id == OPEN_ID {
        return run(&dir, &["issue", "reopen", &number, "-R", &repo]).await.map(|_| ());
    }

    run(&dir, &["issue", "close", &number, "-R", &repo, "--reason", "completed"])
        .await
        .map(|_| ())
}

/// Whether `repo` is `owner/name` and nothing else, so it can go in a route.
fn is_repo(repo: &str) -> bool {
    let part = |p: &str| !p.trim_matches('.').is_empty() && p.chars().all(super::is_slug_char);
    repo.split_once('/').is_some_and(|(owner, name)| part(owner) && part(name))
}

/// Files an issue and answers with it. Sent once, never again on a failure:
/// a second try could file a second one.
pub async fn create_issue(new: &NewIssue) -> Result<Issue, IssueUnavailable> {
    let repo = new.team().or(new.project()).ok_or_else(|| IssueUnavailable::Other("Name the repository, as owner/repo.".into()))?;
    if !is_repo(repo) {
        return Err(IssueUnavailable::Other(format!("{repo:?} isn't a repository. Write owner/repo.")));
    }
    if new.level()?.is_some() {
        return Err(IssueUnavailable::Other("GitHub issues have no priority".into()));
    }

    // GitHub makes a label it has never heard of, so a typo would add one.
    let dir = neutral_dir().await?;
    let known = futures_util::future::join_all(new.labels.iter().map(|label| {
        let route = format!("repos/{repo}/labels/{}", crate::gitlab::encode(label));
        let dir = &dir;
        async move { run(dir, &["api", &route]).await.map_err(|e| no_label(repo, label, e)) }
    }))
    .await;
    known.into_iter().collect::<Result<Vec<_>, _>>()?;

    let mut body = serde_json::json!({ "title": new.title.trim() });
    for (field, value) in [("body", new.body()), ("type", new.kind())] {
        if let Some(value) = value {
            body[field] = value.into();
        }
    }
    if !new.labels.is_empty() {
        body["labels"] = serde_json::json!(new.labels);
    }
    let made = post(&format!("repos/{repo}/issues"), &body).await?;
    map_made(&made, repo).ok_or_else(|| super::made_unread("GitHub"))
}

fn no_label(repo: &str, label: &str, e: IssueUnavailable) -> IssueUnavailable {
    match e {
        IssueUnavailable::Other(said) if said.contains("HTTP 404") => IssueUnavailable::Other(format!("{repo} has no label {label:?}.")),
        other => other,
    }
}

/// REST's answer to a new issue in the names [`map_issue`] reads.
fn map_made(node: &Value, repo: &str) -> Option<Issue> {
    let mut node = node.clone();
    let row = node.as_object_mut()?;
    for (ours, theirs) in [("url", "html_url"), ("id", "node_id"), ("createdAt", "created_at"), ("updatedAt", "updated_at"), ("author", "user")] {
        if let Some(value) = row.get(theirs).cloned() {
            row.insert(ours.into(), value);
        }
    }
    if let Some(mut kind) = row.get("type").filter(|t| t.is_object()).cloned() {
        // REST writes a type's colour small, GraphQL in capitals.
        if let Some(color) = optional(&kind, "color") {
            kind["color"] = color.to_uppercase().into();
        }
        row.insert("issueType".into(), kind);
    }
    map_issue(&node, repo)
}

/// Comments on an issue.
pub async fn comment_issue(identifier: &str, body: &str) -> Result<(), IssueUnavailable> {
    let (repo, number) = split_identifier(identifier)
        .filter(|(repo, _)| is_repo(repo))
        .ok_or_else(|| IssueUnavailable::Other(format!("{identifier} is not an issue identifier")))?;
    post(&format!("repos/{repo}/issues/{number}/comments"), &serde_json::json!({ "body": body })).await.map(drop)
}

/// One issue as a list row reads it, with its description.
///
/// No linked-PR back-fill on an older `gh`: the issue card, the one caller,
/// draws none, and it reads up to twenty of these at once.
pub async fn get_row(repo: &str, number: u64) -> Result<(Issue, Option<String>), IssueUnavailable> {
    let dir = neutral_dir().await?;
    let fields = format!("{LIST_FIELDS},body");
    let (out, _) = run_json(&dir, &["issue", "view", &number.to_string(), "-R", repo], &fields).await?;
    let node = parse(&out)?;
    let issue = map_issue(&node, repo).ok_or_else(|| IssueUnavailable::Other(format!("Could not read {repo}#{number}")))?;
    Ok((issue, optional(&node, "body")))
}

/// The filter row's options: the repositories, the statuses each offers, and
/// the labels of the one being read.
///
/// `teams` carries the repositories because a repository is what an issue here
/// belongs to, and [`Issue::team`](super::Issue::team) is the field the page's
/// `statesFor` lookup joins a row to its workflow on. Projects are empty:
/// GitHub Projects are a workspace-wide board rather than a field on an issue,
/// and reading them is a different query against a different object.
pub async fn list_filters(repo: Option<&str>) -> Result<IssueFilters, IssueUnavailable> {
    let repo = repo.filter(|repo| !repo.is_empty());
    let (repos, labels, issue_types) = tokio::join!(
        picker_repos(),
        async {
            match repo {
                Some(repo) => labels_of(repo).await,
                None => Vec::new(),
            }
        },
        async {
            match repo {
                Some(repo) => types_of(repo).await,
                None => Vec::new(),
            }
        },
    );

    Ok(IssueFilters {
        team_states: repos.iter().map(|repo| (repo.clone(), states())).collect(),
        teams: repos
            .into_iter()
            .map(|repo| IssueGroup {
                id: repo.clone(),
                name: repo,
            })
            .collect(),
        projects: Vec::new(),
        labels,
        issue_types,
    })
}

/// The issue types a repository offers, enabled ones only, in GitHub's order.
///
/// Asked of the repository rather than its org, since that answers `null` for a
/// personal repository instead of failing, and needs no owner lookup. Best
/// effort for the labels' reason: a failure costs the menu, not the page.
async fn types_of(repo: &str) -> Vec<IssueLabel> {
    let (Some((owner, name)), Ok(dir)) = (repo.split_once('/'), neutral_dir().await) else {
        return Vec::new();
    };

    let out = run(
        &dir,
        &[
            "api",
            "graphql",
            "-f",
            "query=query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { issueTypes(first: 25) { nodes { name color isEnabled } } } }",
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
        ],
    )
    .await;

    let body = match out.and_then(|out| parse(&out)) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("[github issue types {repo}] {e:?}");
            return Vec::new();
        }
    };

    // GraphQL fails at exit 0 with an `errors` array, which would otherwise read
    // as a repository with no types.
    if let Some(errors) = body.get("errors") {
        eprintln!("[github issue types {repo}] {errors}");
        return Vec::new();
    }

    map_issue_types(&body)
}

fn map_issue_types(body: &Value) -> Vec<IssueLabel> {
    body.pointer("/data/repository/issueTypes/nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|node| node.get("isEnabled").and_then(Value::as_bool) != Some(false))
        .filter_map(map_issue_type)
        .collect()
}

/// A type as a name and a colour. GitHub names its colours from a fixed set
/// (`RED`, `BLUE`…) rather than hex, so they are mapped onto Primer's own.
fn map_issue_type(node: &Value) -> Option<IssueLabel> {
    let name = optional(node, "name")?;
    let color = match optional(node, "color").as_deref() {
        Some("BLUE") => "#0969da",
        Some("GREEN") => "#1a7f37",
        Some("YELLOW") => "#9a6700",
        Some("ORANGE") => "#bc4c00",
        Some("RED") => "#d1242f",
        Some("PINK") => "#bf3989",
        Some("PURPLE") => "#8250df",
        _ => "#59636e",
    };

    Some(IssueLabel {
        name,
        color: color.to_string(),
    })
}

/// A repository's own labels, in GitHub's own order.
///
/// Best effort: a repository this account cannot list labels for still lists
/// issues, so a failure here costs one section of a menu rather than the page.
/// The cap is GitHub's own maximum for one page — a repository with more labels
/// than that has a filter menu nobody could scan anyway.
async fn labels_of(repo: &str) -> Vec<IssueLabel> {
    let Ok(dir) = neutral_dir().await else {
        return Vec::new();
    };

    let out = run(
        &dir,
        &["label", "list", "-R", repo, "--json", "name,color", "--limit", "100"],
    )
    .await;

    let rows = match out.and_then(|out| parse(&out)) {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("[github labels {repo}] {e:?}");
            return Vec::new();
        }
    };

    rows.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|label| {
            let name = optional(label, "name")?;
            Some(IssueLabel {
                name,
                color: map_label_color(label),
            })
        })
        .collect()
}

// ── the two states ───────────────────────────────────────────────────────────

/// What a status menu writes. Stable strings rather than GitHub ids, since
/// these are the *arguments* to `gh` subcommands rather than anything the API
/// addresses.
const OPEN_ID: &str = "open";
const COMPLETED_ID: &str = "completed";

/// Colours are GitHub's own, read off the glyphs it draws beside an issue: open
/// green, closed purple. Named here rather than taken from the wire because
/// GitHub sends none — a state is two enum words, where Linear's is a row
/// somebody coloured.
fn state(kind: IssueStateKind, id: &str, name: &str, color: &str) -> IssueState {
    IssueState {
        id: id.to_string(),
        name: name.to_string(),
        kind,
        color: color.to_string(),
    }
}

/// Every status a GitHub issue can be in here, in the order work moves through.
/// Fixed, unlike a Linear team's workflow, so this is a constant rather than a
/// read — which is what lets a status menu open on a row the list never asked a
/// second question about.
///
/// **Open and Closed, and `NOT_PLANNED` is deliberately not a third.** GitHub
/// files it as a *reason* under the one closed state rather than as a state of
/// its own, and drawing it as one bought a permanent third heading on the page
/// — almost always empty — plus a menu row for a distinction nothing else here
/// reads. A not-planned issue is closed, and that is what the page says.
fn states() -> Vec<IssueState> {
    vec![
        state(IssueStateKind::Unstarted, OPEN_ID, "Open", "#1a7f37"),
        state(IssueStateKind::Completed, COMPLETED_ID, "Closed", "#8250df"),
    ]
}

/// The state a row is in, from the one field that says it — see [`states`]
/// for why every closed issue reads as Closed whatever its reason.
fn map_state(node: &Value) -> IssueState {
    let closed = node
        .get("state")
        .and_then(Value::as_str)
        .is_some_and(|state| state.eq_ignore_ascii_case("CLOSED"));

    // `states()` is `[Open, Closed]`.
    states().remove(usize::from(closed))
}

// ── wire → vocabulary ────────────────────────────────────────────────────────

/// `owner/repo#123` → `("owner/repo", 123)`. `None` for anything that is not
/// one, which is what keeps a half-typed query out of a lookup.
pub fn split_identifier(text: &str) -> Option<(String, u64)> {
    let (repo, number) = text.trim().rsplit_once('#')?;
    let (owner, name) = repo.split_once('/')?;

    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }

    Some((repo.to_string(), number.parse().ok()?))
}

fn array<'a>(parent: &'a Value, field: &str) -> &'a [Value] {
    parent
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// `None` only for a row with no number — one that cannot be addressed is one
/// no tag could ever reach, so it is dropped rather than drawn. Everything else
/// degrades to a default, which costs a field on screen and not the read.
fn map_issue(node: &Value, repo: &str) -> Option<Issue> {
    let number = node.get("number").and_then(Value::as_u64)?;

    Some(Issue {
        tracker: IssueTracker::Github,
        id: text(node, "id"),
        identifier: format!("{repo}#{number}"),
        title: text(node, "title"),
        url: text(node, "url"),
        state: map_state(node),
        // GitHub has no priority field. `None` is the level, not a failure to
        // read one — and the menu that would change it is not drawn here.
        priority: IssuePriority::None,
        // First only: GitHub allows several and the row draws one face, which
        // is the same reading the PR panel takes of a review.
        assignee: array(node, "assignees").first().and_then(map_person),
        author: node.get("author").and_then(map_person),
        labels: map_labels(node),
        // The repository, which is what the identifier is built from and what
        // the page joins a row to its status menu on.
        team: Some(repo.to_string()),
        project: None,
        updated_at: text(node, "updatedAt"),
        created_at: text(node, "createdAt"),
        pull_requests: pull_requests(node),
        issue_type: node.get("issueType").and_then(map_issue_type),
    })
}

fn map_labels(node: &Value) -> Vec<IssueLabel> {
    array(node, "labels")
        .iter()
        .map(|label| IssueLabel { name: text(label, "name"), color: map_label_color(label) })
        .collect()
}

/// Linked pull requests, by number.
///
/// `closedByPullRequestsReferences` is GitHub's own answer to what the issue
/// sidebar calls Development — the PRs that would close this issue — which is
/// narrower than every PR that happens to mention it, and is the set worth a
/// chip.
fn pull_requests(node: &Value) -> Vec<u32> {
    pr_numbers(
        array(node, "closedByPullRequestsReferences")
            .iter()
            .filter_map(|pr| pr.get("number").and_then(Value::as_u64))
            .map(|number| number as u32),
    )
}

/// Whether the reader's own query already names a sort order.
///
/// **A whole word, not the letters anywhere in the string.** A `contains` check
/// read `resort:x` as a sort qualifier and read a quoted `"sort: by size"` as
/// one too — both of which are ordinary prose to the search API — and each of
/// those silently took the created-order guarantee away. A token *opening* with
/// `sort:` is the only thing GitHub itself reads as the qualifier, and a quoted
/// one keeps its quote, so it fails this test exactly as it should.
fn names_own_sort(text: &str) -> bool {
    text.split_whitespace().any(|word| word.starts_with("sort:"))
}

/// A label's colour with the `#` `gh` leaves off.
///
/// Six hex digits and no hash is what both the issue and the label endpoints
/// send, where every other colour reaching the frontend carries one — so
/// without this a label draws in the inherited colour and nothing says why.
fn map_label_color(label: &Value) -> String {
    optional(label, "color")
        .map(|hex| format!("#{hex}"))
        .unwrap_or_default()
}

fn map_person(value: &Value) -> Option<IssuePerson> {
    let login = optional(value, "login")?;

    Some(IssuePerson {
        // The display name where the account has one; the login is what that
        // reader is called everywhere else on GitHub.
        name: optional(value, "name").unwrap_or_else(|| login.clone()),
        avatar: (!is_bot(value, &login)).then(|| format!("https://github.com/{login}.png")),
    })
}

/// Whether an account is an app rather than a person.
///
/// `github.com/<login>.png` 404s for exactly these — a GitHub App's real login
/// ends in `[bot]`, which `gh` strips from some fields and not others — so a
/// bot draws its initial rather than a broken image. Read off `is_bot` where
/// `gh` sends it, and off the suffix where it does not.
fn is_bot(value: &Value, login: &str) -> bool {
    value.get("is_bot").and_then(Value::as_bool).unwrap_or(false) || login.ends_with("[bot]")
}

/// Oldest first, which is reading order — the same order the PR panel puts a
/// review thread in, and the order `gh` already answers in.
fn map_comments(node: &Value) -> Vec<IssueComment> {
    array(node, "comments")
        .iter()
        .map(|comment| IssueComment {
            author: comment
                .get("author")
                .and_then(map_person)
                // A comment whose author has been deleted has no login on it,
                // and "Unknown" beside the text beats a blank byline.
                .unwrap_or(IssuePerson {
                    name: "Unknown".into(),
                    avatar: None,
                }),
            body: text(comment, "body"),
            created_at: text(comment, "createdAt"),
            url: optional(comment, "url"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guard standing between the reader's own words and the created-order
    /// the list promises, and it reads text somebody typed — so what is *not* a
    /// qualifier matters as much as what is.
    #[test]
    fn only_a_real_sort_qualifier_holds_the_default_back() {
        assert!(names_own_sort("sort:created-asc"));
        assert!(names_own_sort("crash on launch sort:comments"));

        // Prose. Neither of these is a qualifier to GitHub either.
        assert!(!names_own_sort(""));
        assert!(!names_own_sort("resort:foo"));
        assert!(!names_own_sort("how do I resort: the list"));
        assert!(!names_own_sort("\"sort: by size\" in the picker"));
    }

    /// A real `gh issue list -R monorepo-labs/dray --state all --json …`
    /// capture, **with one row added by hand**: that repository has no
    /// not-planned issue and none assigned or labelled, so the third row
    /// carries all three. Its fields are copied verbatim off real captures of
    /// `cli/cli#14490` and `cli/cli#14449` rather than invented.
    const LIST: &str = include_str!("../fixtures/gh_issue_list.json");

    /// A real `gh issue view 14449 -R cli/cli --json …` capture: open, two
    /// labels, an assignee, and two comments.
    const VIEW: &str = include_str!("../fixtures/gh_issue_view.json");

    fn rows() -> Vec<Issue> {
        serde_json::from_str::<Value>(LIST)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|node| map_issue(node, "monorepo-labs/dray"))
            .collect()
    }

    #[test]
    fn a_row_maps_onto_the_vocabulary() {
        let issues = rows();
        assert_eq!(issues.len(), 3);

        let open = issues.iter().find(|i| i.identifier.ends_with("#108")).unwrap();
        assert_eq!(open.identifier, "monorepo-labs/dray#108");
        assert_eq!(open.state.kind, IssueStateKind::Unstarted);
        assert_eq!(open.state.name, "Open");
        // The repository, which is what the page joins a row to its status menu
        // on — the same slot a Linear row puts its team key in.
        assert_eq!(open.team.as_deref(), Some("monorepo-labs/dray"));
        // GitHub has no priority, and this is the level rather than a failure.
        assert_eq!(open.priority, IssuePriority::None);
    }

    /// The two ways a GitHub issue is closed — work that landed, and work
    /// nobody is going to do — both read as Closed: see [`states`] for why the
    /// reason is not a third state.
    #[test]
    fn closing_is_two_states_and_the_reason_is_what_splits_them() {
        let issues = rows();

        let done = issues.iter().find(|i| i.identifier.ends_with("#121")).unwrap();
        assert_eq!(done.state.kind, IssueStateKind::Completed);
        assert_eq!(done.state.name, "Closed");

        let dropped = issues.iter().find(|i| i.identifier.ends_with("#99")).unwrap();
        assert_eq!(dropped.state.kind, IssueStateKind::Completed);
        assert_eq!(dropped.state.name, "Closed");
    }

    /// `gh` sends a label colour as six hex digits with no `#`, where every
    /// other colour reaching the frontend carries one — so without the prefix a
    /// label draws in the inherited colour and nothing says why.
    #[test]
    fn a_label_colour_gains_the_hash_gh_leaves_off() {
        let labelled = rows().into_iter().find(|i| !i.labels.is_empty()).unwrap();

        assert_eq!(labelled.labels[0].name, "suspected-spam");
        assert_eq!(labelled.labels[0].color, "#c62946");
    }

    #[test]
    fn an_assignee_is_a_person_with_a_face() {
        let assigned = rows().into_iter().find(|i| i.assignee.is_some()).unwrap();
        let person = assigned.assignee.unwrap();

        assert_eq!(person.name, "Babak K. Shandiz");
        assert_eq!(
            person.avatar.as_deref(),
            Some("https://github.com/babakks.png")
        );
    }

    /// A GitHub App's avatar 404s at that URL, so it draws its initial instead.
    #[test]
    fn a_bot_has_no_face() {
        let bot = map_person(&serde_json::json!({ "login": "dependabot[bot]" })).unwrap();
        assert!(bot.avatar.is_none());

        let flagged = map_person(&serde_json::json!({ "login": "copilot", "is_bot": true })).unwrap();
        assert!(flagged.avatar.is_none());
    }

    #[test]
    fn an_opened_issue_carries_its_body_and_its_conversation() {
        let node: Value = serde_json::from_str(VIEW).unwrap();
        let issue = map_issue(&node, "cli/cli").unwrap();

        assert_eq!(issue.identifier, "cli/cli#14449");
        assert_eq!(issue.labels.len(), 2);
        assert_eq!(issue.assignee.unwrap().name, "Babak K. Shandiz");

        let comments = map_comments(&node);
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].author.name, "github-actions");
        assert!(!comments[0].body.is_empty());
        // Oldest first, which is reading order.
        assert!(comments[0].created_at <= comments[1].created_at);
    }

    /// The whole of what separates this tracker from Linear, read off the
    /// spelling alone. A bare `#123` is deliberately not one of these.
    #[test]
    fn an_identifier_is_a_repository_and_a_number() {
        assert_eq!(
            split_identifier("monorepo-labs/dray#121"),
            Some(("monorepo-labs/dray".to_string(), 121))
        );
        // Case is kept: GitHub is case-insensitive on a slug, and uppercasing
        // one would make the tag in the prompt disagree with the repository.
        assert_eq!(
            split_identifier("Monorepo-Labs/Dray#1"),
            Some(("Monorepo-Labs/Dray".to_string(), 1))
        );

        for text in ["#121", "dray#121", "owner/repo", "owner/repo#", "/repo#1", "owner/#1"] {
            assert_eq!(split_identifier(text), None, "{text}");
        }
    }

    /// The two ids a status menu writes are what `update_issue` picks its
    /// `gh` subcommand by, so they are pinned rather than left to a refactor.
    #[test]
    fn every_status_names_a_command_update_can_run() {
        let ids: Vec<String> = states().into_iter().map(|state| state.id).collect();

        assert_eq!(ids, vec![OPEN_ID, COMPLETED_ID]);
    }

    /// What `update_issue` reads before it writes, so picking the state an
    /// issue is already on spawns nothing — `gh issue close` reports that
    /// refusal at exit 0, so a no-op cannot be told from a write by its result.
    #[test]
    fn state_is_read_off_the_one_field_that_says_it() {
        let closed = serde_json::json!({ "state": "CLOSED" });
        assert_eq!(map_state(&closed).id, COMPLETED_ID);

        let open = serde_json::json!({ "state": "OPEN" });
        assert_eq!(map_state(&open).id, OPEN_ID);
    }

    /// Shapes measured against `monorepo-labs/dray` and a personal repository,
    /// which answers `issueTypes: null` rather than an error.
    #[test]
    fn issue_types_are_the_enabled_ones_in_hex() {
        let body = serde_json::json!({ "data": { "repository": { "issueTypes": { "nodes": [
            { "name": "Bug", "color": "RED", "isEnabled": true },
            { "name": "Epic", "color": "PURPLE", "isEnabled": false },
            { "name": "Odd", "color": "TEAL", "isEnabled": true },
        ] } } } });
        let types = map_issue_types(&body);
        assert_eq!(types.len(), 2);
        assert_eq!((types[0].name.as_str(), types[0].color.as_str()), ("Bug", "#d1242f"));
        assert_eq!(types[1].color, "#59636e");

        let personal = serde_json::json!({ "data": { "repository": { "issueTypes": null } } });
        assert!(map_issue_types(&personal).is_empty());

        let row = serde_json::json!({ "number": 1, "issueType": null });
        assert_eq!(map_issue(&row, "a/b").unwrap().issue_type, None);
    }

    /// gh 2.46.0's refusal of `issue view --json number,closedByPullRequestsReferences,issueType`,
    /// captured verbatim off that release.
    const OLD_GH_REFUSAL: &str = "Unknown JSON field: \"closedByPullRequestsReferences\"\nAvailable fields:\n  assignees\n  author\n  body\n  closed\n  closedAt\n  comments\n  createdAt\n  id\n  labels\n  milestone\n  number\n  projectCards\n  projectItems\n  reactionGroups\n  state\n  title\n  updatedAt\n  url\n";

    /// One refusal names one field, but the list after it names every field
    /// this `gh` lacks, so one retry covers both 2.46 is missing.
    #[test]
    fn an_old_gh_refusal_names_every_field_it_lacks() {
        let asked = format!("{LIST_FIELDS},body");
        let refused = refused_fields(OLD_GH_REFUSAL, &asked).unwrap();
        assert_eq!(refused, vec![PRS_FIELD.to_string(), "issueType".to_string()]);

        let retry = fields_without(&asked, &refused);
        assert_eq!(retry, "number,title,url,state,assignees,author,labels,createdAt,updatedAt,id,body");
    }

    /// With no list, the named field alone is left out; any other failure is
    /// not a field refusal at all.
    #[test]
    fn a_refusal_without_a_list_still_names_its_field() {
        let refused = refused_fields("Unknown JSON field: \"issueType\"", "number,issueType").unwrap();
        assert_eq!(refused, vec!["issueType".to_string()]);
        assert_eq!(fields_without("number,issueType", &refused), "number");

        assert!(refused_fields("HTTP 404: Not Found", "number").is_none());
        assert!(refused_fields("could not resolve to an Issue", "number").is_none());
    }

    #[test]
    fn the_back_fill_asks_each_issue_by_alias() {
        let query = linked_prs_query(&[708, 1501]);
        assert!(query.starts_with("query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) {"));
        assert!(query.contains("i708: issue(number: 708) { closedByPullRequestsReferences(first: 10) { nodes { number } } }"));
        assert!(query.contains("i1501: issue(number: 1501)"));
        assert_eq!(query.matches('{').count(), query.matches('}').count());
    }

    /// The real answer to that query, written onto rows in `--json`'s shape,
    /// reads back through [`map_issue`] as linked PRs. A row GraphQL did not
    /// answer keeps none.
    #[test]
    fn back_filled_pull_requests_read_like_gh_json_ones() {
        let body: Value = serde_json::from_str(
            r#"{"data":{"repository":{"i708":{"closedByPullRequestsReferences":{"nodes":[]}},"i1501":{"closedByPullRequestsReferences":{"nodes":[{"number":1502}]}}}}}"#,
        )
        .unwrap();
        let mut rows = vec![
            serde_json::json!({ "number": 708, "title": "a" }),
            serde_json::json!({ "number": 1501, "title": "b" }),
            serde_json::json!({ "number": 9, "title": "c" }),
        ];
        merge_linked_prs(&mut rows, &body);

        let prs: Vec<Vec<u32>> = rows
            .iter()
            .map(|row| map_issue(row, "monorepo-labs/dray").unwrap().pull_requests)
            .collect();
        assert_eq!(prs, vec![vec![], vec![1502], vec![]]);
    }

    fn query(scope: IssueScope) -> IssueQuery {
        IssueQuery { tracker: IssueTracker::Github, scope, ..Default::default() }
    }

    #[test]
    fn the_cross_repo_search_asks_whose_issues_and_newest_first() {
        assert_eq!(
            search_text(&query(IssueScope::Involved)),
            "is:issue is:open involves:@me sort:created-desc"
        );
        // There is no "every issue on GitHub", so All is the reader's own.
        assert_eq!(search_text(&query(IssueScope::All)), search_text(&query(IssueScope::Involved)));
        assert_eq!(
            search_text(&IssueQuery { settled: true, ..query(IssueScope::Assigned) }),
            "is:issue is:closed assignee:@me sort:created-desc"
        );
        assert_eq!(
            search_text(&IssueQuery {
                text: Some(" crash sort:updated ".into()),
                label: Some("good \"first\"".into()),
                ..query(IssueScope::Created)
            }),
            "is:issue is:open author:@me label:\"good first\" crash sort:updated"
        );
        let here = |scope| IssueQuery { team_id: Some("o/r".into()), ..query(scope) };
        assert_eq!(search_text(&here(IssueScope::All)), "is:issue is:open repo:o/r sort:created-desc", "one repository does have every issue");
        assert_eq!(search_text(&here(IssueScope::Assigned)), "is:issue is:open repo:o/r assignee:@me sort:created-desc");
    }

    #[test]
    fn a_page_goes_on_only_while_github_says_there_is_more() {
        let page = |more: bool| searched_page(&serde_json::json!({ "data": { "search": { "pageInfo": { "hasNextPage": more, "endCursor": "Y3Vyc29yOjEwMA==" }, "nodes": [] } } }));
        assert_eq!(page(true).next.as_deref(), Some("Y3Vyc29yOjEwMA=="));
        assert_eq!(page(false).next, None);
    }

    /// REST and GraphQL name the same issue's fields differently.
    #[test]
    fn a_made_issue_reads_like_a_listed_one() {
        let made = serde_json::json!({
            "number": 12, "title": "New", "node_id": "I_abc", "html_url": "https://github.com/o/r/issues/12", "url": "https://api.github.com/repos/o/r/issues/12",
            "state": "open", "created_at": "2026-12-23T10:00:00Z", "updated_at": "2026-12-23T10:00:00Z", "user": { "login": "ada" },
            "labels": [{ "name": "bug", "color": "d73a4a" }], "assignees": [], "type": { "name": "Bug", "color": "red" }
        });
        let issue = map_made(&made, "o/r").unwrap();
        assert_eq!((issue.identifier.as_str(), issue.id.as_str(), issue.url.as_str()), ("o/r#12", "I_abc", "https://github.com/o/r/issues/12"));
        assert_eq!((issue.state.id.as_str(), issue.author.unwrap().name.as_str()), (OPEN_ID, "ada"));
        assert_eq!(issue.issue_type.unwrap().color, "#d1242f");
        assert_eq!(issue.created_at, "2026-12-23T10:00:00Z");
    }

    #[test]
    fn only_a_repository_goes_in_a_route() {
        assert!(is_repo("o/r") && is_repo("o/.github") && is_repo("a-b/c_d.e"));
        for not in ["", "o", "o/", "/r", "o/r/x", "o/..", "../r", "o/r?x=1", "o/r#1", "o r/x"] {
            assert!(!is_repo(not), "{not}");
        }
    }

    #[test]
    fn a_searched_row_reads_like_a_listed_one_with_its_own_repo() {
        let body: Value = serde_json::from_str(include_str!("../fixtures/gh_issue_search.json")).unwrap();
        let rows = searched_rows(&body);

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].identifier, "monorepo-labs/dray#2048");
        assert_eq!(rows[0].team.as_deref(), Some("monorepo-labs/dray"));
        assert_eq!(rows[0].state.id, OPEN_ID);
        assert_eq!(rows[0].assignee.as_ref().map(|p| p.name.as_str()), Some("Yogesh"));
        assert!(rows[0].author.as_ref().is_some_and(|p| p.avatar.is_some()));
    }

    /// Lists come wrapped in `nodes`, and a bot carries no `[bot]` on its login.
    #[test]
    fn a_searched_row_unwraps_its_lists_and_knows_a_bot() {
        let body = serde_json::json!({ "data": { "search": { "nodes": [
            {
                "number": 7, "title": "t", "state": "CLOSED",
                "repository": { "nameWithOwner": "o/r" },
                "author": { "__typename": "Bot", "login": "dependabot" },
                "labels": { "nodes": [{ "name": "bug", "color": "d73a4a" }] },
                "closedByPullRequestsReferences": { "nodes": [{ "number": 9 }] },
                "assignees": { "nodes": [] }
            },
            // A search hit that is not an issue comes back as an empty object.
            {}
        ] } } });
        let rows = searched_rows(&body);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].identifier, "o/r#7");
        assert_eq!(rows[0].state.id, COMPLETED_ID);
        assert_eq!(rows[0].labels[0].color, "#d73a4a");
        assert_eq!(rows[0].pull_requests, vec![9]);
        assert_eq!(rows[0].author.as_ref().map(|p| p.avatar.is_none()), Some(true));
    }
}
