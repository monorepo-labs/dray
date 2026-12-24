use crate::types::PrComment;

/// The view of the open task's branch, by the name [`crate::show_prs`] takes:
/// the panel's tab, its badge and its refresh button all read this one.
pub const TASK_VIEW: &str = "task";
/// The view of the pull request open on the pull requests page.
pub const PAGE_VIEW: &str = "page";

/// A comment's id as the prompt picks it: GitHub's own where the server sends
/// one, else its link and time. `commentKey` in `prInbox.ts`.
pub fn comment_key(comment: &PrComment) -> String {
    match comment.id.as_str() {
        "" => format!("{}\0{}", comment.url, comment.created_at),
        id => id.into(),
    }
}
