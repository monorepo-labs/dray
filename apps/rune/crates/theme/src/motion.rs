//! App.css's animations, and the two of Tailwind's own that components use. Every one is Rune's own loop, so nothing redraws the view.

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Anim, Beat, Color, Curve, Easing, El, LoopSpec, Sequence, StepPosition, el, row};

use crate::Theme;

/// Tailwind's `transition-colors`, and what `transition-*` takes when it names no time.
pub const TRANSITION: Anim = Curve::tween_proportional(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0));

/// How far to each side of its middle the shimmer's band reaches, in widths of the text.
const BAND: f32 = 0.3;

/// `shimmer-text` and `shimmer-mask`: `draw` in the muted ink, with a band of the
/// full ink travelling across it, once a second. Reduced motion stills it.
///
/// `draw` is called more than once and must draw the same thing in the ink it is given.
pub fn shimmer(look: &Theme, draw: impl Fn(Color) -> El) -> El {
    let slide = |from: f32| {
        let (from, to) = ([from, 0.0], [from + 2.0, 0.0]);
        LoopSpec::slide(1.0, from, to).easing(Easing::LINEAR)
    };
    let half = |x| 0.5 + x * BAND;
    let stops = [(0.0, 0.0), (half(-1.0), 0.0), (0.5, 1.0), (half(1.0), 0.0), (1.0, 0.0)];
    // A window onto the lit copy slides across while the copy slides back under it.
    let band = |key: &str, from: f32| {
        let back = LoopSpec::slide(1.0, [-from, 0.0], [-from - 2.0, 0.0]).easing(Easing::LINEAR);
        let lit = el()
            .key("lit")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .looping(back)
            .child(draw(look.c.foreground));
        el().key(key)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .a11y_hidden()
            .mask_linear(FRAC_PI_2, stops)
            .looping(slide(from))
            .child(lit)
    };
    // The stylesheet's band is two widths from the next, so one leaves as another
    // arrives. Split so that where a loop rests, halfway, is where CSS rests too.
    row()
        .child(draw(look.c.muted_foreground))
        .child(band("leaving", -0.5))
        .child(band("arriving", -2.5))
}

/// Runs whatever the reader asked of motion: only the shimmer listens there.
fn forever(e: El, beats: &'static [Beat]) -> El {
    e.looping(LoopSpec::sequence(Sequence::new(beats).repeating()).essential(true))
}

/// `animate-rec-blink`: a recording light, fading out and back.
pub fn rec_blink(e: El) -> El {
    const BEATS: &[Beat] = &[Beat::new(0.0), Beat::new(1.2).opacity(0.2), Beat::new(2.4)];
    forever(e, BEATS)
}

/// `animate-rec-pulse`: dictation's light, which breathes rather than blinks.
pub fn rec_pulse(e: El) -> El {
    const BEATS: &[Beat] = &[Beat::new(0.0), Beat::new(0.7).opacity(0.3), Beat::new(1.4)];
    forever(e, BEATS)
}

/// `animate-talk`: a speaking face, whose uneven steps read as words.
pub fn talk(e: El) -> El {
    const fn beat(percent: f64, scale: f32) -> Beat {
        Beat::new(1.6 * percent / 100.0).scale(scale)
    }
    const BEATS: &[Beat] = &[
        beat(0.0, 1.02),
        beat(12.0, 1.1),
        beat(24.0, 1.04),
        beat(38.0, 1.12),
        beat(52.0, 1.03),
        beat(64.0, 1.08),
        beat(80.0, 1.02),
        beat(90.0, 1.09),
        beat(100.0, 1.02),
    ];
    forever(e, BEATS)
}

/// `animate-subtask-spin`: a sixth of a turn at a time, so a lit arm steps round.
pub fn subtask_spin(e: El) -> El {
    const BEATS: &[Beat] = &[
        Beat::new(0.0),
        Beat::new(0.9).rotate(TAU).easing(Easing::Steps(6, StepPosition::End)),
    ];
    forever(e, BEATS)
}

/// Tailwind's `animate-pulse`: what a skeleton does while it waits.
pub fn pulse(e: El) -> El {
    const EASE: Easing = Easing::cubic(0.4, 0.0, 0.6, 1.0);
    const BEATS: &[Beat] = &[
        Beat::new(0.0),
        Beat::new(1.0).opacity(0.5).easing(EASE),
        Beat::new(2.0).easing(EASE),
    ];
    forever(e, BEATS)
}

/// Tailwind's `animate-ping`: a ring that swells and is gone, then waits its turn.
pub fn ping(e: El) -> El {
    const EASE: Easing = Easing::cubic(0.0, 0.0, 0.2, 1.0);
    const BEATS: &[Beat] = &[
        Beat::new(0.0),
        Beat::new(0.75).scale(2.0).opacity(0.0).easing(EASE),
        Beat::new(1.0).scale(2.0).opacity(0.0),
    ];
    forever(e, BEATS)
}
