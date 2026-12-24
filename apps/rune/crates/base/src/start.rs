//! What the next task will start with. Three parts meet here: `new-task`
//! writes [`Start`], `pickers` writes [`Picks`], and the composer sends on both.
//! Each is read with `app.part::<Start>()`, like any part's own state.

use dray_core::events::ApprovalPolicy;
use dray_core::git::BranchList;
use serde_json::Value;

/// Where the next task runs, and which draft the composer is on.
#[derive(Clone, Default)]
pub struct Start {
    /// A checkout's path, or a stand-in for no project or a machine without one.
    pub project: Option<String>,
    /// Of `project`. `None` until read, and for a folder that is no repo.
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

/// What the reader picked for the composer, as picked: a stance this agent can't
/// honour is narrowed by whoever sends or warms, so a draft moved to another
/// agent still holds the one chosen. Opening a draft writes its picks here and
/// then says [`Action::Picked`](crate::Action::Picked). No model means nothing
/// is picked yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    /// As the wire spells it.
    pub harness: Value,
    pub model: String,
    /// As the wire spells it, `Null` for none.
    pub effort: Value,
    pub permission_mode: ApprovalPolicy,
    pub fast: bool,
}
