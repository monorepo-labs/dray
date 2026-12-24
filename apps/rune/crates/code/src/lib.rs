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
pub use file_edits::{EditsOpen, FileEdit, file_edits};
pub use held::{on_ready, version};
pub use lines::Press;
pub use look::CodeLook;
pub use rows::{Line, Opened, Way};
pub use sides::{Counts, ReadRange, Sides, count_changes, count_unified_changes, edit_sides, read_range};
pub use themes::{CODE_THEME_KEY, CODE_THEMES, CodeTheme, Pair, code_theme_pair, stored_code_theme};

use rune::Color;
use rune_kit_core::syntax::{Syntax, SyntaxTheme};
use ui_theme::Theme;

/// What each kind of token is painted: `@pierre/theme`'s light and dark, by the
/// TextMate scope each kind stands for. Only the default pair; see the picker.
const PIERRE: [(Syntax, u32, u32); 17] = [
    (Syntax::Keyword, 0xd32a61, 0xff678d),
    (Syntax::String, 0x199f43, 0x5ecc71),
    (Syntax::Number, 0x1ca1c7, 0x68cdf2),
    (Syntax::Comment, 0x737373, 0x737373),
    (Syntax::Type, 0xa631be, 0xd568ea),
    (Syntax::Function, 0x693acf, 0x9d6afb),
    (Syntax::Property, 0xd47628, 0xffa359),
    (Syntax::Punctuation, 0x636363, 0x636363),
    (Syntax::Inserted, 0x199f43, 0x5ecc71),
    (Syntax::Deleted, 0xd32a61, 0xff678d),
    (Syntax::Parameter, 0x636363, 0xa3a3a3),
    (Syntax::Heading, 0xd5512f, 0xff855e),
    (Syntax::Link, 0x693acf, 0x9d6afb),
    (Syntax::Operator, 0x636363, 0x636363),
    (Syntax::Regex, 0x17a5af, 0x64d1db),
    (Syntax::Attribute, 0x18a46c, 0x60d199),
    (Syntax::Variable, 0xd47628, 0xffa359),
];

/// The colours code is drawn in under `look`.
pub fn syntax(look: &Theme) -> SyntaxTheme {
    let pick = |light, dark| Color::srgb(if look.dark { dark } else { light });
    PIERRE
        .iter()
        .fold(SyntaxTheme::neutral(look.dark), |t, (kind, light, dark)| {
            t.with(*kind, pick(*light, *dark))
        })
}

/// Code no token colours.
pub fn plain(look: &Theme) -> Color {
    CodeLook::new(look, None).fg
}
