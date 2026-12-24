//! A switcher's map: one dot an entry, the active one always in the middle, so the row
//! slides under a fixed centre (`DotTrack.tsx`).

use rune::{Curve, Easing, El, el, row};
use ui_theme::{Theme, fade};

const DOT: f32 = 4.0;
const PITCH: f32 = 8.0;
/// Five slots: odd, so there is a real middle for the active dot to sit in.
const WIDTH: f32 = PITCH * 5.0 - (PITCH - DOT);
const HEIGHT: f32 = 6.0;

/// The dots for `count` entries. It keeps its height with nothing to show, and draws
/// none for one entry: a lone dot would offer a step that goes nowhere.
pub fn dot_track(look: &Theme, count: usize, active: usize) -> El {
    let track = el().h(HEIGHT);
    if count < 2 {
        return track;
    }
    let dots = (0..count).map(|i| {
        let ink = match i == active {
            true => fade(look.c.foreground, 0.8),
            false => fade(look.c.muted_foreground, 0.3),
        };
        el().key(format!("dot/{i}")).size(DOT, DOT).radius(DOT / 2.0).fill(ink)
    });
    let slid = row()
        .key("dots")
        .gap(PITCH - DOT)
        .items_center()
        .children(dots)
        .offset((WIDTH - DOT) / 2.0 - active as f32 * PITCH, 0.0)
        .offset_motion(Curve::tween(0.2, Easing::EASE_OUT));
    track.w(WIDTH).child(
        row()
            .key("track")
            .size(WIDTH, HEIGHT)
            .items_center()
            .clip_x()
            .mask_fade_x(0.3, 0.3)
            .child(slid),
    )
}
