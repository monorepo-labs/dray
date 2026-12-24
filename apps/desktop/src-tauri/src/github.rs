//! A session's pull request, read and acted on through the `gh` CLI.
//!
//! `gh` rather than the REST API on purpose: it already holds the user's auth,
//! their enterprise host config, and the token refresh we would otherwise have
//! to own. The cost is that the feature is absent where `gh` isn't installed or
//! isn't logged in — both surface in the panel as the command that cures them
//! rather than an error, since this is a side view and never the reason the
//! app is open.

use anyhow::Result;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::Path, process::Stdio, sync::LazyLock};
use tokio::{process::Command, sync::Mutex};
use ts_rs::TS;

use crate::binpath;
use crate::git;

mod marks;

/// Where a check ended up, flattened from the two different shapes GitHub
/// reports one in. Callers branch on this and never on the wire's own strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Skipped,
    Cancelled,
    Neutral,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrCheck {
    pub name: String,
    pub state: CheckState,
    /// Where the log lives. `None` for a check that reports no link.
    pub url: Option<String>,
    /// The Actions workflow this run belongs to, when it is one — several
    /// workflows can contribute checks of the same name.
    pub workflow: Option<String>,
    /// The mark of whoever reports this check — Vercel's logo on a Vercel
    /// check. It is what makes a list of check names scannable without reading
    /// them, and it cannot be built from the login: see [`QUERY`].
    pub avatar: Option<String>,
}

/// What kind of entry a timeline row is. A review carries a verdict where a
/// plain comment carries none, and that verdict is most of what the row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum CommentKind {
    Comment,
    Approved,
    ChangesRequested,
    Reviewed,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrComment {
    /// GitHub's node id, unique across comments, reviews and review comments.
    /// What the pull requests page picks rows by: a review's `url` was the
    /// PR's own until reviews asked for theirs. Absent from an older server.
    pub id: String,
    pub author: String,
    /// The commenter's picture. `None` for an account that has none, which the
    /// panel draws as their initial rather than as a gap.
    pub avatar: Option<String>,
    pub body: String,
    pub created_at: String,
    pub url: String,
    pub kind: CommentKind,
    /// The file an inline review comment hangs on — `path:line`, or the path
    /// alone once GitHub has forgotten which line it pointed at. `None` for
    /// everything on the conversation timeline, which hangs on nothing.
    pub path: Option<String>,
    /// Whether the thread has been settled. False for every row that is not a
    /// thread, since only a review thread can be resolved.
    pub resolved: bool,
    /// The rest of the thread, oldest first. Only an inline comment carries
    /// any: a PR's own conversation is flat, so a reply is either part of a
    /// review thread or it is a new comment.
    pub replies: Vec<PrComment>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `OPEN`, `CLOSED` or `MERGED`, carried through as GitHub's own word.
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    pub base_ref_name: String,
    pub head_ref_name: String,
    /// Whether that branch is still on the remote. `headRefName` survives the
    /// branch itself — a merged PR keeps naming the branch it came from — so
    /// the name cannot answer this and `headRef` going null is what does.
    pub head_ref_exists: bool,
    /// Whether the head branch lives in a fork rather than in this repo.
    ///
    /// `head_ref_name` is bare either way — a PR from `alice/dray:feature`
    /// reports `feature` — so the name cannot be told apart from a branch of
    /// our own, and joining it to this repo's slug addresses a *different*
    /// branch that merely shares its name. Unknown reads as `true`, because
    /// the only thing this gates is a deletion.
    pub is_cross_repository: bool,
    /// `MERGEABLE`, `CONFLICTING`, or `UNKNOWN` while GitHub is still working
    /// the merge out — which it starts doing lazily, on being asked.
    pub mergeable: String,
    /// The finer answer: `CLEAN`, `BLOCKED`, `BEHIND`, `DIRTY`, `UNSTABLE`,
    /// `DRAFT`, `HAS_HOOKS`, `UNKNOWN`.
    pub merge_state_status: String,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED`. `None` where the
    /// repo requires no review, which `gh` reports as an empty string.
    pub review_decision: Option<String>,
    pub checks: Vec<PrCheck>,
    /// Comments, reviews and inline threads in one list, oldest first — the
    /// order GitHub reads them in, and the only order in which a bot's reply to
    /// a review makes sense. A thread is one entry carrying its own replies.
    pub comments: Vec<PrComment>,
    /// Lines added and removed across the whole PR, and how many files moved.
    /// The same figures the changes panel shows for a turn, for the same
    /// reason: a row naming a PR says nothing about how much of one it is.
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    pub updated_at: String,
    /// A GitLab MR's own squash setting, which its merge menu starts on.
    /// Absent for GitHub, which has no such setting per PR.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub squash_on_merge: Option<bool>,
}

/// How to land it. The three GitHub offers; the flag each maps to is `gh`'s.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

impl MergeMethod {
    fn flag(self) -> &'static str {
        match self {
            Self::Merge => "--merge",
            Self::Squash => "--squash",
            Self::Rebase => "--rebase",
        }
    }
}

// ── the wire, as GraphQL answers it ──────────────────────────────────────────

/// Everything the panel draws, in one round trip.
///
/// GraphQL rather than `gh pr list --json`, which carries the same fields and
/// was what this used first. The difference is avatars: the rollup `gh` hands
/// back has no image on it at all, and neither does its comment author — only
/// a login, and `github.com/<login>.png` 404s for exactly the accounts that
/// matter, since a GitHub App's real login ends in `[bot]` and `gh` strips it.
/// One query gets the images with the data instead of three REST calls after
/// it.
///
/// `mergeStateStatus` needs no preview header here, checked against the live
/// API rather than assumed.
///
/// **Page sizes are the point cost, and this shape is measured at 2.** GraphQL
/// charges on the shape asked for, not on what comes back: nested `first`s
/// multiply, so one connection at `20 × 50 × 50` reserved a thousand thread
/// comments and cost 11 points per read *of a branch with no PR at all* —
/// 2640 an hour at the settling poll, which is how two Dray instances alone
/// drained the 5000/hour budget and every agent's own `gh` call started
/// failing (DRA-247). Only a connection's *parents* multiply, so the fifty
/// replies under each thread are a leaf and cost nothing; thirty threads is
/// where a reviewer bot's inline comments still fit, and past it the rest is
/// silently absent, as it was past fifty before — paging would cost the points
/// this saves.
///
/// **Open and settled are two aliased connections**, the bargain [`QUERY_MARKS`]
/// makes for the sidebar: a single `first:5` newest-first would drop an older
/// open PR behind five settled ones on a reused branch, and the open-first
/// sort in `read_prs` runs after the cut. Five open covers a stack; two
/// settled is what the panel has to say about a branch whose work landed.
const QUERY: &str = r#"
query($owner:String!,$repo:String!,$branch:String!){
 repository(owner:$owner,name:$repo){
  open: pullRequests(headRefName:$branch,states:OPEN,first:5,orderBy:{field:CREATED_AT,direction:DESC}){nodes{...pr}}
  settled: pullRequests(headRefName:$branch,states:[MERGED,CLOSED],first:2,orderBy:{field:CREATED_AT,direction:DESC}){nodes{...pr}}
 }}
fragment pr on PullRequest{
 number title url state isDraft baseRefName headRefName headRef{name} isCrossRepository mergeable mergeStateStatus reviewDecision updatedAt
 additions deletions changedFiles
 author{login avatarUrl}
 comments(first:50){nodes{id author{login avatarUrl} body createdAt url}}
 reviews(first:50){nodes{id url author{login avatarUrl} body submittedAt state}}
 reviewThreads(first:30){nodes{isResolved path line comments(first:50){nodes{id author{login avatarUrl} body createdAt url pullRequestReview{id}}}}}
 commits(last:1){nodes{commit{statusCheckRollup{contexts(first:50){nodes{
   __typename
   ... on StatusContext{context state targetUrl avatarUrl}
   ... on CheckRun{name status conclusion detailsUrl checkSuite{workflowRun{workflow{name}} app{logoUrl}}}
 }}}}}}
}
"#;

/// Every pull request the sidebar can mark a row with, by head branch.
///
/// One query for the whole sidebar rather than one per row: `gh` costs the
/// better part of a second, so asking per session would be a spawn per visible
/// row on every refresh.
///
/// **Two aliased connections, not `states:[OPEN,MERGED]` in one.** A single
/// connection spends one `first:100` budget across both, ordered by update — so
/// a repo that merges briskly buries an open pull request nobody has touched
/// this week under a hundred recent merges, and the row loses the mark that
/// already worked. Separate budgets cost nothing extra: it is still one query
/// and one spawn.
///
/// Merged is here because a settled branch is what tells the reader the session
/// is done and can be archived. Closed-without-merging is deliberately not:
/// that is work abandoned rather than landed, and it says nothing the row's own
/// timestamp doesn't.
///
/// The open half also carries its tip commit's check rollup — one field, the
/// rollup's own verdict rather than the fifty contexts the panel's query asks
/// for. Only the tip's, for the panel's reason: a check reported against a
/// commit that has since been pushed over describes code nobody is waiting on.
/// The merged half asks for none — its checks are over, and the row says merged.
///
/// One repo a query, which the pull requests page asks for. The sidebar's go
/// out together, in [`marks`]' shape of the same thing.
///
/// The tip's sha and how many checks report on it are there for the merge
/// card, which must not take a push no check has reached yet for a passing
/// one. `contexts{totalCount}` without a `first` is measured free: the query
/// costs 1 point with or without both.
///
/// `$LISTING` is where the open half asks, for the pull requests page alone,
/// what a row there draws — see [`LISTING`].
///
/// `first:100` is a real cap on both halves. A repo with more than a hundred
/// open pull requests marks the hundred most recently touched; a branch merged
/// long enough ago to fall past the hundredth loses its mark, which is the
/// right way round — those are the sessions already dealt with.
const QUERY_MARKS: &str = r#"
query($owner:String!,$repo:String!){
 repository(owner:$owner,name:$repo){
  open: pullRequests(states:OPEN,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{
   number url headRefName headRefOid isDraft mergeable mergeStateStatus reviewDecision $LISTING
   commits(last:1){nodes{commit{statusCheckRollup{state contexts{totalCount}}}}}
  }}
  merged: pullRequests(states:MERGED,first:100,orderBy:{field:UPDATED_AT,direction:DESC}){nodes{
   number url headRefName isDraft
  }}
 }}
"#;

/// What a row on the pull requests page draws — title, author, size, comment
/// counts, and whether the viewer wrote it or is asked to review it — spliced
/// into [`QUERY_MARKS`] only while the page lists the repo, since the sidebar's
/// 30s poll and every phone read would otherwise carry it for nothing. Scalars,
/// objects and bare `totalCount`s, measured free: the query still costs 1 point
/// with them. `reviewRequests` is not here, being a connection under a
/// connection that doubles the cost.
const LISTING: &str = "title updatedAt additions deletions isCrossRepository viewerDidAuthor \
viewerLatestReviewRequest{id} author{login avatarUrl} comments{totalCount} reviewThreads{totalCount}";

/// A GraphQL connection. `nodes` is nullable on every one of them, so the
/// `Option` is load-bearing rather than defensive.
#[derive(Deserialize)]
struct Nodes<T> {
    nodes: Option<Vec<T>>,
    /// Only where asked for, which the marks' check count alone does.
    #[serde(default, rename = "totalCount")]
    total_count: Option<u32>,
}

impl<T> Nodes<T> {
    fn take(this: Option<Self>) -> Vec<T> {
        this.and_then(|n| n.nodes).unwrap_or_default()
    }
}

/// Generic over the repository shape, because both queries here answer with
/// the same two envelopes around `repository` and only what is asked of it
/// differs: which states each aliased `pullRequests` connection asks for.
#[derive(Deserialize)]
struct Response<R> {
    data: Option<ResponseData<R>>,
    /// GraphQL reports a failed query with a 200 and an `errors` array, so a
    /// zero exit code proves nothing on its own.
    #[serde(default)]
    errors: Vec<GraphQlError>,
}

impl<R: DeserializeOwned> Response<R> {
    /// The repository `out` answered with, or the first error GitHub reported.
    ///
    /// Errors are checked before the data: a failed query answers with a 200
    /// and a null `data`, so reading the connection first turns "could not
    /// resolve repository" into "this repo has no pull requests".
    fn repository(out: &str) -> Result<Option<R>, String> {
        let response: Self =
            serde_json::from_str(out).map_err(|e| format!("could not read GitHub's answer: {e}"))?;
        if let Some(first) = response.errors.first() {
            return Err(first.message.clone());
        }
        Ok(response.data.and_then(|d| d.repository))
    }
}

#[derive(Deserialize)]
struct GraphQlError {
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct ResponseData<R> {
    repository: Option<R>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrsRepository {
    open: Option<Nodes<RawPr>>,
    settled: Option<Nodes<RawPr>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAuthor {
    #[serde(default)]
    login: String,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum RawCheck {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        #[serde(default)]
        name: String,
        #[serde(default)]
        status: String,
        /// Null while the run is still going — GraphQL sends null where `gh`
        /// sent an empty string, and reading either as terminal draws a running
        /// check as finished.
        conclusion: Option<String>,
        details_url: Option<String>,
        check_suite: Option<RawCheckSuite>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        #[serde(default)]
        context: String,
        #[serde(default)]
        state: String,
        target_url: Option<String>,
        avatar_url: Option<String>,
    },
    /// A rollup entry of a kind we don't model costs one row, not the whole
    /// response.
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCheckSuite {
    workflow_run: Option<RawWorkflowRun>,
    app: Option<RawApp>,
}

#[derive(Deserialize)]
struct RawWorkflowRun {
    workflow: Option<RawWorkflow>,
}

#[derive(Deserialize)]
struct RawWorkflow {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawApp {
    logo_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawComment {
    #[serde(default)]
    id: String,
    author: Option<RawAuthor>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    url: String,
    /// The review this was left under. Absent on a conversation comment, which
    /// belongs to no review at all.
    pull_request_review: Option<RawNodeId>,
}

/// A node named only so it can be pointed at.
#[derive(Deserialize)]
struct RawNodeId {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReview {
    /// What the threads left under it name it by.
    #[serde(default)]
    id: String,
    /// `…/pull/7#pullrequestreview-…`. Absent from an answer to the query as
    /// it was before it asked, which falls back to the PR's own.
    #[serde(default)]
    url: String,
    author: Option<RawAuthor>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    submitted_at: String,
    #[serde(default)]
    state: String,
}

