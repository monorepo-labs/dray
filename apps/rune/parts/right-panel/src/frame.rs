//! The panel's own frame (`RightPanel.tsx`): one strip, one body per tab.

use rune::{AlignContent, Curve, Easing, El, Side, TextStyle, Tx, WheelEvent, col, el, row, text};
use ui_base::icons::dray;
use ui_base::kit::{self, Button, Size, Variant, grow};
use ui_base::{Action, App, Page, PanelTab, Place, Shortcut, fade, folded, keycaps, type_};

use crate::{State, more, plan, step, tabs, toggle};

const PAIR: [Shortcut; 2] = [Shortcut::PanelTabPrev, Shortcut::PanelTabNext];
/// The dots' band under a bot's panel.
pub const FOOT: f32 = 30.0;

fn label(tab: PanelTab) -> &'static str {
    match tab {
        PanelTab::Changes => "Changes",
        PanelTab::Tasks => "Tasks",
        PanelTab::More => "More",
        PanelTab::Issue => "Issue",
        PanelTab::Docs => "Docs",
        PanelTab::Pull => "PR",
        PanelTab::Plan => "Plan",
    }
}

/// A session's panel: its tabs, and every one visited kept behind the one shown.
pub fn panel(app: &App, session: &str) -> El {
    let empty = State::default();
    let state = app.part::<State>().unwrap_or(&empty);
    let tabs = tabs::tabs(app, state, session);
    let active = tabs::active(app, state, session, &tabs);
    let bot = tabs::bot(app, session).is_some();
    let refresh = (!bot).then(|| refresh(app, active, session)).flatten();
    let body = |tab: PanelTab| {
        let body = match tab {
            PanelTab::Plan => Some(plan::body(app, session, state.plans.get(session))),
            PanelTab::More => Some(more::body(app, session, state)),
            _ => app.draw(Place::Panel(tab, session)),
        };
        col()
            .key(label(tab))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .hidden(tab != active)
            .children(body)
    };
    let strip = (!bot).then(|| strip(tab_row(app, session, &tabs, active), refresh));
    let seen = |tab: &&PanelTab| **tab == active || state.visited.contains(tab);
    let e = shell(app)
        .children(strip)
        .children(tabs.iter().filter(seen).map(|tab| body(*tab)));
    if !bot || tabs.len() < 2 {
        return e;
    }
    let at = tabs.iter().position(|t| *t == active).unwrap_or(0);
    let e = e.child(switcher(app, tabs.len(), at));
    if cfg!(target_os = "macos") {
        e.on_wheel(swipe)
    } else {
        e
    }
}

/// The issues and pull requests pages' panel, which holds one thing and says so.
pub fn page(app: &App, page: Page) -> Option<El> {
    let body = app.draw(Place::Detail(page))?;
    let tab = if page == Page::Pulls {
        PanelTab::Pull
    } else {
        PanelTab::Issue
    };
    let heading = text("Details")
        .font(type_::medium(type_::UI))
        .color(app.look().c.foreground);
    let heading = row().px(8.0).py(4.0).child(heading);
    let body = col().w_full().grow(1.0).min_h(0.0).child(body);
    Some(shell(app).child(strip(heading, refresh(app, tab, ""))).child(body))
}

fn shell(app: &App) -> El {
    col()
        .key("right-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(app.look().var("--sidebar"))
}

fn strip(lead: El, refresh: Option<El>) -> El {
    row()
        .key("strip")
        .w_full()
        .h(34.0)
        .items_center()
        .gap(2.0)
        .px(8.0)
        .pt(6.0)
        .clip_rounded(0.0)
        .window_drag()
        .child(lead)
        .child(grow())
        .children(refresh)
}

fn refresh(app: &App, tab: PanelTab, session: &str) -> Option<El> {
    let reading = app.panel_tab(tab, session)?.refreshing?;
    let caps = keycaps(app, Shortcut::PanelRefresh);
    let button = kit::refresh_button(app.look(), "refresh", reading, caps);
    Some(button.on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::RefreshPanel(tab), tx)))
}

/// The tabs, then their chord. Two lines clipped to one: the caps wrap out of
/// sight whole when they stop fitting, and only then do the tabs scroll.
fn tab_row(app: &App, session: &str, tabs: &[PanelTab], active: PanelTab) -> El {
    let look = app.look();
    let tab = |tab: &PanelTab| {
        let tab = *tab;
        let count = app.panel_tab(tab, session).and_then(|f| f.count);
        let count = count.map(|n| {
            let font = TextStyle {
                features: "'tnum' 1",
                ..type_::UI
            };
            text(n.to_string()).font(font).color(look.c.muted_foreground)
        });
        kit::tab_button(look, label(tab), label(tab), tab == active)
            .children(count)
            .on_press(move |app: &mut App| crate::pick(app, tab))
    };
    let caps = (tabs.len() > 1).then(|| {
        let caps = kit::kbd_group(look, &folded(app, &PAIR)).h_full().pl(6.0);
        if look.dark { caps.dim(0.5) } else { caps }
    });
    let tabs = row()
        .key("tabs")
        .role("tablist")
        .h_full()
        .max_w_full()
        .items_center()
        .gap(2.0)
        .scroll_x()
        .children(tabs.iter().map(tab));
    row()
        .key("tab-row")
        .h_full()
        .shrink()
        .flex_wrap()
        .align_content(AlignContent::Start)
        .items_center()
        .gap(2.0)
        .clip_rounded(0.0)
        .child(tabs)
        .children(caps)
}

