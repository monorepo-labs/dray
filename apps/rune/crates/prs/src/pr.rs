//! What a pull request is, in the order that matters: which branch it is on,
//! which one a row draws, whether it can land. `lib/pr.ts`, with its tests.

use std::collections::HashMap;
use std::sync::LazyLock;

use dray_core::servers::ServerKind;
use dray_core::store::SessionIndexItem;
use regex::Regex;

use crate::types::*;

/// The fields of a session that say which branch its work lands on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Branched<'a> {
    pub branch: Option<&'a str>,
    pub worktree_name: Option<&'a str>,
    pub worktree_removed: bool,
    pub in_place: bool,
    pub archived: bool,
}

impl<'a> From<&'a SessionIndexItem> for Branched<'a> {
    fn from(i: &'a SessionIndexItem) -> Self {
        Branched {
            branch: i.branch.as_deref(),
            worktree_name: i.worktree_name.as_deref(),
            worktree_removed: i.worktree_removed,
            in_place: i.in_place,
            archived: i.archived,
        }
    }
}

/// The branch a session's work lands on, for the lookup and the header alike.
///
/// `observed` is git's own HEAD and wins while the session has a checkout of its
/// own. Once the tree is gone HEAD is a shared checkout's, and says nothing.
pub fn session_branch<'a>(session: impl Into<Branched<'a>>, observed: Option<&str>) -> Option<String> {
    let s = session.into();
    let recorded = s.branch.map(str::to_string);
    if s.worktree_removed || (s.in_place && s.archived) {
        return recorded;
    }
    let own = s
        .worktree_name
        .filter(|n| !n.is_empty())
        .map(|n| format!("worktree-{n}"));
    // A tree still on its own branch whose record names another pushed its work there.
    let pushed_elsewhere = observed == own.as_deref() && s.branch.is_some_and(|b| !b.is_empty());
    match observed.filter(|o| !o.is_empty()) {
        Some(observed) if !pushed_elsewhere => Some(observed.into()),
        _ => recorded.or(own),
    }
}

/// Which pull request a row draws, out of every one on its branch: live work
/// over a record, and the first of a rank, since they come newest first.
pub fn pick_pr_mark<'a>(prs: impl IntoIterator<Item = &'a PrMark>) -> Option<&'a PrMark> {
    prs.into_iter().min_by_key(|pr| match pr.state {
        PrMarkState::Open => pr.is_draft as u8,
        PrMarkState::Merged => 2,
    })
}

/// Whether two readings of a branch's mark say the same, on every field a row or a notice reads.
pub fn same_mark(a: Option<&PrMark>, b: Option<&PrMark>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.checks_state == b.checks_state && same_but_checks(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn same_but_checks(a: &PrMark, b: &PrMark) -> bool {
    a.number == b.number
        && a.state == b.state
        && a.is_draft == b.is_draft
        && a.mergeable == b.mergeable
        && a.merge_state_status == b.merge_state_status
        && a.review_decision == b.review_decision
}

/// Whether the panel's answer for a branch contradicts the sidebar's mark for
/// it, which asks for a new marks read and never draws one itself. Checks are
/// compared loosely: the two sides fold them differently.
pub fn mark_disagrees(mark: Option<&PrMark>, prs: &[PullRequest]) -> bool {
    // Newest first, the marks' order, or ties would pick differently on each side.
    let mut seen: Vec<_> = prs.iter().filter(|pr| pr.state != "CLOSED").collect();
    seen.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let marks: Vec<_> = seen.iter().map(|pr| as_mark(pr)).collect();
    let (mark, pick) = match (mark, pick_pr_mark(&marks)) {
        (Some(mark), Some(pick)) => (mark, pick),
        (mark, pick) => return mark.is_some() != pick.is_some(),
    };
    if !same_but_checks(mark, pick) {
        return true;
    }
    let checks = seen
        .iter()
        .find(|pr| pr.number == pick.number)
        .map_or(&[][..], |pr| &pr.checks);
    let any = |state| checks.iter().any(|c| c.state == state);
    let (pending, failing) = (any(CheckState::Pending), any(CheckState::Failure));
    match mark.checks_state {
        PrChecksState::Running => !pending,
        PrChecksState::Failing => !failing,
        PrChecksState::Clear => failing && !pending,
    }
}

fn as_mark(pr: &PullRequest) -> PrMark {
    let open = pr.state == "OPEN";
    PrMark {
        number: pr.number,
        url: pr.url.clone(),
        head_ref_name: pr.head_ref_name.clone(),
        head_oid: None,
        is_draft: pr.is_draft,
        state: if open { PrMarkState::Open } else { PrMarkState::Merged },
        checks_state: PrChecksState::Clear,
        check_count: None,
        mergeable: open.then(|| pr.mergeable.clone()),
        merge_state_status: open.then(|| pr.merge_state_status.clone()),
        review_decision: pr.review_decision.clone().filter(|_| open),
        listing: None,
        squash_on_merge: None,
    }
}

/// A GitLab merge request's URL as its host and project path.
pub fn merge_request_project(url: &str) -> Option<(String, String)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^https?://([^/]+)/(.+?)/-/merge_requests/\d+").expect("a pattern"));
    let found = RE.captures(url)?;
    Some((found[1].to_lowercase(), found[2].to_string()))
}

/// A GitHub pull request's URL as its host, owner and name.
fn pull_request_repo(url: &str) -> Option<(&str, &str, &str)> {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^https?://([^/]+)/([^/]+)/([^/]+)/pull/\d+").expect("a pattern"));
    let (_, [host, owner, name]) = RE.captures(url)?.extract();
    Some((host, owner, name))
}

/// The repo a pull request's URL names, as `gh --repo` takes it: `owner/name`
/// on github.com, the host first on any other. A GitLab project is its whole
/// `gitlab:host/path` key, since its path has no fixed depth.
pub fn pr_repo_slug(url: &str) -> Option<String> {
    if let Some((host, path)) = merge_request_project(url) {
        return Some(format!("gitlab:{host}/{path}"));
    }
    let (host, owner, name) = pull_request_repo(url)?;
    Some(if host.eq_ignore_ascii_case("github.com") {
        format!("{owner}/{name}")
    } else {
        format!("{host}/{owner}/{name}")
    })
}

/// A marks key for `slug` read through This Mac's `gh`, which needs no checkout.
pub fn slug_key(slug: &str) -> String {
    if slug.starts_with("gitlab:") {
        slug.into()
    } else {
        format!("github:{slug}")
    }
}

/// The slug a [`slug_key`] names, or nothing for a checkout's path.
pub fn slug_of(key: &str) -> Option<&str> {
    key.strip_prefix("github:")
        .or_else(|| key.starts_with("gitlab:").then_some(key))
}

/// The repo a marks read answered for, `host/owner/name`, off its first PR's
/// URL. It is what lets one read serve every checkout of the same repo.
pub fn marks_repo(prs: &[PrMark]) -> Option<String> {
    let url = &prs.first()?.url;
    if let Some((host, path)) = merge_request_project(url) {
        // Without the port, as git's own remote key spells the host.
        let bare = match host.rsplit_once(':') {
            Some((bare, port)) if port.bytes().all(|b| b.is_ascii_digit()) => bare,
            _ => &host,
        };
        return Some(format!("{bare}/{path}").to_lowercase());
    }
    let (host, owner, name) = pull_request_repo(url)?;
    Some(format!("{host}/{owner}/{name}").to_lowercase())
}

/// How long a marks read that failed `failures` times in a row waits: 15s,
/// doubling, at most 10 minutes. In milliseconds.
pub fn marks_retry_delay(failures: u32) -> i64 {
    let doublings = failures.saturating_sub(1).min(16);
    (15_000 << doublings).min(10 * 60_000)
}

/// The merge menu's first pick: a GitLab MR's own squash setting, else squash.
pub fn default_merge_method(squash_on_merge: Option<bool>) -> MergeMethod {
    match squash_on_merge {
        Some(false) => MergeMethod::Merge,
        _ => MergeMethod::Squash,
    }
}

/// The OS a missing CLI is installed on, for [`cli_fix_command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliOs {
    Mac,
    Linux,
    Windows,
}

