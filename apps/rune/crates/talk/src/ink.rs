//! Centres an emoji by its ink rather than by its box (`lib/emojiInk.ts`):
//! every font puts every glyph at its own spot.

use rune::TextStyle;
use rune::text::{ink, measure};

/// How far to move `emoji`, its text box centred, so its ink looks centred.
/// `None` where nothing was drawn.
pub fn nudge(emoji: &str, style: TextStyle) -> Option<(f32, f32)> {
    let ink = ink(emoji, style)?;
    Some(centring(ink.bounds, ink.mass, measure(emoji, &[], style, None)))
}

/// From ink in a text box `size` big to that box's centre: across by its
/// bounds, since an emoji is lopsided sideways by design. Upright by halfway
/// between the bounds' middle and the centre of mass. By bounds alone a thumb
/// sat low under its heavy fist and a heart high over its point; by mass alone
/// they went as far the other way.
fn centring([x, y, w, h]: [f32; 4], mass: [f32; 2], size: (f32, f32)) -> (f32, f32) {
    let middle = (y + h / 2.0 + mass[1]) / 2.0;
    (size.0 / 2.0 - (x + w / 2.0), size.1 / 2.0 - middle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: (f32, f32), want: (f32, f32)) {
        let near = |a: f32, b: f32| (a - b).abs() < 0.005;
        assert!(near(got.0, want.0) && near(got.1, want.1), "{got:?} is not {want:?}");
    }

    #[test]
    fn moves_the_inks_bounds_onto_the_centre_across_and_its_middle_upright() {
        // In a box 20 by 30: ink 1 to 17 across, 1 to 19 down, its mass at 8.
        close(centring([1.0, 1.0, 16.0, 18.0], [3.0, 8.0], (20.0, 30.0)), (1.0, 6.0));
    }

    #[test]
    fn puts_the_middle_halfway_between_the_bounds_and_the_mass() {
        // Bounds 0 to 10, middle 5; a heavy foot pulls the mass to 7.5.
        close(centring([0.0, 0.0, 10.0, 10.0], [5.0, 7.5], (10.0, 10.0)), (0.0, -1.25));
    }

    #[test]
    fn keeps_fractions_so_a_quarter_pixel_off_is_put_right() {
        close(centring([0.0, 0.0, 17.5, 17.0], [0.0, 8.5], (18.0, 17.5)), (0.25, 0.25));
    }
}
