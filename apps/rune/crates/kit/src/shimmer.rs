use rune::{Easing, El, LoopSpec, TextStyle, Transition, el, row, text};

use crate::Look;

/// `.shimmer-text`: a light passing over muted words, once a second. One line,
/// cut with "…" where there is no room.
pub fn shimmer(look: &Look, words: &str, font: TextStyle) -> El {
    let c = &look.c;
    // CSS draws a gradient twice as wide as the box, lit from 35% to 65% of it,
    // and moves it four widths in 2s. That is this band, 0.6 widths wide,
    // crossing two widths a second. Of the box and not the words, which may be cut.
    const BAND: f32 = 0.6;
    let slide = |from: f32, to: f32| LoopSpec::slide(1.0, [from, 0.0], [to, 0.0]).easing(Easing::LINEAR);
    let (from, to) = (-1.0, 7.0 / 3.0);
    let still = |e: El| e.transition(Transition::none()).instant_changes();
    let line = |ink| text(words).font(font).color(ink).truncate();
    // The band travels and the lit copy slides back inside it, so it stays over the words.
    let lit = still(row().absolute(0.0, 0.0).w_frac(1.0 / BAND).h_full())
        .looping(slide(-from * BAND, -to * BAND))
        .child(line(c.foreground));
    let window = still(el().key("light").absolute(0.0, 0.0).w_frac(BAND).h_full())
        .mask_fade_x(0.5, 0.5)
        .looping(slide(from, to))
        .a11y_hidden()
        .child(lit);
    row().shrink().clip_x().child(line(c.muted_foreground)).child(window)
}
