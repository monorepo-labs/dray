use rune::{El, Tx, col, el, icon, row};
use ui_icons::lucide;
use ui_theme::{
    fade, radius,
    shell::{EDGE, TITLEBAR},
};

use crate::{Button, Look, Size, Variant, shadows};

const WINDOWS: bool = cfg!(target_os = "windows");

/// The room the window's buttons take from its right edge, plus a gap
/// (`WindowControls.tsx`). `None` on a Mac, which draws its own on the left.
pub const CONTROLS_TRAIL: Option<f32> = if cfg!(target_os = "macos") {
    None
} else if WINDOWS {
    Some(140.0)
} else {
    Some(108.0)
};

/// Minimize, maximize and close, padded for the titlebar's right end. `None` on a Mac.
pub fn window_controls<S: 'static>(look: &Look, maximized: bool) -> Option<El> {
    CONTROLS_TRAIL?;
    let glyph = |glyph, size| {
        let c = &look.c;
        icon(glyph, size).color(c.muted_foreground).group_color(c.foreground)
    };
    let cross = glyph(&lucide::X, 16.0);
    // White on the red Windows gives it.
    let cross = if WINDOWS {
        cross.group_color(rune::Color::WHITE)
    } else {
        cross
    };
    let button = |name: &str, glyph: El, act: fn(&mut S, &mut Tx)| {
        let e = Button::new(format!("window/{}", name.to_lowercase()))
            .name(name)
            .trailing(glyph)
            .variant(Variant::Ghost)
            .size(Size::IconSm)
            .build(look)
            .on_press(act);
        if WINDOWS {
            e.size(44.0, TITLEBAR)
                .radius(0.0)
                .hover_fill(fade(look.c.foreground, 0.1))
        } else {
            e
        }
    };
    let (name, square) = match maximized {
        // Mirrored, so the window behind stands to the right.
        true => ("Restore", glyph(&lucide::COPY, 14.0).scale_xy(-1.0, 1.0)),
        false => ("Maximize", glyph(&lucide::SQUARE, 14.0)),
    };
    let close = button("Close", cross, |_, tx| tx.close_window());
    let close = if WINDOWS {
        close.hover_fill(rune::Color::srgb(0xe81123))
    } else {
        close
    };
    Some(
        row()
            .h_full()
            .items_center()
            .gap(if WINDOWS { 0.0 } else { 2.0 })
            .px(if WINDOWS { 0.0 } else { 12.0 })
            .child(button("Minimize", glyph(&lucide::MINUS, 16.0), |_, tx| tx.minimize()))
            .child(button(name, square, |_, tx| tx.toggle_maximized()))
            .child(close),
    )
}

/// The raised sheet of a page with no tabs, for a column that starts at the
/// window's top and reaches its right edge (`AppShell`'s `tall`).
///
/// It rises behind the titlebar, its contents holding still. Where Dray draws
/// the window's buttons it would run up under them, so there it stays down and
/// wears one lit tab that stops short of them.
pub fn tall_sheet(look: &Look, content: El) -> El {
    // Clipped inside, since a clip takes an element's own shadow with it.
    let shaped = |corners: [f32; 4], content: El| {
        let inside = col()
            .w_full()
            .h_full()
            .corners(corners)
            .clip_corners(corners)
            .child(content);
        shadows(col(), look.shadow("--shadow-sheet"))
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .corners(corners)
            .fill(look.sheet())
            .child(inside)
    };
    let r = radius::SHEET;
    let column = col().grow(1.0).min_w(0.0).h_full().pr(EDGE).pb(EDGE);
    let Some(trail) = CONTROLS_TRAIL else {
        return column.pt(EDGE).child(shaped([r; 4], content.pt(TITLEBAR - EDGE)));
    };
    column
        .pt(TITLEBAR)
        .child(shaped([0.0, r, r, r], content))
        .child(page_tab(look).pin(Some(-1.0), Some(2.0 - ROOM), Some(trail - 4.0 - ROOM), None))
}

/// Left round a page tab for its shadow and its foot.
const ROOM: f32 = 12.0;

/// `.page-tab` with its right end notched. Its left side runs on down the sheet's own.
fn page_tab(look: &Look) -> El {
    const R: f32 = 10.0;
    const TALL: f32 = TITLEBAR - 2.0;
    let fill = look.sheet();
    let black = |a| rune::Color::BLACK.alpha(a);
    let white = |a| rune::Color::WHITE.alpha(a);
    // Light's side is 8% over 13%, half a point each: one point of their middle.
    let (top, side, foot) = if look.dark {
        (white(0.18), white(0.08), white(0.0))
    } else {
        (black(0.12), black(0.105), black(0.06))
    };
    let body = el()
        // Its foot lies under the cut, so no line crosses onto the sheet.
        .pin(Some(0.0), Some(ROOM), Some(ROOM), None)
        .h(TALL + 1.0)
        .corners([R, R, 0.0, 0.0])
        .fill(fill)
        .border_linear_gradient(
            1.0,
            std::f32::consts::PI,
            [(0.0, top), (0.45, side), (0.72, if look.dark { foot } else { side })],
        );
    let body = if look.dark {
        body
    } else {
        body.box_shadow(rune::Shadow {
            x: 0.0,
            y: 0.0,
            blur: 3.0,
            spread: 0.0,
            color: black(0.1),
            inset: false,
        })
    };
    let at = |d: f32| d / R;
    let flare = el()
        // Over light's side line, which has not faded out by the foot as dark's has.
        .pin(
            None,
            Some(ROOM + TALL - R),
            Some(ROOM - R + if look.dark { 0.0 } else { 1.0 }),
            None,
        )
        .size(R, R)
        .radial_gradient(
            [1.0, 0.0],
            R,
            [
                (0.0, fill.alpha(0.0)),
                (at(R - 1.5), foot.alpha(0.0)),
                (at(R - 1.0), foot),
                (at(R - 0.5), foot),
                (1.0, fill),
            ],
        );
    el().key("page-tab")
        .h(ROOM + TALL)
        .a11y_hidden()
        .clip_rounded(0.0)
        .child(body)
        .child(flare)
}
