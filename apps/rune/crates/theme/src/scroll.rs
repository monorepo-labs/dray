//! App.css's two scroll bars. Put on a viewport with `ScrollBar::scroll_bar_styled`.

pub use rune_kit_core::{ScrollBar, ScrollBarStyle};

use crate::{Theme, fade, mix};
use rune::Color;

/// How thick the bar is, and the room a viewport leaves beside its content for it.
pub const SCROLL_BAR: f32 = 8.0;

impl Theme {
    /// The bar every scrolling box has: there whenever its content overflows.
    pub fn scroll_bar(&self) -> ScrollBarStyle {
        ScrollBarStyle::native(self.c.border, fade(self.c.muted_foreground, 0.4))
            .always_visible()
            .width(SCROLL_BAR)
            .hover_width(SCROLL_BAR)
            .track_inset(0.0)
    }

    /// `scrollbar-overlay` and a table's: shown only while the pointer is over the box.
    pub fn scroll_bar_overlay(&self) -> ScrollBarStyle {
        let thumb = mix(self.c.muted_foreground, 0.35, Color::TRANSPARENT);
        ScrollBarStyle::native(thumb, thumb)
    }
}
