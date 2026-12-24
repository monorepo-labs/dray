//! `DotTrack.tsx`, until the faces crate has it.

use rune::{El, col, el, row};
use ui_base::fade;
use ui_base::theme::Theme;

const DOT: f32 = 4.0;
const PITCH: f32 = 8.0;
/// Five slots: odd, so there is a middle for the active dot to sit in.
const WIDTH: f32 = PITCH * 5.0 - 4.0;
const SLIDE: rune::Anim = rune::Anim::new(rune::Curve::tween(0.2, rune::Easing::cubic(0.0, 0.0, 0.2, 1.0)));

/// A switcher's map: one dot an entry, the active one always in the middle, so
/// the row slides under a fixed centre. `reveal` is given the row to show or hide.
pub fn track(look: &Theme, count: usize, active: usize, reveal: impl FnOnce(El) -> El) -> El {
    // Its height is kept with nothing in it, so showing it moves nothing.
    let slot = col().h(6.0);
    if count < 2 {
        return slot;
    }
    let c = &look.c;
    let dots = (0..count).map(|i| {
        let ink = match i == active {
            true => fade(c.foreground, 0.8),
            false => fade(c.muted_foreground, 0.3),
        };
        el().size(DOT, DOT).radius(DOT / 2.0).fill(ink)
    });
    let dots = row()
        .gap(PITCH - DOT)
        .items_center()
        .children(dots)
        .absolute(0.0, 1.0)
        .offset(WIDTH / 2.0 - DOT / 2.0 - active as f32 * PITCH, 0.0)
        .offset_motion(SLIDE);
    slot.child(reveal(
        el().w(WIDTH).h(6.0).mask_fade_x(0.3, 0.3).a11y_hidden().child(dots),
    ))
}
