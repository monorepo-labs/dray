//! The row over everything: the sidebar's toggle, the switcher and gear over its
//! right end, the tab row, the panel's toggle, and the window's own buttons
//! (`App.tsx`'s header, `WindowControls.tsx`).

use rune::{Anim, Color, Cursor, El, Icon, Side, Tx, el, row};
use ui_base::icons::{dray, hero, lucide};
use ui_base::kit::{Button, Size, Variant};
use ui_base::{Action, App, Page, Place, Shortcut, fade, keycaps, shell::SIDEBAR_RAIL, shell::TITLEBAR};

/// Lucide's `Copy`, mirrored: the front window sits low and left.
static RESTORE: Icon = Icon::svg(
    "window-restore",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><g transform="matrix(-1 0 0 1 24 0)"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"></rect><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"></path></g></svg>"##,
);

const MAC: bool = cfg!(target_os = "macos");
const WINDOWS: bool = cfg!(target_os = "windows");

/// `px-3`, and the row's gap.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
/// `--traffic-lights-w`.
const TRAFFIC_LIGHTS: f32 = 78.0;

/// What the window's buttons take from its right edge, one gap included, for a
/// page's sheet to be notched round. `None` on a Mac, which draws its own.
pub const TRAIL: Option<f32> = if MAC {
    None
} else if WINDOWS {
    Some(3.0 * 44.0 + GAP)
} else {
    Some(3.0 * 28.0 + 2.0 * 2.0 + PAD + GAP)
};

/// Only a windowed Mac has traffic lights over the row to clear.
fn lights(app: &App) -> bool {
    MAC && !app.window.get().full_screen
}

/// What sits before the tab row with no sidebar under it: the padding, the
/// toggle and one gap.
pub fn lead(app: &App) -> f32 {
    (if lights(app) { TRAFFIC_LIGHTS } else { PAD }) + 28.0 + GAP
}

/// Where the tab row starts: the sheet's edge, or right after the toggle where
/// the sidebar ends short of it or the way back to a parent sits between them.
pub fn row_start(app: &App, sidebar: Option<f32>, crumb: bool) -> f32 {
    let lead = lead(app);
    if crumb { lead } else { sidebar.unwrap_or(0.0).max(lead) }
}

pub fn toggle_sidebar(app: &mut App, tx: &mut Tx) {
    let shut = app.sidebar_width().is_none();
    app.prefs.set("ade.sidebarCollapsed", !shut);
    // It is there or it is not: only a tall sheet glides.
    tx.motion_curve(Anim::INSTANT);
}

pub fn titlebar(app: &App, sidebar: Option<f32>, crumb: Option<El>) -> El {
    let look = app.look();
    let tool = |key: &str, name: &str, shortcut, icon, size| {
        chrome_button(key, name, icon, size)
            .build(look)
            .help(name)
            .help_keys(keycaps(app, shortcut))
            .help_side(Side::Right)
    };
    let left = lead(app) - 28.0 - GAP;
    // With no traffic lights it sits over the rail, whose icons centre 2px further in.
    let nudge = if !lights(app) && sidebar == Some(SIDEBAR_RAIL) {
        2.0
    } else {
        0.0
    };
    let toggle = tool(
        "sidebar-toggle",
        "Toggle Sidebar",
        Shortcut::SidebarToggle,
        &dray::PANEL_LEFT,
        18.0,
    )
    .label("Toggle sidebar")
    .on_press(toggle_sidebar);

    let start = row_start(app, sidebar, crumb.is_some());
    let mut before = row()
        .h_full()
        .w(start)
        .items_center()
        .instant_entrances()
        .child_exit_motion(Anim::INSTANT)
        .child(
            el().key("toggle")
                .pin(Some(left + nudge), Some(0.0), None, Some(0.0))
                .items_center()
                // Over the tab row, whose first 10px reach under it.
                .paint_order(1)
                .child(toggle),
        );
    // Over the sidebar's right end, and gone with it. The rail draws its own gear.
    if let Some(width) = sidebar.filter(|w| *w > SIDEBAR_RAIL && crumb.is_none()) {
        let gear = tool("settings", "Settings", Shortcut::Settings, &hero::COG6_TOOTH, 16.0)
            .on_press(|app: &mut App| app.nav.page = Page::Settings);
        before = before.child(
            row()
                .key("over-sidebar")
                .pin(None, Some(0.0), Some(start - width + GAP), Some(0.0))
                .items_center()
                .gap(4.0)
                .children(app.draw(Place::SpaceSwitcher))
                .child(gear),
        );
    }

    let buttons = window_buttons(app, true);
    let end = app.draw(Place::TitlebarEnd);
    row()
        .key("titlebar")
        .h(TITLEBAR)
        .w_full()
        .items_center()
        .clip_soft(0.0)
        .frame_motion(Anim::INSTANT)
        .child_exit_motion(Anim::INSTANT)
        .window_drag()
        .child(before.key("before").frame_motion(Anim::INSTANT).paint_order(1))
        .children(crumb.map(|c| row().key("crumb").h_full().items_center().pr(GAP).child(c)))
        .child(
            row()
                .key("tabs")
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .frame_motion(Anim::INSTANT)
                .children(app.draw(Place::Titlebar)),
        )
        .children(end.map(|e| row().key("end").pl(GAP).items_center().child(e)))
        .child(el().key("gap").w(if buttons.is_some() { GAP } else { PAD }))
        .children(buttons)
}

fn chrome_button(key: &str, name: &str, icon: &'static Icon, size: f32) -> Button {
    Button::new(key)
        .name(name)
        .icon(icon)
        .icon_size(size)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
}

/// Minimize, maximize and close, which Dray draws everywhere but on a Mac.
/// Windows' sit flat against the frame, flush to its edge; Linux keeps small
/// round ones.
pub fn window_buttons(app: &App, padded: bool) -> Option<El> {
    if MAC {
        return None;
    }
    let look = app.look();
    let dress = |button: Button| {
        let button = button.build(look);
        if WINDOWS {
            button
                .size(44.0, TITLEBAR)
                .radius(0.0)
                .hover_fill(fade(look.c.foreground, 0.1))
        } else {
            button
        }
    };
    let button = |key: &str, name: &str, icon, size| dress(chrome_button(key, name, icon, size));
    let (name, glyph) = if app.window.get().maximized {
        ("Restore", &RESTORE)
    } else {
        ("Maximize", &lucide::SQUARE)
    };
    let close = chrome_button("window/close", "Close", &lucide::X, 16.0);
    let close = dress(if WINDOWS { close.hover_ink(Color::WHITE) } else { close })
        .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::CloseWindow, tx));
    let buttons = row()
        .key("window-buttons")
        .h(TITLEBAR)
        .items_center()
        .cursor(Cursor::Default)
        .child(
            button("window/minimize", "Minimize", &lucide::MINUS, 16.0)
                .on_press(|_: &mut App, tx: &mut Tx| tx.minimize()),
        )
        .child(button("window/maximize", name, glyph, 14.0).on_press(|_: &mut App, tx: &mut Tx| tx.toggle_maximized()));
    Some(if WINDOWS {
        buttons.child(close.hover_fill(Color::srgb(0xe81123)))
    } else {
        buttons.gap(2.0).pr(if padded { PAD } else { 0.0 }).child(close)
    })
}
