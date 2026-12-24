//! Pure rules over text: what in a prompt or reply is a file, a session, an issue, a PR, a link.
//!
//! Every offset here is a UTF-8 byte offset, where React's count UTF-16 units.

pub mod borrowed;
pub mod file_path;
pub mod highlight;
pub mod markdown;
pub mod marks;
pub mod mention;
pub mod open_link;
pub mod pr_mention;
pub mod session_tag;
pub mod slash;
pub mod space;
pub mod table;

pub use space::is_space;

/// A text after a pick landed in it, and where the caret goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    pub text: String,
    pub caret: usize,
}

/// The token a menu is filtering on, and what a pick replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    /// Everything after the opener to the token's end, not to the caret, so
    /// backing up to fix a typo filters on the corrected whole.
    pub query: String,
}
