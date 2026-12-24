//! Linear, over its GraphQL API.
//!
//! The one file in the app that talks to a service directly rather than
//! shelling out to a CLI the way `gh` and `claude` are reached — Linear ships
//! no CLI to borrow auth from, so the key is ours to hold and the wire is ours
//! to parse. Everything it answers is turned into the vocabulary next door
//! before it leaves; nothing above this file knows a `LinearIssue` exists.
//!
//! **Two wire facts shape the whole module.** A failed GraphQL query answers
//! `200` with `{"data":null,"errors":[…]}`, so the status code proves nothing
//! and `errors` is checked first — the same trap [`github`](crate::github)
//! documents. And every field is read *out of a `Value`* rather than derived
//! onto a struct: a schema Linear extends must cost one absent field, never a
//! whole list that fails to deserialize and leaves the page empty.

use std::time::Duration;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::{json, Value};

use super::{
    Issue, IssueAsset, IssueComment, IssueDetail, IssueFilters, IssueGroup, IssueLabel, IssuePage, IssuePerson,
    IssuePriority, IssueQuery, IssueScope, IssueState, IssueStateKind, IssueTracker,
    IssueUnavailable, NewIssue, TrackerAccount, optional, pr_numbers, text,
};

const API: &str = "https://api.linear.app/graphql";

/// Long enough for a cold query against a large workspace, short enough that a
/// picker keystroke cannot hang the composer's list for a minute.
const TIMEOUT: Duration = Duration::from_secs(20);

/// One query, with the errors already read.
///
/// The key travels in `Authorization` bare, not as a `Bearer` — that is how
/// Linear takes a *personal* key, and the OAuth spelling is refused.
async fn query(key: &str, document: &str, variables: Value) -> Result<Value, IssueUnavailable> {
    let (status, body) = post(key, document, variables).await.map_err(|e| IssueUnavailable::Offline(e.to_string()))?;
    read(status, body.unwrap_or_default())
}

/// [`query`] for a write a second try would do twice: `Offline` only where it
/// went out and nothing whole came back.
async fn write(key: &str, document: &str, variables: Value) -> Result<Value, IssueUnavailable> {
    match post(key, document, variables).await {
        Err(e) if e.is_connect() => Err(IssueUnavailable::Offline(e.to_string()).unsent("Linear")),
        Err(e) => Err(IssueUnavailable::Offline(e.to_string())),
        Ok((status, body)) if matches!(status.as_u16(), 502 | 504) || (status.is_success() && body.is_none()) => {
            Err(IssueUnavailable::Offline(format!("Linear answered {status} and nothing to read")))
        }
        Ok((status, body)) => read(status, body.unwrap_or_default()),
    }
}

fn api() -> String {
    std::env::var("DRAY_LINEAR_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| API.into())
}

/// Sends one document, answering its body where that is whole and JSON.
async fn post(key: &str, document: &str, variables: Value) -> Result<(reqwest::StatusCode, Option<Value>), reqwest::Error> {
    let response = crate::http()
        .post(api())
        .timeout(TIMEOUT)
        .header("Authorization", key)
        .json(&json!({ "query": document, "variables": variables }))
        .send()
        .await?;
    Ok((response.status(), response.json().await.ok()))
}

/// The status and body are read together: an error body is where Linear says
/// *why*, and a 400 with a readable sentence beats "400" on its own.
fn read(status: reqwest::StatusCode, body: Value) -> Result<Value, IssueUnavailable> {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(IssueUnavailable::Unauthorized);
    }

    if let Some(refused) = first_error(&body) {
        return Err(refused);
    }

    if !status.is_success() {
        return Err(IssueUnavailable::Other(format!("Linear answered {status}")));
    }

    Ok(body.get("data").cloned().unwrap_or(Value::Null))
}

fn first_error(body: &Value) -> Option<IssueUnavailable> {
    let first = body.get("errors")?.as_array()?.first()?;
    // A code in words, "usage limit exceeded". What Linear wrote for a person
    // sits beside it.
    let message = first.get("message").and_then(Value::as_str).unwrap_or("Linear rejected the query");

    // Linear reports a bad key as an ordinary GraphQL error too, so the
    // message is what tells the two apart at 200.
    let lower = message.to_lowercase();
    if lower.contains("authentication") || lower.contains("unauthorized") {
        return Some(IssueUnavailable::Unauthorized);
    }
    let said = first.pointer("/extensions/userPresentableMessage").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    Some(IssueUnavailable::Other(said.unwrap_or(message).to_string()))
}

// ── queries ──────────────────────────────────────────────────────────────────

/// Who the key belongs to. Also what validates it: there is no cheaper call,
/// and it answers with everything the settings row draws.
const VIEWER: &str = r#"
query{viewer{id name organization{name}}}
"#;

/// Every field a row draws, and none it doesn't — no description and no
/// comments, which are [`ISSUE`]'s and cost the better part of the payload.
const ISSUES: &str = r#"
query($filter:IssueFilter,$first:Int!,$after:String){
 issues(filter:$filter,first:$first,after:$after,orderBy:createdAt){pageInfo{hasNextPage endCursor} nodes{
  id identifier title url priority createdAt updatedAt
  state{id name type color}
  assignee{name avatarUrl}
  creator{name avatarUrl}
  labels(first:10){nodes{name color}}
  attachments(first:20){nodes{url}}
  team{key}
  project{name}
 }}}
"#;

/// The same issue by its stable id, which is what a link records.
///
/// Tried first wherever one is held, because the identifier is not stable:
/// moving an issue to another team renumbers it, `DRA-53` becomes `ENG-12`, and
/// a lookup by the recorded spelling then answers "no such issue" for work that
/// is very much still there. The UUID survives that move.
const ISSUE_BY_ID: &str = r#"
query($id:String!){
 issue(id:$id){
  id identifier title url priority createdAt updatedAt description
  state{id name type color}
  assignee{name avatarUrl}
  creator{name avatarUrl}
  labels(first:10){nodes{name color}}
  attachments(first:20){nodes{url}}
  team{key states(first:50){nodes{id name type color position}}}
  project{name}
  comments(first:50){nodes{body createdAt url user{name avatarUrl}}}
 }}
"#;

