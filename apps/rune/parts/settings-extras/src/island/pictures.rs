//! The island drawn small. It is its own black whatever the theme, which is how
//! it looks on screen.

use rune::{Color, El, col, el, row};
use ui_base::kit::Look;
use ui_base::{fade, radius};

/// `bg-gradient-to-br from-sky-300 to-violet-500`.
fn orb(size: f32) -> El {
    let stops = [(0.0, Color::srgb(0x7dd3fc)), (1.0, Color::srgb(0x8b5cf6))];
    el().size(size, size)
        .radius(size / 2.0)
        .clip_rounded(size / 2.0)
        .linear_gradient(135f32.to_radians(), stops)
}

fn line(height: f32) -> El {
    el().h(height)
        .grow(1.0)
        .radius(height / 2.0)
        .fill(Color::WHITE.alpha(0.2))
}

/// The open panel, with the orb beside the input or alone above it.
pub fn layout(expanded: bool) -> El {
    let send = el().size(12.0, 12.0).radius(6.0).fill(Color::WHITE.alpha(0.8));
    let input = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .children((!expanded).then(|| orb(16.0)))
        .child(line(6.0))
        .child(send);
    col()
        .w_full()
        .h(96.0)
        .px(16.0)
        .gap(12.0)
        .justify_center()
        .items_center()
        .radius(18.0)
        .fill(Color::BLACK)
        .children(expanded.then(|| orb(32.0)))
        .child(input)
}

/// A screen with the panel on it: hanging from the notch, or sitting on the Dock.
pub fn position(look: &Look, bottom: bool) -> El {
    let c = &look.c;
    let lg = radius::LG;
    let panel = row()
        .w_frac(0.6)
        .h(if bottom { 24.0 } else { 28.0 })
        .px(8.0)
        .gap(6.0)
        .items_center()
        .corners(if bottom { [lg; 4] } else { [0.0, 0.0, lg, lg] })
        .fill(Color::BLACK)
        .child(orb(10.0))
        .child(line(4.0));
    let screen = col()
        .w_full()
        .h(96.0)
        .items_center()
        .clip_rounded(lg)
        .radius(lg)
        .fill(c.muted);
    let screen = if bottom {
        let app = || el().size(6.0, 6.0).radius(3.0).fill(fade(c.foreground, 0.25));
        let dock = row()
            .h(12.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(radius::MD)
            .fill(fade(c.foreground, 0.1))
            .children((0..5).map(|_| app()));
        screen.justify_end().gap(4.0).pb(6.0).child(panel).child(dock)
    } else {
        let bar = el().absolute(0.0, 0.0).w_full().h(6.0).fill(fade(c.foreground, 0.1));
        screen.child(bar).child(panel)
    };
    // `ring-1` sits outside the box and takes no room, past what the screen clips.
    el().w_full().radius(lg).outline(1.0, 0.0, c.border).child(screen)
}
