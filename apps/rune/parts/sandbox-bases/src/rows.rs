//! The rows and cards the page is made of: `SettingsCard.tsx`,
//! `ServerUpdateLine.tsx` and `SandboxIcon.tsx`, as far as this page draws them.
//! `ui-settings-rows` and `ui-icons` own those files; this goes when they land.

use rune::{Color, El, Icon, col, el, icon, row, text};
use ui_base::kit::{self, Look, grow};
use ui_base::{fade, radius, type_};

use crate::state::Fail;

/// `strokeWidth={2.4}` on a small chevron.
pub static CHEVRON_DOWN: Icon = Icon::svg(
    "bases-chevron-down",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"></path></svg>"##,
);
pub static CHEVRON_UP: Icon = Icon::svg(
    "bases-chevron-up",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"></path></svg>"##,
);
pub static CHEVRON_LEFT: Icon = Icon::svg(
    "bases-chevron-left",
    r##"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"></path></svg>"##,
);
pub static SPARK: Icon = Icon::svg(
    "bases-spark",
    r##"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z"></path></svg>"##,
);

static CUBE: Icon = Icon::svg(
    "bases-cube",
    r##"<svg viewBox="0 0 24 24"><path d="M12 2 21 6.5v11L12 22l-9-4.5v-11z" fill="currentColor"></path></svg>"##,
);
static CUBE_LINES: Icon = Icon::svg(
    "bases-cube-lines",
    r##"<svg viewBox="0 0 24 24"><path d="M3.5 7 12 11.3 20.5 7M12 11.3V21.5" fill="none" stroke="currentColor" stroke-width="1.6"></path></svg>"##,
);
static TILE: Icon = Icon::svg(
    "bases-tile",
    r##"<svg viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="5" fill="currentColor"></rect></svg>"##,
);
static PROMPT: Icon = Icon::svg(
    "bases-prompt",
    r##"<svg viewBox="0 0 24 24"><path d="m8 9 3 3-3 3M13 15h3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"></path></svg>"##,
);
static BRACKETS: Icon = Icon::svg(
    "bases-brackets",
    r##"<svg viewBox="0 0 24 24"><path d="M10 8H8.5v8H10M14 8h1.5v8H14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"></path></svg>"##,
);

/// A sandbox provider's mark. A plugin's is its name's first letter.
pub fn provider_icon(look: &Look, provider: &str, name: &str, size: f32, ink: Color) -> El {
    let (under, over) = match provider {
        "boat" => return icon(&ui_base::icons::dray::BOAT, size).color(ink),
        "instabox" => (&CUBE, icon(&CUBE_LINES, size)),
        "agent37" => (&TILE, icon(&PROMPT, size)),
        "e2b" => (&TILE, icon(&BRACKETS, size)),
        _ => {
            let font = rune::TextStyle {
                line_height: size,
                ..rune::TextStyle::new(size * 14.0 / 24.0, 700.0)
            };
            let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            (&TILE, row().size(size, size).center().child(text(letter).font(font)))
        }
    };
    el().size(size, size)
        .child(icon(under, size).color(ink).absolute(0.0, 0.0))
        .child(over.color(look.c.card).absolute(0.0, 0.0))
}

fn or(set: Color, otherwise: Color) -> Color {
    if set == Color::TRANSPARENT { otherwise } else { set }
}

/// A row of a card. A fixed one's height holds the line under it, as a CSS
/// border does; an auto one grows by it.
pub enum Row {
    Auto(El),
    Fixed(El, f32),
}

