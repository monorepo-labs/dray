//! Highlighted code and diffs, in Dray's colours.
//!
//! Only the palette so far: `rune-highlights` finds the tokens and this says
//! what each is painted. The diff view, the file view and the picker's other
//! themes are the `code` part's (PARTS.md), over OpenCode's `opencode-code-view`.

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
    Color::srgb(if look.dark { 0xfafafa } else { 0x0a0a0a })
}

/// What code sits on: the theme's own ground, which is not the app's.
pub fn ground(look: &Theme) -> Color {
    Color::srgb(if look.dark { 0x0a0a0a } else { 0xffffff })
}

/// A diff's rows: Rune's `DiffView`, the one OpenCode's `opencode-code-view`
/// wraps. Used directly because that crate fixes a line at 24px where Dray's is
/// 20, and `Pal` carries colours but no sizes.
pub mod diff {
    use rune::{Color, TextStyle};
    use rune_kit_core::Kit;
    use rune_kit_core::diff::{DiffLook, FoldRow};
    use ui_theme::{Theme, type_};

    pub use rune_kit_core::diff::{DiffLabel, DiffMode, DiffState, DiffView, FileDiff};

    /// Two texts of one file as a diff, wrapped and in one column as the transcript wants it.
    pub fn state(path: &str, old: &str, new: &str) -> DiffState {
        let mut state = DiffState::new(vec![FileDiff::from_texts(path, old, new)]);
        state.set_mode(DiffMode::Unified);
        state.set_wrap(true);
        state
    }

    /// Mixes in Lab as `@pierre/diffs` does; Oklab is close enough to be the same colour on screen.
    fn mix(a: Color, share: f32, b: Color) -> Color {
        let (a, b) = (a.to_oklab(), b.to_oklab());
        Color::from_oklab(std::array::from_fn(|i| a[i] * share + b[i] * (1.0 - share)))
    }

    /// `@pierre/diffs`' own colours for the Pierre theme pair, formula by formula from its style sheet.
    pub fn look(look: &Theme) -> DiffLook {
        let dark = look.dark;
        let pick = |light, dark_| Color::srgb(if dark { dark_ } else { light });
        let (bg, fg) = (super::ground(look), super::plain(look));
        let ink = pick(0x000000, 0xffffff);
        let (add, del, modified) = (
            pick(0x18a46c, 0x07c480),
            pick(0xd52c36, 0xff2e3f),
            Color::srgb(0x009fff),
        );
        let line = |hue| mix(bg, if dark { 0.80 } else { 0.88 }, hue);
        let gutter = |hue| mix(bg, if dark { 0.85 } else { 0.91 }, hue);
        let word = |hue: Color| hue.alpha(if dark { 0.2 } else { 0.15 });
        let number = mix(fg, 0.65, bg);
        DiffLook::neutral(dark)
            .bg(bg)
            .text(fg)
            .muted(number)
            .faint(number)
            .border(bg)
            .hover(ink.alpha(if dark { 0.06 } else { 0.035 }))
            .added(line(add), gutter(add), word(add))
            .added_bar(add)
            .added_number(add)
            .removed(line(del), gutter(del), word(del))
            .removed_bar(del)
            .removed_number(del)
            .separator(mix(bg, if dark { 0.85 } else { 0.96 }, ink))
            .empty(mix(bg, 0.92, ink))
            .selected(
                mix(bg, if dark { 0.80 } else { 0.88 }, modified),
                mix(bg, if dark { 0.75 } else { 0.85 }, modified),
            )
            .selection(look.c.primary.alpha(0.25))
            .code_font(TextStyle {
                size: 13.0,
                line_height: 20.0,
                ..type_::CODE
            })
    }

    /// Puts Dray's look on a diff view; the caller adds its key and handlers.
    pub fn dressed<S: 'static>(view: DiffView<S>, theme: &Theme) -> DiffView<S> {
        view.look(look(theme))
            .syntax_theme(super::syntax(theme))
            .fold_row(FoldRow::LineInfo)
            .header_height(0.0)
    }

    /// What `DiffView::build` reads everything else from.
    pub fn kit(theme: &Theme) -> Kit {
        Kit::neutral(theme.dark)
    }
}