/// One issue, opened by its human identifier.
///
/// Looked up by team key and number rather than by handing the identifier to
/// `issue(id:)`: that argument is the UUID, and whether it also resolves a
/// human identifier is a convenience nothing in the schema promises. A filter
/// on the two halves is exactly as precise and is documented.
const ISSUE: &str = r#"
query($key:String!,$number:Float!){
 issues(filter:{team:{key:{eq:$key}},number:{eq:$number}},first:1){nodes{
  id identifier title url priority createdAt updatedAt description
  state{id name type color}
  assignee{name avatarUrl}
  creator{name avatarUrl}
  labels(first:10){nodes{name color}}
  attachments(first:20){nodes{url}}
  team{key states(first:50){nodes{id name type color position}}}
  project{name}
  comments(first:50){nodes{body createdAt url user{name avatarUrl}}}
 }}}
"#;

/// Where Linear serves uploaded files. Checked before anything is fetched with
/// the key attached: this command takes a URL out of an issue's own markdown,
/// and markdown is text somebody else wrote — so without this, an issue
/// description could name any host it liked and have the app post a credential
/// to it. The key travels to Linear or nowhere.
const UPLOADS_HOST: &str = "uploads.linear.app";

/// Whether `url` is one of Linear's own uploads, over HTTPS, host-exactly.
///
/// Compared against the parsed host rather than by `starts_with` on the string:
/// `https://uploads.linear.app.evil.test/x` passes a prefix test and is not
/// Linear, and that is the whole point of the check.
///
/// The scheme is half of it, and the half that is easy to leave out. A host
/// check alone accepts `http://uploads.linear.app/…`, and that request carries
/// the key in cleartext for anyone on the path to read — an issue description is
/// text somebody else wrote, so naming the right host over the wrong scheme is
/// one line of markdown away. Rejected rather than upgraded to HTTPS: rewriting
/// a URL somebody else supplied to make it acceptable is a guess about what they
/// meant, and Linear's own uploads are HTTPS.
pub fn is_upload(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .map(|parsed| parsed.scheme() == "https" && parsed.host_str() == Some(UPLOADS_HOST))
        .unwrap_or(false)
}

/// One uploaded file as a `data:` URL.
pub async fn fetch_asset(
    key: &str,
    url: &str,
    max_bytes: u64,
) -> Result<IssueAsset, IssueUnavailable> {
    if !is_upload(url) {
        return Err(IssueUnavailable::Other(
            "that file is not hosted by Linear".into(),
        ));
    }

    let response = crate::http()
        .get(url)
        .timeout(TIMEOUT)
        .header("Authorization", key)
        .send()
        .await
        .map_err(|e| IssueUnavailable::Offline(e.to_string()))?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(IssueUnavailable::Unauthorized);
    }
    if !status.is_success() {
        return Err(IssueUnavailable::Other(format!("Linear answered {status}")));
    }

    // The advertised length first, so an oversized file is refused before its
    // body is read rather than after — the same reading `cat-file --batch-check`
    // exists for on the git side. A server that sends no length is still capped
    // below, on what actually arrived.
    if let Some(len) = response.content_length() {
        if len > max_bytes {
            return Err(IssueUnavailable::Other("that file is too large".into()));
        }
    }

    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        // Split on `;` because the header carries charset with it, and a
        // `data:` URL wants the type alone.
        .map(|value| value.split(';').next().unwrap_or(value).trim().to_string())
        .filter(|mime| !mime.is_empty())
        .unwrap_or_else(|| "application/octet-stream".to_string());

    // Streamed rather than `.bytes()`, and that is the cap actually being
    // enforced. The advertised length above is a courtesy — a server may send
    // none, or send one that lies — and `.bytes()` drains the whole body into
    // memory *before* anything could reject it, so a file with no
    // `Content-Length` was read in full however large it was. Same reading
    // `cat-file --batch-check` exists for on the git side: refuse on the way in,
    // not after.
    let mut body: Vec<u8> = Vec::new();
    let mut response = response;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| IssueUnavailable::Offline(e.to_string()))?
    {
        if body.len() as u64 + chunk.len() as u64 > max_bytes {
            return Err(IssueUnavailable::Other("that file is too large".into()));
        }
        body.extend_from_slice(&chunk);
    }

    Ok(IssueAsset {
        data_url: format!("data:{mime};base64,{}", BASE64.encode(&body)),
        mime,
        bytes: body.len() as u64,
    })
}

/// The filter row's options, and every team's workflow with them. Archived
/// teams and projects are left out by Linear's own defaults, which is the right
/// way round — a filter offering a team nobody works in is a row to skip past.
///
/// The states ride this read rather than the list read, and that is the whole
/// reason the issues page's rows can offer a status menu at all: a workflow is
/// per *team*, so asking for it on every issue would repeat one team's answer a
/// hundred times down the wire. Read once per connection, keyed by team key —
/// which is what a row carries, `DRA` and not a UUID.
const FILTERS: &str = r#"
query{
 teams(first:100){nodes{id key name states(first:50){nodes{id name type color position}}}}
 projects(first:100){nodes{id name}}}
"#;

/// Validates `key` and answers with whose it is.
pub async fn verify(key: &str) -> Result<TrackerAccount, IssueUnavailable> {
    let data = query(key, VIEWER, json!({})).await?;
    let viewer = data
        .get("viewer")
        .ok_or_else(|| IssueUnavailable::Other("Linear answered with no account".into()))?;

    Ok(TrackerAccount {
        tracker: IssueTracker::Linear,
        user_id: text(viewer, "id"),
        user_name: text(viewer, "name"),
        org_name: viewer
            .get("organization")
            .map(|org| text(org, "name"))
            .unwrap_or_default(),
    })
}

/// Issues matching `filters`: the unfinished half most urgent first, the
/// settled half newest filed first, one page from `after`.
///
/// Sorted here rather than by the API. Linear orders by `createdAt` or
/// `updatedAt` and nothing else, and "what should I pick up" is a priority
/// question — so the API's own order is asked for as the *tiebreak* (newest
/// filed first) and the levels are applied over it.
pub async fn list_issues(
    key: &str,
    filters: &IssueQuery,
    after: Option<&str>,
    limit: usize,
) -> Result<IssuePage, IssueUnavailable> {
    let data = query(
        key,
        ISSUES,
        json!({ "filter": build_filter(filters), "first": limit.clamp(1, 250), "after": after }),
    )
    .await?;

    let mut issues = nodes(&data, "issues")
        .iter()
        .filter_map(map_issue)
        .collect::<Vec<_>>();

    // Stable, so the API's newest-filed-first order survives inside a level.
    // Priority still outranks the date here, which is what the headings are for;
    // the date column is in order *within* a level rather than down the page.
    // Only on
    // the unfinished half: priority on a closed issue is a fact about a decision
    // already taken, and sorting by it buries the thing that just landed.
    if !filters.settled {
        issues.sort_by_key(|issue| issue.priority);
    }

    Ok(IssuePage { issues, next: next_page(&data, "/issues/pageInfo"), missing: Vec::new() })
}

