//! `SettingsCard.tsx` and `SettingRow.tsx`, as far as these five tabs use them.
//!
//! `crates/settings-rows` is where they belong. When that job lands, use its
//! own and drop this file.

use rune::{Color, Cursor, El, Icon, Tx, col, el, icon, row, text};
use ui_base::kit::{Look, focus_ring, shadows, switch};
use ui_base::{App, fade, radius, type_};

/// A tab's body: its blocks, 16px apart.
pub fn body(blocks: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(16.0).children(blocks)
}

/// The colour a card is filled with. Only Dray's own dark palette names one.
pub fn card_fill(look: &Look) -> Color {
    named(look, "--settings-card", look.c.card)
}

fn named(look: &Look, var: &str, otherwise: Color) -> Color {
    let c = look.var(var);
    if c.a > 0.0 { c } else { otherwise }
}

/// A quiet heading over what sits under it.
pub fn section(title: El, action: Option<El>, body: El) -> El {
    let head = row()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(row().grow(1.0).min_w(0.0).child(title))
        .children(action);
    col().w_full().gap(4.0).child(head).child(body)
}

/// A section's title as plain words.
pub fn heading(look: &Look, title: &str) -> El {
    text(title)
        .font(type_::medium(type_::UI))
        .color(look.c.muted_foreground)
        .role("heading")
        .truncate()
}

/// The filled card, its rows split by the page's own tone.
pub fn card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    let split = named(look, "--settings-card-divide", look.c.background);
    let mut card = col()
        .w_full()
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .fill(card_fill(look));
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().w_full().h(1.0).fill(split));
        }
        card = card.child(r);
    }
    card
}

/// A row's icon on its tile.
pub fn icon_tile(look: &Look, glyph: &'static Icon, dim: bool) -> El {
    let ink = if dim {
        fade(look.c.muted_foreground, 0.6)
    } else {
        look.c.foreground
    };
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(look.var("--veil-raised"))
        .child(icon(glyph, 16.0).color(ink))
}

/// One row of a card: a tile, a title with a line under it, and its controls.
pub fn card_row(tile: El, title: El, detail: Option<El>, controls: impl IntoIterator<Item = El>) -> El {
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(title).children(detail);
    let row_ = row().min_h(32.0).gap(12.0).items_center().child(tile).child(words);
    col()
        .w_full()
        .padding(8.0)
        .child(row_.child(row().gap(8.0).items_center().children(controls)))
}

/// [`card_row`]'s title, stepping back where the row is off or empty.
pub fn row_title(look: &Look, title: &str, dim: bool) -> El {
    let c = &look.c;
    text(title)
        .font(type_::medium(type_::UI))
        .color(if dim { c.muted_foreground } else { c.foreground })
        .truncate()
}

/// The 12px line under a title.
pub fn quiet(look: &Look, line: impl Into<String>) -> El {
    text(line.into()).font(type_::XS).color(look.c.muted_foreground).wrap()
}

/// `SettingRow`: the label with a line under it, and the control at the far end.
pub fn setting_row(
    look: &Look,
    glyph: &'static Icon,
    label: El,
    line: Option<El>,
    controls: impl IntoIterator<Item = El>,
) -> El {
    row()
        .w_full()
        .min_h(48.0)
        .padding(8.0)
        .gap(12.0)
        .items_center()
        .child(icon_tile(look, glyph, false))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(label).children(line))
        .child(row().gap(12.0).items_center().children(controls))
}

/// A [`setting_row`] with a switch. Its label turns it too, as a `<label>` does.
pub fn switch_row(
    look: &Look,
    key: &str,
    glyph: &'static Icon,
    label: &str,
    on: bool,
    trailing: Option<El>,
    turn: impl Fn(&mut App, bool, &mut Tx) + Clone + 'static,
) -> El {
    let name = switch_label(look, label, on, turn.clone());
    let flip = switch(look, key, label, on).on_press(move |app: &mut App, tx: &mut Tx| turn(app, !on, tx));
    setting_row(look, glyph, name, None, trailing.into_iter().chain([flip]))
}

/// The words beside a switch, which turn it when clicked and are no Tab stop.
pub fn switch_label(look: &Look, label: &str, on: bool, turn: impl Fn(&mut App, bool, &mut Tx) + 'static) -> El {
    row()
        .min_w(0.0)
        .child(row_title(look, label, false))
        .focusable(false)
        .cursor(Cursor::Default)
        .a11y_hidden()
        .on_press(move |app: &mut App, tx: &mut Tx| turn(app, !on, tx))
}

/// SettingsPage's `SegmentedRadio`: a raised card in a recessed rail. `fill`
/// makes the segments share the rail's width.
pub fn segmented_radio<T: Copy + PartialEq + 'static>(
    look: &Look,
    key: &str,
    name: &str,
    options: &[(T, &str)],
    value: T,
    fill: bool,
    pick: impl Fn(&mut App, T, &mut Tx) + Clone + 'static,
) -> El {
    let c = &look.c;
    let segment = |(i, (id, label)): (usize, &(T, &str))| {
        let (id, on, pick) = (*id, *id == value, pick.clone());
        let words = text(*label).font(type_::UI);
        let mut cell = row()
            .key(format!("{key}/{i}"))
            .role("radio")
            .label(*label)
            .checked(on)
            .px(12.0)
            .py(4.0)
            .center()
            .radius(radius::SM)
            .hover_group()
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, 0.0, c.ring)
            .on_press(move |app: &mut App, tx: &mut Tx| pick(app, id, tx));
        if fill {
            cell = cell.grow(1.0);
        }
        if on {
            let lift = rune::Shadow {
                x: 0.0,
                y: 1.0,
                blur: 0.0,
                spread: 0.0,
                color: Color::BLACK.alpha(0.05),
                inset: false,
            };
            shadows(cell.fill(c.card), [lift]).child(words.color(c.foreground))
        } else {
            cell.child(words.color(c.muted_foreground).group_color(c.foreground))
        }
    };
    let rail = row()
        .key(key)
        .role("radiogroup")
        .label(name)
        .focus_group()
        .gap(2.0)
        .padding(2.0)
        .radius(radius::LG)
        .fill(c.muted)
        .children(options.iter().enumerate().map(segment));
    if fill { rail.grow(1.0) } else { rail }
}

/// The lines under a page's cards.
pub fn notes(notes: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(8.0).px(4.0).pt(4.0).children(notes)
}

/// One of [`notes`].
pub fn note(look: &Look, glyph: &'static Icon, line: &str) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(icon(glyph, 12.0).color(look.c.muted_foreground))
        .child(quiet(look, line).min_w(0.0))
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

/// The 3px ring, on something that is not one of the kit's own controls.
pub fn ring(look: &Look, e: El) -> El {
    focus_ring(look, e)
}
