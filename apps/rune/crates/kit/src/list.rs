use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use rune::{Cursor, El, TextStyle, Tx, col, el, icon, row, text};
use ui_icons::lucide;
use ui_theme::{fade, radius, type_};

use crate::{Look, css_transition, focus_ring};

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
            .hover_motion(css_transition(), css_transition())
    };
    focus_ring(look, e.role("button"))
}

/// `ListGroup.tsx`'s heading: a chevron that turns, a name and a count.
pub fn group_header(look: &Look, key: &str, name: &str, count: Option<usize>, open: bool) -> El {
    header(look, key, name, None, count, open)
}

/// [`group_header`] with the group's own mark before its name, for a virtual
/// list, whose rows [`ListGroup`] can't hold.
pub fn group_header_marked(look: &Look, key: &str, name: &str, mark: El, count: Option<usize>, open: bool) -> El {
    header(look, key, name, Some(mark), count, open)
}

fn header(look: &Look, key: &str, name: &str, mark: Option<El>, count: Option<usize>, open: bool) -> El {
    let c = &look.c;
    let quiet = |e: El| {
        e.color(c.muted_foreground)
            .group_color(c.foreground)
            .group_motion(css_transition(), css_transition())
    };
    let e = row()
        .key(key)
        .role("button")
        .label(name)
        .expanded(open)
        .focusable(true)
        .hover_group_pointer()
        .w_full()
        .px(12.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .child(
            quiet(icon(&lucide::CHEVRON_RIGHT, 14.0))
                .rotate(if open { FRAC_PI_2 } else { 0.0 })
                .rotate_motion(css_transition())
                .animated_changes(),
        )
        .children(mark)
        .child(text(name).font(type_::medium(type_::UI)).color(c.foreground))
        .children(count.map(|n| quiet(text(n.to_string()).font(TABULAR))));
    focus_ring(look, e)
}

/// Digits all one width, so a count doesn't shift what follows it.
pub(crate) const TABULAR: TextStyle = TextStyle {
    features: "'tnum' 1",
    ..type_::UI
};

/// Which of a page's groups the reader has folded or opened. A group starts as
/// its own default says.
#[derive(Default)]
pub struct Folds(HashSet<String>);

impl Folds {
    /// Whether group `key` shows its rows.
    pub fn open(&self, key: &str, collapsed_by_default: bool) -> bool {
        self.0.contains(key) == collapsed_by_default
    }

    /// Folds group `key` or opens it.
    pub fn toggle(&mut self, key: &str) {
        if !self.0.remove(key) {
            self.0.insert(key.to_owned());
        }
    }
}

/// `ListGroup.tsx`: rows under a heading that folds them. No fill behind the
/// heading: the gap between groups says it.
pub struct ListGroup {
    key: String,
    label: String,
    icon: Option<El>,
    count: Option<usize>,
    collapsed: bool,
    last: bool,
}

impl ListGroup {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> ListGroup {
        ListGroup {
            key: key.into(),
            label: label.into(),
            icon: None,
            count: None,
            collapsed: false,
            last: false,
        }
    }

    /// The glyph beside the name.
    pub fn icon(mut self, icon: El) -> Self {
        self.icon = Some(icon);
        self
    }

    /// How many rows it holds. `None` until they have been read: a zero there
    /// would be a claim.
    pub fn count(mut self, count: Option<usize>) -> Self {
        self.count = count;
        self
    }

    /// Starts folded.
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    /// The last group of its list keeps no gap under it.
    pub fn last(mut self, last: bool) -> Self {
        self.last = last;
        self
    }

    /// `rows` draws only while the group is open. `on_open` runs each time it
    /// opens, for the rows nobody read before that.
    pub fn build<S: 'static>(
        self,
        look: &Look,
        folds: &Folds,
        at: impl Fn(&mut S) -> &mut Folds + 'static,
        on_open: impl Fn(&mut S, &mut Tx) + 'static,
        rows: impl FnOnce() -> El,
    ) -> El {
        let open = folds.open(&self.key, self.collapsed);
        let key = self.key.clone();
        let head = header(look, &self.key, &self.label, self.icon, self.count, open).on_press(
            move |s: &mut S, tx: &mut Tx| {
                if !open {
                    on_open(s, tx);
                }
                at(s).toggle(&key);
            },
        );
        col()
            .key(format!("{}/group", self.key))
            .w_full()
            .mb(if self.last { 0.0 } else { 6.0 })
            .child(head)
            .children(open.then(rows))
    }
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
        .child(
            lit(icon(&lucide::CHEVRON_RIGHT, 14.0))
                .rotate(turned)
                .rotate_motion(css_transition())
                .animated_changes(),
        );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_starts_as_its_default_says_and_turns_over_from_there() {
        let mut folds = Folds::default();
        assert!(folds.open("open", false));
        assert!(!folds.open("done", true));
        folds.toggle("open");
        folds.toggle("done");
        assert!(!folds.open("open", false));
        assert!(folds.open("done", true));
        folds.toggle("done");
        assert!(!folds.open("done", true));
    }
}