/// One inline conversation: where it hangs, whether it is settled, and every
/// comment on it — the first is what opened it and the rest are replies.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawThread {
    #[serde(default)]
    is_resolved: bool,
    path: Option<String>,
    /// Null once the code it pointed at has been pushed over: GitHub keeps the
    /// thread and forgets the line.
    line: Option<u32>,
    comments: Option<Nodes<RawComment>>,
}

#[derive(Deserialize)]
struct RawCommitNode {
    commit: Option<RawCommit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCommit {
    status_check_rollup: Option<RawRollup>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRollup {
    contexts: Option<Nodes<RawCheck>>,
    /// The rollup's own verdict over every context, which is all the sidebar's
    /// mark needs. Absent from the panel's query, which reads the contexts and
    /// counts them itself; absent from the sidebar's, which asks only for this.
    /// Both fields optional so one shape serves both.
    state: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPr {
    number: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    is_draft: bool,
    author: Option<RawAuthor>,
    #[serde(default)]
    base_ref_name: String,
    #[serde(default)]
    head_ref_name: String,
    /// Null once the branch is deleted, and only then — the one field on the
    /// node that tells a branch still there from one already gone. Only its
    /// presence is read: GraphQL needs a selection under it, but the name it
    /// would carry is `head_ref_name`, which outlives the ref.
    head_ref: Option<IgnoredAny>,
    /// `Option` so that absent can be told from `false` and read as *fork* —
    /// see [`PullRequest::is_cross_repository`].
    is_cross_repository: Option<bool>,
    #[serde(default)]
    mergeable: String,
    #[serde(default)]
    merge_state_status: String,
    review_decision: Option<String>,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    #[serde(default)]
    changed_files: u32,
    comments: Option<Nodes<RawComment>>,
    reviews: Option<Nodes<RawReview>>,
    /// The inline conversations. Not reachable through `reviews`: the review
    /// they were left under carries only its own body, which for a review that
    /// is nothing but file comments is empty.
    review_threads: Option<Nodes<RawThread>>,
    /// Only the tip commit's rollup is asked for: a check reported against an
    /// older commit is describing code that has since been pushed over.
    commits: Option<Nodes<RawCommitNode>>,
    #[serde(default)]
    updated_at: String,
}

impl RawComment {
    /// A timeline row with nothing hanging off it. A thread's own root fills
    /// the rest in afterwards; everything else is already complete.
    fn map(self, kind: CommentKind) -> PrComment {
        PrComment {
            id: self.id,
            author: login(&self.author),
            avatar: avatar(&self.author),
            body: self.body,
            created_at: self.created_at,
            url: self.url,
            kind,
            path: None,
            resolved: false,
            replies: Vec::new(),
        }
    }
}

impl RawThread {
    /// The thread as one row — the comment that opened it, carrying the rest —
    /// and the id of the review it was left under, which is what files it.
    ///
    /// `None` for a thread whose comments have all been deleted: there is
    /// nothing left to draw, and the file it hung on is not a comment.
    fn map(self) -> Option<(Option<String>, PrComment)> {
        let mut comments = Nodes::take(self.comments).into_iter();
        let opener = comments.next()?;

        let review = opener
            .pull_request_review
            .as_ref()
            .map(|r| r.id.clone())
            .filter(|id| !id.is_empty());

        let mut root = opener.map(CommentKind::Comment);
        root.path = self.path.map(|path| match self.line {
            Some(line) => format!("{path}:{line}"),
            None => path,
        });
        root.resolved = self.is_resolved;
        root.replies = comments.map(|c| c.map(CommentKind::Comment)).collect();

        Some((review, root))
    }
}

fn login(author: &Option<RawAuthor>) -> String {
    author.as_ref().map(|a| a.login.clone()).unwrap_or_default()
}

fn avatar(author: &Option<RawAuthor>) -> Option<String> {
    author.as_ref().and_then(|a| a.avatar_url.clone())
}

impl RawCheck {
    fn map(self) -> Option<PrCheck> {
        match self {
            Self::CheckRun {
                name,
                status,
                conclusion,
                details_url,
                check_suite,
            } => {
                let suite = check_suite.unwrap_or(RawCheckSuite {
                    workflow_run: None,
                    app: None,
                });

                Some(PrCheck {
                    name,
                    // A run that hasn't finished has no conclusion yet, so the
                    // status is the answer; once it has one, the conclusion is.
                    state: match conclusion.as_deref() {
                        Some(word) if !word.is_empty() => conclusion_state(word),
                        _ if status == "COMPLETED" => CheckState::Neutral,
                        _ => CheckState::Pending,
                    },
                    url: details_url.filter(|u| !u.is_empty()),
                    workflow: suite
                        .workflow_run
                        .and_then(|r| r.workflow)
                        .map(|w| w.name)
                        .filter(|n| !n.is_empty()),
                    // The app that owns the check suite — the Vercel mark on a
                    // Vercel check. Missing on a check no app claims.
                    avatar: suite.app.and_then(|a| a.logo_url),
                })
            }
            Self::StatusContext {
                context,
                state,
                target_url,
                avatar_url,
            } => Some(PrCheck {
                name: context,
                state: conclusion_state(&state),
                url: target_url.filter(|u| !u.is_empty()),
                workflow: None,
                avatar: avatar_url,
            }),
            Self::Unknown => None,
        }
    }
}

/// Both shapes' terminal words, in one table. `ERROR` and `TIMED_OUT` are
/// failures rather than a state of their own: the panel's question is whether
/// the check is standing in the way, and every one of these does.
fn conclusion_state(word: &str) -> CheckState {
    match word {
        "SUCCESS" => CheckState::Success,
        "FAILURE" | "ERROR" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" => {
            CheckState::Failure
        }
        "SKIPPED" => CheckState::Skipped,
        "CANCELLED" => CheckState::Cancelled,
        "PENDING" | "EXPECTED" | "QUEUED" | "IN_PROGRESS" | "WAITING" | "REQUESTED" => {
            CheckState::Pending
        }
        _ => CheckState::Neutral,
    }
}

fn review_kind(state: &str) -> CommentKind {
    match state {
        "APPROVED" => CommentKind::Approved,
        "CHANGES_REQUESTED" => CommentKind::ChangesRequested,
        _ => CommentKind::Reviewed,
    }
}

impl RawPr {
    fn map(self) -> PullRequest {
        let url = self.url;

        let mut comments: Vec<PrComment> = Nodes::take(self.comments)
            .into_iter()
            .map(|c| c.map(CommentKind::Comment))
            .collect();

        // The inline conversations, filed under the review that left them.
        // Every review comment carries the id of its review, which is the only
        // thing joining the two: a thread standing on its own row says nothing
        // about which pass over the code produced it, and next to a
        // conversation comment it does not read as a reply to anything.
        let mut threads: HashMap<String, Vec<PrComment>> = HashMap::new();
        let mut loose: Vec<PrComment> = Vec::new();

        for raw in Nodes::take(self.review_threads) {
            let Some((review, thread)) = raw.map() else { continue };
            match review {
                Some(id) => threads.entry(id).or_default().push(thread),
                None => loose.push(thread),
            }
        }

        comments.extend(Nodes::take(self.reviews).into_iter().filter_map(|r| {
            let mut replies = threads.remove(&r.id).unwrap_or_default();
            replies.sort_by(|a, b| a.created_at.cmp(&b.created_at));

            // A review with no body is the envelope GitHub wraps inline file
            // comments in. Empty and holding nothing, it draws a card that says
            // nothing — but empty and holding threads it is the only row that
            // names who left them, so it stays and they hang off it.
            if r.body.trim().is_empty() && replies.is_empty() && r.state != "APPROVED" {
                return None;
            }

            Some(PrComment {
                id: r.id,
                kind: review_kind(&r.state),
                author: login(&r.author),
                avatar: avatar(&r.author),
                body: r.body,
                created_at: r.submitted_at,
                url: if r.url.is_empty() { url.clone() } else { r.url },
                path: None,
                resolved: false,
                replies,
            })
        }));

        // A thread whose review is not on the list — one left beyond the fifty
        // we ask for — still belongs on the timeline. It reads as its own note,
        // which is what it is once the review it hung off is out of reach.
        comments.extend(threads.into_values().flatten());
        comments.extend(loose);

        comments.sort_by(|a, b| a.created_at.cmp(&b.created_at));

        let checks = Nodes::take(self.commits)
            .into_iter()
            .filter_map(|node| node.commit)
            .filter_map(|commit| commit.status_check_rollup)
            .flat_map(|rollup| Nodes::take(rollup.contexts))
            .filter_map(RawCheck::map)
            .collect();

        PullRequest {
            number: self.number,
            title: self.title,
            url,
            state: self.state,
            is_draft: self.is_draft,
            author: login(&self.author),
            base_ref_name: self.base_ref_name,
            head_ref_name: self.head_ref_name,
            head_ref_exists: self.head_ref.is_some(),
            is_cross_repository: self.is_cross_repository.unwrap_or(true),
            mergeable: self.mergeable,
            merge_state_status: self.merge_state_status,
            review_decision: self.review_decision.filter(|d| !d.is_empty()),
            checks,
            comments,
            additions: self.additions,
            deletions: self.deletions,
            changed_files: self.changed_files,
            updated_at: self.updated_at,
            squash_on_merge: None,
        }
    }
}

/// Why there is nothing to show, when the reason is not "this branch has no PR".
///
/// Typed rather than a string because the frontend acts differently on each:
/// no GitHub remote hides the tab outright, while a `gh` that is missing or
/// logged out keeps it and names the command that cures it — the reader is in
/// a GitHub repo, and the tab is the only place the app can say so.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum PrUnavailable {
    /// `gh` isn't installed.
    NoCli,
    /// `gh` is installed but has no credentials.
    NotAuthenticated,
    /// Not a git repository, or one with no GitHub remote.
    NoRemote,
    /// The checkout is on GitLab and `glab` isn't installed.
    NoGlab,
    /// `glab` has no credentials for the GitLab host named.
    GlabNotAuthenticated(String),
    /// Anything else, carrying `gh`'s own sentence.
    Other(String),
}

impl PrUnavailable {
    /// Reads `gh`'s stderr for the two failures worth telling apart.
    ///
    /// Matched on substrings of the sentences `gh` prints, captured live:
    /// "To get started with GitHub CLI, please run:  gh auth login" and
    /// "failed to run git: fatal: not a git repository". A reworded message
    /// falls through to `Other`, which still puts the text on screen — the
    /// cost of drift is a tab that stays visible, not a wrong answer.
    fn classify(message: String) -> Self {
        let lower = message.to_lowercase();

        if lower.contains("gh auth login") || lower.contains("authentication token") {
            Self::NotAuthenticated
        } else if lower.contains("not a git repository")
            || lower.contains("no git remotes")
            || lower.contains("none of the git remotes")
        {
            Self::NoRemote
        } else {
            Self::Other(message)
        }
    }
}

// ── running it ────────────────────────────────────────────────────────────────

/// Whether gh says GitHub refused the login itself: revoked, or expired.
pub(crate) fn dead_login(said: &str) -> bool {
    said.to_ascii_lowercase().contains("bad credentials")
}

/// Whether git or gh, cloning or fetching, says GitHub won't show the repo to
/// this login or to none. GitHub answers a private repo and one that doesn't
/// exist alike, so this can't tell them apart.
pub(crate) fn unreadable(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    // A 403 too, and it passes.
    if said.contains("rate limit") {
        return false;
    }
    [
        "could not read username",
        "terminal prompts disabled",
        "repository not found",
        "could not resolve to a repository",
        "authentication failed for",
        "invalid username or token",
        "returned error: 403",
        "write access to repository not granted",
        "http 403",
        "http 404",
    ]
    .iter()
    .any(|s| said.contains(s))
}

/// The one message that is ours rather than `gh`'s, since a binary that does
/// not exist writes no stderr. Sentinel as well as text: [`unavailable`] reads
/// it back to tell "no CLI" from a CLI that answered badly.
pub(crate) const NO_CLI: &str = "GitHub CLI (gh) not found.";

/// Where a `cwd` names a repo by GitHub slug rather than by checkout:
/// `github:owner/name`. A merge card for a task on another machine reads and
/// merges through one, since no checkout of the repo need exist here.
pub const SLUG_PREFIX: &str = "github:";

/// A leading `/` is taken too: the app qualifies a remote server's key as a
/// path, `dray://<server>/github:…`, and unwraps it to `/github:…`.
pub(crate) fn slug_of(cwd: &str) -> Option<&str> {
    let cwd = cwd.strip_prefix('/').unwrap_or(cwd);
    cwd.strip_prefix(SLUG_PREFIX).filter(|slug| slug.contains('/'))
}

/// The repo a pull request's URL names, as its slug: `owner/name` out of
/// `https://github.com/owner/name/pull/7`, and for a GitLab merge request the
/// whole `gitlab:host/group/project` key, since a GitLab path has no fixed
/// depth and no slug could say which forge it is. [`slug_key`] makes either
/// back into a key.
pub fn slug_from_pr_url(url: &str) -> Option<String> {
    if let Some(project) = crate::gitlab::project_from_mr_url(url) {
        return Some(project.key());
    }
    let path = url.split_once("://")?.1.split_once('/')?.1;
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (parts.next() == Some("pull") && !owner.is_empty() && !name.is_empty()).then(|| format!("{owner}/{name}"))
}

/// The key a [`slug_from_pr_url`] slug is read through: `github:owner/name`,
/// or a GitLab key as it already is.
pub fn slug_key(slug: &str) -> String {
    if slug.starts_with(crate::gitlab::KEY_PREFIX) {
        slug.to_string()
    } else {
        format!("{SLUG_PREFIX}{slug}")
    }
}

/// The slug a repo key names: a `github:` key's slug, a `gitlab:` key whole.
pub(crate) fn key_slug(cwd: &str) -> Option<String> {
    let bare = cwd.strip_prefix('/').unwrap_or(cwd);
    match slug_of(cwd) {
        Some(slug) => Some(slug.to_string()),
        None => crate::gitlab::key_of(bare).map(|p| p.key()),
    }
}

/// Runs `gh` in `cwd`. `Err` is the message to put on screen: `gh` writes a
/// readable sentence to stderr for every failure that matters here — not
/// logged in, no remote, no such repo — and rewording them would only make them
/// less like what the user sees in their own terminal.
pub(crate) async fn gh(cwd: &str, args: &[&str]) -> Result<String, String> {
    said(gh_output(cwd, args, None).await?)
}

/// [`gh`] with `input` on its stdin, for text too long to be an argument.
pub(crate) async fn gh_with(cwd: &str, args: &[&str], input: &str) -> Result<String, String> {
    said(gh_output(cwd, args, Some(input)).await?)
}

/// Whether a write that failed with `said`, `gh`'s or `glab`'s words, may have
/// landed: it went out and nothing whole came back. Both print Go's error,
/// which names the step it failed at, so one that never left is told apart.
pub(crate) fn unanswered(said: &str) -> bool {
    // glab wraps its errors, mid-sentence too.
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    let unsent = ["dial tcp", "proxyconnect", "Proxy Authentication Required", "TLS handshake", "tls: ", "x509: "];
    said.contains("HTTP 502")
        || said.contains("HTTP 504")
        || said.trim_end_matches('.').ends_with("unexpected EOF")
        || (said.contains("Post \"http") && !unsent.iter().any(|step| said.contains(step)))
}

fn said(out: std::process::Output) -> Result<String, String> {
    if !out.status.success() {
        return Err(git::stderr_or(&out, || "gh exited with an error".to_string()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Runs `command` with `input` on its stdin, or none. A child that exits
/// without reading it says why itself, so the failed write is not the error.
pub(crate) async fn run_with(command: &mut Command, input: Option<&str>) -> std::io::Result<std::process::Output> {
    use tokio::io::AsyncWriteExt;
    let Some(input) = input else { return command.stdin(Stdio::null()).output().await };
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes()).await;
    }
    child.wait_with_output().await
}

/// [`gh`] however it exited: a GraphQL answer with one error in it exits 1 and
/// still prints the rest.
async fn gh_output(cwd: &str, args: &[&str], input: Option<&str>) -> Result<std::process::Output, String> {
    let bin = binpath::gh().await.ok_or(NO_CLI)?;

    // A repo named by slug has no checkout here: `gh pr` is told which one,
    // and runs from home.
    let mut args = args.to_vec();
    let home;
    let cwd = match slug_of(cwd) {
        Some(slug) => {
            if args.first() == Some(&"pr") {
                args.extend(["--repo", slug]);
            }
            home = std::env::home_dir().ok_or("no home directory")?;
            home.to_str().ok_or("home directory is not UTF-8")?
        }
        None => cwd,
    };

    // A worktree removed outside Dray leaves the session's `cwd` naming a
    // directory that is gone, and the spawn then fails with ENOENT *before*
    // `gh` is reached — which reads as `gh` itself being missing. The startup
    // backfill repairs the entry, so this is the window before the next launch.
    if !Path::new(cwd).is_dir() {
        return Err(format!("{cwd} no longer exists."));
    }

    let mut command = Command::new(bin);
    command
        .args(&args)
        .current_dir(cwd)
        .env("GIT_OPTIONAL_LOCKS", "0")
        // `gh` prompts when it can't decide something on its own, and a prompt
        // written to a pipe nobody reads is a command that never returns.
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    run_with(&mut command, input).await.map_err(|e| format!("could not run gh: {e}"))
}

/// `owner/name` for the repo `cwd` sits in, cached for the process.
///
/// GraphQL takes the repo as arguments where every `gh pr` subcommand works it
/// out from the directory, so this is the one extra call the switch costs. It
/// is paid once per checkout: a remote does not move while the app is running,
/// and the same bargain the command cache and `binpath` already make.
async fn repo_slug(cwd: &str) -> Result<(String, String), String> {
    static SLUGS: LazyLock<Mutex<HashMap<String, (String, String)>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    if let Some((owner, name)) = slug_of(cwd).and_then(|slug| slug.split_once('/')) {
        return Ok((owner.to_string(), name.to_string()));
    }
    if let Some(hit) = SLUGS.lock().await.get(cwd) {
        return Ok(hit.clone());
    }

    let out = gh(cwd, &["repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"]).await?;
    let slug = out.trim();

    let (owner, name) = slug
        .split_once('/')
        .ok_or_else(|| format!("could not read the repository name from {slug:?}"))?;
    let pair = (owner.to_string(), name.to_string());

    SLUGS.lock().await.insert(cwd.to_string(), pair.clone());
    Ok(pair)
}

/// `gh api graphql` against the repo `cwd` sits in, with `owner` and `repo`
/// filled in and `branch` where the query takes one.
async fn graphql(cwd: &str, query: &str, branch: Option<&str>) -> Result<String, String> {
    let (owner, repo) = repo_slug(cwd).await?;
    let owner = format!("owner={owner}");
    let repo = format!("repo={repo}");
    let query = format!("query={query}");
    let branch = branch.map(|b| format!("branch={b}"));

    let mut args = vec!["api", "graphql", "-f", &owner, "-f", &repo, "-f", &query];
    if let Some(branch) = &branch {
        args.extend(["-f", branch]);
    }
    gh(cwd, &args).await
}

/// Every pull request opened from `branch`, newest first, open ones ahead of
/// settled ones.
///
/// A list rather than one answer, because one branch really can carry several:
/// the same fix opened against `main` and a release branch, or a stack where
/// each PR's base is the branch below it. `gh pr view <branch>` collapses that
/// to whichever one it finds first and says nothing about the rest, which is
/// the one failure here the reader could not possibly notice.
///
/// An empty list is the resting state of most branches and reads as `Ok(vec![])`
/// — a branch nobody has opened a PR from is not an error. Everything that
/// stopped us asking comes back as a typed [`PrUnavailable`], because the tab
/// hides for one of those reasons and stays for the rest.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn prs_for_branch(
    cwd: String,
    branch: String,
) -> Result<Vec<PullRequest>, PrUnavailable> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::prs_for_branch(&project, &branch).await.map_err(unavailable);
    }
    match prs_for_branch_inner(&cwd, &branch).await.map_err(unavailable) {
        // With no `gh`, *every* directory answers `NoCli` — the first call
        // fails before anything has looked at the checkout — and the panel
        // keeps its tab for that reason so the install can be offered. So git
        // is asked the question `gh` would have answered, or a machine without
        // the CLI grows a PR tab on sessions that have nothing to do with
        // GitHub. A logged-out `gh` likewise answers before the checkout is
        // read, and a local repo has no PR to log in for.
        Err(PrUnavailable::NoCli | PrUnavailable::NotAuthenticated) if !git::has_github_remote(&cwd).await => {
            Err(PrUnavailable::NoRemote)
        }
        answer => answer,
    }
}

