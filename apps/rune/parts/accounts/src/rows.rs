//! `SettingsCard.tsx`, `SettingRow.tsx`, `InRowConfirm.tsx` and
//! `CommandChip.tsx`, as far as this tab uses them. They are the `settings-rows`
//! job's: when `ui-settings-rows` has them, this file goes.

use rune::{Color, Cursor, El, Icon, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring};
use ui_base::{App, fade, radius, type_};

use crate::state::{self, State};

/// The card's fill: Settings' own in light mode, any other card's elsewhere.
pub fn card_fill(look: &Look) -> Color {
    set(look.var("--settings-card")).unwrap_or(look.c.card)
}

/// `var()` answers clear for a property no rule sets.
fn set(c: Color) -> Option<Color> {
    (c.a > 0.0).then_some(c)
}

/// A heading and what sits under it, `action` at the heading's far end.
pub fn section(look: &Look, title: &str, mark: Option<El>, dim: bool, action: Option<El>, body: Option<El>) -> El {
    let head = row()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .children(mark)
        .child(
            text(title)
                .font(type_::medium(type_::UI))
                .color(heading_ink(look, dim))
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .role("heading"),
        )
        .children(action);
    col().w_full().gap(4.0).child(head).children(body)
}

/// A section heading's colour, for a mark drawn in it.
pub fn heading_ink(look: &Look, dim: bool) -> Color {
    fade(look.c.muted_foreground, if dim { 0.6 } else { 1.0 })
}

/// The filled card, its rows split in the page's own tone.
pub fn card(look: &Look, rows: Vec<El>) -> El {
    let line = set(look.var("--settings-card-divide")).unwrap_or(look.c.background);
    let mut card = col().w_full().radius(radius::XL).fill(card_fill(look));
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().h(1.0).w_full().fill(line));
        }
        card = card.child(r);
    }
    card
}

/// The dot on a tile's corner.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    Good,
    Unsure,
}

/// A row's icon on its tile.
pub fn tile(look: &Look, glyph: &'static Icon, dim: bool, dot: Option<Dot>) -> El {
    let c = &look.c;
    let ink = if dim {
        fade(c.muted_foreground, 0.6)
    } else {
        c.foreground
    };
    tile_of(look, icon(glyph, 16.0).color(ink)).children(dot.map(|dot| {
        let ring = rune::Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 2.0,
            color: c.card,
            inset: false,
        };
        el().size(8.0, 8.0)
            .radius(4.0)
            .fill(match dot {
                Dot::Good => c.accent_add,
                Dot::Unsure => c.accent_command,
            })
            .box_shadow(ring)
            .a11y_hidden()
            .pin(None, None, Some(-2.0), Some(-2.0))
    }))
}

/// The tile alone, round any mark.
pub fn tile_of(look: &Look, mark: El) -> El {
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(look.c.veil_raised)
        .child(mark)
}

/// A row's shape: a tile, what it says, and what it does.
pub fn line(tile: El, words: El) -> El {
    row()
        .w_full()
        .min_h(48.0)
        .padding(8.0)
        .gap(12.0)
        .items_center()
        .child(tile)
        .child(words)
}

/// A title with a line under it.
pub fn words(look: &Look, title: &str, dim: bool, under: Option<&str>) -> El {
    let ink = if dim {
        look.c.muted_foreground
    } else {
        look.c.foreground
    };
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title).font(type_::medium(type_::UI)).color(ink).truncate())
        .children(under.map(|u| quiet(look, u).truncate()))
}

/// A switch's name and what it says under it. The name flips the switch, being
/// its label, and a line that long wraps.
pub fn switch_words(look: &Look, title: &str, under: Option<&str>, flip: impl Fn(&mut App) + 'static) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(label(look, title, move |app: &mut App, _: &mut Tx| flip(app)).truncate())
        .children(under.map(|u| quiet(look, u).wrap()))
}

/// A `<label>`: pressing it is pressing what it names, which says the same
/// itself, so the keyboard skips this one.
pub fn label(look: &Look, words: &str, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    text(words)
        .font(type_::medium(type_::UI))
        .color(look.c.foreground)
        .cursor(Cursor::Default)
        .focusable(false)
        .on_press(press)
}

/// `text-xs text-muted-foreground`.
pub fn quiet(look: &Look, s: &str) -> El {
    text(s).font(type_::XS).color(look.c.muted_foreground)
}

/// Cancel, then the verb, after the question they answer. Cancel leads, so
/// Enter pressed twice out of habit changes nothing.
pub fn cancel_or_confirm(
    look: &Look,
    key: &str,
    question: &str,
    verb: &str,
    busy: bool,
    cancel: impl Fn(&mut App, &mut Tx) + 'static,
    confirm: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let button = |what: &str, label: &str, variant| {
        Button::new(format!("{key}/{what}"))
            .label(label)
            .variant(variant)
            .size(Size::Sm)
    };
    row()
        .gap(4.0)
        .items_center()
        .child(text(question).font(type_::UI).color(look.c.muted_foreground))
        .child(button("cancel", "Cancel", Variant::Ghost).build(look).on_press(cancel))
        .child(
            button("confirm", verb, Variant::Destructive)
                .disabled(busy)
                .build(look)
                .on_press(confirm),
        )
}

/// A shell line with a copy on it. The caller gives it its share of the row.
pub fn command_chip(app: &App, key: &str, command: &str) -> El {
    let look = app.look();
    let c = &look.c;
    let copied = app.part::<State>().is_some_and(|s| s.copied(key));
    let glyph = if copied { &lucide::CHECK } else { &lucide::COPY };
    let (id, line) = (key.to_string(), command.to_string());
    let copy = row()
        .key(format!("{key}/copy"))
        .role("button")
        .label(format!("Copy {command}"))
        .size(24.0, 24.0)
        .center()
        .radius(radius::SM)
        .hover_group()
        .hover_fill(look.var("--sidebar-accent"))
        .cursor(Cursor::Pointer)
        .child(icon(glyph, 14.0).color(c.muted_foreground).group_color(c.foreground));
    row()
        .key(key)
        .h(32.0)
        .min_w(0.0)
        .gap(8.0)
        // `pl-3 pr-1`, and the border Rune draws over them.
        .pl(13.0)
        .pr(5.0)
        .items_center()
        .radius(radius::MD)
        .border(1.0, if look.dark { c.input } else { c.border })
        .child(
            text(command)
                .font(type_::CODE)
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(focus_ring(look, copy).on_press(move |app: &mut App, tx: &mut Tx| {
            state::copy(app, tx, &id, &line);
        }))
}

/// The lines under a page.
pub fn notes(look: &Look, lines: &[(&'static Icon, &str)]) -> El {
    let line = |(glyph, words): &(&'static Icon, &str)| {
        row()
            .gap(8.0)
            .items_center()
            .child(icon(*glyph, 12.0).color(look.c.muted_foreground))
            .child(quiet(look, words).wrap().shrink())
    };
    col().w_full().gap(8.0).px(4.0).pt(4.0).children(lines.iter().map(line))
}