/// A server's OS off its kind. A sandbox is Linux
/// underneath, and so is a server too old to say.
pub fn cli_os_of(kind: Option<ServerKind>) -> CliOs {
    match kind {
        Some(ServerKind::Mac) => CliOs::Mac,
        Some(ServerKind::Windows) => CliOs::Windows,
        _ => CliOs::Linux,
    }
}

/// The command that cures a missing or logged-out CLI. `None` where there is no
/// one command: `gh` on Linux, which gets [`GH_LINUX_PAGE`], and a refusal that
/// is not about a CLI.
pub fn cli_fix_command(missing: &PrUnavailable, local: bool, os: CliOs) -> Option<String> {
    let command = match (missing, os) {
        (PrUnavailable::GlabNotAuthenticated(host), _) if !host.is_empty() => {
            return Some(format!("glab auth login -h {host}"));
        }
        (PrUnavailable::GlabNotAuthenticated(_), _) => "glab auth login",
        (PrUnavailable::NoGlab, CliOs::Windows) => "winget install glab.glab",
        (PrUnavailable::NoGlab, CliOs::Linux) => "sudo snap install glab",
        (PrUnavailable::NoGlab, CliOs::Mac) => "brew install glab",
        (PrUnavailable::NotAuthenticated, _) => "gh auth login",
        (PrUnavailable::NoCli, _) if !local => "dray server install",
        (PrUnavailable::NoCli, CliOs::Windows) => "winget install GitHub.cli",
        (PrUnavailable::NoCli, CliOs::Mac) => "brew install gh",
        _ => return None,
    };
    Some(command.into())
}

/// GitHub's own steps for installing `gh`, one set per distribution.
pub const GH_LINUX_PAGE: &str = "https://github.com/cli/cli/blob/trunk/docs/install_linux.md";

/// Whether the PR tab should exist for a session: where there is a pull request
/// to draw, or a CLI the reader can install or sign in to.
pub fn pr_tab_visible(prs: &[PullRequest], error: Option<&PrUnavailable>) -> bool {
    !prs.is_empty() || error.is_some_and(PrUnavailable::cli_missing)
}

/// What the tab's badge says: how many are still live, and nothing at one.
pub fn pr_badge_count(prs: &[PullRequest]) -> Option<usize> {
    let live = prs.iter().filter(|pr| pr.state != "MERGED").count();
    (live > 1).then_some(live)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ready,
    Blocked,
    Conflict,
    Pending,
    Neutral,
}

/// The fields the verdict turns on, which a mark and a whole pull request both have.
#[derive(Clone, Copy, Debug)]
pub struct MergeState<'a> {
    pub state: &'a str,
    pub is_draft: bool,
    pub mergeable: Option<&'a str>,
    pub merge_state_status: Option<&'a str>,
}

impl<'a> From<&'a PrMark> for MergeState<'a> {
    fn from(pr: &'a PrMark) -> Self {
        MergeState {
            state: match pr.state {
                PrMarkState::Open => "OPEN",
                PrMarkState::Merged => "MERGED",
            },
            is_draft: pr.is_draft,
            mergeable: pr.mergeable.as_deref(),
            merge_state_status: pr.merge_state_status.as_deref(),
        }
    }
}

