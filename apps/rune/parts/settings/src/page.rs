//! The page's frame: the list of tabs on the frame where the sidebar stands,
//! and the picked tab's cards on the sheet beside it.

use rune::{Color, Cursor, El, ScrollPos, ScrollSpec, Side, TextStyle, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Tip, Variant, grow, tall_sheet};
use ui_base::shell::TITLEBAR;
use ui_base::theme::{Palette, SCROLL_BAR, ScrollBar, overfull};
use ui_base::{App, Place, fade, radius, type_, window_controls};
use ui_settings_rows::with_heading;

use crate::tabs::{Tab, tab_of, tabs};
use crate::{State, about, appearance, close, composer, integrations, pick, state};

/// `w-60`, whatever width the sidebar under it has.
const LIST: f32 = 240.0;
const COLUMN: f32 = 640.0;
/// `text-lg`, tightened as the heading writes it.
const TITLE: TextStyle = TextStyle {
    line_height: 28.0,
    tracking: -0.18,
    ..TextStyle::new(18.0, 500.0)
};

pub fn page(app: &App) -> El {
    let tab = tab_of(app);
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
        .group_opacity(0.8, 1.0)
        .on_press(close);
    let tip = Tip::new("Back").keys(vec![vec!["Esc".into()]]).side(Side::Right);
    let back = app.tip("settings/back", back, tip);
    // Around it, since an element's own group does not reach its own opacity.
    let back = row().hover_group_pointer().child(back);
    row()
        .h(TITLEBAR)
        .items_center()
        .window_drag()
        // Where the gear that opened this sits: the sidebar's right end.
        .child(row().w(LIST).pr(8.0).justify_end().child(back))
        .child(grow())
        // Windows' stand flush against the frame.
        .pr(if cfg!(target_os = "windows") { 0.0 } else { 12.0 })
        .children(window_controls(app))
}

/// Scrolls, since the account's card over this many tabs outgrows a window at its shortest.
fn list(app: &App, at: &'static Tab) -> El {
    let list = col()
        .key("settings/tabs")
        .role("tablist")
        .label("Settings")
        .w_full()
        .gap(1.0)
        .focus_group()
        // Focus lands on the picked one, so the arrows work at once and nothing
        // behind the page keeps it.
        .on_mount(|app: &mut App, tx: &mut Tx| {
            tx.focus(tab_key(tab_of(app)), tx.focus_visible());
        })
        .children(tabs(app).map(|tab| tab_row(app, tab, tab.id == at.id)));
    let inner = col()
        .w_full()
        .px(8.0)
        .children(app.draw(Place::SettingsAccount))
        .child(list);
    let scroll = scroller(app, 0, "settings/list", inner);
    col().w(LIST).h_full().pt(TITLEBAR).child(scroll)
}

/// `overflow-y-auto`: a browser's bar takes its width from what overflows.
fn scroller(app: &App, bar: usize, key: &str, inner: El) -> El {
    let mut view = col().child(col().w_full().child(inner));
    let room = if overfull(key, &mut view, state(app).bars[bar]) {
        SCROLL_BAR
    } else {
        0.0
    };
    view.key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pr(room)
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset_state(move |app: &mut App, pos: ScrollPos, tx: &mut Tx| {
            let overflows = pos.max[1] > 0.5;
            if std::mem::replace(&mut app.part_mut::<State>().bars[bar], overflows) == overflows {
                tx.live_only();
            }
        })
        .scroll_bar_styled(app.look().scroll_bar())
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
    let look = app.look();
    let (cards, heading) = with_heading(|| cards(app, tab.id));
    let title = (!heading.own_title).then(|| {
        let name = text(tab.label)
            .font(TITLE)
            .color(look.c.foreground)
            .role("heading")
            .grow(1.0)
            .shrink_by(0.0);
        row()
            .h(32.0)
            .w_full()
            .items_center()
            .gap(8.0)
            .children(heading.leads)
            .child(name)
            .children(heading.actions)
    });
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
        .children(title)
        .child(body.children(cards));
    let column = col().w_full().items_center().child(column);
    // By tab, so a new one opens at its top.
    scroller(app, 1, &format!("settings/scroll/{}", tab.id), column)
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
