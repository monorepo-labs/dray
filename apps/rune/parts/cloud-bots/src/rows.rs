//! What this page's rows have in common past what every Settings tab shares.

use rune::{Color, El, TextStyle, col, text};
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::theme::Theme;
use ui_base::{fade, type_};

/// A call's failure, in words that may hold a path no line has room for.
pub fn failed(look: &Look, error: &str) -> El {
    text(error).font(type_::UI).color(look.c.destructive).wrap_anywhere()
}

/// [`failed`] under the card it came from.
pub fn failure(look: &Look, error: Option<&String>) -> Option<El> {
    error.map(|e| col().w_full().px(4.0).child(failed(look, e)))
}

/// A small button, as every row here ends in.
pub fn button(key: &str, label: impl Into<String>, variant: Variant) -> Button {
    Button::new(key).label(label).variant(variant).size(Size::Sm)
}

/// Tailwind's own sizes, for the few lines set outside the interface's scale.
pub const fn sized(size: f32, line: f32, weight: f32) -> TextStyle {
    TextStyle {
        line_height: line,
        ..TextStyle::new(size, weight)
    }
}

/// The hairline round a panel on a card.
pub fn hairline(look: &Theme) -> Color {
    fade(look.c.foreground, 0.06)
}
