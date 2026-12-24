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

pub fn divider(look: &Look) -> El {
    el().h(1.0).w_full().fill(look.c.border)
}

/// The one quiet line a list draws when it holds nothing.
pub fn empty(look: &Look, note: impl Into<String>) -> El {
    text(note.into()).font(type_::UI).color(look.c.muted_foreground)
}
