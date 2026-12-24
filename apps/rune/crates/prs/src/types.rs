//! What the server answers about pull requests. The core only writes most of
//! these, so they are read here under the same names; a test holds the two together.

pub use dray_core::github::{PrChecksState, PrListing, PrMark, PrMarkState};
use serde::{Deserialize, Serialize};
use ui_base::{Value, error_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Success,
    Failure,
    Pending,
    Skipped,
    Cancelled,
    Neutral,
    /// One a newer server added.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrCheck {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    pub workflow: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentKind {
    Comment,
    Approved,
    ChangesRequested,
    Reviewed,
    /// One a newer server added.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrComment {
    /// Empty from a server older than the pull requests page.
    #[serde(default)]
    pub id: String,
    pub author: String,
    pub avatar: Option<String>,
    pub body: String,
    pub created_at: String,
    pub url: String,
    pub kind: CommentKind,
    /// `path:line`, or the path alone once GitHub has forgotten the line.
    pub path: Option<String>,
    pub resolved: bool,
    pub replies: Vec<PrComment>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub is_draft: bool,
    pub author: String,
    pub base_ref_name: String,
    pub head_ref_name: String,
    pub head_ref_exists: bool,
    pub is_cross_repository: bool,
    pub mergeable: String,
    pub merge_state_status: String,
    pub review_decision: Option<String>,
    pub checks: Vec<PrCheck>,
    pub comments: Vec<PrComment>,
    pub additions: u32,
    pub deletions: u32,
    pub changed_files: u32,
    pub updated_at: String,
    #[serde(default)]
    pub squash_on_merge: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerState {
    Requested,
    Approved,
    ChangesRequested,
    Commented,
    /// One a newer server added.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrReviewer {
    pub name: String,
    pub avatar: Option<String>,
    pub state: ReviewerState,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PrLabel {
    pub name: String,
    pub color: String,
}

/// What the pull requests page says of a pull request beside its checks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrDetail {
    pub body: String,
    pub created_at: String,
    pub author_avatar: Option<String>,
    pub labels: Vec<PrLabel>,
    pub reviewers: Vec<PrReviewer>,
}

/// Why a read has nothing to show, when the reason is not "there is no PR".
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "detail")]
pub enum PrUnavailable {
    NoCli,
    NotAuthenticated,
    NoRemote,
    NoGlab,
    /// The GitLab host `glab` is logged out of.
    GlabNotAuthenticated(String),
    Other(String),
}

impl PrUnavailable {
    /// The refusal as the server types it, or the text of anything else.
    pub fn of(error: &Value) -> PrUnavailable {
        serde_json::from_value(error.clone()).unwrap_or_else(|_| {
            let said = error["detail"].as_str().map(str::to_string);
            PrUnavailable::Other(said.unwrap_or_else(|| error_text(error)))
        })
    }

    /// Whether no retry can mend it: no CLI here, or no remote. Logged out is
    /// retried, since logging in mends it.
    pub fn gave_up(&self) -> bool {
        matches!(
            self,
            PrUnavailable::NoCli | PrUnavailable::NoGlab | PrUnavailable::NoRemote
        )
    }

    /// Whether it is a CLI to install or sign in to, which keeps the tab and
    /// draws the cure rather than an error line.
    pub fn cli_missing(&self) -> bool {
        !matches!(self, PrUnavailable::NoRemote | PrUnavailable::Other(_))
    }
}

/// Whether a machine's own `gh` reaches a repo.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepoAccess {
    Ok,
    NoCli,
    NotAuthenticated,
    NoAccess,
    Unknown { detail: String },
}

#[cfg(test)]
mod tests {
    use dray_core::{github, issues, projects};
    use serde::de::DeserializeOwned;
    use ui_base::json;

    use super::*;

    fn read<T: DeserializeOwned>(core: impl Serialize) -> T {
        serde_json::from_value(serde_json::to_value(core).unwrap()).unwrap()
    }

