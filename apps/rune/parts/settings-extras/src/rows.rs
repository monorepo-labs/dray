//! What these five tabs share beyond `ui-settings-rows`.

use rune::{Color, Cursor, El, Icon, Tx, col, row, text};
use ui_base::kit::{Look, switch};
use ui_base::{App, type_};
use ui_settings_rows::SettingRow;

/// A tab's body: its blocks, 16px apart.
pub fn body(blocks: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(16.0).children(blocks)
}

/// The colour a card is filled with. Only Dray's own dark palette names one.
pub fn card_fill(look: &Look) -> Color {
    let c = look.var("--settings-card");
    if c.a > 0.0 { c } else { look.c.card }
}

/// The quiet 12px line, where it is not a row's own.
pub fn quiet(look: &Look, line: impl Into<String>) -> El {
    text(line.into()).font(type_::XS).color(look.c.muted_foreground).wrap()
}

/// A setting with a switch. Its label turns it too, as a `<label>` does.
pub fn switch_row(
    look: &Look,
    key: &str,
    glyph: &'static Icon,
    label: &str,
    on: bool,
    trailing: Option<El>,
    turn: impl Fn(&mut App, bool, &mut Tx) + Clone + 'static,
) -> El {
    let flip = turn.clone();
    let mut row = SettingRow::new(format!("{key}/label"), label)
        .icon(glyph)
        .on_label(move |app, tx| turn(app, !on, tx))
        .child(switch(look, key, label, on).on_press(move |app: &mut App, tx: &mut Tx| flip(app, !on, tx)));
    if let Some(e) = trailing {
        row = row.trailing(e);
    }
    row.build(look)
}

/// A row picked by clicking it, or Space and Enter on it. A click picks
/// without focusing, so the tint stays the keyboard's alone.
pub fn pickable(
    look: &Look,
    key: String,
    role: &'static str,
    name: &str,
    on: bool,
    pick: Option<impl Fn(&mut App, &mut Tx) + 'static>,
    inner: El,
) -> El {
    let e = col()
        .key(key)
        .w_full()
        .role(role)
        .label(name)
        .checked(on)
        .focusable(true)
        .keyboard_focus_only()
        .no_focus_ring()
        .focus_fill(look.var("--veil-raised"))
        .child(inner);
    match pick {
        Some(pick) => e.cursor(Cursor::Pointer).press_on_return().on_press(pick),
        None => e.aria_disabled(true),
    }
}

/// A pick without a switch: a filled check, or an empty ring.
pub fn pick_mark(look: &Look, on: bool) -> El {
    let mark = row().size(16.0, 16.0).center().radius(8.0);
    if on {
        mark.fill(look.c.foreground).child(check(10.0, 3.5, look.c.background))
    } else {
        mark.border(1.5, look.c.input)
    }
}

/// Lucide's check at a stroke of its own: `width` in its 24px box.
pub fn check(size: f32, width: f32, ink: Color) -> El {
    let at = |x: f32, y: f32| [x * size / 24.0, y * size / 24.0];
    let path = rune::Path::new()
        .move_to(at(4.0, 12.0))
        .line_to(at(9.0, 17.0))
        .line_to(at(20.0, 6.0));
    rune::canvas(
        rune::Shape::new()
            .stroke_path(&path, width * size / 24.0, rune::LineCap::Round, ink)
            .view_box(size, size),
    )
    .size(size, size)
}