/// Each login's answer per repo from [`can_merge_repo`], and when it was read.
static MERGE_ACCESS: LazyLock<Mutex<HashMap<String, (std::time::Instant, bool)>>> = LazyLock::new(Default::default);

/// How long a repo's access answer stands. Access changes rarely, and the card
/// asks on every task row it draws.
const MERGE_ACCESS_FOR: std::time::Duration = std::time::Duration::from_secs(600);

/// Who this machine's `gh` is right now, and whether that account can merge
/// into the repo `cwd` names (#1178).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeAccess {
    /// Read afresh on every ask, never from a cache: a merge runs as whoever
    /// `gh` is at that moment, and an account switched since must not pass as
    /// the one the task's machine used.
    pub login: Option<String>,
    /// Write access or above; `None` where GitHub could not be asked.
    pub can_merge: Option<bool>,
}

/// [`MergeAccess`] for the repo `cwd` names. Asked before Merge is offered for
/// a task whose own machine is down, since that merge runs as this `gh`. The
/// permission is cached per login and repo, so a sign-in as someone else asks
/// again; a failed ask is not cached.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn merge_access(cwd: String) -> MergeAccess {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::merge_access(&project).await;
    }
    let Some(slug) = (match slug_of(&cwd) {
        Some(slug) => Some(slug.to_string()),
        None => repo_slug(&cwd).await.ok().map(|(owner, name)| format!("{owner}/{name}")),
    }) else {
        return MergeAccess::default();
    };
    let key = format!("{SLUG_PREFIX}{slug}");
    // The repo's own host: a lapsed github.com login says nothing of an
    // enterprise one.
    let mut args = vec!["api", "user", "--jq", ".login"];
    if let (Some(host), _) = api_target(&slug) {
        args.extend(["--hostname", host]);
    }
    let login = gh(&key, &args)
        .await
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|login| !login.is_empty());
    let Some(who) = login.clone() else { return MergeAccess::default() };
    let can_merge = can_merge_repo(&slug, &who).await;
    MergeAccess { login, can_merge }
}

/// Whether `login`, this `gh`'s account, can merge into `slug`.
async fn can_merge_repo(slug: &str, login: &str) -> Option<bool> {
    let cached = format!("{login}\n{slug}");
    if let Some((at, can)) = MERGE_ACCESS.lock().await.get(&cached) {
        if at.elapsed() < MERGE_ACCESS_FOR {
            return Some(*can);
        }
    }
    let (host, path) = api_target(slug);
    let mut args = vec!["api", path.as_str(), "--jq", ".permissions"];
    if let Some(host) = host {
        args.extend(["--hostname", host]);
    }
    let can = match gh(&format!("{SLUG_PREFIX}{slug}"), &args).await {
        Ok(out) => can_merge_from(&out)?,
        // GitHub answers a private repo this account cannot see as missing.
        Err(e) if e.contains("HTTP 404") => false,
        Err(_) => return None,
    };
    MERGE_ACCESS.lock().await.insert(cached, (std::time::Instant::now(), can));
    Some(can)
}

/// The `--hostname` and `repos/…` path `gh api` takes for `slug`: a
/// `host/owner/name` slug is a repo on a GitHub that is not github.com.
fn api_target(slug: &str) -> (Option<&str>, String) {
    match slug.split('/').collect::<Vec<_>>().as_slice() {
        [host, owner, name] => (Some(*host), format!("repos/{owner}/{name}")),
        _ => (None, format!("repos/{slug}")),
    }
}

/// Reads `gh api repos/…`'s `permissions`: merging takes write access, which
/// maintain and admin include. Absent is a token that cannot see them.
fn can_merge_from(permissions: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(permissions.trim()).ok()?;
    let object = value.as_object()?;
    Some(["push", "maintain", "admin"].iter().any(|key| object.get(*key).and_then(|v| v.as_bool()) == Some(true)))
}

/// Probes for `gh` again, and answers whether it is there now.
///
/// The panel's recheck button, pressed by a reader who has just installed the
/// CLI on its say-so. The absence is cached for the life of the process, so
/// without this the install they were asked to make appears to change nothing.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn recheck_gh() -> bool {
    binpath::forget_gh();
    MERGE_ACCESS.lock().await.clear();
    // The same button mends a GitLab checkout: glab installed or signed in.
    crate::gitlab::forget();
    // The same absence, cached a second time: the issues side remembers *who*
    // `gh` answered as, and a reader pressing this has usually just installed
    // the CLI or signed in — so an answer taken before that must not outlive it.
    crate::issues::github::forget_account();
    binpath::gh().await.is_some()
}

/// Probes for `glab` again, and answers whether it is there now: the panel's
/// recheck on a GitLab checkout. Everything [`recheck_gh`] forgets goes too.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn recheck_glab() -> bool {
    recheck_gh().await;
    binpath::glab().await.is_some()
}

/// Installs `gh` for onboarding ([`crate::tool_install`]), then looks for it
/// again so the running app sees it. `Ok(false)` is an install that ran and
/// left no `gh` Dray can find. `Err` is one of `tool_install`'s sentinels, or
/// `"no-brew"` on a Mac, which the caller answers by opening GitHub's page or
/// a terminal; anything else is the installer's own last line.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_gh() -> Result<bool, String> {
    if binpath::gh().await.is_some() {
        return Ok(true);
    }
    let ran = crate::tool_install::install_gh().await;
    let missed = ran.is_ok();
    // Found wins over the exit code: winget answers non-zero for a package it
    // already has, apt for an unrelated repo that failed to refresh.
    let result = if recheck_gh().await {
        Ok(true)
    } else {
        ran.and(Err(crate::tool_install::not_found("GitHub CLI")))
    };
    crate::install_error::remember(crate::analytics::OnboardingStep::GithubInstall, None, result)
        .or_else(|said| if missed { Ok(false) } else { Err(said) })
}

/// The same install in a terminal the reader can watch and type a password
/// into: Linux's `sudo`, Windows' winget in PowerShell. `Err("no-installer")`
/// where there is none, which the caller answers with GitHub's page.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn install_gh_in_terminal() -> Result<(), String> {
    let line = crate::tool_install::gh_terminal_line().ok_or(crate::tool_install::NO_INSTALLER)?;
    #[cfg(windows)]
    return crate::apps::run_in_powershell(&line).await;
    #[cfg(not(windows))]
    crate::apps::run_in_terminal(&line, "").await
}

/// Maps a raw `gh` failure onto the reason the panel branches on. Split out so
/// the classifier can be tested without spawning anything.
pub(crate) fn unavailable(message: String) -> PrUnavailable {
    if message.starts_with(NO_CLI) {
        PrUnavailable::NoCli
    } else if message.starts_with(crate::gitlab::NO_CLI) {
        PrUnavailable::NoGlab
    } else if let Some(host) = message.strip_prefix(crate::gitlab::LOGGED_OUT) {
        PrUnavailable::GlabNotAuthenticated(host.to_string())
    } else {
        PrUnavailable::classify(message)
    }
}

