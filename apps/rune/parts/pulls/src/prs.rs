//! What the page needs of `lib/pr.ts`, and the wire's pull request types as it
//! reads them. `crates/prs` is where these belong; it is still empty.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use ui_base::dray_core::github::{PrChecksState, PrMark, PrMarkState};
use ui_base::dray_core::store::SessionIndexItem;
use ui_base::{Value, error_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentKind {
    Comment,
    Approved,
    ChangesRequested,
    Reviewed,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrComment {
    /// Empty from a server older than ids.
    #[serde(default)]
    pub id: String,
    pub author: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub url: String,
    pub kind: CommentKind,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub replies: Vec<PrComment>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub head_ref_name: String,
    #[serde(default)]
    pub base_ref_name: String,
    #[serde(default)]
    pub mergeable: Option<String>,
    #[serde(default)]
    pub merge_state_status: Option<String>,
    #[serde(default)]
    pub review_decision: Option<String>,
    #[serde(default)]
    pub is_draft: bool,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default)]
    pub comments: Vec<PrComment>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Check {
    pub state: String,
}

/// Why a read has nothing to show.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum Unavailable {
    NoCli,
    NotAuthenticated,
    NoRemote,
    NoGlab,
    GlabNotAuthenticated(String),
    Other(String),
}

impl Unavailable {
    /// Reads a command's refusal, whatever shape it came in.
    pub fn of(error: &Value) -> Unavailable {
        serde_json::from_value(error.clone()).unwrap_or_else(|_| Unavailable::Other(error_text(error)))
    }

    /// `gh` or `glab` missing or logged out, which the reader can put right.
    pub fn cli_missing(&self) -> bool {
        !matches!(self, Unavailable::NoRemote | Unavailable::Other(_))
    }

    pub fn gitlab(&self) -> bool {
        matches!(self, Unavailable::NoGlab | Unavailable::GlabNotAuthenticated(_))
    }

    /// Nothing another try would change.
    pub fn gave_up(&self) -> bool {
        matches!(self, Unavailable::NoCli | Unavailable::NoGlab | Unavailable::NoRemote)
    }
}

/// The command that puts a missing CLI right, on this machine.
pub fn cli_fix_command(error: &Unavailable, os: &str) -> Option<String> {
    match error {
        Unavailable::GlabNotAuthenticated(host) if host.is_empty() => Some("glab auth login".into()),
        Unavailable::GlabNotAuthenticated(host) => Some(format!("glab auth login -h {host}")),
        Unavailable::NotAuthenticated => Some("gh auth login".into()),
        Unavailable::NoGlab => Some(
            match os {
                "windows" => "winget install glab.glab",
                "linux" => "sudo snap install glab",
                _ => "brew install glab",
            }
            .into(),
        ),
        Unavailable::NoCli => match os {
            "windows" => Some("winget install GitHub.cli".into()),
            "linux" => None,
            _ => Some("brew install gh".into()),
        },
        Unavailable::NoRemote | Unavailable::Other(_) => None,
    }
}

/// `gh` in no Linux distro is one command, so the page sends the reader here.
pub const GH_LINUX_PAGE: &str = "https://github.com/cli/cli/blob/trunk/docs/install_linux.md";

/// The branch a session's work landed on, off its record alone.
pub fn session_branch(item: &SessionIndexItem) -> Option<String> {
    if item.worktree_removed || (item.in_place && item.archived) {
        return item.branch.clone();
    }
    let own = || item.worktree_name.as_ref().map(|n| format!("worktree-{n}"));
    item.branch.clone().or_else(own)
}

/// A GitLab merge request's host and project path, or `None` for any other address.
pub fn merge_request_project(url: &str) -> Option<(String, String)> {
    static AT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^https?://([^/]+)/(.+?)/-/merge_requests/\d+").expect("a fixed pattern"));
    let found = AT.captures(url)?;
    Some((found[1].to_lowercase(), found[2].to_string()))
}

fn pull_request(url: &str) -> Option<(String, String, String)> {
    static AT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^https?://([^/]+)/([^/]+)/([^/]+)/pull/\d+").expect("a fixed pattern"));
    let found = AT.captures(url)?;
    Some((found[1].into(), found[2].into(), found[3].into()))
}

/// The slug a repo is read by: `owner/name`, `host/owner/name` off github.com,
/// `gitlab:host/path` on GitLab.
pub fn pr_repo_slug(url: &str) -> Option<String> {
    if let Some((host, path)) = merge_request_project(url) {
        return Some(format!("gitlab:{host}/{path}"));
    }
    let (host, owner, name) = pull_request(url)?;
    Some(if host.eq_ignore_ascii_case("github.com") {
        format!("{owner}/{name}")
    } else {
        format!("{host}/{owner}/{name}")
    })
}

pub fn slug_key(slug: &str) -> String {
    if slug.starts_with("gitlab:") {
        slug.into()
    } else {
        format!("github:{slug}")
    }
}

/// The slug a marks key holds. `None` for a checkout's path.
pub fn slug_of(key: &str) -> Option<&str> {
    key.strip_prefix("github:")
        .or_else(|| key.starts_with("gitlab:").then_some(key))
}