/// The cursor of the page after this one, or `None` at the end.
fn next_page(data: &Value, at: &str) -> Option<String> {
    let info = data.pointer(at)?;
    (info.get("hasNextPage").and_then(Value::as_bool) == Some(true)).then(|| optional(info, "endCursor")).flatten()
}

/// One issue, with its description and comments.
///
/// `id` is the stable id off a link that was resolved once, and it is tried
/// first: the identifier renumbers when an issue moves team, so a session linked
/// to `DRA-53` that has since become `ENG-12` reads as an issue that no longer
/// exists. The identifier is the fallback and not the other way round because it
/// is the *only* thing a blind link carries — `dray issue link DRA-53` writes the
/// identifier into both fields, so an `id` that is not a UUID names nothing on
/// Linear's side and is skipped rather than asked about.
///
/// A UUID lookup that comes back empty falls through to the identifier too. The
/// two disagree only for a link written against an issue since deleted, which is
/// a corner worth answering with whatever is live rather than with nothing.
pub async fn get_issue(
    key: &str,
    identifier: &str,
    id: Option<&str>,
) -> Result<IssueDetail, IssueUnavailable> {
    if let Some(id) = id.filter(|id| is_stable_id(id)) {
        match query(key, ISSUE_BY_ID, json!({ "id": id })).await {
            Ok(data) => {
                if let Some(node) = data.get("issue").filter(|node| !node.is_null()) {
                    return read_detail(node, identifier);
                }
            }
            // Not fatal: the identifier below is a second way to ask the same
            // question, and answering it beats reporting the first attempt.
            Err(e) => eprintln!("[issue {identifier}] by id: {e:?}"),
        }
    }

    let (team, number) = split_identifier(identifier).ok_or_else(|| {
        IssueUnavailable::Other(format!("{identifier} is not an issue identifier"))
    })?;

    let data = query(key, ISSUE, json!({ "key": team, "number": number })).await?;

    let node = nodes(&data, "issues")
        .first()
        .cloned()
        .ok_or_else(|| IssueUnavailable::Other(format!("No issue {identifier}")))?;

    read_detail(&node, identifier)
}

/// Whether `id` is Linear's own id rather than an identifier a blind link wrote
/// into the same field. A UUID and a `DRA-53` cannot be confused for each other,
/// which is the property `unlink_session_issue` already leans on.
fn is_stable_id(id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok()
}

fn read_detail(node: &Value, identifier: &str) -> Result<IssueDetail, IssueUnavailable> {
    let issue = map_issue(node)
        .ok_or_else(|| IssueUnavailable::Other(format!("Could not read {identifier}")))?;

    Ok(IssueDetail {
        issue,
        // Linear sends an empty string for an issue nobody wrote a description
        // for, and an empty box on screen says less than a sentence saying so.
        description: node
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|body| !body.is_empty())
            .map(str::to_string),
        comments: map_comments(node),
        states: map_team_states(node),
    })
}

/// Moves an issue's status, its priority, or both.
///
/// One mutation for the pair, so a reader changing both in one go could never
/// land half of it — and `issueUpdate` takes them in one input anyway. An
/// input with neither field is refused before the request goes out: Linear
/// answers `success` for it, which reads as a write that happened.
///
/// The mutation's own `issue` echo is deliberately not read. The panel draws a
/// whole [`IssueDetail`] — description, comments, the team's states — and
/// asking for that field set back here would be a fourth copy of it in this
/// file, free to drift from the three above. The caller re-reads instead.
const UPDATE: &str = r#"
mutation($id:String!,$input:IssueUpdateInput!){
 issueUpdate(id:$id,input:$input){success}}
"#;

/// The mutation's input, or `None` where the caller asked for no change.
///
/// Split out so the one thing worth pinning here is testable with nothing
/// spawned: `Some(IssuePriority::None)` is a write of wire `0` and *not* the
/// same as `None`, which is "leave it". Collapsing the two would make clearing
/// a priority silently do nothing.
fn update_input(state_id: Option<&str>, priority: Option<IssuePriority>) -> Option<Value> {
    let mut input = serde_json::Map::new();

    if let Some(state_id) = state_id {
        input.insert("stateId".into(), json!(state_id));
    }
    if let Some(priority) = priority {
        input.insert("priority".into(), json!(priority.to_wire()));
    }

    (!input.is_empty()).then(|| Value::Object(input))
}

pub async fn update_issue(
    key: &str,
    id: &str,
    state_id: Option<&str>,
    priority: Option<IssuePriority>,
) -> Result<(), IssueUnavailable> {
    let input = update_input(state_id, priority)
        .ok_or_else(|| IssueUnavailable::Other("Nothing to change".into()))?;

    let data = query(key, UPDATE, json!({ "id": id, "input": input })).await?;

    // `success: false` is how Linear refuses a write it understood — a state
    // belonging to another team, most likely. It comes back at 200 with no
    // `errors`, so without this the panel re-reads, finds nothing moved, and
    // silently redraws what the reader was already looking at.
    match data.pointer("/issueUpdate/success").and_then(Value::as_bool) {
        Some(true) => Ok(()),
        _ => Err(IssueUnavailable::Other("Linear refused the change".into())),
    }
}

/// Where a new issue can go: each team, and the teams a project sits in,
/// since an issue there needs one.
const PLACES: &str = r#"
query{
 teams(first:100){nodes{id key name}}
 projects(first:100){nodes{id name teams(first:1){nodes{id}}}}}
"#;

const LABELS: &str = r#"
query($filter:IssueLabelFilter){issueLabels(filter:$filter,first:100){nodes{id name team{id}}}}
"#;

const CREATE: &str = r#"
mutation($input:IssueCreateInput!){
 issueCreate(input:$input){success issue{
  id identifier title url priority createdAt updatedAt
  state{id name type color}
  assignee{name avatarUrl}
  creator{name avatarUrl}
  labels(first:10){nodes{name color}}
  attachments(first:20){nodes{url}}
  team{key}
  project{name}
 }}}
"#;