/// The foot of a bot's panel: dots over the view, one press stepping on.
fn switcher(app: &App, count: usize, at: usize) -> El {
    let sidebar = app.look().var("--sidebar");
    let hint = if cfg!(target_os = "macos") {
        "or swipe the panel"
    } else {
        "Next panel view"
    };
    row()
        .key("switcher")
        .role("button")
        .label("Next panel view")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(FOOT)
        .center()
        .gradient(fade(sidebar, 0.0), sidebar)
        .cursor(rune::Cursor::Pointer)
        .no_focus_ring()
        .child(dots(app, count, at))
        .help(hint)
        .help_keys(folded(app, &PAIR).concat())
        .help_side(Side::Top)
        .help_delay(0.4)
        .on_press(|app: &mut App| step(app, 1))
}

/// `DotTrack.tsx`: the one shown always in the middle, the row sliding under it.
fn dots(app: &App, count: usize, at: usize) -> El {
    const DOT: f32 = 4.0;
    const PITCH: f32 = 8.0;
    const WIDTH: f32 = PITCH * 5.0 - 4.0;
    let c = &app.look().c;
    let dot = |i: usize| {
        // Two inks trading places: a fill has no curve of its own to change on.
        let ink = |key: &str, ink, on| {
            el().key(key)
                .absolute(0.0, 0.0)
                .size(DOT, DOT)
                .radius(DOT / 2.0)
                .fill(ink)
                .opacity(if on { 1.0 } else { 0.0 })
                .opacity_motion(Curve::tween(0.15, Easing::cubic(0.4, 0.0, 0.2, 1.0)))
        };
        el().key(i.to_string())
            .size(DOT, DOT)
            .child(ink("rest", fade(c.muted_foreground, 0.3), i != at))
            .child(ink("lit", fade(c.foreground, 0.8), i == at))
    };
    let dots = row()
        .key("dots")
        .absolute(0.0, 1.0)
        .gap(PITCH - DOT)
        .offset((WIDTH - DOT) / 2.0 - at as f32 * PITCH, 0.0)
        .offset_motion(Curve::tween(0.2, Easing::cubic(0.0, 0.0, 0.2, 1.0)))
        .children((0..count).map(dot));
    el().size(WIDTH, 6.0)
        .clip_rounded(0.0)
        .mask_fade_x(0.3, 0.3)
        .child(dots)
}

/// Finger travel before a swipe takes its one step.
const SWIPE: f32 = 30.0;

/// A sideways swipe steps once, as soon as it has travelled far enough. Never
/// takes the wheel, so what scrolls under it still does.
fn swipe(app: &mut App, e: WheelEvent, _: &mut Tx) -> bool {
    use rune::GesturePhase::{Began, Ended, Moved};
    let state = app.part_mut::<State>();
    if e.momentum || !e.precise {
        return false;
    }
    match e.phase {
        Began => state.swipe = Some(0.0),
        Ended => state.swipe = None,
        Moved => {
            // Fingers moving left go forward, as a page does.
            let travel = state.swipe.map(|t| t - e.dx);
            state.swipe = travel.filter(|t| t.abs() < SWIPE);
            if let Some(travel) = travel.filter(|t| t.abs() >= SWIPE) {
                step(app, if travel > 0.0 { 1 } else { -1 });
            }
        }
    }
    false
}

/// The titlebar's button for it. The issues and pulls pages have a panel only
/// while a row is open, and the other pages none.
pub fn toggle_button(app: &App) -> Option<El> {
    let on_page = matches!(app.nav.page, Page::Issues | Page::Pulls);
    let shows = match app.nav.page {
        Page::Task => app.nav.session.is_some(),
        _ => on_page && app.nav.panel.is_some(),
    };
    if !shows {
        return None;
    }
    let button = Button::new("panel-toggle")
        .name("Toggle panel")
        .icon(&dray::PANEL_RIGHT)
        .icon_size(18.0)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .muted()
        .build(app.look())
        .help("Toggle Panel")
        .help_keys(keycaps(app, Shortcut::PanelToggle))
        .help_side(Side::Left);
    Some(button.on_press(move |app: &mut App, tx: &mut Tx| {
        if on_page {
            app.act(Action::Panel(None), tx);
        } else {
            toggle(app);
        }
    }))
}
