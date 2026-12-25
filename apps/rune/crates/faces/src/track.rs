//! A switcher's map: one dot an entry, the active one always in the middle, so the row
//! slides under a fixed centre (`DotTrack.tsx`).

use rune::{Color, Curve, Easing, El, el, row};
use ui_theme::{Theme, fade};

const DOT: f32 = 4.0;
const PITCH: f32 = 8.0;
/// Five slots: odd, so there is a real middle for the active dot to sit in.
const WIDTH: f32 = PITCH * 5.0 - (PITCH - DOT);
const HEIGHT: f32 = 6.0;
/// Tailwind's `ease-out` and `transition-colors`.
const SLIDE: Curve = Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0));
const COLOURS: Curve = Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// The dots for `count` entries. It keeps its height with nothing to show, and draws
/// none for one entry: a lone dot would offer a step that goes nowhere.
pub fn dot_track(look: &Theme, count: usize, active: usize) -> El {
    let track = el().h(HEIGHT);
    if count < 2 {
        return track;
    }
    let dots = (0..count).map(|i| {
        // One colour over the other, since a fill has no curve of its own here.
        let ink = |key: &'static str, ink: Color, on: bool| {
            let dot = el().key(key).absolute(0.0, 0.0).size(DOT, DOT).radius(DOT / 2.0);
            dot.fill(ink)
                .opacity(f32::from(u8::from(on)))
                .opacity_motion(COLOURS)
                .animated_changes()
        };
        el().key(format!("dot/{i}"))
            .size(DOT, DOT)
            .child(ink("off", fade(look.c.muted_foreground, 0.3), i != active))
            .child(ink("on", fade(look.c.foreground, 0.8), i == active))
    });
    let slid = row()
        .key("dots")
        .gap(PITCH - DOT)
        .items_center()
        .children(dots)
        .offset((WIDTH - DOT) / 2.0 - active as f32 * PITCH, 0.0)
        .offset_motion(SLIDE)
        .animated_changes();
    // Not `mask_fade_x`, which draws nothing faded the first time it comes up.
    let ends = WIDTH * 0.3;
    track.w(WIDTH).child(
        row()
            .key("track")
            .size(WIDTH, HEIGHT)
            .items_center()
            .clip_x()
            .clip_fade_x_linear(ends, ends)
            .child(slid),
    )
}
