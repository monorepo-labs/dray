use rune::{Anim, Color, Cursor, El, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Look, focus_ring};
use ui_base::{fade, radius, type_};

use crate::{Mark, Words};

/// Rows are at least this tall.
pub(crate) const ROW: f32 = 48.0;

/// A heading and what sits under it.
pub struct Section {
    title: Words,
    icon: Option<Mark>,
    action: Option<El>,
    dim: bool,
    body: Vec<El>,
}

impl Section {
    pub fn new(title: impl Into<Words>) -> Section {
        Section {
            title: title.into(),
            icon: None,
            action: None,
            dim: false,
            body: Vec::new(),
        }
    }

    pub fn icon(mut self, icon: impl Into<Mark>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// At the heading's far end: a harness's switch, a theme's keys.
    pub fn action(mut self, action: El) -> Self {
        self.action = Some(action);
        self
    }

    /// The heading of something switched off.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    pub fn child(mut self, e: El) -> Self {
        self.body.push(e);
        self
    }

    pub fn children(mut self, es: impl IntoIterator<Item = El>) -> Self {
        self.body.extend(es);
        self
    }

    pub fn build(self, look: &Look) -> El {
        let muted = look.c.muted_foreground;
        let ink = if self.dim { fade(muted, 0.6) } else { muted };
        let title = self.title.title(ink).grow(1.0).min_w(0.0);
        let heading = row()
            .role("heading")
            .w_full()
            .h(32.0)
            .px(4.0)
            .gap(8.0)
            .items_center()
            .children(self.icon.map(|i| i.draw(14.0, ink)))
            .child(title)
            .children(self.action);
        col().w_full().gap(4.0).child(heading).children(self.body)
    }
}

/// A custom property only some palettes set, or what stands in for it.
fn var_or(look: &Look, name: &str, other: Color) -> Color {
    match look.var(name) {
        Color::TRANSPARENT => other,
        c => c,
    }
}

/// The filled card, no border, its rows split by the page's own tone.
pub fn card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    let split = var_or(look, "--settings-card-divide", look.c.background);
    let rows: Vec<El> = rows.into_iter().collect();
    let last = rows.len().saturating_sub(1);
    // Only a [`LinkRow`] has a fill or a ring of its own for these to round.
    let rows = rows.into_iter().enumerate().map(|(i, e)| {
        let (top, foot) = (corner(i == 0), corner(i == last));
        if top + foot > 0.0 {
            e.corners([top, top, foot, foot])
        } else {
            e
        }
    });
    divided(rows, split)
        .radius(radius::XL)
        .fill(var_or(look, "--settings-card", look.c.card))
}

const fn corner(round: bool) -> f32 {
    if round { radius::XL } else { 0.0 }
}

/// `divide-y`: a line under every row but the last, taking a pixel of room as a border does.
pub fn divided(rows: impl IntoIterator<Item = El>, line: Color) -> El {
    let rows: Vec<El> = rows.into_iter().collect();
    let last = rows.len().saturating_sub(1);
    col().w_full().children(rows.into_iter().enumerate().map(|(i, e)| {
        if i == last {
            e
        } else {
            e.border_sides([0.0, 0.0, 1.0, 0.0], line).border_layout()
        }
    }))
}

/// One row of a card: a tile, a title with a line under it, and what the row
/// does at its end. Lines that need the row's width go in [`CardRow::below`].
pub struct CardRow {
    title: Words,
    icon: Option<El>,
    detail: Vec<Words>,
    dim: bool,
    controls: Vec<El>,
    below: Vec<Words>,
    wrap: bool,
    asking: bool,
}

impl CardRow {
    pub fn new(title: impl Into<Words>) -> CardRow {
        CardRow {
            title: title.into(),
            icon: None,
            detail: Vec::new(),
            dim: false,
            controls: Vec::new(),
            below: Vec::new(),
            wrap: false,
            asking: false,
        }
    }

    /// An [`IconTile`](crate::IconTile), or a picture in its place.
    pub fn icon(mut self, tile: El) -> Self {
        self.icon = Some(tile);
        self
    }

    /// Adds a line under the title.
    pub fn detail(mut self, line: impl Into<Words>) -> Self {
        self.detail.push(line.into());
        self
    }

