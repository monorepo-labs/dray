use rune::El;
use ui_theme::radius;

use crate::{Look, popover_surface};

/// `alert.tsx`'s frame: a popover's surface, since it floats over a page
/// rather than sitting in one. The caller lays out what is inside,
/// whose own ink is `--popover-foreground`.
pub fn alert(look: &Look, e: El) -> El {
    popover_surface(look, e)
        .role("alert")
        .radius(radius::LG)
        .border(1.0, look.c.border)
}