const COMMENT: &str = r#"
mutation($input:CommentCreateInput!){
 commentCreate(input:$input){success}}
"#;

/// The team and project a new issue goes to, read off what was named: a team
/// by id, key or name, or a project by id or name, which brings its first team.
/// Nothing named is the only team, where there is just one.
fn place(places: &Value, team: Option<&str>, project: Option<&str>) -> Result<(String, Option<String>), String> {
    let is = |node: &Value, said: &str| {
        optional(node, "id").as_deref() == Some(said)
            || ["key", "name"].iter().any(|f| optional(node, f).is_some_and(|v| v.eq_ignore_ascii_case(said)))
    };
    let teams = nodes(places, "teams");
    let find_team = |said: &str| teams.iter().find(|t| is(t, said)).map(|t| text(t, "id"));
    let names = || teams.iter().map(|t| text(t, "key")).collect::<Vec<_>>().join(", ");

    let mut team = match team {
        Some(said) => Some(find_team(said).ok_or_else(|| format!("Linear has no team {said:?}. It has: {}.", names()))?),
        None => None,
    };
    let mut in_project = None;
    if let Some(said) = project {
        match nodes(places, "projects").iter().find(|p| is(p, said)) {
            Some(found) => {
                in_project = optional(found, "id");
                team = team.or_else(|| nodes(found, "teams").first().and_then(|t| optional(t, "id")));
            }
            None if team.is_none() && find_team(said).is_some() => team = find_team(said),
            None => return Err(format!("Linear has no project or team {said:?}.")),
        }
    }
    match (team, teams) {
        (Some(team), _) => Ok((team, in_project)),
        (None, [only]) => Ok((text(only, "id"), in_project)),
        _ => Err(format!("Name the team the issue goes to: {}.", names())),
    }
}

/// The ids of the labels `wanted` names, `team`'s own ahead of the
/// workspace's.
fn label_ids(found: &Value, wanted: &[String], team: &str) -> Result<Vec<String>, String> {
    let all = nodes(found, "issueLabels");
    let owner = |l: &Value| l.pointer("/team/id").and_then(Value::as_str).map(str::to_string);
    wanted
        .iter()
        .map(|name| {
            let named = || all.iter().filter(|l| text(l, "name").eq_ignore_ascii_case(name));
            let label = named().find(|l| owner(l).as_deref() == Some(team)).or_else(|| named().find(|l| owner(l).is_none()));
            label.and_then(|l| optional(l, "id")).ok_or_else(|| format!("Linear has no label {name:?} there."))
        })
        .collect()
}

/// Files an issue and answers with it. Sent once, never again on a failure:
/// a second try could file a second one.
pub async fn create_issue(key: &str, new: &NewIssue) -> Result<Issue, IssueUnavailable> {
    if new.kind().is_some() {
        return Err(IssueUnavailable::Other("Linear issues have no type.".into()));
    }
    let priority = new.level()?;
    let places = query(key, PLACES, json!({})).await.map_err(|e| e.unsent("Linear"))?;
    let (team, project) = place(&places, new.team(), new.project()).map_err(IssueUnavailable::Other)?;
    let labels = if new.labels.is_empty() {
        Vec::new()
    } else {
        let any: Vec<Value> = new.labels.iter().map(|l| json!({ "name": { "eqIgnoreCase": l } })).collect();
        let found = query(key, LABELS, json!({ "filter": { "or": any } })).await.map_err(|e| e.unsent("Linear"))?;
        label_ids(&found, &new.labels, &team).map_err(IssueUnavailable::Other)?
    };

    let mut input = json!({ "teamId": team, "title": new.title.trim() });
    for (field, value) in [("description", new.body()), ("projectId", project.as_deref())] {
        if let Some(value) = value {
            input[field] = value.into();
        }
    }
    if let Some(priority) = priority {
        input["priority"] = priority.to_wire().into();
    }
    if !labels.is_empty() {
        input["labelIds"] = json!(labels);
    }

    let data = write(key, CREATE, json!({ "input": input })).await?;
    if data.pointer("/issueCreate/success").and_then(Value::as_bool) != Some(true) {
        return Err(IssueUnavailable::Other("Linear refused the issue.".into()));
    }
    data.pointer("/issueCreate/issue").and_then(map_issue).ok_or_else(|| super::made_unread("Linear"))
}

/// Comments on an issue, found by its own id where a link holds one.
pub async fn comment_issue(key: &str, identifier: &str, id: Option<&str>, body: &str) -> Result<(), IssueUnavailable> {
    let id = match id.filter(|id| is_stable_id(id)) {
        Some(id) => id.to_string(),
        None => get_issue(key, identifier, None).await.map_err(|e| e.unsent("Linear"))?.issue.id,
    };
    let data = write(key, COMMENT, json!({ "input": { "issueId": id, "body": body } })).await?;
    match data.pointer("/commentCreate/success").and_then(Value::as_bool) {
        Some(true) => Ok(()),
        _ => Err(IssueUnavailable::Other("Linear refused the comment.".into())),
    }
}

pub async fn list_filters(key: &str) -> Result<IssueFilters, IssueUnavailable> {
    let data = query(key, FILTERS, json!({})).await?;

    Ok(IssueFilters {
        teams: map_groups(&data, "teams"),
        projects: map_groups(&data, "projects"),
        // Linear filters by team and project here; a label list is per team and
        // would be a fourth section nobody asked for. The section is drawn only
        // where this is non-empty, so leaving it so is what withholds it.
        labels: Vec::new(),
        issue_types: Vec::new(),
        // A team with no key names nothing a row could join on, so it is left
        // out rather than filed under an empty string — where it would answer
        // for every row whose own team came back blank.
        team_states: nodes(&data, "teams")
            .iter()
            .filter_map(|team| {
                let key = optional(team, "key")?;
                Some((key, map_states(team)))
            })
            .collect(),
    })
}

// ── building the filter ──────────────────────────────────────────────────────

