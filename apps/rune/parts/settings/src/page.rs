//! The page's frame: the list of tabs on the frame where the sidebar stands,
//! and the picked tab's cards on the sheet beside it.

use rune::{Color, Cursor, El, ScrollSpec, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant, grow, tall_sheet, window_controls};
use ui_base::shell::TITLEBAR;
use ui_base::theme::Palette;
use ui_base::{App, Place, fade, radius, type_};

use crate::tabs::{TABS, Tab, tab_of};
use crate::{about, appearance, close, composer, integrations, pick};

/// `w-60`, whatever width the sidebar under it has.
const LIST: f32 = 240.0;
const COLUMN: f32 = 640.0;
/// `text-lg`, tightened as the heading writes it.
const TITLE: TextStyle = TextStyle {
    line_height: 28.0,
    tracking: -0.01,
    ..TextStyle::new(18.0, 500.0)
};

pub fn page(app: &App) -> El {
    let tab = tab_of(app.nav.settings);
    let body = row()
        .w_full()
        .h_full()
        .child(list(app, tab))
        .child(tall_sheet(app.look(), content(app, tab)));
    col()
        .key("settings-page")
        .w_full()
        .h_full()
        .fill(app.look().frame())
        .child(body)
        .child(header(app).pin(Some(0.0), Some(0.0), Some(0.0), None))
}

fn header(app: &App) -> El {
    let look = app.look();
    let back = Button::new("settings/back")
        .name("Back")
        .icon(&lucide::ARROW_LEFT)
        .icon_size(16.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .build(look)
        .help("Back")
        .help_keys(["Esc"])
        .help_side(Side::Right)
        .hover_group()
        .group_opacity(0.8, 1.0)
        .on_press(close);
    row()
        .h(TITLEBAR)
        .items_center()
        .window_drag()
        // Where the gear that opened this sits: the sidebar's right end.
        .child(row().w(LIST).pr(8.0).justify_end().child(back))
        .child(grow())
        .children(window_controls::<App>(look, app.window.get().maximized))
}

/// Scrolls, since the account's card over this many tabs outgrows a window at its shortest.
fn list(app: &App, at: &'static Tab) -> El {
    let tabs = col()
        .key("settings/tabs")
        .role("tablist")
        .label("Settings")
        .w_full()
        .gap(1.0)
        .focus_group()
        // Focus lands on the picked one, so the arrows work at once and nothing
        // behind the page keeps it.
        .on_mount(|app: &mut App, tx: &mut Tx| {
            tx.focus(tab_key(tab_of(app.nav.settings)), tx.focus_visible());
        })
        .children(TABS.iter().map(|tab| tab_row(app, tab, tab.id == at.id)));
    let inner = col()
        .w_full()
        .px(8.0)
        .children(app.draw(Place::SettingsAccount))
        .child(tabs);
    let scroll = col()
        .key("settings/list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(inner);
    col().w(LIST).h_full().pt(TITLEBAR).child(scroll)
}

fn tab_key(tab: &Tab) -> String {
    format!("settings/tab/{}", tab.id)
}

fn tab_row(app: &App, tab: &'static Tab, on: bool) -> El {
    let look = app.look();
    let ink = |e: El| {
        if on {
            e.color(look.var("--sidebar-accent-foreground"))
        } else {
            e.color(look.c.muted_foreground).group_color(look.c.foreground)
        }
    };
    let e = row()
        .key(tab_key(tab))
        .role("tab")
        .label(tab.label)
        .a11y_selected(on)
        .focus_selected(on)
        .h(28.0)
        .w_full()
        .px(6.0)
        .gap(6.0)
        .items_center()
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .hover_group()
        .focus_ring(2.0, -2.0, fade(look.c.foreground, 0.55))
        .child(ink(icon(tab.icon, 14.0)))
        .child(ink(text(tab.label).font(type_::UI)))
        .on_press(move |app: &mut App| pick(app, tab.id));
    if on { e.fill(picked(look)) } else { e }
}

/// The picked tab's fill. On the default light palette's white frame it steps back a little.
fn picked(look: &Look) -> Color {
    let fill = look.sidebar_selected();
    if look.palette == Palette::Default && !look.dark {
        fade(fill, 0.8)
    } else {
        fill
    }
}

fn content(app: &App, tab: &'static Tab) -> El {
    let title = || {
        row()
            .h(32.0)
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(tab.label)
                    .font(TITLE)
                    .color(app.look().c.foreground)
                    .role("heading"),
            )
            .children(app.draw(Place::SettingsHeader(tab.id)).map(|e| {
                // The slot runs to the row's end; what lands in it sits there.
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(8.0)
                    .items_center()
                    .justify_end()
                    .child(e)
            }))
    };
    let body = col()
        .key(format!("settings/body/{}", tab.id))
        .role("tabpanel")
        .label(tab.label)
        .w_full()
        .gap(16.0);
    let column = col()
        .w_full()
        .max_w(COLUMN)
        .px(32.0)
        .pt(8.0)
        .pb(64.0)
        .gap(16.0)
        .child(app.draw(Place::SettingsTitle(tab.id)).unwrap_or_else(title))
        .child(body.children(cards(app, tab.id)));
    col()
        // By tab, so each opens at its own top.
        .key(format!("settings/scroll/{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().items_center().child(column))
}

/// What a tab shows. Composer and Integrations lead with rows of this part's,
/// and the part that owns the rest of the tab draws under them.
pub fn cards(app: &App, id: &'static str) -> Vec<El> {
    let mut cards = match id {
        "appearance" => return appearance::cards(app),
        "about" => return about::cards(app),
        "composer" => vec![composer::card(app)],
        "integrations" => vec![integrations::card(app)],
        _ => Vec::new(),
    };
    cards.extend(app.draw(Place::SettingsTab(id)));
    cards
}
