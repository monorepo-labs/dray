//! The window's frame: the titlebar, the sidebar's column, the sheet the main
//! column is drawn on, and the panel beside it (`AppShell.tsx`).
//!
//! It knows no part by name. Each piece is a [`Place`] it asks the app for.
//! Still to do: tall pages, dragging panes wider, the rail, split panes, the
//! branch button, Mac glass (PARTS.md, "shell").

use rune::{Cursor, El, KeyEvent, Tx, col, el, row};
use ui_base::icons::{dray, hero, lucide};
use ui_base::kit::{Button, Size, Variant, grow, shadows};
use ui_base::{
    Action, App, Page, Part, Place, Shortcut, keycaps, label, pressed, radius,
    shell::{EDGE, GAP, TITLEBAR},
};

pub struct Shell;

/// The right panel's width until dragging one is ported.
const PANEL: f32 = 400.0;
/// What sits left of the tabs when the sidebar does not reach that far.
const LEAD: f32 = if cfg!(target_os = "macos") { 114.0 } else { 48.0 };

impl Part for Shell {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        matches!(place, Place::Frame).then(|| frame(app))
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        if is(Shortcut::SidebarToggle) {
            toggle_sidebar(app);
        } else if is(Shortcut::Settings) {
            app.act(Action::Go(Page::Settings), tx);
        } else {
            return false;
        }
        true
    }
}

fn toggle_sidebar(app: &mut App) {
    let shut = app.sidebar_width().is_none();
    app.prefs.set("ade.sidebarCollapsed", !shut);
}

fn frame(app: &App) -> El {
    let sidebar = app.sidebar_width();
    let session = app.nav.session.as_deref().filter(|_| app.nav.page == Page::Task);
    let panel = session
        .filter(|_| app.nav.panel.is_some())
        .and_then(|id| app.draw(Place::RightPanel(id)));
    let mut body = row().grow(1.0).min_h(0.0).pr(EDGE).pb(EDGE);
    body = match sidebar {
        Some(width) => body.child(col().w(width).h_full().children(app.draw(Place::Sidebar))),
        None => body.child(el().w(EDGE)),
    };
    body = body.child(sheet(app, main_column(app)).grow(1.0).min_w(0.0));
    if let Some(panel) = panel {
        body = body.child(el().w(GAP)).child(sheet(app, panel).w(PANEL));
    }
    col().w_full().h_full().child(titlebar(app, sidebar)).child(body)
}

/// The rounded card everything but the chrome is drawn on.
fn sheet(app: &App, content: El) -> El {
    let look = app.look();
    shadows(col(), look.shadow("--shadow-sheet"))
        .h_full()
        .radius(radius::SHEET)
        .fill(look.sheet())
        .clip_rounded(radius::SHEET)
        .child(content)
}

fn main_column(app: &App) -> El {
    let Some(id) = app.nav.session.as_deref().filter(|_| app.nav.page == Page::Task) else {
        return app.draw(Place::Page(app.nav.page)).unwrap_or_else(el);
    };
    let column = col().w_full().h_full().min_h(0.0);
    let view = app.draw(Place::View(app.nav.view, id)).unwrap_or_else(el);
    if app.nav.view != ui_base::View::Chat {
        return column.child(view);
    }
    column
        .child(col().grow(1.0).min_h(0.0).w_full().child(view))
        .children(app.draw_all(Place::AboveComposer(Some(id))))
        .children(app.draw(Place::Composer(Some(id))))
}

fn titlebar(app: &App, sidebar: Option<f32>) -> El {
    let look = app.look();
    let mac = cfg!(target_os = "macos") && !app.window.get().full_screen;
    let tool = |key: &str, shortcut, icon, size| {
        chrome_button(key, label(shortcut), icon, size)
            .build(look)
            .help(label(shortcut))
            .help_keys(keycaps(app, shortcut))
    };
    let mut bar = row().key("titlebar").h(TITLEBAR).w_full().items_center().window_drag();
    let toggle = tool("sidebar-toggle", Shortcut::SidebarToggle, &dray::PANEL_LEFT, 18.0).on_press(toggle_sidebar);
    let mut lead = row()
        .h_full()
        .items_center()
        .pl(if mac { 78.0 } else { 12.0 })
        .gap(8.0)
        .child(toggle);
    match sidebar {
        Some(width) => {
            let gear = tool("settings", Shortcut::Settings, &hero::COG6_TOOTH, 16.0)
                .on_press(|app: &mut App, tx: &mut Tx| app.act(Action::Go(Page::Settings), tx));
            lead = lead.w(width.max(LEAD)).pr(8.0).child(grow()).child(gear);
        }
        None => lead = lead.w(LEAD),
    }
    bar = bar
        .child(lead)
        .child(row().h_full().grow(1.0).min_w(0.0).children(app.draw(Place::Titlebar)));
    if cfg!(target_os = "macos") {
        bar
    } else {
        bar.child(window_buttons(app))
    }
}

fn chrome_button(key: &str, name: &str, icon: &'static rune::Icon, size: f32) -> Button {
    Button::new(key)
        .name(name)
        .icon(icon)
        .icon_size(size)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
}

/// Minimize, maximize and close. Drawn by Dray everywhere but on a Mac.
fn window_buttons(app: &App) -> El {
    let look = app.look();
    let windows = cfg!(target_os = "windows");
    let shape = |e: El| if windows { e.size(44.0, TITLEBAR).radius(0.0) } else { e };
    let button = |key: &str, name: &str, icon, act: fn(&mut App, &mut Tx)| {
        shape(chrome_button(key, name, icon, 16.0).build(look))
            .cursor(Cursor::Default)
            .on_press(act)
    };
    let maximized = app.window.get().maximized;
    let (name, glyph) = if maximized {
        ("Restore", &lucide::COPY)
    } else {
        ("Maximize", &lucide::SQUARE)
    };
    let close = button("window/close", "Close", &lucide::X, |_, tx| tx.close_window());
    row()
        .h_full()
        .items_center()
        .gap(if windows { 0.0 } else { 2.0 })
        .px(if windows { 0.0 } else { 12.0 })
        .child(button("window/minimize", "Minimize", &lucide::MINUS, |_, tx| {
            tx.minimize()
        }))
        .child(button("window/maximize", name, glyph, |_, tx| tx.toggle_maximized()))
        .child(if windows {
            close.hover_fill(rune::Color::srgb(0xe81123))
        } else {
            close
        })
}
