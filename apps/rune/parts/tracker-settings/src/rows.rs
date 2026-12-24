//! The card, its rows and the in-row question every Settings tab is made of
//! (`SettingsCard.tsx`, `InRowConfirm.tsx`), and the copied prompt.
//!
//! A stand-in for `ui-settings-rows`, whose job is not in yet.

use rune::{Color, El, Tx, col, el, row, text};
use ui_base::kit::{Button, Look, Size, Variant};
use ui_base::{App, radius, type_};

pub const LIST_TRACKER_PROMPT: &str = "Make a Dray plugin for <my issue tracker> and list it in the Dray marketplace. Follow the guide at https://www.drayhq.com/docs/plugins/list-your-plugin.";

/// A heading and what sits under it.
pub fn section(look: &Look, title: &str, children: impl IntoIterator<Item = El>) -> El {
    let heading = text(title)
        .font(type_::medium(type_::UI))
        .color(look.c.muted_foreground)
        .truncate();
    // Keyed, or the one above coming or going would make this one anew.
    col()
        .key(format!("section/{title}"))
        .w_full()
        .gap(4.0)
        .child(row().role("heading").h(32.0).px(4.0).items_center().child(heading))
        .children(children)
}

/// The filled card, no border, its rows split by the page's own tone.
pub fn card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    let or = |name, plain: Color| match look.var(name) {
        set if set.a > 0.0 => set,
        _ => plain,
    };
    let line = or("--settings-card-divide", look.c.background);
    let mut card = col()
        .w_full()
        .radius(radius::XL)
        .fill(or("--settings-card", look.c.card));
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().h(1.0).w_full().fill(line));
        }
        card = card.child(row);
    }
    card
}

/// One row of a card: a tile, a title with a line under it, and what the row
/// does at its end. `below` needs the row's width.
pub struct CardRow {
    pub icon: El,
    pub title: String,
    pub detail: Option<El>,
    pub below: Option<El>,
    pub controls: Vec<El>,
}

impl CardRow {
    pub fn build(self, look: &Look, key: &str) -> El {
        let title = text(self.title)
            .font(type_::medium(type_::UI))
            .color(look.c.foreground)
            .truncate();
        let words = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(2.0)
            .child(title)
            .children(self.detail);
        let line = row()
            .w_full()
            .min_h(32.0)
            .items_center()
            .gap(12.0)
            .child(self.icon)
            .child(words)
            .child(row().items_center().gap(8.0).children(self.controls));
        col()
            .key(key)
            .w_full()
            .padding(8.0)
            .gap(8.0)
            .child(line)
            .children(self.below.map(|e| col().w_full().pl(44.0).child(e)))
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

/// Cancel, then the verb. Cancel leads so Enter pressed twice out of habit
/// changes nothing.
pub fn cancel_or_confirm(
    look: &Look,
    key: &str,
    verb: &str,
    busy: bool,
    cancel: impl Fn(&mut App, &mut Tx) + 'static,
    confirm: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    row()
        .items_center()
        .gap(6.0)
        .child(
            Button::new(format!("{key}/cancel"))
                .label("Cancel")
                .variant(Variant::Ghost)
                .size(Size::Sm)
                .build(look)
                .on_press(cancel),
        )
        .child(
            Button::new(format!("{key}/confirm"))
                .label(verb)
                .variant(Variant::Destructive)
                .size(Size::Sm)
                .disabled(busy)
                .build(look)
                .on_press(confirm),
        )
}
