/// What a notice is about. It picks the card's button, its colour and how long it stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    Completed,
    Asking,
    /// Offers to delete a settled task's worktree.
    Worktree,
    /// A pull request turned ready to merge.
    Pr,
    WorktreeFailed,
    IssueFailed,
    DraftSaved,
}

/// One in-app card. What it reports on and its kind are its identity: a second
/// of the same kind replaces the first.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// A session's id, bar two kinds: `IssueFailed` names an issue and
    /// `DraftSaved` a draft.
    pub about: String,
    pub kind: NoticeKind,
    /// "Needs permission", "Done". It doesn't name the session: the sidebar marks the row.
    pub label: String,
    /// Drawn muted beside the label.
    pub subject: Option<String>,
    /// A second line.
    pub detail: Option<String>,
}

impl Notice {
    pub fn new(about: impl Into<String>, kind: NoticeKind, label: impl Into<String>) -> Notice {
        Notice {
            about: about.into(),
            kind,
            label: label.into(),
            subject: None,
            detail: None,
        }
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// The app's own clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Notification,
    Celebration,
    DictationStart,
    DictationStop,
}