/// [`IssueQuery`] as Linear's `IssueFilter`.
///
/// Every clause is additive and every one is optional, so the resting state —
/// assigned to me, not yet finished — is what an empty query produces. Text is
/// matched against the title *or* the description: an issue is usually found by
/// a word in its body, and searching titles alone reads as the picker not
/// finding issues that plainly exist.
fn build_filter(query: &IssueQuery) -> Value {
    let mut filter = serde_json::Map::new();

    match query.scope {
        IssueScope::Assigned | IssueScope::Involved => {
            filter.insert("assignee".into(), json!({ "isMe": { "eq": true } }));
        }
        IssueScope::Created => {
            filter.insert("creator".into(), json!({ "isMe": { "eq": true } }));
        }
        IssueScope::All => {}
    }

    // Always one side or the other, never both. `in` on the settled read rather
    // than dropping the clause: an unbounded read would hand the page the whole
    // workspace to filter down to two groups it drew collapsed.
    let settled = ["completed", "canceled"];
    filter.insert(
        "state".into(),
        if query.settled {
            json!({ "type": { "in": settled } })
        } else {
            json!({ "type": { "nin": settled } })
        },
    );

    if let Some(team) = query.team_id.as_deref().filter(|id| !id.is_empty()) {
        filter.insert("team".into(), json!({ "id": { "eq": team } }));
    }

    if let Some(project) = query.project_id.as_deref().filter(|id| !id.is_empty()) {
        filter.insert("project".into(), json!({ "id": { "eq": project } }));
    }

    if let Some(text) = query
        .text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        // An identifier typed in full is an address, not a search: `DRA-53`
        // should reach DRA-53 rather than every issue mentioning it. Matched
        // alongside the text clauses rather than instead of them, since a
        // half-typed key is still prose.
        let mut any = vec![
            json!({ "title": { "containsIgnoreCase": text } }),
            json!({ "description": { "containsIgnoreCase": text } }),
        ];

        if let Some((team, number)) = split_identifier(text) {
            any.push(json!({ "team": { "key": { "eq": team } }, "number": { "eq": number } }));
        }

        filter.insert("or".into(), Value::Array(any));
    }

    Value::Object(filter)
}

/// `DRA-53` → `("DRA", 53)`. `None` for anything that isn't one, which is what
/// keeps a half-typed query out of the identifier clause.
fn split_identifier(text: &str) -> Option<(String, f64)> {
    let (key, number) = text.trim().split_once('-')?;
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }

    Some((key.to_uppercase(), number.parse::<u32>().ok()? as f64))
}

// ── wire → vocabulary ────────────────────────────────────────────────────────

/// A connection's `nodes`, or nothing. Every connection Linear answers with is
/// nullable, so this being tolerant is what keeps an issue with no labels from
/// costing the row it is on.
fn nodes<'a>(parent: &'a Value, field: &str) -> &'a [Value] {
    parent
        .get(field)
        .and_then(|c| c.get("nodes"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// `None` only for a node missing its identifier — a row that cannot be
/// addressed is one no tag could ever reach, so it is dropped rather than drawn.
/// Everything else degrades to a default, which costs a field on screen and not
/// the read.
fn map_issue(node: &Value) -> Option<Issue> {
    let identifier = optional(node, "identifier")?;

    Some(Issue {
        tracker: IssueTracker::Linear,
        id: text(node, "id"),
        identifier,
        title: text(node, "title"),
        url: text(node, "url"),
        state: map_state(node.get("state")),
        priority: IssuePriority::from_wire(
            node.get("priority").and_then(Value::as_f64).unwrap_or(0.0) as i64,
        ),
        assignee: node.get("assignee").and_then(map_person),
        author: node.get("creator").and_then(map_person),
        labels: nodes(node, "labels")
            .iter()
            .map(|label| IssueLabel {
                name: text(label, "name"),
                color: text(label, "color"),
            })
            .collect(),
        // An issue in no project carries `"project": null`, which is present
        // and so maps: filtered, or it crossed the wire as an empty name.
        team: node.get("team").filter(|team| !team.is_null()).map(|team| text(team, "key")),
        project: node
            .get("project")
            .filter(|project| !project.is_null())
            .map(|project| text(project, "name")),
        updated_at: text(node, "updatedAt"),
        created_at: text(node, "createdAt"),
        pull_requests: pull_requests(node),
        issue_type: None,
    })
}

/// Linked pull requests, by number, out of the issue's attachments.
///
/// Read off each attachment's **URL** rather than off `sourceType`, which is
/// Linear's own word for where an attachment came from and is a different
/// string per integration, undocumented and free to move — where
/// `github.com/<owner>/<repo>/pull/<n>` is GitHub's own shape and is what the
/// GitHub half of this feature already reads a PR number out of. An attachment
/// that is not a PR — a Slack thread, a Sentry issue, a document — simply
/// answers `None`, which is most of them.
///
/// One PR can be attached twice, which [`pr_numbers`] folds.
fn pull_requests(node: &Value) -> Vec<u32> {
    pr_numbers(
        nodes(node, "attachments")
            .iter()
            .filter_map(|attachment| pull_request_number(&text(attachment, "url"))),
    )
}

/// The number in `https://github.com/<owner>/<repo>/pull/<n>`, or `None` for a
/// URL that is not one. Enterprise GitHub is deliberately not matched — the
/// host would have to be configured from somewhere, and the cost of missing it
/// is a chip rather than a wrong one.
fn pull_request_number(url: &str) -> Option<u32> {
    let mut parts = url.strip_prefix("https://github.com/")?.split('/');

    // Both names have to be *there*: `github.com///pull/7` splits into the right
    // number of segments and is no pull request, and a chip drawn off one would
    // name a number nothing on GitHub answers to.
    let (owner, repo, kind) = (parts.next()?, parts.next()?, parts.next()?);
    if owner.is_empty() || repo.is_empty() || kind != "pull" {
        return None;
    }

    // A trailing `#discussion_r…` or a query is ordinary on a link somebody
    // pasted, and neither is part of the number.
    parts.next()?.split(['?', '#']).next()?.parse().ok()
}

/// An issue always has a state; a *missing* one is a schema surprise, and
/// "Unknown" on one row says more than a dropped row does.
fn map_state(value: Option<&Value>) -> IssueState {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return IssueState {
            id: String::new(),
            name: "Unknown".into(),
            kind: IssueStateKind::Other,
            color: String::new(),
        };
    };

    IssueState {
        id: text(value, "id"),
        name: text(value, "name"),
        kind: match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "triage" => IssueStateKind::Triage,
            "backlog" => IssueStateKind::Backlog,
            "unstarted" => IssueStateKind::Unstarted,
            "started" => IssueStateKind::Started,
            "completed" => IssueStateKind::Completed,
            "canceled" => IssueStateKind::Canceled,
            _ => IssueStateKind::Other,
        },
        color: text(value, "color"),
    }
}