async fn prs_for_branch_inner(cwd: &str, branch: &str) -> Result<Vec<PullRequest>, String> {
    read_prs(&graphql(cwd, QUERY, Some(branch)).await?)
}

/// Splits parsing off the spawn so the fixture can exercise it.
fn read_prs(out: &str) -> Result<Vec<PullRequest>, String> {
    let mut prs: Vec<PullRequest> = Response::<PrsRepository>::repository(out)?
        .map(|r| Nodes::take(r.open).into_iter().chain(Nodes::take(r.settled)))
        .into_iter()
        .flatten()
        .map(RawPr::map)
        .collect();

    // An open PR is the one being worked on whatever its age, so it outranks a
    // newer merged one — otherwise reopening an old branch shows the reader the
    // PR they already landed.
    prs.sort_by(|a, b| {
        let rank = |pr: &PullRequest| u8::from(pr.state != "OPEN");
        rank(a).cmp(&rank(b)).then(b.number.cmp(&a.number))
    });

    Ok(prs)
}

/// Which of the two connections a mark came from.
///
/// Not parsed off the wire: [`QUERY_MARKS`] asks each state in its own aliased
/// connection, so the connection *is* the answer and a `state` field would be a
/// second copy of it free to disagree. Only the two states the sidebar draws —
/// closed-without-merging is not asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "UPPERCASE")]
pub enum PrMarkState {
    Open,
    Merged,
}

/// One pull request, cut down to what a sidebar row can draw.
///
/// Deliberately not a `PullRequest`: the row says "this branch has a PR, and
/// what became of it" and nothing else, so carrying checks, comments and review
/// threads for every session in the list would be payload nobody reads.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrMark {
    pub number: u64,
    /// Where the mark opens it. A scalar, so asking costs no rate-limit points.
    pub url: String,
    /// The branch it was opened from — what the caller matches a session by.
    pub head_ref_name: String,
    /// The tip commit's sha, on the open half alone. A push is a new one,
    /// which is what restarts the merge card's wait for checks to register.
    /// Optional in TS too, since a server older than the field sends none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub head_oid: Option<String>,
    pub is_draft: bool,
    pub state: PrMarkState,
    pub checks_state: PrChecksState,
    /// How many checks and statuses report on the tip, on the open half alone.
    /// Zero is both "no CI" and "CI not started yet", which only a count seen on
    /// an earlier push can tell apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub check_count: Option<u32>,
    /// Enough of the panel's merge fields to answer "can this land now", which
    /// the sidebar itself draws nothing from — the notice for a pull request
    /// turning ready does, and this is the only read that runs for a session
    /// nobody is looking at. The panel's query is gated on its own tab being
    /// on screen, which is precisely when there is nothing to announce.
    ///
    /// `None` on the merged half, where they are not asked for. The frontend
    /// reads that as *unknown* rather than as ready — see `mergeVerdict`.
    pub mergeable: Option<String>,
    pub merge_state_status: Option<String>,
    /// `APPROVED`, `CHANGES_REQUESTED` or `REVIEW_REQUIRED`; `None` where the
    /// repo asks for no review, and on the merged half.
    pub review_decision: Option<String>,
    /// What the pull requests page draws on the row, on the open half alone.
    /// Absent from a server older than the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub listing: Option<PrListing>,
    /// A GitLab MR's own squash setting, which its merge menu starts on.
    /// Absent for GitHub, which has no such setting per PR.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub squash_on_merge: Option<bool>,
}

/// A pull request as the pull requests page lists it, beside its [`PrMark`].
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrListing {
    pub title: String,
    pub author: String,
    pub author_avatar: Option<String>,
    pub updated_at: String,
    pub additions: u32,
    pub deletions: u32,
    /// Conversation comments plus inline threads, the two lists the panel
    /// draws as one timeline.
    pub comment_count: u32,
    /// The head branch lives in someone else's fork, so a session here can
    /// neither match it by name nor push to it.
    pub is_cross_repository: bool,
    pub viewer_did_author: bool,
    /// A review is asked of the viewer and not yet given. Requests to a team
    /// the viewer is in are not counted.
    pub review_requested: bool,
}

/// What CI on the tip commit has to say, cut to the two things a row can show.
///
/// Passing is folded in with "no checks at all" on purpose: a row that says
/// nothing is a row with nothing to do, and marking every green branch green a
/// second time makes the mark that *does* need reading harder to find. So this
/// is a three-way, not the rollup's five-way — `SUCCESS` and an absent rollup
/// both reach the reader as [`PrChecksState::Clear`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "UPPERCASE")]
pub enum PrChecksState {
    /// Still going, and going to finish on its own — the one state here worth
    /// an indicator the reader can watch.
    Running,
    /// Settled badly. Drawn by recolouring the pull request's own glyph rather
    /// than by adding a second mark: it is a fact *about* the PR, not another
    /// thing on the row.
    Failing,
    /// Passing, or no CI configured at all. Nothing to say either way.
    Clear,
}

impl PrChecksState {
    /// Reads GitHub's `StatusState` into the three the row draws.
    ///
    /// `EXPECTED` is running, not failing: it means a required check has not
    /// reported yet, which is a wait rather than a verdict. `ERROR` sits with
    /// `FAILURE` — a check that could not run is one that has not passed, and
    /// telling them apart is the panel's job, not a row's.
    ///
    /// Anything unrecognised reads as [`PrChecksState::Clear`], which is the safe
    /// way round: a vocabulary GitHub adds later shows nothing rather than
    /// painting every row red.
    fn from_rollup(state: &str) -> Self {
        match state {
            "PENDING" | "EXPECTED" => Self::Running,
            "FAILURE" | "ERROR" => Self::Failing,
            _ => Self::Clear,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPrMark {
    number: u64,
    #[serde(default)]
    url: String,
    #[serde(default)]
    head_ref_name: String,
    head_ref_oid: Option<String>,
    /// Always false on a merged one — GitHub clears the flag on merge — so this
    /// is only ever read for the open half. One node shape for both keeps the
    /// query symmetrical.
    #[serde(default)]
    is_draft: bool,
    /// Only asked for on the open half, so absent — not empty — on the merged
    /// one. Same nesting the panel's query walks, so the same structs read it.
    commits: Option<Nodes<RawCommitNode>>,
    /// The same rollup, where it was asked of the pull request itself.
    status_check_rollup: Option<RawRollup>,
    /// Asked for on the open half alone, for the same reason `commits` is: a
    /// merged pull request cannot become ready to merge, and `mergeStateStatus`
    /// is the one field here GitHub computes *on being asked* — so putting it
    /// on the merged connection would spend that work a hundred times over to
    /// answer a question nobody asks.
    mergeable: Option<String>,
    merge_state_status: Option<String>,
    review_decision: Option<String>,
    /// The listing, asked for on the open half alone. `title` being there is
    /// what says it was asked.
    title: Option<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    is_cross_repository: Option<bool>,
    #[serde(default)]
    viewer_did_author: bool,
    viewer_latest_review_request: Option<IgnoredAny>,
    author: Option<RawAuthor>,
    comments: Option<Nodes<IgnoredAny>>,
    review_threads: Option<Nodes<IgnoredAny>>,
}

impl RawPrMark {
    fn listing(&mut self) -> Option<PrListing> {
        let count = |n: &Option<Nodes<IgnoredAny>>| n.as_ref().and_then(|n| n.total_count).unwrap_or(0);
        Some(PrListing {
            title: self.title.take()?,
            author: login(&self.author),
            author_avatar: avatar(&self.author),
            updated_at: std::mem::take(&mut self.updated_at),
            additions: self.additions,
            deletions: self.deletions,
            comment_count: count(&self.comments) + count(&self.review_threads),
            // Unknown reads as a fork, `PullRequest::is_cross_repository`'s rule.
            is_cross_repository: self.is_cross_repository.unwrap_or(true),
            viewer_did_author: self.viewer_did_author,
            review_requested: self.viewer_latest_review_request.is_some(),
        })
    }
}

/// The tip commit's rollup, read into what the row draws.
///
/// `commits(last:1)` asks for one, so anything else — no commits, no rollup, no
/// CI — is [`PrChecksState::Clear`] rather than an error: a repo without checks is
/// the ordinary case, not a failure to read one.
///
/// The count is `None` where the rollup was not asked for (the merged half) and
/// zero where the tip carries none.
fn read_checks(state: PrMarkState, pr: &mut RawPrMark) -> (PrChecksState, Option<u32>) {
    let asked = (state == PrMarkState::Open).then_some(0);
    let rollup = pr.status_check_rollup.take().or_else(|| {
        Nodes::take(pr.commits.take())
            .into_iter()
            .filter_map(|node| node.commit)
            .find_map(|commit| commit.status_check_rollup)
    });
    let Some(rollup) = rollup else {
        return (PrChecksState::Clear, asked);
    };
    let state = rollup.state.as_deref().map_or(PrChecksState::Clear, PrChecksState::from_rollup);
    (state, rollup.contexts.and_then(|c| c.total_count).or(asked))
}

/// The two-connection answer: `pullRequests` asked twice under two aliases.
#[derive(Deserialize)]
struct MarksRepository {
    open: Option<Nodes<RawPrMark>>,
    merged: Option<Nodes<RawPrMark>>,
}

/// Every pull request in the repo `cwd` sits in that a sidebar row can be
/// marked with — open ones and merged ones.
///
/// One call for a whole sidebar's worth of rows — see [`QUERY_MARKS`]. The
/// caller matches a session to its entry by branch, so this answers a list
/// rather than a map: which branch a session lands on is the frontend's own
/// rule (a worktree session's is rebuilt from its worktree name), and building
/// the map here would be a second copy of it. One branch can carry several, so
/// picking which one a row draws is the caller's too.
///
/// `listing` adds each open PR's [`PrListing`], for the pull requests page.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn pr_marks(cwd: String, listing: Option<bool>) -> Result<Vec<PrMark>, PrUnavailable> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::marks(&project, listing.unwrap_or(false)).await.map_err(unavailable);
    }
    match listing.unwrap_or(false) {
        true => pr_marks_alone(&cwd, true).await.map_err(unavailable),
        false => marks::read(&cwd).await.map_err(unavailable),
    }
}

/// One repo's marks in a request of their own: the pull requests page's read,
/// and what [`marks`] falls back to.
async fn pr_marks_alone(cwd: &str, listing: bool) -> Result<Vec<PrMark>, String> {
    let query = QUERY_MARKS.replace("$LISTING", if listing { LISTING } else { "" });
    read_pr_marks(&graphql(cwd, &query, None).await?)
}

/// Splits parsing off the spawn, like [`read_prs`].
fn read_pr_marks(out: &str) -> Result<Vec<PrMark>, String> {
    Response::<MarksRepository>::repository(out).map(marks_of)
}

fn marks_of(repo: Option<MarksRepository>) -> Vec<PrMark> {
    let (open, merged) = match repo {
        Some(r) => (Nodes::take(r.open), Nodes::take(r.merged)),
        None => (Vec::new(), Vec::new()),
    };

    open.into_iter()
        .map(|pr| (PrMarkState::Open, pr))
        .chain(merged.into_iter().map(|pr| (PrMarkState::Merged, pr)))
        .map(|(state, pr)| mark_of(state, pr))
        .collect()
}

fn mark_of(state: PrMarkState, mut pr: RawPrMark) -> PrMark {
    let listing = pr.listing();
    let (checks_state, check_count) = read_checks(state, &mut pr);
    PrMark {
        number: pr.number,
        url: pr.url,
        checks_state,
        check_count,
        head_ref_name: pr.head_ref_name,
        head_oid: pr.head_ref_oid.filter(|o| !o.is_empty()),
        is_draft: pr.is_draft,
        state,
        mergeable: pr.mergeable,
        merge_state_status: pr.merge_state_status,
        review_decision: pr.review_decision.filter(|d| !d.is_empty()),
        listing,
        squash_on_merge: None,
    }
}

/// The pull requests page's list across every repository the reader can see:
/// one GitHub search, `is:pr is:open involves:@me`, narrowed to an owner when
/// one is picked. Each answer carries what a marks read with its listing does,
/// plus the repo, so the page needs no checkout to list a PR.
///
/// Measured at 1 point with `rateLimit{cost}`, a hundred PRs across any number
/// of repos, where reading those repos one by one is a point each. The search
/// index lags a write by a few seconds, which a list polled on a minute does
/// not notice. `viewer` and its organizations ride along free, for the owner
/// menu.
const QUERY_SEARCH: &str = r#"
query($q:String!){
 viewer{login organizations(first:50){nodes{login}}}
 search(query:$q,type:ISSUE,first:100){nodes{... on PullRequest{
  number url headRefName headRefOid isDraft mergeable mergeStateStatus reviewDecision $LISTING
  repository{nameWithOwner owner{__typename}}
  commits(last:1){nodes{commit{statusCheckRollup{state contexts{totalCount}}}}}
 }}}
}"#;

/// What the pull requests page lists: the reader's open pull requests across
/// GitHub, and the owners they can narrow it to.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrSearch {
    /// The reader's own login, first among the owners.
    pub viewer: String,
    /// The organizations the reader belongs to, as GitHub lists them.
    pub orgs: Vec<String>,
    /// GitHub's pull requests, then the GitLab merge requests of every host
    /// glab is signed in to, newest activity first.
    pub prs: Vec<SearchedPr>,
    /// The GitLab hosts whose read failed, each with glab's sentence, and
    /// `github.com` where GitHub failed and merge requests still list. Where
    /// they do not, GitHub's failure is the command's error, as before.
    pub failed: Vec<SearchFailed>,
}

/// One forge the search could not read: a GitLab host, or `github.com`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
pub struct SearchFailed {
    pub host: String,
    pub detail: String,
}

