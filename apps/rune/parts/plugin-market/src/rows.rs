//! `SettingsCard.tsx`'s pieces, as this section needs them. `settings-rows`
//! owns them for every tab; these go when that is in.

use rune::{El, col, row, text};
use ui_base::kit::Look;
use ui_base::{radius, type_};

/// A heading over what sits under it, with its controls at the far end.
pub fn section(look: &Look, title: &str, action: El, body: El) -> El {
    let heading = row()
        .h(32.0)
        .w_full()
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(
            text(title)
                .font(type_::medium(type_::UI))
                .color(look.c.muted_foreground)
                .role("heading")
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(action);
    col().w_full().gap(4.0).child(heading).child(body)
}

/// The filled card, no border, its rows split by the page's own tone.
pub fn card(look: &Look, rows: Vec<El>) -> El {
    // Default's light palette alone sets these; the rest fall back.
    let or = |name, other| Some(look.var(name)).filter(|c| c.a > 0.0).unwrap_or(other);
    let line = or("--settings-card-divide", look.c.background);
    let last = rows.len().saturating_sub(1);
    let split = |(i, e): (usize, El)| {
        let line = (i < last).then(|| rune::el().h(1.0).w_full().fill(line));
        std::iter::once(e).chain(line)
    };
    col()
        .w_full()
        .radius(radius::XL)
        .fill(or("--settings-card", look.c.card))
        .children(rows.into_iter().enumerate().flat_map(split))
}

/// One row of a card: a tile, a title over a line, and its controls at the end.
#[derive(Default)]
pub struct CardRow {
    pub icon: Option<El>,
    pub title: String,
    pub detail: Option<El>,
    pub controls: Vec<El>,
    /// Drawn under the row, indented to the title.
    pub below: Option<El>,
}

impl CardRow {
    pub fn build(self, look: &Look, key: &str) -> El {
        let tiled = self.icon.is_some();
        let title = text(self.title)
            .font(type_::medium(type_::UI))
            .color(look.c.foreground)
            .truncate();
        let mut words = col().grow(1.0).shrink().gap(2.0).child(title).children(self.detail);
        if !tiled {
            words = words.pl(4.0);
        }
        let controls = row().items_center().gap(8.0).children(self.controls);
        let line = row()
            .w_full()
            .min_h(32.0)
            .gap(12.0)
            .items_center()
            .children(self.icon)
            .child(words)
            .child(controls);
        let below = self.below.map(|e| {
            row()
                .w_full()
                .pl(if tiled { 44.0 } else { 4.0 })
                .child(e.grow(1.0).shrink())
        });
        col()
            .key(key)
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .child(line)
            .children(below)
    }
}

/// A row's icon on its tile.
pub fn icon_tile(look: &Look, icon: El) -> El {
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(look.c.veil_raised)
        .child(icon)
}
