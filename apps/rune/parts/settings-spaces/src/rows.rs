//! What these tabs share beside `ui-settings-rows`' own.

use rune::{Cursor, El, Icon, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring, kbd};
use ui_base::type_;
use ui_settings_rows::{CardRow, IconTile};

/// The tab's body. Commits land at once in it, as a web page's do, bar what
/// asks to glide.
pub fn page(key: &str, children: Vec<El>) -> El {
    col().key(key).w_full().gap(16.0).instant_changes().children(children)
}

/// A row's name, cut short where it must be.
pub fn name(look: &Look, name: &str) -> El {
    text(name.to_string())
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .truncate()
}

/// The quiet line under a name.
pub fn detail(look: &Look, line: &str) -> El {
    text(line.to_string()).font(type_::XS).color(look.c.muted_foreground)
}

/// The one row of an empty list.
pub fn empty_row(look: &Look, glyph: &'static Icon, title: &str) -> CardRow {
    CardRow::new(title)
        .icon(IconTile::new(glyph).dim(true).build(look))
        .dim(true)
}

/// A bare icon at a row's end.
pub fn icon_button(look: &Look, key: String, glyph: &'static Icon, name: String) -> El {
    Button::new(key)
        .name(name)
        .icon(glyph)
        .icon_size(14.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(look)
}

/// A quiet button with its icon first: "New space", "Reset all to defaults".
pub fn quiet_button(look: &Look, key: &str, glyph: &'static Icon, label: &str) -> El {
    Button::new(key)
        .label(label)
        .icon(glyph)
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .muted()
        .build(look)
        // `pl-2`, and the border.
        .pl(9.0)
}

/// A menu's trigger that hugs its label, up to 160.
pub fn pick_trigger(look: &Look, key: String, name: Option<String>, lead: Option<El>, label: &str, open: bool) -> El {
    let (rest, lit) = (look.c.muted_foreground, look.c.foreground);
    let ink = |e: El| e.color(if open { lit } else { rest }).group_color(lit);
    let words = ink(text(label.to_string()).font(type_::medium(type_::UI))).truncate();
    let inside = row()
        .gap(4.0)
        .items_center()
        .shrink()
        .children(lead)
        .child(words)
        .child(ink(icon(&lucide::CHEVRON_DOWN, 12.0)).dim(0.6));
    Button::new(key)
        .name(name.unwrap_or_else(|| label.into()))
        .variant(Variant::Ghost)
        .size(Size::Sm)
        .trailing(inside)
        .menu_open(open)
        .build(look)
        .px(9.0)
        .max_w(160.0)
}

/// A chord's caps in a row.
pub fn keycaps(look: &Look, caps: &[String]) -> El {
    row()
        .gap(4.0)
        .items_center()
        .children(caps.iter().map(|c| kbd(look, c)))
}

/// A keyed button with none of `Button`'s chrome.
pub fn bare_button(look: &Look, key: String, name: String) -> El {
    let e = row().key(key).role("button").label(name).cursor(Cursor::Pointer);
    focus_ring(look, e)
}
