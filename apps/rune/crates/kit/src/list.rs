use rune::{Cursor, El, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Look, focus_ring};

/// The sidebar's row shape: 28px, 8px corners, the hover fill at half the
/// selected one's strength. Everything that lists tasks starts from it.
pub fn list_row(look: &Look, key: impl rune::IntoMemoKey, active: bool) -> El {
    let accent = look.sidebar_selected();
    let e = row()
        .key(key)
        .min_h(28.0)
        .w_full()
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer);
    let e = if active {
        e.fill(accent)
    } else {
        e.hover_fill(fade(accent, 0.5))
    };
    focus_ring(look, e.role("button"))
}

/// `ListGroup.tsx`'s heading: a chevron that turns, a name and a count.
pub fn group_header(look: &Look, key: &str, name: &str, count: Option<usize>, open: bool) -> El {
    group_header_marked(look, key, None, name, count, open)
}

/// [`group_header`] with the group's own mark before its name.
pub fn group_header_marked(
    look: &Look,
    key: &str,
    mark: Option<El>,
    name: &str,
    count: Option<usize>,
    open: bool,
) -> El {
    let c = &look.c;
    row()
        .key(key)
        .role("button")
        .label(name)
        .expanded(open)
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .hover_group()
        .child(
            icon(&lucide::CHEVRON_RIGHT, 14.0)
                .color(c.muted_foreground)
                .group_color(c.foreground)
                .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }),
        )
        .children(mark)
        .child(text(name).font(type_::medium(type_::UI)).color(c.foreground))
        .children(count.map(|n| {
            text(n.to_string())
                .font(rune::TextStyle {
                    features: "'tnum' 1",
                    ..type_::UI
                })
                .color(c.muted_foreground)
                .group_color(c.foreground)
        }))
}

/// The title over one of the panel's lists, its count beside it. The caller
/// adds whatever sits at its far end.
pub fn section_heading(look: &Look, title: &str, count: Option<String>) -> El {
    heading(title, count, |e| e.color(look.c.muted_foreground), None)
}

/// A [`section_heading`] with a list folded under it: `of` names what it folds.
/// The whole row toggles it, and its chevron is the button.
pub fn fold_heading<S: 'static>(
    look: &Look,
    title: &str,
    count: Option<String>,
    of: &str,
    open: bool,
    toggle: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let c = &look.c;
    let lit = |e: El| e.color(c.muted_foreground).group_color(c.foreground);
    let turned = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    let chevron = row()
        .key("fold")
        .role("button")
        .label(format!("{} {of}", if open { "Hide" } else { "Show" }))
        .expanded(open)
        .child(lit(icon(&lucide::CHEVRON_RIGHT, 14.0)).rotate(turned));
    let press = toggle.clone();
    let chevron = focus_ring(look, chevron.radius(radius::SM)).on_press(move |s: &mut S| press(s));
    heading(title, count, lit, Some(chevron))
        .hover_group_pointer()
        .focusable(false)
        .on_press(move |s: &mut S| toggle(s))
}

fn heading(title: &str, count: Option<String>, ink: impl Fn(El) -> El, chevron: Option<El>) -> El {
    let count = count.map(|n| {
        ink(text(n).font(rune::TextStyle {
            features: "'tnum' 1",
            ..type_::UI
        }))
    });
    let words = row()
        .gap(6.0)
        .items_center()
        .child(ink(text(title).font(type_::UI)))
        .children(count)
        .children(chevron);
    row()
        .key(title)
        .w_full()
        .items_center()
        .px(12.0)
        .pt(16.0)
        .pb(8.0)
        .child(words)
}

pub fn divider(look: &Look) -> El {
    el().h(1.0).w_full().fill(look.c.border)
}

/// The one quiet line a list draws when it holds nothing.
pub fn empty(look: &Look, note: impl Into<String>) -> El {
    text(note.into()).font(type_::UI).color(look.c.muted_foreground)
}
