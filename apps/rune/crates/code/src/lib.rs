//! Highlighted code and diffs, as the React app draws them with `@pierre/diffs`
//! and Shiki: a file's diff, a ranged read, the edits of a patch, and the
//! colours of a Markdown fence.
//!
//! Rows are drawn here rather than by Rune's own `DiffView`, whose folds, bars,
//! gutter and stripes cannot be made to look the same. `rune-highlights` finds
//! the tokens and `colours.txt` says what Shiki would have painted them.

mod code_view;
mod diff_view;
mod fence;
mod file_colours;
mod file_edits;
mod held;
mod highlight;
mod hunks;
mod lines;
mod look;
mod myers;
mod rows;
mod sides;
#[cfg(test)]
mod tests;
mod themes;
mod words;

pub use code_view::code_view;
pub use diff_view::{DiffView, diff_view};
pub use fence::{FenceCode, Fences, highlight_fence};
pub use file_colours::FileColours;
pub use file_edits::{EditsOpen, FileEdit, file_edits};
pub use held::{on_ready, version};
pub use lines::Press;
pub use look::CodeLook;
pub use rows::{Line, Opened, Way};
pub use sides::{Counts, ReadRange, Sides, count_changes, count_unified_changes, edit_sides, read_range};
pub use themes::{CODE_THEME_KEY, CODE_THEMES, CodeTheme, Pair, code_theme_pair, stored_code_theme};

use rune::Color;
use rune_kit_core::syntax::SyntaxTheme;
use ui_theme::Theme;

/// The colours of Rune's own highlighter under `look`, for code this crate does not draw.
pub fn syntax(look: &Theme) -> SyntaxTheme {
    CodeLook::new(look, None).syntax()
}

/// Code no token colours, under `look`.
pub fn plain(look: &Theme) -> Color {
    CodeLook::new(look, None).plain()
}

/// What code sits on under `look`: the code theme's own ground, not the app's.
pub fn ground(look: &Theme) -> Color {
    CodeLook::new(look, None).ground()
}
