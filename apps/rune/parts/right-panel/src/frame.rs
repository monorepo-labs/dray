//! The panel's own frame (`RightPanel.tsx`): one strip, one body per tab.

use rune::{AlignContent, El, Side, TextStyle, Tx, WheelEvent, col, row, text};
use ui_base::faces::dot_track;
use ui_base::kit::{self, Tip, grow};
use ui_base::{Action, App, Page, PanelTab, Place, Shortcut, fade, hint, type_};
use ui_open_with::{DIR_OPENER, open_in_button};

use crate::{State, more, plan, step, tabs};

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
    let strip = (!bot).then(|| {
        let cwd = app.store.session(session).map(|i| i.cwd.as_str());
        let open = cwd.and_then(|cwd| open_in_button(app, "panel", cwd, &DIR_OPENER, None));
        strip(tab_row(app, session, &tabs, active), refresh.into_iter().chain(open))
    });
    let seen = |tab: &&PanelTab| **tab == active || state.visited.contains(tab);
    let e = shell(app)
        .children(strip)
        .children(tabs.iter().filter(seen).map(|tab| body(*tab)));
    if !bot || tabs.len() < 2 {
        return e;
    }
    let at = tabs.iter().position(|t| *t == active).unwrap_or(0);
    let e = e.child(switcher(app, tabs.len(), at));
    if kit::HAS_SWIPE { e.on_wheel(swipe) } else { e }
}

/// A sideways swipe over a bot's panel steps it.
pub fn swipe(app: &mut App, e: WheelEvent, _: &mut Tx) -> bool {
    let (ours, by) = app.part_mut::<State>().swipe.step(e);
    if let Some(by) = by {
        step(app, by);
    }
    ours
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

fn strip(lead: El, actions: impl IntoIterator<Item = El>) -> El {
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
        .child(row().gap(4.0).items_center().children(actions))
}

fn refresh(app: &App, tab: PanelTab, session: &str) -> Option<El> {
    let reading = app.panel_tab(tab, session)?.refreshing?;
    let button = kit::refresh_button(app.look(), "panel/refresh", reading)
        .on_press(move |app: &mut App, tx: &mut Tx| app.act(Action::RefreshPanel(tab), tx));
    let tip = Tip::new("Refresh").keys(hint(app, &[Shortcut::PanelRefresh]));
    Some(app.tip("panel/refresh", button, tip.side(Side::Left)))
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
    let caps = kit::shortcut_keys(look, &hint(app, &PAIR)).filter(|_| tabs.len() > 1);
    let caps = caps.map(|caps| {
        let caps = caps.h_full().pl(6.0);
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
    let words = if kit::HAS_SWIPE {
        "or swipe the panel"
    } else {
        "Next panel view"
    };
    let track = row()
        .key("panel/switcher")
        .role("button")
        .label("Next panel view")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(FOOT)
        .center()
        .gradient(fade(sidebar, 0.0), sidebar)
        .cursor(rune::Cursor::Pointer)
        .no_focus_ring()
        .child(dot_track(app.look(), count, at))
        .on_press(|app: &mut App| step(app, 1));
    let tip = Tip::empty().keys(hint(app, &PAIR)).words(words);
    app.tip("panel/switcher", track, tip.side(Side::Top).delay(0.4))
}
