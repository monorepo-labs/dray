use rune::{El, LineCap, Path, Shape, TextEdit, TextStyle, canvas, el, icon, row, text, text_input};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Look, focus_ring};

/// Inputs are 14px on a 20px line, a step over the page's 13.
const INPUT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// `input.tsx`. The caller chains `.on_edit(|s| &mut s.field)` on what
/// `shape` hands it, since that is where the text itself lives.
pub fn input(look: &Look, key: &str, edit: &TextEdit, placeholder: &str, shape: impl FnOnce(El) -> El) -> El {
    let c = &look.c;
    let field = text_input(edit, INPUT)
        .key(format!("{key}/text"))
        .single_line()
        .color(c.foreground)
        .placeholder(placeholder, c.muted_foreground)
        .label(placeholder)
        .grow(1.0)
        .no_focus_ring();
    row()
        .key(key)
        .h(32.0)
        .px(10.0)
        .items_center()
        .radius(radius::LG)
        .border(1.0, c.input)
        .fill(if look.dark {
            fade(c.input, 0.3)
        } else {
            rune::Color::TRANSPARENT
        })
        .focus_within_ring(3.0, 0.0, fade(c.ring, 0.5))
        .child(shape(field))
}

/// `switch.tsx`: 28×16, a 14px thumb travelling 12.
pub fn switch(look: &Look, key: &str, name: &str, on: bool) -> El {
    let c = &look.c;
    let track = el()
        .key(key)
        .role("switch")
        .label(name)
        .checked(on)
        .size(28.0, 16.0)
        .radius(8.0)
        .fill(if on { c.primary } else { fade(c.muted_foreground, 0.3) })
        .cursor(rune::Cursor::Pointer)
        .child(
            el().absolute(1.0, 1.0)
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(c.background)
                .offset(if on { 12.0 } else { 0.0 }, 0.0),
        );
    focus_ring(look, track)
}

/// `kbd.tsx`: one keycap. Arrows are icons, as `ShortcutKeys` draws them: the
/// characters sit high in a cap and thin out. Keys folded into one cap come
/// joined by a thin space.
pub fn kbd(look: &Look, label: &str) -> El {
    let ink = look.c.muted_foreground;
    let key = |key: &str| match key {
        "\u{2190}" => icon(&lucide::ARROW_LEFT, 12.0).color(ink),
        "\u{2191}" => icon(&lucide::ARROW_UP, 12.0).color(ink),
        "\u{2192}" => icon(&lucide::ARROW_RIGHT, 12.0).color(ink),
        "\u{2193}" => icon(&lucide::ARROW_DOWN, 12.0).color(ink),
        _ => text(key).font(type_::medium(type_::XS)).color(ink),
    };
    row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .gap(4.0)
        .center()
        .radius(radius::SM)
        .fill(look.c.muted)
        .children(label.split('\u{2009}').map(key))
}

/// `spinner.tsx`: a 15% arc on a faint ring, once round in 0.4s.
pub fn spinner(size: f32, ink: rune::Color) -> El {
    let arc = |share: f32, color| {
        let path = Path::arc([size / 2.0; 2], size / 2.0 - 1.0, 0.0, std::f32::consts::TAU * share);
        canvas(
            Shape::new()
                .stroke_path(&path, 2.0, LineCap::Round, color)
                .view_box(size, size),
        )
        .absolute(0.0, 0.0)
        .size(size, size)
    };
    el().size(size, size)
        .role("status")
        .label("Loading")
        .child(arc(1.0, fade(ink, 0.2)))
        .child(arc(0.15, ink).looping(rune::LoopSpec::rotation(0.4)))
}
