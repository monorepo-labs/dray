//! The row over everything: the sidebar's toggle, the switcher and gear over its
//! right end, the tab row, the panel's toggle, and the window's own buttons
//! (`App.tsx`'s header, `WindowControls.tsx`).

use rune::{Anim, El, Icon, Side, Tx, el, row};
use ui_base::icons::{dray, hero};
use ui_base::kit::{Button, Size, Tip, Variant};
use ui_base::shell::{SIDEBAR_RAIL, TITLEBAR, TRAFFIC_LIGHTS};
use ui_base::{Action, App, Page, Place, Shortcut, hint, window_controls};

/// `px-3`, and the row's gap.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;

/// Only a windowed Mac has traffic lights over the row to clear.
fn lights(app: &App) -> bool {
    cfg!(target_os = "macos") && !app.window.get().full_screen
}

/// What sits before the tab row with no sidebar under it: the padding, the
/// toggle and one gap.
pub fn lead(app: &App) -> f32 {
    (if lights(app) { TRAFFIC_LIGHTS } else { PAD }) + 28.0 + GAP
}

/// Where the tab row starts: the sheet's edge, or right after the toggle where
/// the sidebar ends short of it.
pub fn row_start(app: &App, sidebar: Option<f32>) -> f32 {
    sidebar.unwrap_or(0.0).max(lead(app))
}

/// Whether the row opens on the way back to a hidden task's parent, which it
/// draws over the sidebar's end. A task lit in a bot's row has none.
fn has_crumb(app: &App) -> bool {
    let id = app.nav.session.as_deref().filter(|_| app.nav.main() == Page::Task);
    let task = id.and_then(|id| app.store.session(id)).filter(|i| i.hidden);
    let parent = task.and_then(|i| i.adopted_by.as_ref().or(i.parent_session_id.as_ref()));
    app.nav.row.is_none() && parent.is_some_and(|id| app.store.session(id).is_some())
}

pub fn toggle_sidebar(app: &mut App, tx: &mut Tx) {
    let shut = app.sidebar_width().is_none();
    app.prefs.set("ade.sidebarCollapsed", !shut);
    // It is there or it is not: only a tall sheet glides.
    tx.motion_curve(Anim::INSTANT);
}

pub fn titlebar(app: &App, sidebar: Option<f32>) -> El {
    let look = app.look();
    let tool = |key: &str, name: &str, shortcut, icon, size| {
        let button = chrome_button(key, name, icon, size).build(look);
        let tip = Tip::new(name).keys(hint(app, &[shortcut])).side(Side::Right);
        app.tip(key, button, tip)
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

    let start = row_start(app, sidebar);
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
    if let Some(width) = sidebar.filter(|w| *w > SIDEBAR_RAIL && !has_crumb(app)) {
        let gear = tool("settings", "Settings", Shortcut::Settings, &hero::COG6_TOOTH, 16.0)
            .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::OpenSettings("servers"), tx));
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

    // Windows' stand flush against the frame's edge.
    let edge = if cfg!(target_os = "windows") { 0.0 } else { PAD };
    let buttons = window_controls(app).map(|b| row().key("window-controls").h_full().pr(edge).child(b));
    let end = app.draw(Place::PanelToggle);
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
