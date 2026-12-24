//! `SettingsCard.tsx`'s pieces and `InRowConfirm.tsx`'s pair, as far as this tab
//! uses them. PARTS.md's "settings-rows" owns them for every tab: once it is in,
//! this file goes and the tab draws its.

use rune::{Color, El, Icon, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::{fade, radius, type_};

/// A heading over what sits under it, with `action` at the heading's far end.
pub fn section(look: &Look, title: &str, action: Option<El>, body: El) -> El {
    let key = title.to_string();
    let title = text(title)
        .font(type_::medium(type_::UI))
        .color(look.c.muted_foreground)
        .role("heading")
        .truncate()
        .grow(1.0)
        .shrink();
    let head = row()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(title)
        .children(action);
    col().key(key).w_full().gap(4.0).child(head).child(body)
}

/// A custom property App.css sets in some palettes only.
fn var_or(look: &Look, name: &str, rest: Color) -> Color {
    let set = look.var(name);
    if set.a > 0.0 { set } else { rest }
}

/// The filled card, its rows split by the page's own tone.
pub fn card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    split(look, var_or(look, "--settings-card-divide", look.c.background), rows)
}

/// A card that is one list, whose rows React splits with `divide-background`
/// in every palette.
pub fn list_card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    split(look, look.c.background, rows)
}

fn split(look: &Look, line: Color, rows: impl IntoIterator<Item = El>) -> El {
    let fill = var_or(look, "--settings-card", look.c.card);
    let mut rows = rows.into_iter().peekable();
    let mut card = col().w_full().radius(radius::XL).fill(fill);
    while let Some(row) = rows.next() {
        // The line is the row's own, inside its hover and its ring.
        card = card.child(match rows.peek() {
            Some(_) => row.border_sides([0.0, 0.0, 1.0, 0.0], line).border_layout(),
            None => row,
        });
    }
    card
}

/// A row of its own shape keeps the card's corners under its hover and ring.
pub fn row_corners(at: usize, count: usize) -> [f32; 4] {
    let top = if at == 0 { radius::XL } else { 0.0 };
    let foot = if at + 1 == count { radius::XL } else { 0.0 };
    [top, top, foot, foot]
}

/// A tile, a title with a line under it, and the row's control at its end.
pub fn card_row(look: &Look, tile: El, title: El, detail: Option<&str>, control: El) -> El {
    let detail = detail.map(|d| text(d).font(type_::XS).color(look.c.muted_foreground).wrap());
    let words = col()
        .grow(1.0)
        .shrink()
        .gap(2.0)
        // A title that is a label is pressed on its words, not beside them.
        .items_start()
        .child(title.font(type_::medium(type_::UI)).color(look.c.foreground).truncate())
        .children(detail);
    row().w_full().padding(8.0).child(
        row()
            .w_full()
            .min_h(32.0)
            .gap(12.0)
            .items_center()
            .child(tile)
            .child(words)
            .child(control),
    )
}

/// A row's icon on its tile. `ink` where the glyph wears a colour of its own.
pub fn icon_tile(look: &Look, glyph: &'static Icon, dim: bool, ink: Option<Color>) -> El {
    let c = &look.c;
    let rest = if dim {
        fade(c.muted_foreground, 0.6)
    } else {
        c.foreground
    };
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(c.veil_raised)
        .child(icon(glyph, 16.0).color(ink.unwrap_or(rest)))
}

/// The lines under a page: what is worth knowing about all of it.
pub fn notes(notes: impl IntoIterator<Item = El>) -> El {
    col().key("notes").w_full().px(4.0).pt(4.0).gap(8.0).children(notes)
}

pub fn note(look: &Look, glyph: &'static Icon, words: &str) -> El {
    let ink = look.c.muted_foreground;
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(icon(glyph, 12.0).color(ink))
        .child(text(words).font(type_::XS).color(ink).wrap().shrink())
}

/// `ConfirmOrKeep` at its `sm` size: Confirm, then an X to keep the row. The
/// names are spoken, since the pair sits on a row among others like it.
pub fn confirm_or_keep(look: &Look, key: &str, confirm: &str, keep: &str) -> (El, El) {
    let yes = Button::new(format!("{key}/confirm"))
        .label("Confirm")
        .name(confirm)
        .variant(Variant::Destructive)
        .size(Size::Sm)
        .build(look)
        // `px-2.5`, the clear border included.
        .px(11.0);
    let no = ghost(look, format!("{key}/keep"), &lucide::X, keep);
    (yes, no)
}

/// A row's own quiet icon button.
pub fn ghost(look: &Look, key: String, glyph: &'static Icon, name: &str) -> El {
    Button::new(key)
        .icon(glyph)
        .name(name)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
}