/// The team's own workflow states, in the order Linear draws them.
///
/// Sorted by kind and then by `position`, which is the two-level ordering
/// Linear itself uses: `position` is only meaningful *within* a type, so a
/// single sort on it interleaves Done with Todo. A state with no id is dropped
/// — it names nothing a write could set.
fn map_team_states(node: &Value) -> Vec<IssueState> {
    let Some(team) = node.get("team").filter(|team| !team.is_null()) else {
        return Vec::new();
    };

    map_states(team)
}

/// The same, from a team node itself — what the filters read hands back.
fn map_states(team: &Value) -> Vec<IssueState> {
    let mut states: Vec<(f64, IssueState)> = nodes(team, "states")
        .iter()
        .filter(|state| !text(state, "id").is_empty())
        .map(|state| {
            (
                state.get("position").and_then(Value::as_f64).unwrap_or(0.0),
                map_state(Some(state)),
            )
        })
        .collect();

    states.sort_by(|(a_pos, a), (b_pos, b)| a.kind.cmp(&b.kind).then(a_pos.total_cmp(b_pos)));

    states.into_iter().map(|(_, state)| state).collect()
}

fn map_person(value: &Value) -> Option<IssuePerson> {
    if value.is_null() {
        return None;
    }

    Some(IssuePerson {
        name: text(value, "name"),
        avatar: optional(value, "avatarUrl"),
    })
}

/// Oldest first, which is reading order — the same order the PR panel puts a
/// review thread in.
fn map_comments(node: &Value) -> Vec<IssueComment> {
    let mut comments: Vec<IssueComment> = nodes(node, "comments")
        .iter()
        .map(|comment| IssueComment {
            author: comment
                .get("user")
                .and_then(map_person)
                // A comment left by an integration has no user on it, and
                // "Unknown" beside the text beats a row with a blank byline.
                .unwrap_or(IssuePerson {
                    name: "Unknown".into(),
                    avatar: None,
                }),
            body: text(comment, "body"),
            created_at: text(comment, "createdAt"),
            url: optional(comment, "url"),
        })
        .collect();

    comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    comments
}