    #[test]
    fn reads_what_the_core_writes() {
        let comment = github::PrComment {
            id: "c".into(),
            author: "ada".into(),
            avatar: None,
            body: "Looks good".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            url: "u".into(),
            kind: github::CommentKind::ChangesRequested,
            path: Some("src/pr.rs:4".into()),
            resolved: true,
            replies: Vec::new(),
        };
        let pr: PullRequest = read(github::PullRequest {
            number: 7,
            title: "t".into(),
            url: "u".into(),
            state: "OPEN".into(),
            is_draft: false,
            author: "ada".into(),
            base_ref_name: "main".into(),
            head_ref_name: "feature".into(),
            head_ref_exists: true,
            is_cross_repository: false,
            mergeable: "MERGEABLE".into(),
            merge_state_status: "CLEAN".into(),
            review_decision: None,
            checks: vec![github::PrCheck {
                name: "ci".into(),
                state: github::CheckState::Pending,
                url: None,
                workflow: Some("CI".into()),
                avatar: None,
            }],
            comments: vec![comment],
            additions: 3,
            deletions: 1,
            changed_files: 2,
            updated_at: "2026-01-01T00:00:00Z".into(),
            squash_on_merge: None,
        });
        assert_eq!(pr.checks[0].state, CheckState::Pending);
        assert_eq!(pr.comments[0].kind, CommentKind::ChangesRequested);

        let detail: PrDetail = read(github::PrDetail {
            body: "b".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            author_avatar: None,
            labels: vec![issues::IssueLabel {
                name: "bug".into(),
                color: "ff0000".into(),
            }],
            reviewers: vec![github::PrReviewer {
                name: "ada".into(),
                avatar: None,
                state: github::ReviewerState::ChangesRequested,
            }],
        });
        assert_eq!(detail.reviewers[0].state, ReviewerState::ChangesRequested);

        for (core, ours) in [
            (github::PrUnavailable::NoCli, PrUnavailable::NoCli),
            (github::PrUnavailable::NotAuthenticated, PrUnavailable::NotAuthenticated),
            (github::PrUnavailable::NoRemote, PrUnavailable::NoRemote),
            (github::PrUnavailable::NoGlab, PrUnavailable::NoGlab),
            (
                github::PrUnavailable::GlabNotAuthenticated("h".into()),
                PrUnavailable::GlabNotAuthenticated("h".into()),
            ),
            (
                github::PrUnavailable::Other("x".into()),
                PrUnavailable::Other("x".into()),
            ),
        ] {
            assert_eq!(PrUnavailable::of(&serde_json::to_value(core).unwrap()), ours);
        }
        assert_eq!(
            read::<RepoAccess>(projects::RepoAccess::Unknown { detail: "d".into() }),
            RepoAccess::Unknown { detail: "d".into() }
        );
        assert_eq!(read::<RepoAccess>(projects::RepoAccess::NoAccess), RepoAccess::NoAccess);
        for (ours, core) in [
            (MergeMethod::Merge, github::MergeMethod::Merge),
            (MergeMethod::Squash, github::MergeMethod::Squash),
            (MergeMethod::Rebase, github::MergeMethod::Rebase),
        ] {
            assert_eq!(json!(ours), json!(core));
        }
    }

    #[test]
    fn gives_up_only_where_no_retry_can_mend_it() {
        let gave_up = |error: Value| PrUnavailable::of(&error).gave_up();
        assert!(gave_up(json!({ "kind": "no_cli" })));
        assert!(gave_up(json!({ "kind": "no_remote" })));
        assert!(!gave_up(json!({ "kind": "not_authenticated" })));
        assert!(gave_up(json!({ "kind": "no_glab" })));
        assert!(!gave_up(
            json!({ "kind": "glab_not_authenticated", "detail": "gitlab.example.com" })
        ));
        assert!(!gave_up(
            json!({ "kind": "other", "detail": "API rate limit exceeded" })
        ));
        assert!(!gave_up(json!("not connected")));
        assert!(!gave_up(Value::Null));
    }

    #[test]
    fn a_refusal_in_words_keeps_them() {
        assert_eq!(
            PrUnavailable::of(&json!("not connected")),
            PrUnavailable::Other("not connected".into())
        );
        assert_eq!(
            PrUnavailable::of(&json!({ "kind": "brand_new", "detail": "say this" })),
            PrUnavailable::Other("say this".into())
        );
    }
}
