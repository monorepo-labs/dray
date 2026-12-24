//! What the server's git reads answer, as `serde` reads them.

use serde::Deserialize;

/// One path that differs between two snapshots.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    /// The name it had, for a rename.
    pub old_path: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub binary: bool,
}

/// Everything that changed between two snapshots.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChangeSet {
    pub base: String,
    /// The snapshot the list was built from, which a file's own read names again.
    pub head: String,
    pub files: Vec<ChangedFile>,
    pub added: u32,
    pub removed: u32,
}

/// One file's two sides. A side it did not have is `None`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVersions {
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub unreadable: Option<Unreadable>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unreadable {
    Binary,
    TooLarge,
}

/// Why there is no diff. "Not UTF-8" rather than "binary": git's own test is
/// for NULs, so such a file can have real line counts on the row above this.
pub fn unreadable_text(why: Unreadable) -> &'static str {
    match why {
        Unreadable::Binary => "Not UTF-8 text — no diff to show.",
        Unreadable::TooLarge => "File is too large to diff here.",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    /// The first parent. `None` on a root commit.
    pub parent: Option<String>,
    pub subject: String,
    pub body: String,
    pub author: String,
    pub author_email: String,
    pub authored_at: String,
}
