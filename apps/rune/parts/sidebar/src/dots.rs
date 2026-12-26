//! The switchers' dots (`DotTrack.tsx`), shown and hidden by what they map.

use rune::{El, col};
use ui_base::faces::dot_track;
use ui_base::theme::Theme;

/// `reveal` is given the row to show or hide.
pub fn track(look: &Theme, count: usize, active: usize, reveal: impl FnOnce(El) -> El) -> El {
    // Its height is kept with nothing in it, so showing it moves nothing.
    let slot = col().h(6.0);
    match count < 2 {
        true => slot,
        false => slot.child(reveal(dot_track(look, count, active).a11y_hidden())),
    }
}
