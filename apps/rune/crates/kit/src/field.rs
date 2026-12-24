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
    let state = FieldState {
        focused: edit.focused,
        ..FieldState::default()
    };
    input_box(look, key, state, shape(field))
}

/// What an input's box shows of the field in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldState {
    pub focused: bool,
    pub invalid: bool,
    pub disabled: bool,
}

/// `inputClassName`: the box alone, for a caller whose field is not a plain [`input`].
pub fn input_box(look: &Look, key: &str, state: FieldState, field: El) -> El {
    let c = &look.c;
    let (edge, ring) = match (state.invalid, look.dark) {
        (true, true) => (fade(c.destructive, 0.5), fade(c.destructive, 0.4)),
        (true, false) => (c.destructive, fade(c.destructive, 0.2)),
        _ if state.focused => (c.ring, fade(c.ring, 0.5)),
        _ => (c.input, fade(c.ring, 0.5)),
    };
    let fill = match (look.dark, state.disabled) {
        (true, false) => fade(c.input, 0.3),
        (true, true) => fade(c.input, 0.8),
        (false, false) => rune::Color::TRANSPARENT,
        (false, true) => fade(c.input, 0.5),
    };
    let mut e = row()
        .key(key)
        .h(32.0)
        // `px-2.5` and the border, which Rune draws over the padding.
        .px(11.0)
        .items_center()
        .radius(radius::LG)
        .border(1.0, edge)
        .fill(fill)
        .child(field);
    // A refused value wears its ring with or without focus.
    e = if state.invalid {
        e.outline(3.0, 0.0, ring)
    } else {
        e.focus_within_ring(3.0, 0.0, ring)
    };
    if state.disabled { e.dim(0.5) } else { e }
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
    keycap(look, label, look.c.muted_foreground)
}

/// [`kbd`] whose label turns `lit` with the hover group it sits in, as a menu's lit row does.
pub(crate) fn keycap(look: &Look, label: &str, lit: rune::Color) -> El {
    let ink = look.c.muted_foreground;
    let key = |key: &str| match key {
        "\u{2190}" => icon(&lucide::ARROW_LEFT, 12.0).color(ink).group_color(lit),
        "\u{2191}" => icon(&lucide::ARROW_UP, 12.0).color(ink).group_color(lit),
        "\u{2192}" => icon(&lucide::ARROW_RIGHT, 12.0).color(ink).group_color(lit),
        "\u{2193}" => icon(&lucide::ARROW_DOWN, 12.0).color(ink).group_color(lit),
        _ => text(key).font(type_::medium(type_::XS)).color(ink).group_color(lit),
    };
    row()
        .h(20.0)
        .min_w(20.0)
        .px(4.0)
        .gap(4.0)
        .center()
        .radius(radius::SM)
        .fill(look.c.muted)
        .children(label.split(FOLD).map(key))
}

/// Joins the keys of a folded cap: `[` and `]` on one.
pub const FOLD: char = '\u{2009}';

/// `ShortcutKeys.tsx`: runs of caps in a row, a cap holding several keys drawn
/// with each apart, an arrow as its icon.
pub fn kbd_group(look: &Look, runs: &[Vec<String>]) -> El {
    let ink = look.c.muted_foreground;
    let mut caps = Vec::new();
    for (i, run) in runs.iter().enumerate() {
        if i > 0 {
            caps.push(text("/").font(type_::UI).color(ink));
        }
        caps.extend(run.iter().map(|cap| kbd(look, cap)));
    }
    row().gap(4.0).items_center().children(caps)
}

/// `spinner.tsx`: a 15% arc on a faint ring, once round in 0.4s.
pub fn spinner(size: f32, ink: rune::Color) -> El {
    let arc = |share: f32, color| {
        let path = Path::arc([size / 2.0; 2], size * 6.0 / 16.0, 0.0, std::f32::consts::TAU * share);
        canvas(
            Shape::new()
                .stroke_path(&path, size / 8.0, LineCap::Round, color)
                .view_box(size, size),
        )
        .absolute(0.0, 0.0)
        .size(size, size)
    };
    el().size(size, size)
        .a11y_hidden()
        .child(arc(1.0, fade(ink, 0.2)))
        .child(arc(0.15, ink).looping(rune::LoopSpec::rotation(0.4)))
}