    /// Off, or not there: the title steps back.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    /// Lets a long title take the lines it needs rather than cutting it.
    pub fn wrap_title(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// Its controls hold a question, which takes a line of its own where it
    /// would leave the title no room.
    pub fn asking(mut self, asking: bool) -> Self {
        self.asking = asking;
        self
    }

    /// Adds a control at the row's end.
    pub fn child(mut self, control: El) -> Self {
        self.controls.push(control);
        self
    }

    pub fn children(mut self, controls: impl IntoIterator<Item = El>) -> Self {
        self.controls.extend(controls);
        self
    }

    /// Adds a line under the whole row, indented to the title.
    pub fn below(mut self, line: impl Into<Words>) -> Self {
        self.below.push(line.into());
        self
    }

    pub fn build(self, look: &Look) -> El {
        let c = &look.c;
        let ink = if self.dim { c.muted_foreground } else { c.foreground };
        let title = match self.title {
            Words::Text(s) if self.wrap => text(s).font(type_::medium(type_::UI)).color(ink).wrap(),
            words => words.title(ink),
        };
        let mut words = col()
            .grow(1.0)
            .min_w(if self.asking { 112.0 } else { 0.0 })
            .gap(2.0)
            .child(title);
        if !self.detail.is_empty() {
            let lines = self.detail.into_iter().map(|d| d.detail(look));
            words = words.child(col().w_full().items_start().gap(4.0).children(lines));
        }
        let indent = if self.icon.is_some() { 44.0 } else { 4.0 };
        if self.icon.is_none() {
            words = words.pl(4.0);
        }
        let mut line = row()
            .w_full()
            .min_h(32.0)
            .items_center()
            .gap(12.0)
            .children(self.icon)
            .child(words);
        if !self.controls.is_empty() {
            let mut controls = row().items_center().gap(8.0).children(self.controls);
            if self.asking {
                line = line.flex_wrap().justify_end();
                controls = controls.max_w_full();
            }
            line = line.child(controls);
        }
        let mut e = col().w_full().padding(8.0).gap(8.0).child(line);
        if !self.below.is_empty() {
            let lines = self.below.into_iter().map(|b| b.detail(look));
            e = e.child(col().w_full().pl(indent).gap(8.0).children(lines));
        }
        e
    }
}

/// A row that is a way out of the app: the whole row opens its page, and the
/// mark at its end says it leaves. Chain `.on_press(…)` on what it builds.
pub struct LinkRow {
    key: String,
    icon: El,
    title: String,
    detail: Option<String>,
}

impl LinkRow {
    pub fn new(key: impl Into<String>, icon: El, title: impl Into<String>) -> LinkRow {
        LinkRow {
            key: key.into(),
            icon,
            title: title.into(),
            detail: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn build(self, look: &Look) -> El {
        let muted = look.c.muted_foreground;
        let name = match &self.detail {
            Some(d) => format!("{} {d}", self.title),
            None => self.title.clone(),
        };
        let detail = self.detail.map(|d| text(d).font(type_::XS).color(muted).truncate());
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(Words::Text(self.title).title(look.c.foreground))
            .children(detail);
        let e = row()
            .key(self.key)
            .role("button")
            .label(name)
            .w_full()
            .min_h(ROW)
            .padding(8.0)
            .gap(12.0)
            .items_center()
            .cursor(Cursor::Pointer)
            .hover_group_pointer()
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .hover_fill(look.c.veil_raised)
            .child(self.icon)
            .child(words)
            .child(icon(&lucide::EXTERNAL_LINK, 14.0).color(muted).mr(4.0));
        focus_ring(look, e)
    }
}

/// The lines under a page: what is worth knowing about all of it. On the
/// card's own left edge, so they read as the page's last lines.
pub fn notes(lines: impl IntoIterator<Item = El>) -> El {
    col().w_full().items_start().gap(8.0).px(4.0).pt(4.0).children(lines)
}

/// One of them.
pub fn note(look: &Look, icon: impl Into<Mark>, words: impl Into<Words>) -> El {
    row()
        .max_w_full()
        .items_center()
        .gap(8.0)
        .child(icon.into().draw(12.0, look.c.muted_foreground))
        .child(words.into().detail(look).shrink())
}
