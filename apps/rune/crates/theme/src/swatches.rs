//! The theme picker: every palette as a named square, picked by looking at it
//! (`ThemeSwatches.tsx`). Settings' Theme row draws it.

use std::f32::consts::PI;

use rune::{Color, Cursor, El, Key, KeyEvent, Tx, col, el, row, text};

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
            .tab_index(if on { 0 } else { -1 })
            // `outline-none`: focus shows on the square's edge instead.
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
    // By hand and not a `focus_group`, whose arrows step from what has focus. These
    // step from the pick, which the theme's own chord may have moved since.
    let at = Palette::ALL.iter().position(|p| *p == look.palette).unwrap_or(0);
    let count = Palette::ALL.len();
    let rove = move |s: &mut S, key: &KeyEvent, tx: &mut Tx| {
        if key.mods.cmd || key.mods.ctrl || key.mods.alt {
            return false;
        }
        let to = match key.key {
            Key::Right | Key::Down => (at + 1) % count,
            Key::Left | Key::Up => (at + count - 1) % count,
            Key::Home => 0,
            Key::End => count - 1,
            _ => return false,
        };
        pick(s, Palette::ALL[to], tx);
        tx.focus(Palette::ALL[to].id(), true);
        true
    };
    row()
        .role("radiogroup")
        .on_key(rove)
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
            .focus_ring(1.0, -1.0, own.c.ring)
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
