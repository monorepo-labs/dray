//! The rows and cards of a Settings page (`SettingRow.tsx`, `SettingsCard.tsx`,
//! `InRowConfirm.tsx`). `ui-settings-rows` is where they belong; this is what
//! this part needs of them until that crate is written.

use rune::{Cursor, El, Icon, Tx, col, el, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, focus_ring, kbd};
use ui_base::{App, Shortcut, keycaps, radius, type_};

/// One row of a card: its icon on a tile, its name with a line under it, and its control.
pub struct Row {
    key: String,
    icon: &'static Icon,
    label: &'static str,
    description: Option<El>,
    trailing: Option<El>,
    press: Option<Press>,
}

type Press = Box<dyn Fn(&mut App, &mut Tx)>;

impl Row {
    pub fn new(key: &str, icon: &'static Icon, label: &'static str) -> Row {
        Row {
            key: format!("settings/{key}/row"),
            icon,
            label,
            description: None,
            trailing: None,
            press: None,
        }
    }

    /// What a press on the name does, a web label's way: the control's own act.
    /// A row whose control is several, such as a radio group, has none.
    pub fn on_label(mut self, press: impl Fn(&mut App, &mut Tx) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    /// State, not explanation: a version, or why the control is disabled.
    pub fn description(self, look: &Look, line: Option<impl Into<String>>) -> Self {
        let line = line.map(|l| detail(l).color(look.c.muted_foreground));
        self.description_el(line)
    }

    pub fn description_el(mut self, line: Option<El>) -> Self {
        self.description = line;
        self
    }

    /// A hint about the control, just before it.
    pub fn trailing(mut self, e: Option<El>) -> Self {
        self.trailing = e;
        self
    }

    pub fn build(self, look: &Look, control: Option<El>) -> El {
        let mut name = text(self.label)
            .color(look.c.foreground)
            .font(type_::medium(type_::UI))
            .truncate()
            .w_full();
        if let Some(press) = self.press {
            // The pointer's way in alone: the keyboard has the control.
            name = name.on_press(press).focusable(false);
        }
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(name)
            .children(self.description.map(|e| e.key("description")));
        let mut e = row()
            .key(self.key)
            .min_h(48.0)
            .w_full()
            .items_center()
            .gap(12.0)
            .padding(8.0)
            .child(tile(look, icon(self.icon, 16.0).color(look.c.foreground)))
            .child(words);
        if self.trailing.is_some() || control.is_some() {
            let end = row().shrink_by(0.0).items_center().gap(12.0);
            e = e.child(end.children(self.trailing).children(control));
        }
        e
    }
}

/// The line under a row's name.
pub fn detail(line: impl Into<String>) -> El {
    text(line.into()).font(type_::XS).wrap()
}

/// The filled card, its rows split by the page's own tone.
pub fn card(look: &Look, rows: impl IntoIterator<Item = El>) -> El {
    let or = |name, other| {
        let own = look.var(name);
        if own.a > 0.0 { own } else { other }
    };
    let split = or("--settings-card-divide", look.c.background);
    let mut e = col()
        .w_full()
        .radius(radius::XL)
        .fill(or("--settings-card", look.c.card));
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            e = e.child(el().h(1.0).w_full().fill(split));
        }
        e = e.child(row);
    }
    e
}

/// A quiet heading over a card, with what sits at its far end.
pub fn section(look: &Look, title: &'static str, action: Option<El>, card: El) -> El {
    let head = row()
        .h(32.0)
        .w_full()
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(
            text(title)
                .font(type_::medium(type_::UI))
                .color(look.c.muted_foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(action);
    col().w_full().gap(4.0).child(head).child(card)
}

/// A row's icon, on its tile.
pub fn tile(look: &Look, glyph: El) -> El {
    row()
        .size(32.0, 32.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::LG)
        .fill(look.c.veil_raised)
        .child(glyph)
}

/// Which end of its card a row is, whose corners its hover fill then takes.
#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    First,
    Middle,
    Last,
}

/// A row that leaves the app: all of it opens `url`.
pub fn link_row(
    look: &Look,
    mark: El,
    title: &'static str,
    detail: Option<&'static str>,
    url: &'static str,
    edge: Edge,
) -> El {
    let r = |on| if on { radius::XL } else { 0.0 };
    let (top, foot) = (r(edge == Edge::First), r(edge == Edge::Last));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(title)
                .font(type_::medium(type_::UI))
                .color(look.c.foreground)
                .truncate(),
        )
        .children(detail.map(|d| text(d).font(type_::XS).color(look.c.muted_foreground).truncate()));
    let e = row()
        .key(format!("settings/link/{title}"))
        .role("button")
        .label(title)
        .min_h(48.0)
        .w_full()
        .items_center()
        .gap(12.0)
        .padding(8.0)
        .corners([top, top, foot, foot])
        .hover_fill(look.c.veil_raised)
        .cursor(Cursor::Pointer)
        .child(mark)
        .child(words)
        .child(
            icon(&lucide::EXTERNAL_LINK, 14.0)
                .color(look.c.muted_foreground)
                .mr(4.0),
        );
    focus_ring(look, e).on_press(move |_: &mut App, tx: &mut Tx| open_url(url, tx))
}

/// In the reader's own browser, never the app's.
pub fn open_url(url: &str, tx: &mut Tx) {
    if let Err(e) = tx.open_url(url) {
        log::warn!("could not open {url}: {e:?}");
    }
}

/// The page's last lines, under its cards.
pub fn notes(look: &Look, lines: impl IntoIterator<Item = (&'static Icon, El)>) -> El {
    let c = look.c;
    let line = |(glyph, words): (&'static Icon, El)| {
        row()
            .gap(8.0)
            .items_center()
            .child(icon(glyph, 12.0).color(c.muted_foreground))
            .child(words)
    };
    col().gap(8.0).px(4.0).pt(4.0).children(lines.into_iter().map(line))
}

/// A row's question, asked in place. Cancel leads, so Enter twice changes nothing.
pub fn cancel_or_confirm(
    look: &Look,
    key: &str,
    verb: &str,
    destructive: bool,
    cancel: fn(&mut App, &mut Tx),
    confirm: fn(&mut App, &mut Tx),
) -> El {
    let button = |name: &str, label: &str, variant| {
        Button::new(format!("settings/{key}/{name}"))
            .label(label)
            .variant(variant)
            .size(Size::Sm)
            .build(look)
    };
    let sure = if destructive {
        Variant::Destructive
    } else {
        Variant::Outline
    };
    row()
        .items_center()
        .gap(6.0)
        .child(button("cancel", "Cancel", Variant::Ghost).on_press(cancel))
        .child(button("confirm", verb, sure).on_press(confirm))
}

/// `ShortcutKeys.tsx`: a chord's caps, or nothing where the reader unbound it.
pub fn shortcut_keys(app: &App, shortcut: Shortcut) -> Option<El> {
    let caps = keycaps(app, shortcut);
    let look = app.look();
    (!caps.is_empty()).then(|| {
        row()
            .gap(4.0)
            .items_center()
            .children(caps.iter().map(|cap| kbd(look, cap)))
    })
}
