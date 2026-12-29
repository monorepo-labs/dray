//! Where the next task will start. `new-task` writes [`Start`] and the composer
//! sends on it, with the picks in [`ui_store::Controls`]. It is read with
//! `app.part::<Start>()`, like any part's own state.

use dray_core::git::BranchList;

/// Where the next task runs, and which draft the composer is on.
#[derive(Clone, Default)]
pub struct Start {
    /// Of the store's `project`. `None` until read, and for a folder that is no repo.
    pub branches: Option<BranchList>,
    pub branch: Option<String>,
    /// Whether the task gets a worktree of its own.
    pub worktree: bool,
    /// The branch that worktree starts on, `None` for the default one.
    pub base: Option<String>,
    /// The reader's own sandbox account the task gets a machine on, in place of
    /// the checkout's.
    pub sandbox: Option<String>,
    /// The open draft's id.
    pub draft: Option<String>,
    /// ⌘S was pressed inside a draft, which saves itself: the hint under the
    /// composer lights up to say so.
    pub nudged: bool,
    /// Tasks saved to start later, as the sidebar lists them.
    pub drafts: Vec<DraftRow>,
}

/// What the rest of the app knows of the Feed, which the `feed` part keeps.
#[derive(Clone, Default)]
pub struct FeedFacts {
    /// Posts still waiting on the reader, which its row in the sidebar counts.
    pub waiting: usize,
    /// The composer key of the reply open there, which dictation speaks into.
    pub reply: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftRow {
    pub id: String,
    /// Its first line, or "Empty draft".
    pub title: String,
    pub project: Option<String>,
    pub created: String,
}

impl Start {
    /// Which composer the new-task page shows: the draft's, else its own. It is
    /// the `session` that composer says and hears in [`Typing`](crate::Typing)
    /// and [`Action::Compose`](crate::Action::Compose).
    pub fn composer_key(&self) -> Option<String> {
        self.draft.as_deref().map(draft_key)
    }
}

/// An open draft's composer key. Never a session's id, which is a bare uuid.
pub fn draft_key(id: &str) -> String {
    format!("draft:{id}")
}
