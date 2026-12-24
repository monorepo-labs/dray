//! The theme picker: every palette as a named square, picked by looking at it
//! (`ThemeSwatches.tsx`). Settings' Theme row draws it.

use std::f32::consts::PI;

use rune::{Color, Cursor, El, Tx, col, el, row, text};

use crate::{Mode, Palette, Theme, fade, is_dark, motion::TRANSITION, radius, type_};

/// The row of swatches. The caller names it with `.label(…)`.
///
/// Each draws its own palette in the reader's chosen `mode`, not the window's: a
/// dark-only palette is dark while the ones beside it stay light. `compact` drops
/// the names for smaller squares. Arrows, Home and End move and pick at once.
pub fn swatches<S: 'static>(
    look: &Theme,
    mode: Mode,
    system_dark: bool,
    compact: bool,
    pick: fn(&mut S, Palette, &mut Tx),
) -> El {
    let one = |palette: Palette| {
        let on = palette == look.palette;
        let own = Theme::new(palette, is_dark(palette, mode, system_dark), false);
        let mut button = col()
            .key(palette.id())
            .role("radio")
            .checked(on)
            .label(palette.label())
            .cursor(Cursor::Pointer)
            .focusable(true)
            // `outline-none`: what focus shows is the pick it moves with it.
            .focus_ring(0.0, 0.0, Color::TRANSPARENT)
            .hover_group_pointer()
            .items_center()
            .gap(6.0)
            .on_press(move |s: &mut S, tx: &mut Tx| pick(s, palette, tx))
            .child(square(&own, on, if compact { 32.0 } else { 48.0 }));
        if !compact {
            let ink = if on { look.c.foreground } else { look.c.muted_foreground };
            button = button.child(text(palette.label()).font(type_::UI).color(ink));
        }
        button
    };
    row()
        .role("radiogroup")
        .focus_group()
        .items_start()
        .gap(if compact { 8.0 } else { 12.0 })
        .children(Palette::ALL.map(one))
}

/// The palette's page with a wedge of its card, which is what tells the dark ones apart.
fn square(own: &Theme, on: bool, size: f32) -> El {
    let (page, card) = (own.c.background, own.var("--surface-card"));
    // CSS's 135deg, whose hard stop sits at 52%.
    let fill = [(0.0, page), (0.52, page), (0.52, card), (1.0, card)];
    let e = el()
        .key("swatch")
        .size(size, size)
        .radius(radius::MD)
        .linear_gradient(PI * 0.75, fill)
        .group_motion(TRANSITION, TRANSITION);
    if on {
        e.border(1.0, Color::TRANSPARENT).outline(2.0, 2.0, own.c.ring)
    } else {
        e.border(1.0, own.c.border)
            .group_border(fade(own.c.muted_foreground, 0.6))
    }
}