/// `SettingsCard`: filled, borderless, its rows split by the page's own tone.
pub fn card(look: &Look, fill: Option<Color>, rows: Vec<Row>) -> El {
    let line = or(look.var("--settings-card-divide"), look.c.background);
    let last = rows.len().saturating_sub(1);
    let mut card = col()
        .w_full()
        .radius(radius::XL)
        .fill(fill.unwrap_or_else(|| or(look.var("--settings-card"), look.c.card)));
    for (i, r) in rows.into_iter().enumerate() {
        card = card.child(match r {
            Row::Auto(e) => e,
            Row::Fixed(e, h) => e.h(if i == last { h } else { h - 1.0 }),
        });
        if i != last {
            card = card.child(el().h(1.0).w_full().fill(line));
        }
    }
    card
}

/// `CardRow`: a tile, a title with a line under it, and what the row does at its end.
pub fn card_row(look: &Look, tile: Option<El>, title: &str, dim: bool, detail: Option<El>, controls: Vec<El>) -> El {
    let c = &look.c;
    let ink = if dim { c.muted_foreground } else { c.foreground };
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .pl(if tile.is_none() { 4.0 } else { 0.0 })
        .child(
            text(title.to_string())
                .font(type_::medium(type_::UI))
                .color(ink)
                .truncate(),
        )
        .children(detail);
    let ends = (!controls.is_empty()).then(|| row().items_center().gap(8.0).children(controls));
    col().w_full().padding(8.0).child(
        row()
            .w_full()
            .min_h(32.0)
            .items_center()
            .gap(12.0)
            .children(tile)
            .child(words)
            .children(ends),
    )
}

/// `IconTile`: an icon on its tile.
pub fn tile(look: &Look, dim: bool, glyph: &'static Icon) -> El {
    let c = &look.c;
    let ink = if dim {
        fade(c.muted_foreground, 0.6)
    } else {
        c.foreground
    };
    row()
        .size(32.0, 32.0)
        .center()
        .radius(radius::LG)
        .fill(c.veil_raised)
        .child(icon(glyph, 16.0).color(ink))
}

/// `SettingsSection`: a heading, and what it does at its far end.
pub fn section(look: &Look, title: &str, action: Option<El>) -> El {
    let ink = look.c.muted_foreground;
    let name = text(title.to_string())
        .font(type_::medium(type_::UI))
        .color(ink)
        .truncate()
        .grow(1.0)
        .min_w(0.0);
    let head = row()
        .role("heading")
        .label(title)
        .w_full()
        .h(32.0)
        .px(4.0)
        .gap(8.0)
        .items_center()
        .child(name)
        .children(action);
    col().w_full().gap(4.0).child(head)
}

/// The setup page's heading: a count beside the name, tighter to its card.
pub fn heading(look: &Look, title: &str, count: Option<String>, actions: Vec<El>) -> El {
    let ink = look.c.muted_foreground;
    row()
        .w_full()
        .h(32.0)
        .pl(4.0)
        .gap(6.0)
        .items_center()
        .child(text(title.to_string()).font(type_::medium(type_::UI)).color(ink))
        .children(count.map(|n| text(n).font(type_::UI).color(fade(ink, 0.7))))
        .child(grow())
        .children(actions)
}

/// This Mac's own name for itself.
const HERE: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This machine"
};

/// `FailureLine`: a server too old for the call asks for an update, anything
/// else reads as itself. This Mac updates with the app, so its line has no button.
pub fn failure(look: &Look, fail: &Fail) -> El {
    match fail {
        Fail::TooOld => row().w_full().min_h(32.0).items_center().child(
            text(format!("{HERE} needs an update"))
                .font(type_::UI)
                .color(look.c.foreground)
                .wrap(),
        ),
        Fail::Said(said) => text(said.clone())
            .font(type_::UI)
            .color(look.c.destructive)
            .wrap_anywhere(),
    }
}

/// A step still running, said in a line.
pub fn step_line(look: &Look, label: &str) -> El {
    let ink = look.c.muted_foreground;
    row()
        .h(32.0)
        .gap(8.0)
        .items_center()
        .child(kit::spinner(16.0, ink))
        .child(text(label.to_string()).font(type_::medium(type_::UI)).color(ink))
}