/// One pull request the search found, with the repo it lives in.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct SearchedPr {
    /// `owner/name`, the slug `github:` keys and `gh --repo` take; a GitLab
    /// merge request's whole `gitlab:host/path` key, as `prRepoSlug` spells it.
    pub repo: String,
    /// The repo's owner is an organization, not a person: what the Owner menu
    /// searches it by (`org:` or `user:`), membership or not.
    pub owner_is_org: bool,
    pub mark: PrMark,
}

#[derive(Deserialize)]
struct RawSearchData {
    viewer: Option<RawViewer>,
    search: Option<Nodes<serde_json::Value>>,
}

#[derive(Deserialize)]
struct RawViewer {
    #[serde(default)]
    login: String,
    organizations: Option<Nodes<RawAuthor>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSearched {
    #[serde(flatten)]
    pr: RawPrMark,
    repository: Option<RawNamed>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawNamed {
    #[serde(default)]
    name_with_owner: String,
    owner: Option<RawOwner>,
}

#[derive(Deserialize)]
struct RawOwner {
    #[serde(rename = "__typename", default)]
    typename: String,
}

/// The reader's open pull requests across GitHub, as `filter` picks them:
/// those involving the reader (the default), authored by them, or awaiting
/// their review. `owner` narrows them to one organization (`org:`) or to a
/// person's account (`user:`); `org` says which the owner is, read off an
/// earlier answer — GitHub's search drops every PR when the qualifier names
/// the wrong kind. Without it, only the reader's own login reads as a person.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn pr_search(
    owner: Option<String>,
    org: Option<bool>,
    filter: Option<PrSearchFilter>,
) -> Result<PrSearch, PrUnavailable> {
    let filter = filter.unwrap_or_default();
    let owner = owner.filter(|o| !o.is_empty());
    let (github, gitlab) = tokio::join!(pr_search_inner(owner.as_deref(), org, filter), crate::gitlab::search(filter));
    merge_searches(github.map_err(unavailable), gitlab, owner.as_deref())
}

/// GitHub's answer with GitLab's merge requests added, narrowed to `owner` by
/// their top-level group, newest activity first.
///
/// GitHub failing stays the command's error wherever GitLab lists nothing, so
/// a reader on GitHub alone sees exactly what they saw before. Where merge
/// requests do list, they are drawn: no `gh` or a logged-out one is quiet, as
/// a GitLab host not signed in is, and anything else is a red row. A picked
/// owner GitHub has never heard of, a GitLab group, is no error there: GitHub
/// answers it with nothing.
fn merge_searches(
    github: Result<PrSearch, PrUnavailable>,
    gitlab: crate::gitlab::Searched,
    owner: Option<&str>,
) -> Result<PrSearch, PrUnavailable> {
    let owned = |found: &SearchedPr| {
        owner.is_none_or(|o| {
            crate::gitlab::project_from_mr_url(&found.mark.url)
                .is_some_and(|p| p.path.split('/').next().is_some_and(|top| top.eq_ignore_ascii_case(o)))
        })
    };
    let mut failed: Vec<SearchFailed> =
        gitlab.failed.into_iter().map(|(host, detail)| SearchFailed { host, detail }).collect();
    let mut answer = match github {
        Ok(found) => found,
        Err(e) if gitlab.prs.iter().any(owned) => {
            if let PrUnavailable::Other(detail) = e {
                failed.insert(0, SearchFailed { host: "github.com".into(), detail });
            }
            PrSearch { viewer: String::new(), orgs: Vec::new(), prs: Vec::new(), failed: Vec::new() }
        }
        Err(e) => return Err(e),
    };
    answer.prs.extend(gitlab.prs.into_iter().filter(owned));
    answer.failed = failed;
    // Two forges interleaved by when each PR last moved. Stable, and every
    // GitHub time reads, so GitHub's own `sort:updated-desc` order stands.
    let at = |pr: &SearchedPr| {
        pr.mark.listing.as_ref().and_then(|l| chrono::DateTime::parse_from_rfc3339(&l.updated_at).ok()).map(|t| t.timestamp_millis())
    };
    answer.prs.sort_by_key(|pr| std::cmp::Reverse(at(pr)));
    Ok(answer)
}

/// Which of the reader's pull requests a search asks for.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrSearchFilter {
    #[default]
    Involves,
    Author,
    ReviewRequested,
}

impl PrSearchFilter {
    fn qualifier(self) -> &'static str {
        match self {
            Self::Involves => "involves:@me",
            Self::Author => "author:@me",
            Self::ReviewRequested => "review-requested:@me",
        }
    }
}

async fn pr_search_inner(owner: Option<&str>, org: Option<bool>, filter: PrSearchFilter) -> Result<PrSearch, String> {
    let home = std::env::home_dir().ok_or("no home directory")?;
    let home = home.to_str().ok_or("home directory is not UTF-8")?;
    // A login is letters, digits and dashes; anything else is no owner GitHub
    // has, and would be search syntax smuggled into the query.
    let owner = owner.filter(|o| !o.is_empty() && o.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let is_org = match (owner, org) {
        (Some(_), Some(org)) => org,
        (Some(o), None) => !gh(home, &["api", "user", "--jq", ".login"]).await?.trim().eq_ignore_ascii_case(o),
        (None, _) => false,
    };
    let scope = match owner {
        Some(o) if is_org => format!(" org:{o}"),
        Some(o) => format!(" user:{o}"),
        None => String::new(),
    };
    let q = format!("q=is:pr is:open {} archived:false sort:updated-desc{scope}", filter.qualifier());
    let query = format!("query={}", QUERY_SEARCH.replace("$LISTING", LISTING));
    read_pr_search(&gh(home, &["api", "graphql", "-f", &q, "-f", &query]).await?)
}

/// Splits parsing off the spawn, like [`read_prs`].
fn read_pr_search(out: &str) -> Result<PrSearch, String> {
    #[derive(Deserialize)]
    struct Answer {
        data: Option<RawSearchData>,
        #[serde(default)]
        errors: Vec<GraphQlError>,
    }
    let answer: Answer = serde_json::from_str(out).map_err(|e| format!("could not read GitHub's answer: {e}"))?;
    if let Some(first) = answer.errors.first() {
        return Err(first.message.clone());
    }
    let data = answer.data.ok_or("GitHub answered with nothing")?;
    let viewer = data.viewer.unwrap_or(RawViewer { login: String::new(), organizations: None });
    let prs = Nodes::take(data.search)
        .into_iter()
        // A node the fragment did not match — never a PR — arrives empty.
        .filter_map(|node| serde_json::from_value::<RawSearched>(node).ok())
        .filter_map(|found| {
            let named = found.repository?;
            let owner_is_org = named.owner.is_some_and(|o| o.typename == "Organization");
            let repo = named.name_with_owner;
            (!repo.is_empty()).then(|| SearchedPr { repo, owner_is_org, mark: mark_of(PrMarkState::Open, found.pr) })
        })
        .collect();
    Ok(PrSearch {
        viewer: viewer.login,
        orgs: Nodes::take(viewer.organizations).into_iter().map(|o| o.login).filter(|l| !l.is_empty()).collect(),
        prs,
        failed: Vec::new(),
    })
}

/// Merges the PR. Returns once `gh` has, so the caller can refetch and show
/// the landed state rather than guess at it.
///
/// The branch is deliberately left behind — no `--delete-branch`. A worktree
/// session has its own branch checked out, so `git branch -D` refuses it and
/// the cleanup fails after the merge has already landed; cleaning up worktrees
/// is its own job, not a checkbox on this one.
///
/// A failure is still checked against the PR before being reported: `gh pr
/// merge` can fail with the merge already through (a post-merge step, a lost
/// connection), and reporting the exit code alone tells the reader their merge
/// failed when it is on `main`.
///
/// `settle` names a bot's task the merge lands, settled here once it has
/// rather than by each client: only the server reaches a task on another
/// machine, which the phone never connects to. Answers whether it took one
/// on, so a client can tell a server from before `settle` and settle itself.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn merge_pr(
    cwd: String,
    number: u64,
    method: MergeMethod,
    settle: Option<String>,
    sink: crate::sink::Sink,
) -> Result<bool, String> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        crate::gitlab::merge(&project, number, method).await?;
    // An unverifiable merge has to read as the failure it was reported as.
    } else if let Err(e) = gh(&cwd, &["pr", "merge", &number.to_string(), method.flag()]).await {
        if merged_state(&cwd, number).await != Some(true) {
            return Err(e);
        }
    }
    crate::analytics::feature_used("pr_merged");
    // Only ever the reader's merge, from a client: a bot and its tasks merge
    // with `gh` and never reach this, so the bot is told of it.
    crate::bots::note_merge(&cwd, number, settle.as_deref(), &sink).await;
    let Some(task) = settle else { return Ok(false) };
    // Off the reply: a task on another machine can take a while to settle.
    tokio::spawn(async move {
        let Some(head) = pr_head(&cwd, number).await else { return };
        if let Err(e) = crate::orchestration::settle_merged(&task, &head, &sink).await {
            eprintln!("[merge] could not settle {task}: {e:#}");
        }
    });
    Ok(true)
}

/// The PR's head branch, where it is one of this repo's: a fork's branch can
/// share a task's name, and unknown counts as a fork.
pub(crate) async fn pr_head(cwd: &str, number: u64) -> Option<String> {
    pr_head_read(cwd, number).await.ok().flatten()
}

/// [`pr_head`], with a failed read kept apart from a fork's PR: `Err` where
/// GitHub could not be asked, so a caller can ask again later.
pub(crate) async fn pr_head_read(cwd: &str, number: u64) -> Result<Option<String>, String> {
    if let Some(project) = crate::gitlab::project_of(cwd).await {
        return crate::gitlab::head_read(&project, number).await;
    }
    let out = gh(cwd, &["pr", "view", &number.to_string(), "--json", "headRefName,isCrossRepository"]).await?;
    let pr: serde_json::Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    if pr["isCrossRepository"].as_bool() != Some(false) {
        return Ok(None);
    }
    Ok(pr["headRefName"].as_str().map(str::to_string))
}

/// Whether the PR is merged, or `None` where asking failed too.
async fn merged_state(cwd: &str, number: u64) -> Option<bool> {
    if let Some(project) = crate::gitlab::project_of(cwd).await {
        return crate::gitlab::merged_state(&project, number).await;
    }
    let out = gh(cwd, &["pr", "view", &number.to_string(), "--json", "state"])
        .await
        .ok()?;
    let value: serde_json::Value = serde_json::from_str(&out).ok()?;

    Some(value.get("state")?.as_str()? == "MERGED")
}

/// Deletes a merged or closed PR's head branch from the remote, and nothing
/// else.
///
/// The local branch and the worktree holding it belong to the settle flow,
/// which already deletes both; the remote ref is the one thing nothing owned.
/// Keeping the halves apart also sidesteps `git branch -D` refusing a branch
/// some worktree still has checked out — the same refusal that keeps
/// [`merge_pr`] from passing `--delete-branch`.
///
/// **Takes the PR, not a branch name, and that is the guard.** A fork's PR
/// reports its head as a bare `feature`, indistinguishable from a branch of
/// ours, so a name from the UI joined to this repo's slug can address a
/// different branch that merely shares it — deleting our `feature` while the
/// fork's survives. The name is therefore read back from the PR here, behind a
/// refusal for anything cross-repository, rather than composed anywhere the
/// two could come apart. Same seam the permission rules keep: the durable,
/// irreversible act is resolved in Rust and the UI only names which PR.
///
/// Unknown counts as a fork. A shape we failed to parse must not reach a
/// delete, so both fields fail closed.
///
/// The REST endpoint rather than `git push --delete`: this takes no working
/// tree, so it deletes the branch of a session whose checkout has already gone.
/// A ref that is already deleted answers 422 rather than success, so the button
/// is gated on `head_ref_exists` instead of this call being safe to repeat.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn delete_branch(cwd: String, number: u64) -> Result<(), String> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::delete_branch(&project, number).await;
    }
    let (owner, repo) = repo_slug(&cwd).await?;

    let out = gh(
        &cwd,
        &["pr", "view", &number.to_string(), "--json", "headRefName,isCrossRepository"],
    )
    .await?;

    let branch = head_ref_to_delete(&out)?;

    let path = format!("repos/{owner}/{repo}/git/refs/heads/{}", ref_path(&branch));

    gh(&cwd, &["api", "-X", "DELETE", &path]).await.map(|_| ())
}

/// A branch name as the tail of a REST path.
///
/// Slashes stay: `refs/heads/<branch>` is a path, so `fix/thing` addresses the
/// ref it names. Everything else outside the unreserved set is escaped, because
/// a ref may hold what a URL gives meaning to — `gh api` cuts the path at a
/// `#`, so deleting `release#hotfix` sent the DELETE for `release`.
fn ref_path(branch: &str) -> String {
    let mut out = String::with_capacity(branch.len());
    for byte in branch.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The branch `delete_branch` may delete, or why it may not.
///
/// Split out from the call so the refusal is testable without a network: it is
/// the half that decides whether an irreversible thing happens.
fn head_ref_to_delete(json: &str) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("could not read that pull request: {e}"))?;

    if value.get("isCrossRepository").and_then(serde_json::Value::as_bool) != Some(false) {
        return Err("that branch lives in a fork, so it is not this repository's to delete".into());
    }

    value
        .get("headRefName")
        .and_then(serde_json::Value::as_str)
        .filter(|branch| !branch.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "that pull request reports no head branch".to_string())
}

/// Reopens a PR closed elsewhere. There is no `close_pr` beside it on purpose:
/// this panel exists to get work landed, and abandoning a PR is a decision with
/// a discussion attached to it, which happens on GitHub.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn reopen_pr(cwd: String, number: u64) -> Result<(), String> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::reopen(&project, number).await;
    }
    gh(&cwd, &["pr", "reopen", &number.to_string()]).await.map(|_| ())
}