impl<'a> From<&'a PullRequest> for MergeState<'a> {
    fn from(pr: &'a PullRequest) -> Self {
        MergeState {
            state: &pr.state,
            is_draft: pr.is_draft,
            mergeable: Some(&pr.mergeable),
            merge_state_status: Some(&pr.merge_state_status),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeVerdict {
    Merged,
    Closed,
    Conflict,
    Unknown,
    Draft,
    Behind,
    Blocked,
    Unstable,
    Ready,
}

/// Why a pull request can or cannot land. GitHub answers across three fields
/// that overlap, and the order they are read in is the whole of it: a closed
/// PR's merge state is stale, and a conflict outranks a failing check.
pub fn merge_verdict<'a>(pr: impl Into<MergeState<'a>>) -> MergeVerdict {
    let pr = pr.into();
    match pr.state {
        "MERGED" => return MergeVerdict::Merged,
        "CLOSED" => return MergeVerdict::Closed,
        _ => {}
    }
    if pr.mergeable == Some("CONFLICTING") || pr.merge_state_status == Some("DIRTY") {
        return MergeVerdict::Conflict;
    }
    // Ahead of unknown: a draft is stored, never recomputed, so an `UNKNOWN`
    // window cannot make it less true.
    if pr.is_draft {
        return MergeVerdict::Draft;
    }
    // Not having asked is not an answer either.
    if matches!(pr.mergeable, None | Some("UNKNOWN")) {
        return MergeVerdict::Unknown;
    }
    match pr.merge_state_status {
        None | Some("UNKNOWN") => MergeVerdict::Unknown,
        Some("BEHIND") => MergeVerdict::Behind,
        Some("BLOCKED") => MergeVerdict::Blocked,
        Some("UNSTABLE") => MergeVerdict::Unstable,
        // `CLEAN` and `HAS_HOOKS`.
        Some(_) => MergeVerdict::Ready,
    }
}

/// Whether it can land right now, or `None` where GitHub has not worked it out:
/// it recomputes every open PR whose base moves, so unknown is not a no.
pub fn ready_to_merge<'a>(pr: impl Into<MergeState<'a>>) -> Option<bool> {
    match merge_verdict(pr) {
        MergeVerdict::Unknown => None,
        verdict => Some(verdict == MergeVerdict::Ready),
    }
}

/// One step of "which pull requests have just become ready": what to remember,
/// and which sessions changed. A first sighting changes nothing, a session no
/// longer watched is forgotten, and an unknown reading keeps the last real one.
pub fn ready_transitions<'a>(
    prev: &HashMap<String, bool>,
    observed: impl IntoIterator<Item = (&'a str, Option<bool>)>,
) -> (HashMap<String, bool>, Vec<String>) {
    let mut next = HashMap::new();
    let mut became = Vec::new();
    for (session, ready) in observed {
        let held = prev.get(session).copied();
        let Some(ready) = ready else {
            next.extend(held.map(|held| (session.to_string(), held)));
            continue;
        };
        next.insert(session.to_string(), ready);
        if ready && held == Some(false) {
            became.push(session.to_string());
        }
    }
    (next, became)
}

/// [`ready_to_merge`] for the "Ready to merge" card, which also waits for the
/// checks: GitHub reads one as `CLEAN` while a check it does not require runs.
pub fn ready_to_announce(mark: &PrMark) -> Option<bool> {
    ready_to_merge(mark).map(|ready| ready && mark.checks_state != PrChecksState::Running)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readiness {
    pub tone: Tone,
    pub label: String,
    /// One line of why, or nothing where the label says all of it.
    pub detail: Option<String>,
}

/// Whether the PR can land, in the words the panel says it in.
pub fn merge_readiness(pr: &PullRequest) -> Readiness {
    let base = &pr.base_ref_name;
    let checks = summarize_checks(&pr.checks);
    let (tone, label, detail) = match merge_verdict(pr) {
        // GitHub says `UNSTABLE` for a check still going as for one that failed,
        // and `CLEAN` over one it does not require.
        MergeVerdict::Unstable | MergeVerdict::Ready if checks.pending > 0 => {
            let (label, why) = match checks.failed > 0 {
                true => ("Checks not passing", "something is red and checks are still running."),
                false => ("Checks running", "checks are still running."),
            };
            (Tone::Pending, label, Some(format!("Merging is allowed, but {why}")))
        }
        MergeVerdict::Merged => (Tone::Neutral, "Merged", None),
        MergeVerdict::Closed => (Tone::Neutral, "Closed without merging", None),
        MergeVerdict::Conflict => {
            let detail = format!("Resolve against {base} before merging.");
            (Tone::Conflict, "Conflicts with base", Some(detail))
        }
        MergeVerdict::Unknown => (Tone::Pending, "Checking mergeability…", None),
        MergeVerdict::Draft => (
            Tone::Neutral,
            "Draft",
            Some("Mark ready to request review and merge.".into()),
        ),
        MergeVerdict::Behind => {
            return Readiness {
                tone: Tone::Blocked,
                label: format!("Behind {base}"),
                detail: Some("Update the branch before merging.".into()),
            };
        }
        MergeVerdict::Blocked => {
            let why = match pr.review_decision.as_deref() {
                Some("CHANGES_REQUESTED") => "Changes were requested.",
                Some("REVIEW_REQUIRED") => "A review is required.",
                _ => "A required check or rule is not satisfied.",
            };
            (Tone::Blocked, "Blocked", Some(why.into()))
        }
        MergeVerdict::Unstable => (
            Tone::Pending,
            "Checks not passing",
            Some("Merging is allowed, but something is red.".into()),
        ),
        MergeVerdict::Ready => (Tone::Ready, "Ready to merge", None),
    };
    Readiness {
        tone,
        label: label.into(),
        detail,
    }
}

/// A pull request's state in a word or two, for a row or a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrStatus {
    Merged,
    Closed,
    Conflict,
    ChecksFailing,
    ChecksRunning,
    Draft,
    ChangesRequested,
    NeedsReview,
    Behind,
    Blocked,
    Unknown,
    Ready,
}

impl PrStatus {
    pub const fn tone(self) -> Tone {
        match self {
            PrStatus::Merged | PrStatus::Closed | PrStatus::Draft | PrStatus::Unknown => Tone::Neutral,
            PrStatus::Conflict => Tone::Conflict,
            PrStatus::ChecksFailing | PrStatus::ChecksRunning => Tone::Pending,
            PrStatus::ChangesRequested | PrStatus::NeedsReview | PrStatus::Behind | PrStatus::Blocked => Tone::Blocked,
            PrStatus::Ready => Tone::Ready,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            PrStatus::Merged => "Merged",
            PrStatus::Closed => "Closed",
            PrStatus::Conflict => "Conflicts",
            PrStatus::ChecksFailing => "Checks failing",
            PrStatus::ChecksRunning => "Checks running",
            PrStatus::Draft => "Draft",
            PrStatus::ChangesRequested => "Changes requested",
            PrStatus::NeedsReview => "Needs review",
            PrStatus::Behind => "Behind base",
            PrStatus::Blocked => "Blocked",
            PrStatus::Unknown => "Checking…",
            PrStatus::Ready => "Ready to merge",
        }
    }
}

