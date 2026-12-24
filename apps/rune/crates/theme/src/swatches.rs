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
        .focus_group_active(look.palette.id())
        .focus_group_wrap(true)
        .items_start()
        .gap(if compact { 8.0 } else { 12.0 })
        .children(Palette::ALL.map(one))
}

/// The palette's page with a wedge of its card, which is what tells the dark ones apart.
fn square(own: &Theme, on: bool, size: f32) -> El {
    let (page, card) = (own.c.background, own.var("--surface-card"));
    // CSS's 135deg, whose hard stop sits at 52%.
    let fill = [(0.0, page), (0.52, page), (0.52, card), (1.0, card)];
    let inside = size - 2.0;
    // CSS sizes a background to the box inside the border and repeats it beneath,
    // so the wedge's far side comes round to the left and top edges.
    let repeat = |w, h| el().absolute(0.0, 0.0).size(w, h).fill(card);
    let edge = el()
        .key("edge")
        .absolute(0.0, 0.0)
        .size(size, size)
        .radius(radius::MD)
        .group_motion(TRANSITION, TRANSITION);
    let edge = if on {
        edge.border(1.0, Color::TRANSPARENT)
    } else {
        edge.border(1.0, own.c.border)
            .group_border(fade(own.c.muted_foreground, 0.6))
    };
    let paint = el()
        .key("paint")
        .size(size, size)
        .clip_rounded(radius::MD)
        .fill(page)
        .child(repeat(1.0, size - 1.0))
        .child(repeat(size - 1.0, 1.0))
        .child(
            el().absolute(1.0, 1.0)
                .size(inside, inside)
                .linear_gradient(PI * 0.75, fill),
        )
        .child(edge);
    // Apart from the paint, whose clip would take the outline too.
    let swatch = el().key("swatch").size(size, size).radius(radius::MD).child(paint);
    if on {
        swatch.outline(2.0, 2.0, own.c.ring)
    } else {
        swatch
    }
}