fn map_groups(data: &Value, field: &str) -> Vec<IssueGroup> {
    let mut groups: Vec<IssueGroup> = nodes(data, field)
        .iter()
        .filter_map(|node| {
            let id = optional(node, "id")?;
            Some(IssueGroup {
                id,
                name: text(node, "name"),
            })
        })
        .collect();

    // Alphabetical: a filter menu is read by name, and Linear's own order here
    // is by creation, which nobody remembers.
    groups.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape Linear answers a list query with, cut to one node. Hand-written
    /// rather than captured, because a capture would carry a real workspace's
    /// issues into the repo — so the fields here are the ones [`ISSUES`] asks
    /// for, and this test is what keeps the two in step.
    fn node() -> Value {
        json!({
            "id": "3fa1",
            "identifier": "DRA-53",
            "title": "Issue tracker integration",
            "url": "https://linear.app/drayhq/issue/DRA-53",
            "priority": 2.0,
            "updatedAt": "2026-08-27T06:11:15.154Z",
            "description": "Long body the prompt never sees.",
            "state": { "name": "In Progress", "type": "started", "color": "#f2c94c" },
            "assignee": { "name": "Maya Kowalski", "avatarUrl": "https://x/y.png" },
            "labels": { "nodes": [{ "name": "Feature", "color": "#bb87fc" }] },
            "attachments": { "nodes": [
                { "url": "https://github.com/monorepo-labs/dray/pull/143" },
                { "url": "https://linear.app/drayhq/document/whatever" },
                { "url": "https://github.com/monorepo-labs/dray/pull/12#discussion_r1" }
            ]},
            "team": { "key": "DRA" },
            "project": { "name": "Integrations" },
            "comments": { "nodes": [
                { "body": "second", "createdAt": "2026-08-27T09:00:00.000Z", "url": null,
                  "user": { "name": "A", "avatarUrl": null } },
                { "body": "first", "createdAt": "2026-08-27T08:00:00.000Z", "url": "https://c",
                  "user": { "name": "B", "avatarUrl": null } }
            ]}
        })
    }

    #[test]
    fn a_page_goes_on_only_while_linear_says_there_is_more() {
        let page = |more: bool| next_page(&json!({ "issues": { "pageInfo": { "hasNextPage": more, "endCursor": "3fa1" } } }), "/issues/pageInfo");
        assert_eq!((page(true).as_deref(), page(false)), (Some("3fa1"), None));
        assert_eq!(next_page(&json!({ "issues": { "nodes": [] } }), "/issues/pageInfo"), None);
    }

    #[test]
    fn a_new_issue_finds_its_team() {
        let team = |id: &str, key: &str, name: &str| json!({ "id": id, "key": key, "name": name });
        let places = json!({
            "teams": { "nodes": [team("t1", "DRA", "Dray"), team("t2", "OPS", "Operations")] },
            "projects": { "nodes": [{ "id": "p1", "name": "Launch", "teams": { "nodes": [{ "id": "t2" }] } }] }
        });
        let to = |team: &str, project| Ok((team.to_string(), project));
        assert_eq!(place(&places, Some("dra"), None), to("t1", None));
        assert_eq!(place(&places, None, Some("operations")), to("t2", None), "a person names a team as a project too");
        assert_eq!(place(&places, None, Some("launch")), to("t2", Some("p1".into())));
        assert_eq!(place(&places, Some("t1"), Some("p1")), to("t1", Some("p1".into())));
        assert!(place(&places, None, None).unwrap_err().contains("DRA, OPS"));
        assert!(place(&places, Some("nope"), None).is_err() && place(&places, None, Some("nope")).is_err());
        let one = json!({ "teams": { "nodes": [team("t1", "DRA", "Dray")] } });
        assert_eq!(place(&one, None, None), to("t1", None));
    }

    #[test]
    fn a_label_is_the_teams_own_before_the_workspaces() {
        let found = json!({ "issueLabels": { "nodes": [
            { "id": "w", "name": "Bug", "team": null },
            { "id": "mine", "name": "bug", "team": { "id": "t1" } },
            { "id": "theirs", "name": "Chore", "team": { "id": "t2" } }
        ] } });
        assert_eq!(label_ids(&found, &["bug".into()], "t1"), Ok(vec!["mine".to_string()]));
        assert_eq!(label_ids(&found, &["bug".into()], "t9"), Ok(vec!["w".to_string()]));
        assert!(label_ids(&found, &["Chore".into()], "t1").unwrap_err().contains("Chore"), "another team's label can't go on it");
    }

    /// The one thing standing between an attachment list and a PR chip, and it
    /// reads a URL somebody else wrote — so the shapes that are *not* a pull
    /// request matter as much as the one that is.
    #[test]
    fn a_pull_request_is_told_from_every_other_attachment() {
        assert_eq!(
            pull_request_number("https://github.com/monorepo-labs/dray/pull/143"),
            Some(143)
        );
        assert_eq!(
            pull_request_number("https://github.com/o/r/pull/7#discussion_r1"),
            Some(7)
        );
        assert_eq!(pull_request_number("https://github.com/o/r/pull/7?w=1"), Some(7));

        // An issue, a commit and a repository are all attachments too.
        assert_eq!(pull_request_number("https://github.com/o/r/issues/7"), None);
        // The right number of segments and no repository in them.
        assert_eq!(pull_request_number("https://github.com///pull/7"), None);
        assert_eq!(pull_request_number("https://github.com/o//pull/7"), None);
        assert_eq!(pull_request_number("https://github.com/o/r"), None);
        // Not GitHub at all, and the prefix test is what says so.
        assert_eq!(pull_request_number("https://github.com.evil.test/o/r/pull/7"), None);
        assert_eq!(pull_request_number("http://github.com/o/r/pull/7"), None);
        assert_eq!(pull_request_number("https://slack.com/archives/C1/p1"), None);
    }

    #[test]
    fn an_issue_maps_onto_the_vocabulary() {
        let issue = map_issue(&node()).unwrap();

        assert_eq!(issue.identifier, "DRA-53");
        assert_eq!(issue.priority, IssuePriority::High);
        assert_eq!(issue.state.kind, IssueStateKind::Started);
        assert_eq!(issue.state.name, "In Progress");
        assert_eq!(issue.team.as_deref(), Some("DRA"));
        assert_eq!(issue.project.as_deref(), Some("Integrations"));
        // Sorted, and the document among them is no pull request.
        assert_eq!(issue.pull_requests, vec![12, 143]);
        assert_eq!(issue.labels.len(), 1);
        assert_eq!(issue.assignee.unwrap().name, "Maya Kowalski");
    }

    /// The point of reading fields out of a `Value`: a node stripped to almost
    /// nothing still draws a row rather than failing the whole list.
    #[test]
    fn a_sparse_node_costs_fields_and_not_the_read() {
        let issue = map_issue(&json!({ "identifier": "DRA-1" })).unwrap();

        assert_eq!(issue.title, "");
        assert_eq!(issue.priority, IssuePriority::None);
        assert_eq!(issue.state.kind, IssueStateKind::Other);
        assert!(issue.assignee.is_none());
        assert!(issue.labels.is_empty());
    }

    #[test]
    fn a_node_with_no_identifier_is_dropped() {
        assert!(map_issue(&json!({ "title": "no address" })).is_none());
    }

    #[test]
    fn comments_come_back_oldest_first() {
        let comments = map_comments(&node());

        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].body, "first");
        assert_eq!(comments[1].body, "second");
    }

    /// The key travels to Linear or nowhere. A description is text somebody
    /// else wrote, and it names the URL this fetch is handed — so without the
    /// host check, an issue could point at any server it liked and have the app
    /// post a credential to it.
    #[test]
    fn only_linears_own_uploads_get_the_key() {
        assert!(is_upload("https://uploads.linear.app/a/b/c.png"));

        // A prefix test passes this one, which is exactly why the check is on
        // the parsed host and not on the string.
        assert!(!is_upload("https://uploads.linear.app.evil.test/x.png"));
        assert!(!is_upload("https://evil.test/?u=uploads.linear.app"));
        // The API host is not the upload host, and neither is a bare path.
        assert!(!is_upload("https://api.linear.app/graphql"));
        assert!(!is_upload("/relative/path.png"));
        assert!(!is_upload("not a url"));
        // Right host, wrong scheme: that request would put the key on the wire
        // in cleartext.
        assert!(!is_upload("http://uploads.linear.app/a/b/c.png"));
    }

    #[test]
    fn only_a_uuid_is_worth_asking_linear_about() {
        // What a resolved link records.
        assert!(is_stable_id("9c1a7f2e-0b64-4c3a-9f1d-7e5b2a8c4d61"));
        // What a blind `dray issue link DRA-53` writes into the same field.
        assert!(!is_stable_id("DRA-53"));
        assert!(!is_stable_id(""));
        // Right shape, wrong alphabet — a lookup on this can only 404.
        assert!(!is_stable_id("9c1a7f2e-0b64-4c3a-9f1d-7e5b2a8c4dzz"));
    }

    #[test]
    fn a_comment_left_by_no_user_still_draws() {
        let comments = map_comments(&json!({
            "comments": { "nodes": [{ "body": "hi", "createdAt": "t", "user": null }] }
        }));

        assert_eq!(comments[0].author.name, "Unknown");
    }

    /// The resting state, and the one most reads use.
    #[test]
    fn the_default_filter_is_mine_and_unfinished() {
        let filter = build_filter(&IssueQuery::default());

        assert_eq!(filter["assignee"]["isMe"]["eq"], true);
        assert_eq!(filter["state"]["type"]["nin"][0], "completed");
        assert_eq!(filter["state"]["type"]["nin"][1], "canceled");
        assert!(filter.get("or").is_none());
    }

    /// The settled read is the *complement*, not a widening — or the page would
    /// have to pull a whole workspace back to fill two collapsed groups.
    #[test]
    fn the_settled_read_asks_for_the_other_half() {
        let filter = build_filter(&IssueQuery {
            settled: true,
            ..Default::default()
        });

        assert_eq!(filter["state"]["type"]["in"][0], "completed");
        assert_eq!(filter["state"]["type"]["in"][1], "canceled");
        assert!(filter["state"]["type"].get("nin").is_none());
    }

    #[test]
    fn widening_drops_the_clauses_that_narrow() {
        let filter = build_filter(&IssueQuery {
            scope: IssueScope::All,
            ..Default::default()
        });

        assert!(filter.get("assignee").is_none());
        assert!(filter.get("creator").is_none());
    }

    /// The two halves of "my issues", and they are exclusive: an issue you
    /// filed and somebody else owns is not one you are working on.
    #[test]
    fn created_asks_about_the_creator_and_not_the_assignee() {
        let filter = build_filter(&IssueQuery {
            scope: IssueScope::Created,
            ..Default::default()
        });

        assert_eq!(filter["creator"]["isMe"]["eq"], true);
        assert!(filter.get("assignee").is_none());
    }

    #[test]
    fn text_matches_title_or_body() {
        let filter = build_filter(&IssueQuery {
            text: Some("worktree".into()),
            ..Default::default()
        });

        let any = filter["or"].as_array().unwrap();
        assert_eq!(any.len(), 2, "no identifier clause for prose");
        assert_eq!(any[0]["title"]["containsIgnoreCase"], "worktree");
        assert_eq!(any[1]["description"]["containsIgnoreCase"], "worktree");
    }

    /// A whole identifier is an address, so it gets a clause of its own —
    /// without it, typing `DRA-53` finds every issue that mentions DRA-53 and
    /// not, reliably, DRA-53.
    #[test]
    fn a_whole_identifier_gets_its_own_clause() {
        let filter = build_filter(&IssueQuery {
            text: Some("dra-53".into()),
            ..Default::default()
        });

        let any = filter["or"].as_array().unwrap();
        assert_eq!(any.len(), 3);
        assert_eq!(any[2]["team"]["key"]["eq"], "DRA");
        assert_eq!(any[2]["number"]["eq"], 53.0);
    }

    #[test]
    fn an_empty_query_adds_no_text_clause() {
        let filter = build_filter(&IssueQuery {
            text: Some("   ".into()),
            ..Default::default()
        });

        assert!(filter.get("or").is_none());
    }

    #[test]
    fn identifiers_split_into_a_key_and_a_number() {
        assert_eq!(split_identifier("DRA-53"), Some(("DRA".into(), 53.0)));
        assert_eq!(split_identifier("dra-53"), Some(("DRA".into(), 53.0)));
        assert_eq!(split_identifier("DRA-"), None);
        assert_eq!(split_identifier("53"), None);
        assert_eq!(split_identifier("DRA-53x"), None);
    }

    /// A 200 carrying `errors` is a *failure*, and the status code says nothing
    /// about it — the one wire fact this module is most likely to be broken by.
    #[test]
    fn errors_are_read_before_data() {
        let said = |body: Value| match first_error(&body) {
            Some(IssueUnavailable::Other(said)) => Some(said),
            Some(IssueUnavailable::Unauthorized) => Some("unauthorized".into()),
            _ => None,
        };
        assert_eq!(said(json!({ "data": null, "errors": [{ "message": "Entity not found" }] })).as_deref(), Some("Entity not found"));
        assert!(said(json!({ "data": { "viewer": {} } })).is_none());
        // An error array with an unfamiliar shape still reads as an error.
        assert!(said(json!({ "errors": [{}] })).is_some());

        // Both as captured: a workspace at its plan's limit, and a bad key.
        let full = json!({ "data": null, "errors": [{ "message": "usage limit exceeded", "extensions": {
            "code": "USAGE_LIMIT_EXCEEDED", "userPresentableMessage": "You've exceeded the free issue limit for this workspace." } }] });
        assert_eq!(said(full).as_deref(), Some("You've exceeded the free issue limit for this workspace."));
        let key = json!({ "errors": [{ "message": "Authentication required, not authenticated", "extensions": {
            "code": "AUTHENTICATION_ERROR", "userPresentableMessage": "You need to authenticate to access this operation." } }] });
        assert_eq!(said(key).as_deref(), Some("unauthorized"));
    }

    /// `position` alone is not an ordering across a workflow — Linear only
    /// makes it meaningful *within* one state type, so a team whose states were
    /// reordered lists Done above Todo unless the kind is sorted on first.
    #[test]
    fn team_states_read_in_workflow_order() {
        let node = json!({ "team": { "key": "DRA", "states": { "nodes": [
            { "id": "d", "name": "Done", "type": "completed", "color": "#0a0", "position": 0.0 },
            { "id": "r", "name": "In Review", "type": "started", "color": "#fc0", "position": 2.0 },
            { "id": "p", "name": "In Progress", "type": "started", "color": "#fc0", "position": 1.0 },
            { "id": "t", "name": "Todo", "type": "unstarted", "color": "#eee", "position": 9.0 },
            // No id: nothing a write could name, so it is dropped rather than
            // offered as a status that cannot be set.
            { "name": "Ghost", "type": "started", "color": "#000", "position": 0.0 }
        ]}}});

        let names: Vec<_> = map_team_states(&node)
            .iter()
            .map(|state| state.name.clone())
            .collect();

        assert_eq!(names, ["Todo", "In Progress", "In Review", "Done"]);
    }

    /// An issue with no team on it must not fail the read — the panel simply
    /// draws its status as a glyph with no menu behind it.
    #[test]
    fn a_teamless_issue_offers_no_states() {
        assert!(map_team_states(&json!({ "team": Value::Null })).is_empty());
        assert!(map_team_states(&json!({})).is_empty());
    }

    /// "No priority" is a level a reader can pick, so it has to reach the wire
    /// as `0` — and an absent priority has to reach it not at all.
    #[test]
    fn clearing_a_priority_is_not_the_same_as_leaving_it() {
        assert_eq!(
            update_input(None, Some(IssuePriority::None)),
            Some(json!({ "priority": 0 }))
        );
        assert_eq!(
            update_input(Some("state-1"), None),
            Some(json!({ "stateId": "state-1" }))
        );
        // Linear answers `success` for an empty input, which would read as a
        // write that happened.
        assert_eq!(update_input(None, None), None);
    }

    /// Every level survives the trip out and back. The two tables are written
    /// separately and a typo in either is invisible until a priority set here
    /// reads back as a different one.
    #[test]
    fn priority_round_trips_through_the_wire() {
        for level in [
            IssuePriority::Urgent,
            IssuePriority::High,
            IssuePriority::Medium,
            IssuePriority::Low,
            IssuePriority::None,
        ] {
            assert_eq!(IssuePriority::from_wire(level.to_wire()), level);
        }
    }

    #[test]
    fn groups_come_back_alphabetical() {
        let data = json!({ "teams": { "nodes": [
            { "id": "2", "name": "web" },
            { "id": "1", "name": "Dray" }
        ]}});

        let teams = map_groups(&data, "teams");
        assert_eq!(teams[0].name, "Dray");
        assert_eq!(teams[1].name, "web");
    }
}
