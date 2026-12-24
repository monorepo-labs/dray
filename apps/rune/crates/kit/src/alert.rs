use rune::{El, Icon, TextStyle, col, icon, row, text};
use ui_theme::{radius, type_};

use crate::{Look, popover_surface};

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// `alert.tsx`'s frame alone, 10 by 8 inside, for a caller that lays out its own
/// title, buttons and ink (`--popover-foreground`).
pub fn alert(look: &Look, e: El) -> El {
    popover_surface(look, e)
        .role("alert")
        .px(10.0)
        .py(8.0)
        .radius(radius::LG)
        .border(1.0, look.c.border)
        .border_layout()
}

/// `alert.tsx`: a boxed note, as wide as it is let be.
pub struct Alert {
    title: String,
    description: Option<String>,
    child: Option<El>,
    icon: Option<&'static Icon>,
}

impl Alert {
    /// One that says `title` and nothing more.
    pub fn new(title: impl Into<String>) -> Alert {
        Alert {
            title: title.into(),
            description: None,
            child: None,
            icon: None,
        }
    }

    /// The quiet sentence under the title.
    pub fn description(mut self, words: impl Into<String>) -> Self {
        self.description = Some(words.into());
        self
    }

    /// Anything else under the title, in inks of its own.
    pub fn child(mut self, e: El) -> Self {
        self.child = Some(e);
        self
    }

    /// A 16px glyph in a column of its own.
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Draws it.
    pub fn build(self, look: &Look) -> El {
        let ink = look.var("--popover-foreground");
        let title = text(self.title)
            .font(type_::medium(TEXT))
            .color(ink)
            .selectable(true)
            .wrap();
        let quiet = look.c.muted_foreground;
        let about = self
            .description
            .map(|d| text(d).font(TEXT).color(quiet).selectable(true).wrap());
        let words = col()
            .selection_group(true)
            .grow(1.0)
            .shrink()
            .gap(2.0)
            .child(title)
            .children(about)
            .children(self.child);
        let body = row()
            .w_full()
            .gap(8.0)
            .items_start()
            .children(self.icon.map(|i| icon(i, 16.0).color(ink).mt(2.0)))
            .child(words);
        alert(look, body)
    }
}
