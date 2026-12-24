use rune::El;
use rune_kit_core::ScrollBarStyle;

use crate::Look;
use ui_theme::fade;

/// What the bar takes from the box: leave it as end padding while it overflows.
pub const SCROLL_BAR: f32 = 8.0;

/// The app's own scroll bar (`::-webkit-scrollbar` in App.css) over the end
/// edge of `viewport`, which fills its parent. There while the content overflows.
pub fn scroll_bar(look: &Look, viewport: El) -> El {
    ScrollBarStyle::native(look.c.border, fade(look.c.muted_foreground, 0.4))
        .webkit_parts(SCROLL_BAR, 0.0, 0.0)
        .inside()
        .always_visible()
        .fill_viewport(viewport)
}
