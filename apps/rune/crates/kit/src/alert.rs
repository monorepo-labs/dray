use rune::{El, Icon, TextStyle, col, icon, row, text};
use ui_theme::{radius, type_};

use crate::{Look, popover_surface};

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// `alert.tsx`: a boxed note, as wide as it is let be.
pub struct Alert {
    title: String,
    description: Option<El>,
    icon: Option<&'static Icon>,
}

impl Alert {
    /// One that says `title` and nothing more.
    pub fn new(title: impl Into<String>) -> Alert {
        Alert {
            title: title.into(),
            description: None,
            icon: None,
        }
    }

    /// The quiet sentence under the title.
    pub fn description(self, words: impl Into<String>) -> Self {
        self.child(text(words.into()).font(TEXT).wrap())
    }

    /// Anything else under the title, in the quiet ink where it sets none.
    pub fn child(mut self, e: El) -> Self {
        self.description = Some(e);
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
        let title = text(self.title).font(type_::medium(TEXT)).color(ink).wrap();
        let words = col()
            .grow(1.0)
            .shrink()
            .gap(2.0)
            .child(title)
            .children(self.description.map(|d| col().color(look.c.muted_foreground).child(d)));
        let box_ = row()
            .role("alert")
            .w_full()
            .px(10.0)
            .py(8.0)
            .gap(8.0)
            .items_start()
            .radius(radius::LG)
            .border(1.0, look.c.border)
            .border_layout()
            .children(self.icon.map(|i| icon(i, 16.0).color(ink).mt(2.0)))
            .child(words);
        popover_surface(look, box_)
    }
}