/// Takes a draft out of draft. The other direction (`--undo`) isn't offered:
/// the panel's job is getting work landed, and a PR reopened as a draft is a
/// state the reader can set on GitHub in the rare case they want it.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn mark_pr_ready(cwd: String, number: u64) -> Result<(), String> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::mark_ready(&project, number).await;
    }
    gh(&cwd, &["pr", "ready", &number.to_string()]).await.map(|_| ())
}

/// What the pull requests page's details pane draws beyond the panel's read:
/// one PR's own words, labels and reviewers, by number.
///
/// **Its own query, not more fields on [`QUERY`].** That one sits at 2 points
/// and even `labels(first:5)` on its fragment tips it to 3, on a read every PR
/// tab polls; this one is measured at 1 and runs only when a PR is opened on
/// the page or moves.
const QUERY_DETAIL: &str = r#"
query($owner:String!,$repo:String!,$number:Int!){
 repository(owner:$owner,name:$repo){pullRequest(number:$number){
  body createdAt author{login avatarUrl}
  labels(first:20){nodes{name color}}
  reviewRequests(first:20){nodes{requestedReviewer{__typename
   ... on User{login avatarUrl} ... on Bot{login avatarUrl} ... on Mannequin{login avatarUrl} ... on Team{name avatarUrl}}}}
  latestReviews(first:20){nodes{state author{login avatarUrl}}}
 }}}