/// The repo a read's marks are of, `host/owner/name` in lower case.
pub fn marks_repo(prs: &[PrMark]) -> Option<String> {
    let url = &prs.first()?.url;
    if let Some((host, path)) = merge_request_project(url) {
        let host = host.split(':').next().unwrap_or_default();
        return Some(format!("{host}/{path}").to_lowercase());
    }
    let (host, owner, name) = pull_request(url)?;
    Some(format!("{host}/{owner}/{name}").to_lowercase())
}

/// The one pull request of several on a branch that its mark speaks for: an
/// open one, then a draft, then a merged one, the first of its kind.
fn picked_mark<T>(prs: impl Iterator<Item = T>, of: impl Fn(&T) -> (bool, bool)) -> Option<T> {
    prs.min_by_key(|pr| match of(pr) {
        (true, false) => 0,
        (true, true) => 1,
        (false, _) => 2,
    })
}

/// The mark `branch` draws.
pub fn branch_mark<'a>(marks: &'a [PrMark], branch: &str) -> Option<&'a PrMark> {
    let own = marks.iter().filter(|m| m.head_ref_name == branch);
    picked_mark(own, |m| (m.state == PrMarkState::Open, m.is_draft))
}

/// What of a mark a row or a notice reads, checks aside.
fn said(m: &PrMark) -> impl PartialEq + use<> {
    (
        (m.number, m.state == PrMarkState::Open, m.is_draft),
        (
            m.mergeable.clone(),
            m.merge_state_status.clone(),
            m.review_decision.clone(),
        ),
    )
}

/// Whether two readings of one branch's mark say the same.
pub fn same_mark(a: Option<&PrMark>, b: Option<&PrMark>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => said(a) == said(b) && a.checks_state == b.checks_state,
        (None, None) => true,
        _ => false,
    }
}

/// Whether the pane's answer for a branch contradicts the mark the list holds
/// for it, which is when the list is read again. Checks are compared loosely:
/// the mark's is GitHub's own rollup, and the pane holds each one apart.
pub fn mark_disagrees(mark: Option<&PrMark>, prs: &[PullRequest]) -> bool {
    let mut seen: Vec<_> = prs
        .iter()
        .filter(|p| p.state == "OPEN" || p.state == "MERGED")
        .collect();
    // The marks' own order, which is what settles a tie.
    seen.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let pick = picked_mark(seen.into_iter(), |p| (p.state == "OPEN", p.is_draft));
    let (Some(mark), Some(pr)) = (mark, pick) else {
        return mark.is_some() != pick.is_some();
    };
    let open = pr.state == "OPEN";
    let while_open = |field: &Option<String>| field.clone().filter(|_| open);
    let same = said(mark)
        == said(&PrMark {
            number: pr.number,
            is_draft: pr.is_draft,
            state: if open { PrMarkState::Open } else { PrMarkState::Merged },
            mergeable: while_open(&pr.mergeable),
            merge_state_status: while_open(&pr.merge_state_status),
            review_decision: while_open(&pr.review_decision),
            ..mark.clone()
        });
    let any = |state: &str| pr.checks.iter().any(|c| c.state == state);
    let (pending, failing) = (any("pending"), any("failure"));
    !same
        || match mark.checks_state {
            PrChecksState::Running => !pending,
            PrChecksState::Failing => !failing,
            PrChecksState::Clear => failing && !pending,
        }
}

/// Whether a checkout's path belongs to a repo: its root, or a worktree under it.
pub fn in_repo(cwd: &str, repo: &str) -> bool {
    cwd.strip_prefix(repo)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// How long after its nth failure in a row a read is tried again, in milliseconds.
pub fn marks_retry_delay(failures: u32) -> i64 {
    (15_000 * (1_i64 << failures.saturating_sub(1).min(10))).min(600_000)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Conflict,
    Unknown,
    Draft,
    Behind,
    Blocked,
    Unstable,
    Ready,
}

/// Whether an open pull request can land, off its merge fields.
pub fn merge_verdict(draft: bool, mergeable: Option<&str>, status: Option<&str>) -> Verdict {
    if mergeable == Some("CONFLICTING") || status == Some("DIRTY") {
        return Verdict::Conflict;
    }
    if draft {
        return Verdict::Draft;
    }
    match (mergeable, status) {
        (None | Some("UNKNOWN"), _) | (_, None | Some("UNKNOWN")) => Verdict::Unknown,
        (_, Some("BEHIND")) => Verdict::Behind,
        (_, Some("BLOCKED")) => Verdict::Blocked,
        (_, Some("UNSTABLE")) => Verdict::Unstable,
        _ => Verdict::Ready,
    }
}

/// Something on it is still moving, so it is worth asking about sooner.
pub fn is_settling(pr: &PullRequest) -> bool {
    pr.state == "OPEN"
        && (pr.mergeable.as_deref() == Some("UNKNOWN")
            || pr.merge_state_status.as_deref() == Some("UNKNOWN")
            || pr.checks.iter().any(|c| c.state == "pending"))
}

/// A bot's comment without what it hides in it for GitHub.
pub fn strip_bot_markers(body: &str) -> String {
    static REFS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?im)^\[[a-z-]+\]: #[^\n]*\n?").expect("a fixed pattern"));
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("a fixed pattern"));
    let body = REFS.replace_all(body, "");
    HIDDEN.replace_all(&body, "").trim().to_string()
}
