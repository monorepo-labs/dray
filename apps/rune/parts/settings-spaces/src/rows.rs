//! What these tabs are built from: `SettingsCard.tsx`, `InRowConfirm.tsx` and
//! the row half of `rowReorder.tsx`. Here until `ui-settings-rows` has them.

use rune::{Cursor, El, Icon, KeyEvent, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring, kbd};
use ui_base::{App, fade, radius, type_};

/// The tab's body. Commits land at once in it, as a web page's do, bar what
/// asks to glide.
pub fn page(key: &str, children: Vec<El>) -> El {
    col().key(key).w_full().gap(16.0).instant_changes().children(children)
}

/// A heading over its card, with what acts on the list at the heading's end.
pub fn section(look: &Look, title: &str, action: Option<El>, body: El) -> El {
    let name = text(title.to_string())
        .font(type_::medium(type_::UI))
        .color(look.c.muted_foreground)
        .truncate()
        .grow(1.0);
    let heading = row()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(name)
        .children(action);
    col().key(title).gap(4.0).child(heading).child(body)
}

/// The filled card, its blocks split by the page's own tone.
pub fn card(look: &Look, blocks: Vec<El>) -> El {
    let or = |own: rune::Color, else_| if own.a > 0.0 { own } else { else_ };
    let split = or(look.var("--settings-card-divide"), look.c.background);
    let last = blocks.len().saturating_sub(1);
    let blocks = blocks
        .into_iter()
        .enumerate()
        .map(|(i, b)| col().child(b).children((i < last).then(|| el().h(1.0).fill(split))));
    col()
        .radius(radius::XL)
        .fill(or(look.var("--settings-card"), look.c.card))
        .children(blocks)
}

/// A row's icon on its tile.
pub fn tile(look: &Look, glyph: &'static Icon, dim: bool) -> El {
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

/// `CardRow`: a tile, a title with a line under it, the controls at its end,
/// and what needs the row's width below.
pub fn card_row(tile: El, title: El, line: Option<El>, end: Vec<El>, below: Option<El>) -> El {
    let line = line.map(|l| l.wrap());
    let words = col().gap(2.0).grow(1.0).shrink().child(title).children(line);
    let mut main = row().min_h(32.0).gap(12.0).items_center().child(tile).child(words);
    if !end.is_empty() {
        main = main.child(row().gap(8.0).items_center().children(end));
    }
    col()
        .padding(8.0)
        .gap(8.0)
        .child(main)
        .children(below.map(|b| col().pl(44.0).child(b)))
}

/// The one row of an empty list.
pub fn empty_row(look: &Look, glyph: &'static Icon, title: &str, line: Option<&str>) -> El {
    let title = name(look, title).color(look.c.muted_foreground);
    card_row(
        tile(look, glyph, true),
        title,
        line.map(|l| detail(look, l)),
        vec![],
        None,
    )
}

/// The lines under a page: what is worth knowing about all of it.
pub fn notes(lines: impl IntoIterator<Item = El>) -> El {
    col().gap(8.0).px(4.0).pt(4.0).items_start().children(lines)
}

/// One of them.
pub fn note(look: &Look, glyph: &'static Icon, line: El) -> El {
    row()
        .gap(8.0)
        .items_center()
        .max_w_full()
        .child(icon(glyph, 12.0).color(look.c.muted_foreground))
        .child(line.shrink())
}

/// `ConfirmOrKeep`: a row's own "are you sure".
pub fn confirm_or_keep(
    look: &Look,
    key: &str,
    name: &str,
    confirm: impl Fn(&mut App, &mut Tx) + 'static,
    keep: impl Fn(&mut App) + 'static,
) -> El {
    let yes = Button::new(format!("{key}/confirm"))
        .label("Confirm")
        .name(format!("Remove {name}"))
        .variant(Variant::Destructive)
        .size(Size::Xs)
        .build(look)
        .on_press(confirm);
    let no = Button::new(format!("{key}/keep"))
        .name(format!("Keep {name}"))
        .icon(&lucide::X)
        .variant(Variant::Ghost)
        .size(Size::IconXs)
        .muted()
        .build(look)
        .on_press(keep);
    row().gap(4.0).items_center().child(yes).child(no)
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

/// The handle a row is dragged or arrowed by. The drag itself is the row's.
pub fn grip(
    look: &Look,
    key: String,
    name: &str,
    on_key: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + 'static,
) -> El {
    let c = &look.c;
    row()
        .key(key)
        .role("button")
        .label(format!("Reorder {name}"))
        .size(16.0, 28.0)
        .center()
        .radius(radius::SM)
        .cursor(Cursor::Grab)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.ring)
        .hover_group()
        .on_key(on_key)
        .child(
            icon(&lucide::GRIP_VERTICAL, 14.0)
                .color(c.muted_foreground)
                .group_color(c.foreground),
        )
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

/// The inside of a menu's radio row: the check has its own place at the end,
/// kept free on every row.
pub fn radio_row(look: &Look, lead: Option<El>, label: &str, on: bool) -> El {
    let ink = look.var("--popover-foreground");
    let words = text(label.to_string()).font(type_::UI).color(ink).truncate();
    let check = || {
        icon(&lucide::CHECK, 16.0)
            .color(ink)
            .pin(None, Some(1.0), Some(2.0), None)
    };
    row()
        .gap(6.0)
        .pr(26.0)
        .items_center()
        .children(lead)
        .child(words)
        .children(on.then(check))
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