/// What is in the way first, then what is still running, then what review
/// says, then GitHub's own verdict: the thing to fix first wins.
pub fn pr_status(pr: &PrMark) -> PrStatus {
    let verdict = merge_verdict(pr);
    let review = pr.review_decision.as_deref();
    match verdict {
        MergeVerdict::Merged => PrStatus::Merged,
        MergeVerdict::Closed => PrStatus::Closed,
        MergeVerdict::Conflict => PrStatus::Conflict,
        _ if pr.checks_state == PrChecksState::Failing => PrStatus::ChecksFailing,
        _ if pr.checks_state == PrChecksState::Running => PrStatus::ChecksRunning,
        MergeVerdict::Draft => PrStatus::Draft,
        _ if review == Some("CHANGES_REQUESTED") => PrStatus::ChangesRequested,
        _ if review == Some("REVIEW_REQUIRED") => PrStatus::NeedsReview,
        MergeVerdict::Unstable => PrStatus::ChecksFailing,
        MergeVerdict::Behind => PrStatus::Behind,
        MergeVerdict::Blocked => PrStatus::Blocked,
        MergeVerdict::Unknown => PrStatus::Unknown,
        MergeVerdict::Ready => PrStatus::Ready,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckSummary {
    pub passed: usize,
    pub failed: usize,
    pub pending: usize,
    pub total: usize,
}

/// How many checks passed, failed and are still going, of all there are.
pub fn summarize_checks(checks: &[PrCheck]) -> CheckSummary {
    let count = |state| checks.iter().filter(|c| c.state == state).count();
    CheckSummary {
        passed: count(CheckState::Success),
        failed: count(CheckState::Failure),
        pending: count(CheckState::Pending),
        total: checks.len(),
    }
}

/// True while something is visibly in flight, which picks the panel's poll rate
/// and not whether it polls: a check not registered yet leaves nothing to see.
pub fn is_settling(pr: &PullRequest) -> bool {
    pr.state == "OPEN"
        && (pr.mergeable == "UNKNOWN"
            || pr.merge_state_status == "UNKNOWN"
            || pr.checks.iter().any(|c| c.state == CheckState::Pending))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr() -> PullRequest {
        PullRequest {
            number: 1,
            title: "t".into(),
            url: "u".into(),
            state: "OPEN".into(),
            is_draft: false,
            author: "a".into(),
            base_ref_name: "main".into(),
            head_ref_name: "feature".into(),
            head_ref_exists: true,
            is_cross_repository: false,
            mergeable: "MERGEABLE".into(),
            merge_state_status: "CLEAN".into(),
            review_decision: None,
            checks: Vec::new(),
            comments: Vec::new(),
            additions: 0,
            deletions: 0,
            changed_files: 0,
            updated_at: String::new(),
            squash_on_merge: None,
        }
    }

    fn mark() -> PrMark {
        as_mark(&pr())
    }

    fn merged(number: u64) -> PrMark {
        PrMark {
            number,
            state: PrMarkState::Merged,
            mergeable: None,
            merge_state_status: None,
            ..mark()
        }
    }

    fn check(state: CheckState) -> PrCheck {
        PrCheck {
            name: "c".into(),
            state,
            url: None,
            workflow: None,
            avatar: None,
        }
    }

    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    mod pr_repo_slug {
        use super::*;

        #[test]
        fn names_a_github_com_repo_as_owner_name_and_any_other_host_in_full() {
            assert_eq!(pr_repo_slug("https://github.com/acme/app/pull/7"), some("acme/app"));
            assert_eq!(
                pr_repo_slug("https://git.corp.example/acme/app/pull/7"),
                some("git.corp.example/acme/app")
            );
        }

        #[test]
        fn names_a_gitlab_project_as_its_whole_key_nested_groups_and_all() {
            let key = "gitlab:gitlab.example.com/acme/platform/app";
            let slug = pr_repo_slug("https://GitLab.example.com/acme/platform/app/-/merge_requests/1732").unwrap();
            assert_eq!(slug, key);
            assert_eq!(slug_key(&slug), key);
            assert_eq!(
                slug_of("gitlab:gitlab.example.com/acme/app"),
                Some("gitlab:gitlab.example.com/acme/app")
            );
            assert_eq!(slug_key("acme/app"), "github:acme/app");
            assert_eq!(slug_of("github:acme/app"), Some("acme/app"));
            assert_eq!(slug_of("/home/ada/app"), None);
        }

        #[test]
        fn names_nothing_for_a_url_that_is_no_pull_request() {
            assert_eq!(pr_repo_slug("https://github.com/acme/app/issues/7"), None);
            assert_eq!(pr_repo_slug("https://gitlab.example.com/acme/app/-/issues/7"), None);
            assert_eq!(pr_repo_slug(""), None);
        }
    }

    mod session_branch {
        use super::*;

        fn on<'a>(branch: Option<&'a str>, worktree: Option<&'a str>) -> Branched<'a> {
            Branched {
                branch,
                worktree_name: worktree,
                ..Branched::default()
            }
        }

        #[test]
        fn names_a_worktree_session_with_no_record_yet_the_way_the_cli_does() {
            assert_eq!(
                session_branch(on(None, Some("calm-owl")), None),
                some("worktree-calm-owl")
            );
        }

        #[test]
        fn reads_a_worktree_sessions_branch_off_the_record() {
            let own = on(Some("worktree-calm-owl"), Some("calm-owl"));
            assert_eq!(session_branch(own, None), some("worktree-calm-owl"));
            let head = on(Some("fix/thing"), Some("pr-7"));
            assert_eq!(session_branch(head, None), some("fix/thing"));
            assert_eq!(session_branch(head, Some("other")), some("other"));
        }

        #[test]
        fn uses_the_checked_out_branch_otherwise() {
            assert_eq!(session_branch(on(Some("feature"), None), None), some("feature"));
            assert_eq!(session_branch(on(None, None), None), None);
        }

        #[test]
        fn keeps_naming_the_prs_branch_after_the_worktree_is_deleted() {
            assert_eq!(
                session_branch(on(Some("worktree-calm-owl"), None), None),
                some("worktree-calm-owl")
            );
        }

        #[test]
        fn lets_gits_own_reading_of_head_outrank_the_guess() {
            let own = on(Some("worktree-calm-owl"), Some("calm-owl"));
            assert_eq!(session_branch(own, Some("fix/thing")), some("fix/thing"));
            assert_eq!(
                session_branch(on(Some("feature"), None), Some("fix/thing")),
                some("fix/thing")
            );
        }

        #[test]
        fn lets_the_recorded_push_branch_outrank_a_tree_still_on_its_own_branch() {
            let pushed = on(Some("my-fix"), Some("calm-owl"));
            assert_eq!(session_branch(pushed, Some("worktree-calm-owl")), some("my-fix"));
            assert_eq!(session_branch(pushed, Some("fix/thing")), some("fix/thing"));
        }

        #[test]
        fn ignores_the_shared_checkouts_head_once_the_worktree_is_gone() {
            let gone = Branched {
                worktree_removed: true,
                ..on(Some("worktree-calm-owl"), None)
            };
            assert_eq!(session_branch(gone, Some("main")), some("worktree-calm-owl"));
        }

        #[test]
        fn believes_a_settled_in_place_tasks_record_over_the_checkouts_head() {
            let task = Branched {
                in_place: true,
                ..on(Some("worktree-calm-owl"), None)
            };
            assert_eq!(session_branch(task, Some("my-fix")), some("my-fix"));
            let settled = Branched { archived: true, ..task };
            assert_eq!(
                session_branch(settled, Some("worktree-next-task")),
                some("worktree-calm-owl")
            );
        }

        #[test]
        fn falls_back_while_there_is_no_reading_to_use() {
            let own = on(Some("worktree-calm-owl"), Some("calm-owl"));
            assert_eq!(session_branch(own, None), some("worktree-calm-owl"));
            assert_eq!(session_branch(own, Some("")), some("worktree-calm-owl"));
            assert_eq!(
                session_branch(on(None, Some("calm-owl")), None),
                some("worktree-calm-owl")
            );
            assert_eq!(session_branch(on(Some("feature"), None), None), some("feature"));
        }
    }

    mod merge_readiness {
        use super::*;

        fn status(word: &str) -> PullRequest {
            PullRequest {
                merge_state_status: word.into(),
                ..pr()
            }
        }

        fn mergeable(word: &str) -> PullRequest {
            PullRequest {
                mergeable: word.into(),
                ..pr()
            }
        }

        #[test]
        fn reads_a_clean_open_pr_as_ready() {
            assert_eq!(merge_readiness(&pr()).tone, Tone::Ready);
        }

        #[test]
        fn puts_a_conflict_above_every_other_state() {
            assert_eq!(merge_readiness(&mergeable("CONFLICTING")).tone, Tone::Conflict);
            assert_eq!(merge_readiness(&status("DIRTY")).tone, Tone::Conflict);
            let draft = PullRequest {
                is_draft: true,
                ..mergeable("CONFLICTING")
            };
            assert_eq!(merge_readiness(&draft).tone, Tone::Conflict);
        }

        #[test]
        fn does_not_call_an_unresolved_mergeability_ready() {
            assert_eq!(merge_readiness(&mergeable("UNKNOWN")).tone, Tone::Pending);
        }

        #[test]
        fn does_not_call_an_unresolved_merge_state_ready_either() {
            assert_eq!(merge_readiness(&status("UNKNOWN")).tone, Tone::Pending);
        }

        #[test]
        fn reads_a_clean_tree_with_hooks_to_run_as_ready() {
            assert_eq!(merge_readiness(&status("HAS_HOOKS")).tone, Tone::Ready);
            assert_eq!(merge_readiness(&status("CLEAN")).tone, Tone::Ready);
        }

        #[test]
        fn reports_a_closed_or_merged_pr_from_its_state_not_its_merge_status() {
            let merged = PullRequest {
                state: "MERGED".into(),
                ..status("UNKNOWN")
            };
            assert_eq!(merge_readiness(&merged).label, "Merged");
            let closed = PullRequest {
                state: "CLOSED".into(),
                ..pr()
            };
            assert_eq!(merge_readiness(&closed).tone, Tone::Neutral);
        }

        #[test]
        fn names_why_a_blocked_pr_is_blocked() {
            let blocked = PullRequest {
                review_decision: some("CHANGES_REQUESTED"),
                ..status("BLOCKED")
            };
            assert_eq!(merge_readiness(&blocked).detail, some("Changes were requested."));
        }

        #[test]
        fn distinguishes_behind_base_from_blocked() {
            assert_eq!(merge_readiness(&status("BEHIND")).label, "Behind main");
        }

        fn checked(pr: PullRequest, states: &[CheckState]) -> Readiness {
            let checks = states.iter().map(|s| check(*s)).collect();
            merge_readiness(&PullRequest { checks, ..pr })
        }

        #[test]
        fn says_checks_are_running_while_they_are_whatever_github_calls_it() {
            use CheckState::*;
            for word in ["UNSTABLE", "CLEAN"] {
                let running = checked(status(word), &[Success, Pending]);
                assert_eq!(running.label, "Checks running");
                assert!(!running.detail.unwrap().contains("red"));
            }
            let both = checked(status("UNSTABLE"), &[Failure, Pending]);
            assert_eq!(both.label, "Checks not passing");
            assert!(both.detail.unwrap().contains("still running"));
        }

        #[test]
        fn keeps_a_real_blocker_over_running_checks() {
            let pending = [CheckState::Pending];
            assert_eq!(checked(status("BEHIND"), &pending).label, "Behind main");
            assert_eq!(checked(mergeable("CONFLICTING"), &pending).tone, Tone::Conflict);
        }
    }

    mod ready_to_merge {
        use super::*;

        #[test]
        fn the_card_waits_for_checks_github_does_not() {
            let running = PrMark {
                checks_state: PrChecksState::Running,
                ..mark()
            };
            assert_eq!(ready_to_announce(&running), Some(false));
            assert_eq!(ready_to_announce(&mark()), Some(true));
            let unknown = PrMark {
                mergeable: some("UNKNOWN"),
                ..running
            };
            assert_eq!(ready_to_announce(&unknown), None, "or a recompute reads as a change");
        }

        fn with(change: impl FnOnce(&mut PrMark)) -> Option<bool> {
            let mut mark = mark();
            change(&mut mark);
            ready_to_merge(&mark)
        }

        #[test]
        fn answers_for_a_sidebar_mark_and_for_a_full_pull_request_alike() {
            assert_eq!(ready_to_merge(&mark()), Some(true));
            assert_eq!(ready_to_merge(&pr()), Some(true));
            assert_eq!(merge_readiness(&pr()).tone, Tone::Ready);
        }

        #[test]
        fn is_false_for_everything_standing_in_the_way() {
            assert_eq!(with(|m| m.is_draft = true), Some(false));
            assert_eq!(with(|m| m.mergeable = some("CONFLICTING")), Some(false));
            for status in ["BLOCKED", "BEHIND", "UNSTABLE"] {
                assert_eq!(with(|m| m.merge_state_status = some(status)), Some(false), "{status}");
            }
        }

        #[test]
        fn reads_a_draft_as_a_plain_no_even_while_mergeability_is_unknown() {
            let draft = |change: fn(&mut PrMark)| {
                with(|m| {
                    m.is_draft = true;
                    change(m);
                })
            };
            assert_eq!(draft(|m| m.mergeable = some("UNKNOWN")), Some(false));
            assert_eq!(draft(|m| m.merge_state_status = some("UNKNOWN")), Some(false));
            let conflicted = PrMark {
                is_draft: true,
                mergeable: some("CONFLICTING"),
                ..mark()
            };
            assert_eq!(merge_verdict(&conflicted), MergeVerdict::Conflict);
        }

        #[test]
        fn answers_none_where_github_has_not_worked_it_out() {
            assert_eq!(with(|m| m.mergeable = None), None);
            assert_eq!(with(|m| m.merge_state_status = None), None);
            assert_eq!(with(|m| m.mergeable = some("UNKNOWN")), None);
            assert_eq!(with(|m| m.merge_state_status = some("UNKNOWN")), None);
        }

        #[test]
        fn reads_a_merged_pull_request_as_a_plain_no_never_as_not_knowing() {
            assert_eq!(ready_to_merge(&merged(1)), Some(false));
        }
    }

    mod ready_transitions {
        use super::*;

        fn seen(readings: &[(&str, bool)]) -> HashMap<String, bool> {
            readings.iter().map(|(id, r)| (id.to_string(), *r)).collect()
        }

        #[test]
        fn records_a_first_sighting_without_announcing_it() {
            let (next, became) = ready_transitions(&seen(&[]), [("a", Some(true)), ("b", Some(false))]);
            assert!(became.is_empty());
            assert_eq!(next, seen(&[("a", true), ("b", false)]));
        }

        #[test]
        fn announces_the_change_out_of_not_ready_once() {
            let (next, became) = ready_transitions(&seen(&[("a", false)]), [("a", Some(true))]);
            assert_eq!(became, ["a"]);
            assert!(ready_transitions(&next, [("a", Some(true))]).1.is_empty());
        }

        #[test]
        fn announces_again_after_it_stops_being_ready() {
            let (next, _) = ready_transitions(&seen(&[("a", false)]), [("a", Some(true))]);
            let (broke, became) = ready_transitions(&next, [("a", Some(false))]);
            assert!(became.is_empty());
            assert_eq!(ready_transitions(&broke, [("a", Some(true))]).1, ["a"]);
        }

        #[test]
        fn forgets_a_session_it_stops_being_told_about() {
            let (seeded, _) = ready_transitions(&seen(&[("a", false)]), [("a", Some(false))]);
            let (away, _) = ready_transitions(&seeded, []);
            assert!(away.is_empty());
            assert!(ready_transitions(&away, [("a", Some(true))]).1.is_empty());
        }

        #[test]
        fn says_nothing_when_a_ready_pr_goes_unknown_and_comes_back() {
            let (ready, _) = ready_transitions(&seen(&[]), [("a", Some(true))]);
            let (unknown, became) = ready_transitions(&ready, [("a", None)]);
            assert!(became.is_empty());
            assert_eq!(unknown.get("a"), Some(&true));
            assert!(ready_transitions(&unknown, [("a", Some(true))]).1.is_empty());
        }

        #[test]
        fn still_announces_a_pr_that_was_blocked_before_it_went_unknown() {
            let (blocked, _) = ready_transitions(&seen(&[]), [("a", Some(false))]);
            let (unknown, _) = ready_transitions(&blocked, [("a", None)]);
            assert_eq!(unknown.get("a"), Some(&false));
            assert_eq!(ready_transitions(&unknown, [("a", Some(true))]).1, ["a"]);
        }

        #[test]
        fn records_nothing_for_a_session_whose_first_reading_is_unknown() {
            let (first, became) = ready_transitions(&seen(&[]), [("a", None)]);
            assert!(became.is_empty() && first.is_empty());
            assert!(ready_transitions(&first, [("a", Some(true))]).1.is_empty());
        }
    }

    #[test]
    fn counts_each_terminal_state_apart_from_the_rest() {
        use CheckState::*;
        let checks = [Success, Failure, Pending, Skipped].map(check);
        let expected = CheckSummary {
            passed: 1,
            failed: 1,
            pending: 1,
            total: 4,
        };
        assert_eq!(summarize_checks(&checks), expected);
    }

    #[test]
    fn settles_only_while_something_can_still_change_by_itself() {
        let with = |change: fn(&mut PullRequest)| {
            let mut pr = pr();
            change(&mut pr);
            is_settling(&pr)
        };
        assert!(with(|p| p.checks = vec![check(CheckState::Pending)]));
        assert!(with(|p| p.mergeable = "UNKNOWN".into()));
        assert!(with(|p| p.merge_state_status = "UNKNOWN".into()));
        assert!(!with(|p| p.checks = vec![check(CheckState::Success)]));
        assert!(!with(|p| {
            p.state = "CLOSED".into();
            p.checks = vec![check(CheckState::Pending)];
        }));
    }

    #[test]
    fn the_badge_says_nothing_for_a_single_pull_request() {
        assert_eq!(pr_badge_count(&[pr()]), None);
        assert_eq!(pr_badge_count(&[]), None);
    }

    #[test]
    fn the_badge_leaves_merged_ones_out() {
        let of = |state: &str| PullRequest {
            state: state.into(),
            ..pr()
        };
        let draft = PullRequest { is_draft: true, ..pr() };
        assert_eq!(pr_badge_count(&[pr(), of("MERGED")]), None);
        assert_eq!(pr_badge_count(&[pr(), of("CLOSED")]), Some(2));
        assert_eq!(pr_badge_count(&[pr(), draft, of("MERGED")]), Some(2));
    }

    mod pr_tab_visible {
        use super::*;

        #[test]
        fn keeps_the_tab_where_the_reader_can_set_up_their_way_out_of_it() {
            assert!(pr_tab_visible(&[], Some(&PrUnavailable::NoCli)));
            assert!(pr_tab_visible(&[], Some(&PrUnavailable::NotAuthenticated)));
        }

        #[test]
        fn hides_it_for_everything_else_with_nothing_to_show() {
            assert!(!pr_tab_visible(&[], Some(&PrUnavailable::NoRemote)));
            assert!(!pr_tab_visible(&[], Some(&PrUnavailable::Other("boom".into()))));
            assert!(!pr_tab_visible(&[], None));
        }

        #[test]
        fn follows_the_rows_once_there_are_any_failed_refresh_or_not() {
            assert!(pr_tab_visible(&[pr()], None));
            assert!(pr_tab_visible(&[pr()], Some(&PrUnavailable::Other("boom".into()))));
        }
    }

    mod pick_pr_mark {
        use super::*;

        fn open(number: u64) -> PrMark {
            PrMark { number, ..mark() }
        }

        fn draft(number: u64) -> PrMark {
            PrMark {
                is_draft: true,
                ..open(number)
            }
        }

        fn picked(prs: &[PrMark]) -> Option<u64> {
            pick_pr_mark(prs).map(|pr| pr.number)
        }

        #[test]
        fn has_nothing_to_pick_from_an_empty_list() {
            assert_eq!(picked(&[]), None);
        }

        #[test]
        fn takes_an_open_one_over_a_merged_one_whichever_order_they_arrive_in() {
            assert_eq!(picked(&[merged(4), open(9)]), Some(9));
            assert_eq!(picked(&[open(9), merged(4)]), Some(9));
        }

        #[test]
        fn takes_a_draft_over_a_merged_one_for_the_same_reason() {
            assert_eq!(picked(&[merged(4), draft(9)]), Some(9));
        }

        #[test]
        fn takes_a_real_open_one_over_a_draft() {
            assert_eq!(picked(&[draft(9), open(8)]), Some(8));
        }

        #[test]
        fn says_merged_when_that_is_all_there_is() {
            assert_eq!(picked(&[merged(4)]), Some(4));
        }

        #[test]
        fn keeps_the_first_within_a_rank() {
            assert_eq!(picked(&[open(9), open(2)]), Some(9));
        }
    }

    mod mark_disagrees {
        use super::*;

        fn state(number: u64, state: &str) -> PullRequest {
            PullRequest {
                number,
                state: state.into(),
                ..pr()
            }
        }

        #[test]
        fn agrees_where_the_panel_says_what_the_mark_says() {
            assert!(!mark_disagrees(Some(&mark()), &[pr()]));
            assert!(!mark_disagrees(None, &[]));
            assert!(!mark_disagrees(None, &[state(1, "CLOSED")]));
        }

        #[test]
        fn disagrees_on_the_fields_both_carry() {
            assert!(mark_disagrees(Some(&mark()), &[state(1, "MERGED")]));
            let blocked = PullRequest {
                merge_state_status: "BLOCKED".into(),
                ..pr()
            };
            assert!(mark_disagrees(Some(&mark()), &[blocked]));
            assert!(mark_disagrees(Some(&mark()), &[PullRequest { is_draft: true, ..pr() }]));
            assert!(mark_disagrees(Some(&mark()), &[]));
            assert!(mark_disagrees(None, &[pr()]));
        }

        #[test]
        fn picks_the_same_pull_request_the_mark_would() {
            let prs = [state(2, "OPEN"), state(1, "MERGED")];
            assert!(!mark_disagrees(Some(&PrMark { number: 2, ..mark() }), &prs));
            assert!(mark_disagrees(Some(&merged(1)), &prs));
        }

        #[test]
        fn breaks_ties_the_way_the_marks_do_newest_updated_first() {
            let at = |number, updated: &str| PullRequest {
                number,
                updated_at: updated.into(),
                ..pr()
            };
            let prs = [at(1, "2026-01-01T00:00:00Z"), at(2, "2026-02-01T00:00:00Z")];
            assert!(!mark_disagrees(Some(&PrMark { number: 2, ..mark() }), &prs));
            assert!(mark_disagrees(Some(&PrMark { number: 1, ..mark() }), &prs));
        }

        #[test]
        fn compares_checks_loosely_in_the_two_directions_a_row_shows() {
            let of = |state| PrMark {
                checks_state: state,
                ..mark()
            };
            let with = |states: &[CheckState]| {
                [PullRequest {
                    checks: states.iter().copied().map(check).collect(),
                    ..pr()
                }]
            };
            use CheckState::*;
            let (running, failing) = (of(PrChecksState::Running), of(PrChecksState::Failing));
            assert!(!mark_disagrees(Some(&running), &with(&[Pending])));
            assert!(mark_disagrees(Some(&running), &with(&[Success])));
            assert!(!mark_disagrees(Some(&failing), &with(&[Failure])));
            assert!(mark_disagrees(Some(&failing), &with(&[Success])));
            assert!(mark_disagrees(Some(&mark()), &with(&[Failure])));
            assert!(!mark_disagrees(Some(&mark()), &with(&[Failure, Pending])));
            assert!(!mark_disagrees(Some(&mark()), &with(&[Success])));
        }
    }

    #[test]
    fn same_mark_reads_every_field_a_row_or_notice_does() {
        let base = mark();
        assert!(same_mark(Some(&base), Some(&mark())));
        let running = PrMark {
            checks_state: PrChecksState::Running,
            ..mark()
        };
        assert!(!same_mark(Some(&base), Some(&running)));
        let blocked = PrMark {
            merge_state_status: some("BLOCKED"),
            ..mark()
        };
        assert!(!same_mark(Some(&base), Some(&blocked)));
        let reviewed = PrMark {
            review_decision: some("CHANGES_REQUESTED"),
            ..mark()
        };
        assert!(!same_mark(Some(&base), Some(&reviewed)));
        assert!(!same_mark(Some(&base), None));
        assert!(same_mark(None, None));
    }

    mod pr_status {
        use super::*;

        fn label(change: impl FnOnce(&mut PrMark)) -> &'static str {
            let mut mark = mark();
            change(&mut mark);
            pr_status(&mark).label()
        }

        #[test]
        fn names_each_state_a_row_draws() {
            let ready = pr_status(&mark());
            assert_eq!(
                (ready, ready.tone(), ready.label()),
                (PrStatus::Ready, Tone::Ready, "Ready to merge")
            );
            assert_eq!(pr_status(&merged(1)).label(), "Merged");
            assert_eq!(
                label(|m| {
                    m.mergeable = some("CONFLICTING");
                    m.merge_state_status = some("DIRTY");
                }),
                "Conflicts"
            );
            assert_eq!(
                label(|m| {
                    m.checks_state = PrChecksState::Running;
                    m.merge_state_status = some("BLOCKED");
                }),
                "Checks running"
            );
            assert_eq!(
                label(|m| {
                    m.checks_state = PrChecksState::Failing;
                    m.merge_state_status = some("UNSTABLE");
                }),
                "Checks failing"
            );
            for (review, says) in [
                ("REVIEW_REQUIRED", "Needs review"),
                ("CHANGES_REQUESTED", "Changes requested"),
            ] {
                let blocked = label(|m| {
                    m.merge_state_status = some("BLOCKED");
                    m.review_decision = some(review);
                });
                assert_eq!(blocked, says);
            }
            assert_eq!(
                label(|m| {
                    m.is_draft = true;
                    m.merge_state_status = some("DRAFT");
                }),
                "Draft"
            );
            assert_eq!(label(|m| m.mergeable = some("UNKNOWN")), "Checking…");
        }

        #[test]
        fn orders_what_is_in_the_way_before_what_is_running() {
            assert_eq!(
                label(|m| {
                    m.mergeable = some("CONFLICTING");
                    m.checks_state = PrChecksState::Failing;
                }),
                "Conflicts"
            );
            assert_eq!(
                label(|m| {
                    m.checks_state = PrChecksState::Failing;
                    m.review_decision = some("CHANGES_REQUESTED");
                    m.merge_state_status = some("BLOCKED");
                }),
                "Checks failing"
            );
            assert_eq!(
                label(|m| {
                    m.state = PrMarkState::Merged;
                    m.checks_state = PrChecksState::Failing;
                    m.review_decision = some("CHANGES_REQUESTED");
                }),
                "Merged"
            );
        }

        #[test]
        fn uses_the_pr_panels_yellow_for_checks_and_review() {
            assert_eq!(PrStatus::ChecksRunning.tone(), Tone::Pending);
            assert_eq!(PrStatus::ChecksFailing.tone(), Tone::Pending);
            assert_eq!(PrStatus::NeedsReview.tone(), Tone::Blocked);
        }
    }

    #[test]
    fn marks_repo_reads_host_owner_and_name_off_a_prs_url() {
        let at = |url: &str| {
            marks_repo(&[PrMark {
                url: url.into(),
                ..mark()
            }])
        };
        assert_eq!(
            at("https://github.com/Monorepo-Labs/dray/pull/1075"),
            some("github.com/monorepo-labs/dray")
        );
        assert_eq!(
            at("http://localhost:8929/acme/platform/web-app/-/merge_requests/3"),
            some("localhost/acme/platform/web-app")
        );
        assert_eq!(
            at("https://gitlab.example.com/Acme/platform/app/-/merge_requests/9"),
            some("gitlab.example.com/acme/platform/app")
        );
        assert_eq!(at("https://github.com/monorepo-labs/dray/issues/3"), None);
        assert_eq!(marks_repo(&[]), None);
    }

    #[test]
    fn the_retry_doubles_from_15s_and_stops_at_10_minutes() {
        assert_eq!(
            [1, 2, 3, 4, 5, 6, 7, 20].map(marks_retry_delay),
            [15_000, 30_000, 60_000, 120_000, 240_000, 480_000, 600_000, 600_000]
        );
    }

    #[test]
    fn starts_on_the_mrs_own_squash_setting_and_on_squash_for_github() {
        assert_eq!(default_merge_method(Some(false)), MergeMethod::Merge);
        assert_eq!(default_merge_method(Some(true)), MergeMethod::Squash);
        assert_eq!(default_merge_method(None), MergeMethod::Squash);
    }

    #[test]
    fn reads_a_servers_os_off_its_kind_linux_for_sandboxes_and_the_unsaid() {
        assert_eq!(cli_os_of(Some(ServerKind::Mac)), CliOs::Mac);
        assert_eq!(cli_os_of(Some(ServerKind::Windows)), CliOs::Windows);
        for kind in [ServerKind::Boat, ServerKind::Cloud, ServerKind::Server] {
            assert_eq!(cli_os_of(Some(kind)), CliOs::Linux);
        }
        assert_eq!(cli_os_of(None), CliOs::Linux);
    }

    #[test]
    fn names_the_cure_for_each_missing_cli_glabs_login_with_its_host() {
        use CliOs::*;
        use PrUnavailable::*;
        let fix = |missing, local, os| cli_fix_command(&missing, local, os);
        assert_eq!(fix(NoCli, true, Mac), some("brew install gh"));
        assert_eq!(fix(NoCli, true, Windows), some("winget install GitHub.cli"));
        assert_eq!(fix(NoCli, true, Linux), None);
        assert_eq!(fix(NoCli, false, Linux), some("dray server install"));
        assert_eq!(fix(NotAuthenticated, true, Mac), some("gh auth login"));
        assert_eq!(fix(NoGlab, false, Mac), some("brew install glab"));
        assert_eq!(fix(NoGlab, false, Linux), some("sudo snap install glab"));
        assert_eq!(fix(NoGlab, true, Windows), some("winget install glab.glab"));
        let host = GlabNotAuthenticated("gitlab.example.com".into());
        assert_eq!(fix(host, true, Mac), some("glab auth login -h gitlab.example.com"));
        assert_eq!(
            fix(GlabNotAuthenticated(String::new()), true, Mac),
            some("glab auth login")
        );
    }
}