"#;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrDetail {
    /// The description as GitHub stores it: markdown, images as links.
    pub body: String,
    pub created_at: String,
    pub author_avatar: Option<String>,
    pub labels: Vec<crate::issues::IssueLabel>,
    /// Asked and answered, one entry per person or team.
    pub reviewers: Vec<PrReviewer>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct PrReviewer {
    /// A login, or a team's name.
    pub name: String,
    pub avatar: Option<String>,
    pub state: ReviewerState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum ReviewerState {
    /// Asked and not yet answered, or asked again after answering.
    Requested,
    Approved,
    ChangesRequested,
    Commented,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetailRepository {
    pull_request: Option<RawDetail>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDetail {
    #[serde(default)]
    body: String,
    #[serde(default)]
    created_at: String,
    author: Option<RawAuthor>,
    labels: Option<Nodes<RawLabel>>,
    review_requests: Option<Nodes<RawReviewRequest>>,
    latest_reviews: Option<Nodes<RawLatestReview>>,
}

#[derive(Deserialize)]
struct RawLabel {
    #[serde(default)]
    name: String,
    #[serde(default)]
    color: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReviewRequest {
    requested_reviewer: Option<RawRequested>,
}

/// A user, bot and mannequin carry a login; a team carries a name. Both
/// optional so one shape reads all four.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRequested {
    login: Option<String>,
    name: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct RawLatestReview {
    #[serde(default)]
    state: String,
    author: Option<RawAuthor>,
}

/// One pull request's description, labels and reviewers — see [`QUERY_DETAIL`].
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn pr_detail(cwd: String, number: u64) -> Result<PrDetail, PrUnavailable> {
    if let Some(project) = crate::gitlab::project_of(&cwd).await {
        return crate::gitlab::detail(&project, number).await.map_err(unavailable);
    }
    pr_detail_inner(&cwd, number).await.map_err(unavailable)
}

async fn pr_detail_inner(cwd: &str, number: u64) -> Result<PrDetail, String> {
    let (owner, repo) = repo_slug(cwd).await?;
    let (owner, repo) = (format!("owner={owner}"), format!("repo={repo}"));
    let query = format!("query={QUERY_DETAIL}");
    // `-F`, not `-f`: the variable is an `Int!` and `-f` sends a string.
    let number = format!("number={number}");
    let args = ["api", "graphql", "-f", &owner, "-f", &repo, "-f", &query, "-F", &number];
    read_pr_detail(&gh(cwd, &args).await?)
}

/// Splits parsing off the spawn, like [`read_prs`].
fn read_pr_detail(out: &str) -> Result<PrDetail, String> {
    let raw = Response::<DetailRepository>::repository(out)?
        .and_then(|r| r.pull_request)
        .ok_or("GitHub did not find this pull request.")?;

    // Answered first, then asked: a request standing beside a review is a
    // re-request, which is the newer fact, so it replaces the verdict.
    let mut reviewers: Vec<PrReviewer> = Nodes::take(raw.latest_reviews)
        .into_iter()
        .filter_map(|r| {
            let state = match r.state.as_str() {
                "APPROVED" => ReviewerState::Approved,
                "CHANGES_REQUESTED" => ReviewerState::ChangesRequested,
                "COMMENTED" => ReviewerState::Commented,
                // Pending is the viewer's own unsent draft; dismissed is no
                // longer a verdict.
                _ => return None,
            };
            Some(PrReviewer { name: login(&r.author), avatar: avatar(&r.author), state })
        })
        .collect();
    for request in Nodes::take(raw.review_requests) {
        let Some(who) = request.requested_reviewer else { continue };
        let Some(name) = who.login.or(who.name).filter(|n| !n.is_empty()) else { continue };
        let asked = PrReviewer { name, avatar: who.avatar_url, state: ReviewerState::Requested };
        match reviewers.iter_mut().find(|r| r.name == asked.name) {
            Some(existing) => *existing = asked,
            None => reviewers.push(asked),
        }
    }

    Ok(PrDetail {
        body: raw.body,
        created_at: raw.created_at,
        author_avatar: avatar(&raw.author),
        labels: Nodes::take(raw.labels)
            .into_iter()
            // GitHub's colour is bare hex; the issues page's labels carry `#`.
            .map(|l| crate::issues::IssueLabel { name: l.name, color: format!("#{}", l.color) })
            .collect(),
        reviewers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real capture: `gh api graphql` against a PR carrying a Vercel status
    /// context, two app-owned check runs, two bot comments, a review with a
    /// body, two bodyless review envelopes, and four inline threads — one of
    /// them resolved, two hanging on a line GitHub has since forgotten. Every
    /// avatar in it is one no `<login>.png` guess could have produced.
    const FIXTURE: &str = include_str!("fixtures/pr_graphql.json");

    fn parse() -> PullRequest {
        read_prs(FIXTURE).expect("fixture parses").pop().expect("one PR")
    }

    #[test]
    fn reads_both_check_shapes() {
        let pr = parse();
        assert_eq!(pr.checks.len(), 3);
        // `StatusContext` carries its name on `context`, `CheckRun` on `name`.
        assert!(pr.checks.iter().any(|c| c.name == "Vercel"));
        assert!(pr.checks.iter().any(|c| c.name == "Vercel Preview Comments"));
        assert!(pr.checks.iter().all(|c| c.state == CheckState::Success));
    }

    /// Both shapes hide the image in a different place — `avatarUrl` on a
    /// status context, `checkSuite.app.logoUrl` on a run — and a check with
    /// neither is what the panel falls back to a glyph for.
    #[test]
    fn every_check_carries_its_reporter_image() {
        let pr = parse();
        assert!(
            pr.checks.iter().all(|c| c.avatar.is_some()),
            "missing avatars: {:?}",
            pr.checks
        );
    }

    #[test]
    fn comment_and_review_authors_carry_images() {
        let pr = parse();
        assert!(pr.comments.iter().all(|c| c.avatar.is_some()));
    }

    #[test]
    fn merges_comments_and_reviews_oldest_first() {
        let pr = parse();
        // Two conversation comments and three reviews. The four inline threads
        // are on none of those rows — they hang off the review that left them.
        assert_eq!(pr.comments.len(), 5);
        assert_eq!(pr.comments[0].author, "vercel");
        assert_eq!(pr.comments[0].kind, CommentKind::Comment);
        assert!(pr.comments.iter().any(|c| c.kind == CommentKind::Reviewed));
        assert!(pr.comments.windows(2).all(|w| w[0].created_at <= w[1].created_at));
        // Nothing on the timeline itself is a file comment.
        assert!(pr.comments.iter().all(|c| c.path.is_none()));
    }

    /// Every inline thread sits under its own review, joined by the id its
    /// first comment carries. Standing on the timeline they read as ordinary
    /// comments and say nothing about which pass over the code produced them.
    #[test]
    fn inline_threads_hang_off_the_review_that_left_them() {
        let pr = parse();
        let threads: Vec<_> = pr.comments.iter().flat_map(|c| &c.replies).collect();

        assert_eq!(threads.len(), 4);
        assert!(threads.iter().all(|t| t.path.is_some()));
        assert_eq!(threads.iter().filter(|t| t.resolved).count(), 1);
        // Devin left two file comments in one pass, so both are on one row.
        let devin = pr
            .comments
            .iter()
            .find(|c| c.author == "devin-ai-integration")
            .expect("devin's review");
        assert_eq!(devin.replies.len(), 2);
        // A line GitHub still knows is appended; one it has forgotten leaves
        // the path standing alone.
        assert!(threads
            .iter()
            .any(|t| t.path.as_deref() == Some("apps/desktop/src/hooks/useRepo.ts:80")));
        assert!(threads.iter().any(|t| {
            t.path.as_deref() == Some("apps/desktop/src/components/changes/ChangesView.tsx")
        }));
    }

    /// A review that is nothing but file comments has an empty body, and it is
    /// the only row that names who left them.
    #[test]
    fn a_bodyless_review_holding_threads_is_kept() {
        let pr = parse();
        let envelopes: Vec<_> = pr
            .comments
            .iter()
            .filter(|c| c.body.trim().is_empty() && !c.replies.is_empty())
            .collect();

        assert_eq!(envelopes.len(), 2);
        assert!(envelopes.iter().all(|e| e.author == "greptile-apps"));
    }

    /// A thread's later comments are replies inside it, not rows of their own.
    /// No capture holds one yet, so this pins the shape.
    #[test]
    fn a_threads_later_comments_are_replies() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,
            "reviews":{"nodes":[{"id":"R1","author":{"login":"bot"},"body":"",
              "state":"COMMENTED","submittedAt":"2026-01-01T00:00:00Z"}]},
            "reviewThreads":{"nodes":[
            {"isResolved":false,"path":"src/main.rs","line":12,"comments":{"nodes":[
              {"author":{"login":"bot"},"body":"this leaks","createdAt":"2026-01-01T00:00:00Z",
               "pullRequestReview":{"id":"R1"}},
              {"author":{"login":"me"},"body":"fixed","createdAt":"2026-01-01T00:05:00Z",
               "pullRequestReview":{"id":"R1"}}]}}]}}]}}}}"#;
        let prs = read_prs(out).expect("thread parses");

        assert_eq!(prs[0].comments.len(), 1);
        let thread = &prs[0].comments[0].replies[0];
        assert_eq!(thread.author, "bot");
        assert_eq!(thread.path.as_deref(), Some("src/main.rs:12"));
        assert_eq!(thread.replies.len(), 1);
        assert_eq!(thread.replies[0].author, "me");
        // The row sorts by what opened the thread, not by its last reply.
        assert_eq!(thread.created_at, "2026-01-01T00:00:00Z");
    }

    /// A thread whose review is out of reach still belongs on the timeline —
    /// it reads as its own note, which is what it is with nothing to hang off.
    #[test]
    fn a_thread_with_no_review_of_its_own_stands_alone() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,"reviewThreads":{"nodes":[
            {"path":"src/main.rs","line":3,"comments":{"nodes":[
              {"author":{"login":"bot"},"body":"look here","createdAt":"2026-01-01T00:00:00Z"}]}}]}}]}}}}"#;
        let prs = read_prs(out).expect("orphan thread parses");

        assert_eq!(prs[0].comments.len(), 1);
        assert_eq!(prs[0].comments[0].path.as_deref(), Some("src/main.rs:3"));
    }

    /// Every comment on a thread can be deleted, and what is left is a file
    /// path rather than anything to draw.
    #[test]
    fn an_empty_thread_draws_no_row() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,"reviewThreads":{"nodes":[
            {"path":"src/main.rs","comments":{"nodes":[]}}]}}]}}}}"#;
        assert!(read_prs(out).expect("empty thread parses")[0].comments.is_empty());
    }

    /// GraphQL sends `null` where the repo requires no review, and an empty
    /// badge is worse than none.
    #[test]
    fn an_absent_review_decision_is_none() {
        assert!(parse().review_decision.is_none());
    }

    /// GraphQL reports a failed query with a 200 and an `errors` array, so a
    /// zero exit proves nothing — read as success this returns no PRs and the
    /// panel says the branch has none.
    #[test]
    fn a_graphql_error_is_an_error() {
        let out = r#"{"data":null,"errors":[{"message":"Could not resolve to a Repository."}]}"#;
        assert_eq!(
            read_prs(out).unwrap_err(),
            "Could not resolve to a Repository."
        );
    }

    /// Null connections are the shape a PR with no checks, no comments and no
    /// threads arrives in, and they must not fail the response.
    #[test]
    fn null_connections_read_as_empty() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[
            {"number":7,"comments":{"nodes":null},"reviews":null,"reviewThreads":{"nodes":null},
             "commits":{"nodes":[]}}]}}}}"#;
        let prs = read_prs(out).expect("nulls parse");
        assert!(prs[0].checks.is_empty() && prs[0].comments.is_empty());
    }

    /// An unmodelled rollup entry costs its own row and nothing else.
    #[test]
    fn an_unknown_check_shape_is_dropped() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,
            "commits":{"nodes":[{"commit":{"statusCheckRollup":{"contexts":{"nodes":[
              {"__typename":"SomethingNew","name":"x"},
              {"__typename":"StatusContext","context":"CI","state":"PENDING"}]}}}}]}}]}}}}"#;
        let prs = read_prs(out).expect("unknown shape parses");
        assert_eq!(prs[0].checks.len(), 1);
        assert_eq!(prs[0].checks[0].state, CheckState::Pending);
    }

    /// A running check has a null conclusion, and reading that as terminal
    /// would draw it as finished.
    #[test]
    fn a_running_check_is_pending() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,
            "commits":{"nodes":[{"commit":{"statusCheckRollup":{"contexts":{"nodes":[
              {"__typename":"CheckRun","name":"build","status":"IN_PROGRESS",
               "conclusion":null}]}}}}]}}]}}}}"#;
        let prs = read_prs(out).expect("running check parses");
        assert_eq!(prs[0].checks[0].state, CheckState::Pending);
    }

    /// The envelope GitHub wraps inline file comments in carries no body.
    #[test]
    fn a_bodyless_review_is_dropped_unless_it_approves() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,"reviews":{"nodes":[
            {"author":{"login":"a"},"body":"","state":"COMMENTED"},
            {"author":{"login":"b"},"body":"","state":"APPROVED"}]}}]}}}}"#;
        let prs = read_prs(out).expect("reviews parse");
        assert_eq!(prs[0].comments.len(), 1);
        assert_eq!(prs[0].comments[0].kind, CommentKind::Approved);
    }

    /// An open PR outranks a newer settled one: reopening an old branch must
    /// not show the reader the PR they already landed.
    #[test]
    fn open_prs_sort_ahead_of_settled_ones() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[
            {"number":9,"state":"MERGED"},{"number":3,"state":"OPEN"},
            {"number":7,"state":"CLOSED"},{"number":5,"state":"OPEN"}]}}}}"#;
        let prs = read_prs(out).expect("list parses");
        assert_eq!(
            prs.iter().map(|p| p.number).collect::<Vec<_>>(),
            vec![5, 3, 9, 7]
        );
    }

    /// `gh`'s own sentences, captured live. A missing CLI is our message, not
    /// `gh`'s, since a binary that does not exist writes no stderr.
    #[test]
    fn gh_failures_classify_by_what_the_reader_has_to_do() {
        assert!(matches!(
            unavailable(format!("{NO_CLI} Install it to see pull requests here.")),
            PrUnavailable::NoCli
        ));
        assert!(matches!(
            unavailable(
                "To get started with GitHub CLI, please run:  gh auth login".to_string()
            ),
            PrUnavailable::NotAuthenticated
        ));
        assert!(matches!(
            unavailable(
                "failed to run git: fatal: not a git repository (or any of the parent \
                 directories): .git"
                    .to_string()
            ),
            PrUnavailable::NoRemote
        ));
    }

    /// A reworded message must still reach the reader rather than being
    /// swallowed as one of the known cases.
    #[test]
    fn an_unrecognised_failure_keeps_its_text() {
        match unavailable("GraphQL: API rate limit exceeded".to_string()) {
            PrUnavailable::Other(m) => assert!(m.contains("rate limit")),
            other => panic!("classified as {other:?}"),
        }
    }

    #[test]
    fn diff_counts_come_through() {
        let pr = parse();
        assert_eq!((pr.additions, pr.deletions, pr.changed_files), (2155, 66, 22));
    }

    /// The connections are read together, and the open one is not a filter
    /// on the other: a merged PR and an open one on the same branch both
    /// come back, open first, whichever alias each arrived under.
    #[test]
    fn open_and_settled_connections_are_both_read() {
        let out = r#"{"data":{"repository":{
          "open":{"nodes":[{"number":9,"headRefName":"fix/thing","state":"OPEN"}]},
          "settled":{"nodes":[{"number":7,"headRefName":"fix/thing","state":"MERGED"}]}}}}"#;
        let numbers: Vec<u64> = read_prs(out).unwrap().iter().map(|pr| pr.number).collect();
        assert_eq!(numbers, vec![9, 7]);
    }

    /// `headRefName` outlives the branch — a merged PR goes on naming the one
    /// it came from — so only `headRef` going null says the ref is gone.
    /// Verified against the live API: deleting the branch flipped `headRef` to
    /// null and left `headRefName` exactly as it was.
    #[test]
    fn head_ref_says_whether_the_branch_is_still_there() {
        let out = |head_ref: &str| {
            format!(
                r#"{{"data":{{"repository":{{"open":{{"nodes":[
                  {{"number":1,"headRefName":"fix/thing","headRef":{head_ref}}}]}}}}}}}}"#
            )
        };

        let live = read_prs(&out(r#"{"name":"fix/thing"}"#)).expect("parses");
        assert!(live[0].head_ref_exists);
        assert_eq!(live[0].head_ref_name, "fix/thing");
        // Absent from this payload, so it reads as a fork and draws no button.
        assert!(live[0].is_cross_repository);

        let deleted = read_prs(&out("null")).expect("parses");
        assert!(!deleted[0].head_ref_exists);
        // The name survives, which is what lets the row go on naming it.
        assert_eq!(deleted[0].head_ref_name, "fix/thing");
    }

    /// A fork's head is reported bare — `feature`, not `alice/dray:feature` —
    /// so joining it to this repo's slug addresses *our* `feature` and deletes
    /// the wrong branch while the fork's survives. Verified against the live
    /// API on a real cross-repo PR (`cli/cli#13807`): `headRefName` came back
    /// as a plain branch name with `headRepository` naming the fork, and
    /// `headRef` non-null, so nothing else here would have stopped it.
    #[test]
    fn a_fork_branch_is_not_ours_to_delete() {
        let out = r#"{"headRefName":"feature","isCrossRepository":true}"#;
        let err = head_ref_to_delete(out).expect_err("a fork branch is refused");
        assert!(err.contains("fork"), "{err}");
    }

    #[test]
    fn pr_detail_reads_labels_and_reviewers() {
        // A real capture: two labels, a review request whose reviewer GitHub
        // hides from this viewer (null), one to a person, and a bot's review.
        let detail = read_pr_detail(include_str!("fixtures/pr_detail.json")).expect("parses");
        assert!(!detail.body.is_empty());
        assert_eq!(detail.created_at, "2026-11-20T01:54:00Z");
        assert!(detail.author_avatar.is_some());
        let labels: Vec<_> = detail.labels.iter().map(|l| (l.name.as_str(), l.color.as_str())).collect();
        assert_eq!(labels, [("external", "#2700AF"), ("ready-for-review", "#39d965")]);
        let reviewers: Vec<_> = detail.reviewers.iter().map(|r| (r.name.as_str(), r.state)).collect();
        assert_eq!(
            reviewers,
            [("copilot-pull-request-reviewer", ReviewerState::Commented), ("sergiou87", ReviewerState::Requested)]
        );
    }

    #[test]
    fn a_re_request_replaces_the_earlier_verdict() {
        let out = r#"{"data":{"repository":{"pullRequest":{"body":"","createdAt":"",
            "reviewRequests":{"nodes":[{"requestedReviewer":{"__typename":"Team","name":"core","avatarUrl":null}},
                                       {"requestedReviewer":{"__typename":"User","login":"ann","avatarUrl":null}}]},
            "latestReviews":{"nodes":[{"state":"APPROVED","author":{"login":"ann"}},
                                      {"state":"DISMISSED","author":{"login":"bob"}},
                                      {"state":"PENDING","author":{"login":"cy"}}]}}}}}"#;
        let detail = read_pr_detail(out).expect("parses");
        let reviewers: Vec<_> = detail.reviewers.iter().map(|r| (r.name.as_str(), r.state)).collect();
        assert_eq!(reviewers, [("ann", ReviewerState::Requested), ("core", ReviewerState::Requested)]);
    }

    #[test]
    fn a_missing_pr_detail_is_an_error() {
        assert!(read_pr_detail(r#"{"data":{"repository":{"pullRequest":null}}}"#).is_err());
    }

    /// Both halves fail closed. An answer we could not parse, or one missing
    /// the flag, must not reach a delete — this is the one irreversible thing
    /// on the pane, and "we could not tell" is not permission.
    #[test]
    fn an_unreadable_answer_is_refused_rather_than_guessed() {
        for out in [
            r#"{"headRefName":"feature"}"#,
            r#"{"headRefName":"feature","isCrossRepository":null}"#,
            r#"{"isCrossRepository":false}"#,
            r#"{"headRefName":"","isCrossRepository":false}"#,
            "not json at all",
        ] {
            assert!(head_ref_to_delete(out).is_err(), "should refuse: {out}");
        }
    }

    /// The name comes back from the PR rather than from the caller, so what is
    /// deleted is what GitHub says the head is.
    #[test]
    fn a_same_repo_branch_resolves_to_its_own_name() {
        let out = r#"{"headRefName":"fix/slash","isCrossRepository":false}"#;
        assert_eq!(head_ref_to_delete(out).unwrap(), "fix/slash");
    }

    /// A ref may hold what a URL reads as syntax, and the request must still
    /// name that ref and no shorter one.
    #[test]
    fn a_branch_name_survives_being_a_url_path() {
        assert_eq!(ref_path("fix/slash"), "fix/slash");
        assert_eq!(ref_path("release#hotfix"), "release%23hotfix");
        assert_eq!(ref_path("a?b%c d"), "a%3Fb%25c%20d");
        assert_eq!(ref_path("naïve"), "na%C3%AFve");
    }

    /// Absence has to read as *gone*, not as there. The button is the one
    /// destructive thing on this pane, and a shape we failed to get back would
    /// otherwise draw it over a branch that may not exist — a click answered
    /// with a 422. Under-offering costs a trip to GitHub; over-offering costs
    /// an error on work already landed.
    #[test]
    fn a_missing_head_ref_field_reads_as_gone() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[
            {"number":1,"headRefName":"fix/thing"}]}}}}"#;
        let prs = read_prs(out).expect("parses");
        assert!(!prs[0].head_ref_exists);
    }

    /// The sidebar's query carries the branch and the draft flag, and a draft
    /// is an open PR — reading it as anything else leaves the row unmarked for
    /// exactly the PR that has just been opened.
    #[test]
    fn pr_marks_carry_their_branch_and_draft_flag() {
        let out = r#"{"data":{"repository":{
            "open":{"nodes":[
              {"number":9,"headRefName":"worktree-calm-navy-beacon","isDraft":true},
              {"number":8,"headRefName":"fix/thing","isDraft":false}]},
            "merged":{"nodes":[]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");
        assert_eq!(prs.len(), 2);
        assert_eq!(prs[0].head_ref_name, "worktree-calm-navy-beacon");
        assert!(prs[0].is_draft);
        assert!(!prs[1].is_draft);
    }

    /// The merge fields ride the open half alone, so the merged half answers
    /// `None` for them. The frontend has to read that as *not knowing* rather
    /// than as nothing standing in the way — a merged mark reporting itself
    /// ready to merge would raise a card for work that already landed.
    #[test]
    fn pr_marks_carry_merge_state_on_the_open_half_only() {
        let out = r#"{"data":{"repository":{
            "open":{"nodes":[
              {"number":9,"headRefName":"fix/live","isDraft":false,
               "mergeable":"MERGEABLE","mergeStateStatus":"CLEAN","reviewDecision":"CHANGES_REQUESTED"}]},
            "merged":{"nodes":[{"number":4,"headRefName":"fix/landed","isDraft":false}]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");
        assert_eq!(prs[0].mergeable.as_deref(), Some("MERGEABLE"));
        assert_eq!(prs[0].review_decision.as_deref(), Some("CHANGES_REQUESTED"));
        assert_eq!(prs[1].review_decision, None);
        assert_eq!(prs[0].merge_state_status.as_deref(), Some("CLEAN"));
        assert_eq!(prs[1].mergeable, None);
        assert_eq!(prs[1].merge_state_status, None);
    }

    /// The search reads each PR as the marks do, with its repo; an empty node
    /// is skipped, and the viewer's orgs come along.
    #[test]
    fn a_search_lists_prs_across_repos() {
        let out = r#"{"data":{"viewer":{"login":"me","organizations":{"nodes":[{"login":"acme"}]}},
            "search":{"nodes":[
              {"number":9,"url":"https://github.com/acme/app/pull/9","headRefName":"fix","isDraft":false,
               "title":"Fix","updatedAt":"2026-11-20T11:04:51Z","isCrossRepository":false,"viewerDidAuthor":true,
               "author":{"login":"me"},"repository":{"nameWithOwner":"acme/app"},
               "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE","contexts":{"totalCount":2}}}}]}},
              {}]}}}"#;
        let found = read_pr_search(out).expect("parses");
        assert_eq!(found.viewer, "me");
        assert_eq!(found.orgs, ["acme"]);
        assert_eq!(found.prs.len(), 1);
        assert_eq!(found.prs[0].repo, "acme/app");
        assert!(!found.prs[0].owner_is_org, "no owner type read as a person");
        assert_eq!(found.prs[0].mark.listing.as_ref().map(|l| l.title.as_str()), Some("Fix"));
        assert!(matches!(found.prs[0].mark.checks_state, PrChecksState::Failing));
        assert!(read_pr_search(r#"{"errors":[{"message":"bad"}]}"#).is_err());
    }

    /// The listing is spliced into the open half and nowhere else, and only
    /// when asked: a placeholder left in or doubled is a query GitHub refuses.
    #[test]
    fn the_listing_rides_the_marks_query_only_when_asked() {
        assert_eq!(QUERY_MARKS.matches("$LISTING").count(), 1);
        let open_half = QUERY_MARKS.split("merged:").next().unwrap();
        assert!(open_half.contains("$LISTING"));
        let without = QUERY_MARKS.replace("$LISTING", "");
        assert!(!without.contains("viewerDidAuthor") && !without.contains("title"));
        assert!(QUERY_MARKS.replace("$LISTING", LISTING).contains("viewerLatestReviewRequest{id}"));
    }

    /// The pull requests page's row rides the open half; the merged half and
    /// an answer from before the page carry none.
    #[test]
    fn open_pr_marks_carry_a_listing() {
        let out = r#"{"data":{"repository":{
            "open":{"nodes":[
              {"number":9,"headRefName":"fix/live","isDraft":false,"title":"Fix it",
               "updatedAt":"2026-11-20T11:04:51Z","additions":12,"deletions":3,
               "isCrossRepository":false,"viewerDidAuthor":true,
               "viewerLatestReviewRequest":{"id":"RR_1"},
               "author":{"login":"ada","avatarUrl":"https://a/ada.png"},
               "comments":{"totalCount":2},"reviewThreads":{"totalCount":3}},
              {"number":8,"headRefName":"fork","isDraft":false,"title":"From a fork",
               "viewerLatestReviewRequest":null,"author":null}]},
            "merged":{"nodes":[{"number":4,"headRefName":"fix/landed","isDraft":false}]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");

        let listing = prs[0].listing.as_ref().expect("open half lists");
        assert_eq!(listing.title, "Fix it");
        assert_eq!(listing.author, "ada");
        assert_eq!(listing.author_avatar.as_deref(), Some("https://a/ada.png"));
        assert_eq!((listing.additions, listing.deletions), (12, 3));
        assert_eq!(listing.comment_count, 5);
        assert!(!listing.is_cross_repository);
        assert!(listing.viewer_did_author && listing.review_requested);

        let fork = prs[1].listing.as_ref().expect("open half lists");
        assert!(fork.is_cross_repository, "unknown reads as a fork");
        assert!(!fork.review_requested && !fork.viewer_did_author);
        assert_eq!(fork.comment_count, 0);

        assert!(prs[2].listing.is_none());
    }

    /// Every timeline row carries its node id, and a review links to itself
    /// rather than to the PR — the page picks rows by one and quotes the other.
    #[test]
    fn comments_carry_ids_and_reviews_their_own_url() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[{"number":7,"url":"https://github.com/o/r/pull/7",
            "comments":{"nodes":[{"id":"IC_1","author":{"login":"a"},"body":"hi","createdAt":"1",
              "url":"https://github.com/o/r/pull/7#issuecomment-1"}]},
            "reviews":{"nodes":[
              {"id":"PRR_1","url":"https://github.com/o/r/pull/7#pullrequestreview-1","author":{"login":"b"},
               "body":"looks off","submittedAt":"2","state":"CHANGES_REQUESTED"},
              {"id":"PRR_2","author":{"login":"c"},"body":"old server","submittedAt":"3","state":"COMMENTED"}]},
            "reviewThreads":{"nodes":[{"isResolved":false,"path":"a.rs","line":4,"comments":{"nodes":[
              {"id":"PRRC_1","author":{"login":"b"},"body":"here","createdAt":"2",
               "url":"https://github.com/o/r/pull/7#discussion_r1","pullRequestReview":{"id":"PRR_1"}},
              {"id":"PRRC_2","author":{"login":"a"},"body":"done","createdAt":"4",
               "url":"https://github.com/o/r/pull/7#discussion_r2","pullRequestReview":{"id":"PRR_9"}}]}}]}}]}}}}"#;
        let pr = read_prs(out).expect("parses").pop().expect("one PR");
        let ids: Vec<&str> = pr.comments.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["IC_1", "PRR_1", "PRR_2"]);

        let review = &pr.comments[1];
        assert_eq!(review.url, "https://github.com/o/r/pull/7#pullrequestreview-1");
        assert_eq!(review.replies[0].id, "PRRC_1");
        assert_eq!(review.replies[0].replies[0].id, "PRRC_2");
        assert_eq!(pr.comments[2].url, "https://github.com/o/r/pull/7", "no url falls back to the PR's");
    }

    /// State comes from which connection answered, not from a field — see
    /// [`PrMarkState`]. Both halves reach the caller in one list.
    #[test]
    fn pr_marks_state_comes_from_the_connection() {
        let out = r#"{"data":{"repository":{
            "open":{"nodes":[{"number":9,"headRefName":"fix/live","isDraft":false}]},
            "merged":{"nodes":[{"number":4,"headRefName":"fix/landed","isDraft":false}]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");
        assert_eq!(prs.len(), 2);
        assert_eq!(prs[0].state, PrMarkState::Open);
        assert_eq!(prs[1].state, PrMarkState::Merged);
        assert_eq!(prs[1].head_ref_name, "fix/landed");
    }

    /// The row draws three things off five wire values, and each fold is one
    /// somebody could reasonably get backwards: a settled rollup read as
    /// running leaves the row spinning forever, and a running one read as
    /// failing paints it red before CI has said anything.
    #[test]
    fn the_rollup_folds_into_the_three_states_a_row_draws() {
        let mark = |rollup: &str| {
            let out = format!(
                r#"{{"data":{{"repository":{{"open":{{"nodes":[
                  {{"number":9,"headRefName":"b","isDraft":false,
                    "commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{rollup}}}}}]}}}}]}},
                  "merged":{{"nodes":[]}}}}}}}}"#
            );
            read_pr_marks(&out).expect("pr marks parse").remove(0).checks_state
        };

        assert_eq!(mark(r#"{"state":"PENDING"}"#), PrChecksState::Running);
        // A required check that has not reported yet is a wait, not a verdict.
        assert_eq!(mark(r#"{"state":"EXPECTED"}"#), PrChecksState::Running);
        assert_eq!(mark(r#"{"state":"FAILURE"}"#), PrChecksState::Failing);
        // A check that could not run is one that has not passed.
        assert_eq!(mark(r#"{"state":"ERROR"}"#), PrChecksState::Failing);
        // Passing says nothing, and neither does no CI at all — most repos.
        assert_eq!(mark(r#"{"state":"SUCCESS"}"#), PrChecksState::Clear);
        assert_eq!(mark("null"), PrChecksState::Clear);
        // A word GitHub adds later must show nothing, not paint the row red.
        assert_eq!(mark(r#"{"state":"SOMETHING_NEW"}"#), PrChecksState::Clear);
    }

    /// The merged half is asked for no commits, so the field is absent rather
    /// than empty — and absent must not fail the line the open half rode in on.
    #[test]
    fn a_mark_with_no_commits_asked_for_still_parses() {
        let out = r#"{"data":{"repository":{
            "open":{"nodes":[]},
            "merged":{"nodes":[{"number":4,"headRefName":"b","isDraft":false}]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");
        assert_eq!(prs[0].checks_state, PrChecksState::Clear);
        assert_eq!(prs[0].check_count, None);
        assert_eq!(prs[0].head_oid, None);
    }

    /// The merge card waits on these: a tip no check has reached yet reads as
    /// zero, not as unknown, and a push is told by its sha.
    #[test]
    fn open_marks_carry_their_tip_and_check_count() {
        let out = r#"{"data":{"repository":{"open":{"nodes":[
            {"number":1,"headRefName":"a","headRefOid":"abc","isDraft":false,
             "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"SUCCESS","contexts":{"totalCount":3}}}}]}},
            {"number":2,"headRefName":"b","headRefOid":"def","isDraft":false,
             "commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}}
        ]},"merged":{"nodes":[]}}}}"#;
        let prs = read_pr_marks(out).expect("pr marks parse");
        assert_eq!((prs[0].head_oid.as_deref(), prs[0].check_count), (Some("abc"), Some(3)));
        assert_eq!((prs[1].head_oid.as_deref(), prs[1].check_count), (Some("def"), Some(0)));
    }

    /// Same 200-with-errors trap the branch query has: a zero exit code proves
    /// nothing, and reading it as success marks every row as PR-less.
    #[test]
    fn a_pr_mark_query_error_is_an_error() {
        let out = r#"{"data":null,"errors":[{"message":"Could not resolve to a Repository"}]}"#;
        assert!(read_pr_marks(out).is_err());
    }

    /// A repo with nothing on one side answers a null connection, not an empty
    /// one — on each half independently.
    #[test]
    fn no_pr_marks_reads_as_empty() {
        let out = r#"{"data":{"repository":{"open":{"nodes":null},"merged":{"nodes":null}}}}"#;
        assert!(read_pr_marks(out).expect("null connections parse").is_empty());
    }

    #[test]
    fn merge_methods_map_to_gh_flags() {
        assert_eq!(MergeMethod::Squash.flag(), "--squash");
        assert_eq!(MergeMethod::Rebase.flag(), "--rebase");
        assert_eq!(MergeMethod::Merge.flag(), "--merge");
    }

    #[test]
    fn a_pr_url_names_its_repo() {
        assert_eq!(slug_from_pr_url("https://github.com/monorepo-labs/dray/pull/954").as_deref(), Some("monorepo-labs/dray"));
        assert_eq!(slug_from_pr_url("https://github.com/monorepo-labs/dray/issues/9"), None);
        assert_eq!(slug_from_pr_url("not a url"), None);
    }

    #[test]
    fn a_slug_cwd_is_told_from_a_path() {
        assert_eq!(slug_of("github:monorepo-labs/dray"), Some("monorepo-labs/dray"));
        assert_eq!(slug_of("/github:monorepo-labs/dray"), Some("monorepo-labs/dray"));
        assert_eq!(slug_of("/home/me/dray"), None);
        assert_eq!(slug_of("github:nothing"), None);
    }

    /// Write access merges; read and triage do not; no permissions at all is
    /// a token that cannot see them, which is not a yes.
    #[test]
    fn merge_access_needs_write() {
        let perms = |push: bool, maintain: bool, admin: bool| {
            format!(r#"{{"admin":{admin},"maintain":{maintain},"push":{push},"triage":true,"pull":true}}"#)
        };
        assert_eq!(can_merge_from(&perms(true, false, false)), Some(true));
        assert_eq!(can_merge_from(&perms(false, true, false)), Some(true));
        assert_eq!(can_merge_from(&perms(false, false, true)), Some(true));
        assert_eq!(can_merge_from(&perms(false, false, false)), Some(false));
        assert_eq!(can_merge_from("{}\n"), Some(false));
        assert_eq!(can_merge_from(""), None);
    }

    /// An enterprise slug carries its host; a github.com one none.
    #[test]
    fn api_target_reads_the_host() {
        assert_eq!(api_target("acme/app"), (None, "repos/acme/app".to_string()));
        assert_eq!(api_target("git.corp.example/acme/app"), (Some("git.corp.example"), "repos/acme/app".to_string()));
    }

    /// The round trip a merged task's settle rests on (`bots::note_seen_merge`,
    /// `stalls::remote_with_pr`): a PR's URL to its slug, the slug to the key
    /// it is read through, and the key back to the slug.
    #[test]
    fn a_pr_url_round_trips_through_its_key_on_either_forge() {
        let gitlab = "https://gitlab.example.com/acme/platform/app/-/merge_requests/7";
        let slug = slug_from_pr_url(gitlab).unwrap();
        assert_eq!(slug, "gitlab:gitlab.example.com/acme/platform/app");
        assert_eq!(slug_key(&slug), slug, "a GitLab key is never prefixed again");
        assert_eq!(key_slug(&slug_key(&slug)).as_deref(), Some(slug.as_str()));
        assert_eq!(key_slug(&format!("/{slug}")).as_deref(), Some(slug.as_str()));
        let github = slug_from_pr_url("https://github.com/acme/app/pull/7").unwrap();
        assert_eq!(slug_key(&github), "github:acme/app");
        assert_eq!(key_slug(&slug_key(&github)).as_deref(), Some("acme/app"));
        assert_eq!(key_slug("/Users/me/app"), None);
    }

    fn searched(repo: &str, url: &str, updated_at: &str) -> SearchedPr {
        let mark = serde_json::from_value(serde_json::json!({
            "number": 1, "url": url, "headRefName": "b", "isDraft": false, "state": "OPEN",
            "checksState": "CLEAR", "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
            "listing": {"title": "t", "author": "a", "authorAvatar": null, "updatedAt": updated_at,
                        "additions": 0, "deletions": 0, "commentCount": 0, "isCrossRepository": false,
                        "viewerDidAuthor": true, "reviewRequested": false}
        }))
        .unwrap();
        SearchedPr { repo: repo.into(), owner_is_org: false, mark }
    }

    fn gitlab_found(groups: &[&str]) -> crate::gitlab::Searched {
        crate::gitlab::Searched {
            prs: groups
                .iter()
                .map(|g| searched(&format!("gitlab:gitlab.com/{g}/p"), &format!("https://gitlab.com/{g}/p/-/merge_requests/1"), "2026-12-11T10:00:00Z"))
                .collect(),
            failed: vec![("gitlab.example.com".into(), "500 Internal Server Error".into())],
        }
    }

    #[test]
    fn merge_requests_list_beside_pull_requests_newest_first() {
        let github = PrSearch {
            viewer: "me".into(),
            orgs: vec![],
            prs: vec![
                searched("acme/new", "https://github.com/acme/new/pull/1", "2026-12-11T11:00:00Z"),
                searched("acme/old", "https://github.com/acme/old/pull/1", "2026-12-10T09:00:00Z"),
            ],
            failed: vec![],
        };
        let found = merge_searches(Ok(github), gitlab_found(&["Group"]), None).unwrap();
        let repos: Vec<_> = found.prs.iter().map(|p| p.repo.as_str()).collect();
        assert_eq!(repos, ["acme/new", "gitlab:gitlab.com/Group/p", "acme/old"]);
        assert_eq!(found.failed[0].host, "gitlab.example.com");

        // An owner narrows GitLab by its top-level group, case aside; GitHub
        // narrowed its own half already.
        let none = PrSearch { viewer: "me".into(), orgs: vec![], prs: vec![], failed: vec![] };
        let found = merge_searches(Ok(none), gitlab_found(&["group", "other"]), Some("GROUP")).unwrap();
        assert_eq!(found.prs.len(), 1);
    }

    #[test]
    fn github_failing_is_the_error_only_where_gitlab_lists_nothing() {
        let empty = crate::gitlab::Searched::default();
        assert!(matches!(merge_searches(Err(PrUnavailable::NoCli), empty, None), Err(PrUnavailable::NoCli)));

        // No gh, or a logged-out one, is quiet once merge requests list.
        let found = merge_searches(Err(PrUnavailable::NotAuthenticated), gitlab_found(&["g"]), None).unwrap();
        assert_eq!((found.prs.len(), found.failed.len()), (1, 1));

        let found = merge_searches(Err(PrUnavailable::Other("rate limited".into())), gitlab_found(&["g"]), None).unwrap();
        assert_eq!((found.failed[0].host.as_str(), found.failed[0].detail.as_str()), ("github.com", "rate limited"));
    }
}
