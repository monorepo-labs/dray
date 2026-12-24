use rune::{Easing, El, LoopSpec, TextStyle, Transition, el, row, text};

use crate::Look;

/// `.shimmer-text`: a light passing over muted words, once a second. One line,
/// cut with "…" where there is no room.
pub fn shimmer(look: &Look, words: &str, font: TextStyle) -> El {
    let c = &look.c;
    // CSS draws a gradient twice as wide as the words, lit from 35% to 65% of
    // it, and moves it four widths in 2s. That is this band, 0.6 widths wide,
    // crossing two widths a second.
    let band = rune::text::measure(words, &[], font, None).0 * 0.6;
    let slide = |from: f32, to: f32| LoopSpec::slide(1.0, [from, 0.0], [to, 0.0]).easing(Easing::LINEAR);
    let (from, to) = (-1.0, 7.0 / 3.0);
    let still = |e: El| e.transition(Transition::none()).instant_changes();
    // The band travels and the lit copy slides back inside it, so it stays over the words.
    let lit = still(el().absolute(0.0, 0.0).w(band).h_full())
        .looping(slide(-from, -to))
        .child(text(words).font(font).color(c.foreground).absolute(0.0, 0.0));
    let window = still(el().key("light").absolute(0.0, 0.0).w(band).h_full())
        .clip_fade_x_linear(band / 2.0, band / 2.0)
        .looping(slide(from, to))
        .a11y_hidden()
        .child(lit);
    row()
        .min_w(0.0)
        .clip_x()
        .child(text(words).font(font).color(c.muted_foreground).truncate())
        .child(window)
}
