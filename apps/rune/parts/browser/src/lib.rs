//! The in-app browser: a session's pages with their toolbar, start page, device
//! sizes and profiles, and Settings' Browser tab. The page itself is
//! `Place::WebPage`, whose engine answers the `browser_*` commands sent here.

mod address;
mod calls;
mod chrome;
mod device;
mod marks;
#[cfg(test)]
mod pane_tests;
pub mod settings;
mod start;
mod stopped;
pub mod web;

use rune::{Color, El, KeyEvent, Tx, col, el, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::icons::lucide;
use ui_base::kit::{Item, Menu};
use ui_base::{
    Action, App, NewTaskBrowser, Page, ParkedPage, Part, Place, RowTab, Shortcut, TabAsk, View, pressed, type_,
};

use crate::calls::web;
use crate::web::{Pane, Web, tabs_from};

pub struct Browser;

impl Part for Browser {
    fn id(&self) -> &'static str {
        "browser"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::View(View::Browser, session) => Some(pane(app, &main(&calls::browser_of(app, session)))),
            Place::WebPane(session, tab) => Some(pane(
                app,
                &Pane {
                    session: session.into(),
                    tab: Some(tab),
                },
            )),
            Place::Page(Page::NewTask) => {
                let own = app.part::<NewTaskBrowser>().filter(|b| b.lit)?;
                Some(pane(app, &main(own.id())))
            }
            Place::TabMark(session, key) => tab_mark(app, session, key),
            Place::TabEdge(_, key) => {
                let Key::Page(id) = key_of(key)? else { return None };
                app.part::<Web>()?.driven(id)?;
                Some(marks::beam(app.look()))
            }
            Place::SettingsTab("browser") => Some(settings::tab(app)),
            Place::Overlay => Some(watchers(app)),
            _ => None,
        }
    }

    fn tabs(&self, session: &str, app: &App) -> Vec<RowTab> {
        let browser = calls::browser_of(app, session);
        app.part::<Web>().map_or_else(Vec::new, |w| row_tabs(w, &browser))
    }

    fn connected(&self, app: &mut App) {
        // An answer an event overtook is older than what it would replace.
        let seen = web(app).heard;
        app.call("browser_profiles", json!({}), move |app, reply, _| {
            let read = reply.ok().and_then(|p| Deserialize::deserialize(&p).ok());
            if read.is_some() && web(app).heard.0 == seen.0 {
                web(app).profiles = read;
            }
        });
        app.call("chromium_status", json!({}), move |app, reply, _| {
            let read = reply.ok().and_then(|s| Deserialize::deserialize(&s).ok());
            if read.is_some() && web(app).heard.1 == seen.1 {
                web(app).chromium = read;
            }
        });
        if let Some(browser) = calls::row_browser(app) {
            calls::fetch_tabs(app, &browser);
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let session = payload["sessionId"].as_str().unwrap_or_default();
        let tab = payload["tab"].as_i64();
        let now = calls::now(app);
        match name {
            "browser_tabs" => {
                let tabs = tabs_from(&payload["tabs"]);
                marks::want_icons(app, tabs.iter().map(|t| t.favicon.as_str()));
                web(app).land(session, tabs, now);
                calls::show_wanted(app, tx);
                calls::leave_if_empty(app, session, tx);
            }
            "browser_driven" => {
                let run = payload["run"].as_u64().unwrap_or_default();
                web(app).drive(run, tab, payload["verb"].as_str(), now);
                calls::arm(app);
            }
            "browser_recording" => {
                web(app).record(session, tab, now);
                calls::tick(app);
            }
            "browser_profiles" => {
                web(app).heard.0 += 1;
                web(app).profiles = Deserialize::deserialize(payload).ok();
            }
            "chromium_status" => {
                web(app).heard.1 += 1;
                web(app).chromium = Deserialize::deserialize(payload).ok();
                // A read that failed as the engine started is asked again.
                if let Some(browser) = calls::row_browser(app) {
                    calls::fetch_tabs(app, &browser);
                }
            }
            "session_deleted" => web(app).forget(session),
            _ => {}
        }
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |app: &App, s, tx: &Tx| pressed(app, s, key, tx);
        if is(app, Shortcut::BrowserNewTab, tx) {
            if app.nav.page == Page::NewTask {
                app.part_mut::<NewTaskBrowser>();
            }
            let Some(browser) = calls::row_browser(app) else {
                return false;
            };
            calls::new_tab(app, &browser, tx);
            return true;
        }
        let Some(Pane { session, .. }) = calls::on_screen(app) else {
            return false;
        };
        let w = web(app);
        let blank = w.blanks(&session).active.is_some();
        if is(app, Shortcut::TabClose, tx) {
            let any = blank || !web(app).pages(&session).is_empty();
            if any {
                calls::close_shown(app, &session, tx);
            }
            return any;
        }
        if app.nav.page != Page::Task {
            return false;
        }
        if is(app, Shortcut::PanelRefresh, tx) {
            if !blank && web(app).active(&session).is_some() {
                calls::navigate(app, &main(&session), "reload");
            }
        } else if is(app, Shortcut::SubtabPrev, tx) {
            calls::step(app, &session, false);
        } else if is(app, Shortcut::SubtabNext, tx) {
            calls::step(app, &session, true);
        } else {
            return false;
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            Action::OpenUrl(url) => calls::open_link(app, url, tx),
            Action::Tab(session, key, ask) => {
                let Some(key) = key_of(key) else { return false };
                let browser = calls::browser_of(app, session);
                asked(app, &browser, key, ask, tx);
            }
            // The row turns the tab in its own slot. Without one, the blank
            // goes and the view shows.
            Action::TurnTab(session, view, _) => {
                let browser = calls::browser_of(app, session);
                if let Some(id) = web(app).blanks(&browser).active {
                    calls::close_blank(app, &browser, id, false, tx);
                }
                app.act(Action::Show(*view), tx);
            }
            _ => return false,
        }
        true
    }
}

fn main(session: &str) -> Pane {
    Pane {
        session: session.into(),
        tab: None,
    }
}

/// Which of the row's tabs a key names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Page(i64),
    Blank(u32),
    /// The row's + menu.
    New,
}

fn key_of(key: &str) -> Option<Key> {
    match key.split_once(':')? {
        ("page", id) => id.parse().ok().map(Key::Page),
        ("blank", "new") => Some(Key::New),
        ("blank", id) => id.parse().ok().map(Key::Blank),
        _ => None,
    }
}

/// The browser's tabs for the titlebar's row: its pages, then the blanks.
fn row_tabs(w: &Web, browser: &str) -> Vec<RowTab> {
    let blanks = w.blanks(browser);
    let recorded = w.recorded(browser).map(|(tab, _)| tab);
    let pages = w.pages(browser).iter().map(|t| RowTab {
        key: format!("page:{}", t.id),
        label: w.label(t, browser),
        active: t.active && blanks.active.is_none(),
        fill: w
            .colour(t, browser)
            .map(|[r, g, b]| Color::srgb(u32::from_be_bytes([0, r, g, b]))),
        closable: recorded != Some(t.id),
    });
    let empty = blanks.ids.iter().map(|id| RowTab {
        key: format!("blank:{id}"),
        label: match w.parked(browser, *id) {
            Some(page) if page.title.is_empty() => address::host_of(&page.url),
            Some(page) => page.title.clone(),
            None => "New tab".into(),
        },
        active: blanks.active == Some(*id),
        fill: None,
        closable: true,
    });
    pages.chain(empty).collect()
}

/// What the row asks of one of the browser's tabs.
fn asked(app: &mut App, browser: &str, key: Key, ask: &TabAsk, tx: &mut Tx) {
    match (ask, key) {
        (TabAsk::Pick, Key::New) => calls::new_tab(app, browser, tx),
        (TabAsk::Pick, Key::Page(id)) => {
            calls::show(app, tx);
            calls::activate(app, browser, id);
        }
        (TabAsk::Pick, Key::Blank(id)) => {
            calls::show(app, tx);
            calls::pick_blank(app, browser, id, tx);
        }
        (TabAsk::Close | TabAsk::Drop, Key::Page(id)) => calls::close_page(app, browser, id, tx),
        (TabAsk::Close, Key::Blank(id)) => calls::close_blank(app, browser, id, true, tx),
        (TabAsk::Drop, Key::Blank(id)) => calls::close_blank(app, browser, id, false, tx),
        (TabAsk::Move(to), Key::Page(id)) => calls::move_tab(app, browser, id, *to),
        (TabAsk::Menu(at), Key::Page(id)) => {
            let w = web(app);
            let open = w.page(browser, id).is_some_and(|t| !t.url.is_empty());
            if open && w.recorded(browser).is_none_or(|(tab, _)| tab != id) {
                app.open_menu(format!("{TAB_MENU}{id}/{browser}"), at.clone());
            }
        }
        (TabAsk::Park(page), _) => park(app, browser, page.clone()),
        _ => {}
    }
}

fn park(app: &mut App, browser: &str, page: ParkedPage) {
    marks::want_icons(app, [page.favicon.as_str()]);
    web(app).add_blank(browser, Some(page));
}

/// A tab's right-click menu, by its page and session.
const TAB_MENU: &str = "browser/tab/";

fn tab_menu(app: &App) {
    let Some(open) = &app.menu else { return };
    let Some((id, browser)) = open.id.strip_prefix(TAB_MENU).and_then(|k| k.split_once('/')) else {
        return;
    };
    let Ok(id) = id.parse::<i64>() else { return };
    let browser = browser.to_string();
    let duplicate = Item::new("Duplicate tab")
        .icon(&lucide::COPY_PLUS)
        .on_select(move |app: &mut App, tx| calls::duplicate(app, &browser, id, tx));
    let menu = Menu::new(open.id.clone(), open.at.clone(), vec![duplicate.into()])
        .ui_text()
        .width(160.0);
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

fn tab_mark(app: &App, session: &str, key: &str) -> Option<El> {
    let look = app.look();
    let browser = calls::browser_of(app, session);
    let none = Web::default();
    let w = app.part::<Web>().unwrap_or(&none);
    let ink = look.c.foreground;
    Some(match key_of(key)? {
        Key::Page(id) => match (w.driven(id), w.page(&browser, id)) {
            (Some(doing), _) => marks::orb(look, key, doing),
            (None, Some(t)) => marks::favicon(app, &t.favicon, t.error.is_some(), ink),
            (None, None) => return None,
        },
        Key::Blank(id) => match w.parked(&browser, id) {
            Some(page) => marks::favicon(app, &page.favicon, false, ink),
            None => marks::globe(look),
        },
        Key::New => marks::globe(look),
    })
}

/// Elements nobody sees: what has to happen when the session, or where one is
/// filed, changes under the browser.
fn watchers(app: &App) -> El {
    tab_menu(app);
    let fetch = calls::row_browser(app).map(|browser| {
        start::unseen(format!("fetch/{browser}")).on_mount(move |app: &mut App, _| calls::fetch_tabs(app, &browser))
    });
    let new = app
        .part::<NewTaskBrowser>()
        .map(|b| format!("{}/{:?}", b.id(), b.project));
    let filed = format!("spaces/{}/{}", app.store.list_version, new.unwrap_or_default());
    el().key("browser/watch")
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .a11y_hidden()
        .children(fetch)
        .child(el().key(filed).on_mount(|app: &mut App, _| calls::file_spaces(app)))
}

/// One browser: a session's, or a split pane's single tab.
fn pane(app: &App, pane: &Pane) -> El {
    let look = app.look();
    let none = Web::default();
    let w = app.part::<Web>().unwrap_or(&none);
    let tab = w.current(pane);
    let gone = calls::stopped(app, pane);
    let shown = tab.filter(|_| gone.is_none());
    let main = pane.tab.is_none();
    let mut stage = col().key("stage").grow(1.0).min_h(0.0).w_full();
    stage = match (tab, &gone) {
        (None, _) if !main => stage.child(
            row().w_full().h_full().center().child(
                text("This page was closed.")
                    .font(type_::UI)
                    .color(look.c.muted_foreground),
            ),
        ),
        (None, _) => stage.child(start::start(app, pane)),
        (Some(tab), Some(gone)) => stage.child(stopped::stopped(app, w, pane, tab, gone)),
        (Some(tab), None) => {
            let page = app
                .draw(Place::WebPage(&pane.session, tab.id))
                .unwrap_or_else(|| el().grow(1.0));
            match w.viewport(&pane.session).filter(|_| main) {
                Some(size) => stage.child(device::framed(look, size, page)),
                None => stage.child(page),
            }
        }
    };
    let recorded = w
        .recorded(&pane.session)
        .filter(|(id, _)| tab.is_some_and(|t| t.id == *id));
    let notice = recorded.map(|(_, since)| {
        let secs = (calls::now(app) - since).max(0) / 1000;
        marks::recording(look, secs)
    });
    let bar = shown.filter(|_| main).and_then(|_| device::bar(app, &pane.session));
    let of = pane.session.clone();
    col()
        .key(format!("browser/{}", pane.tab.map_or("main".into(), |t| t.to_string())))
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(chrome::chrome(app, pane, tab))
        .children(bar)
        .child(device::measured(stage.children(notice), pane))
        .children(main.then(|| calls::typing(w, &pane.session)))
        .child(start::unseen(format!("fetch/{of}")).on_mount(move |app: &mut App, _| calls::fetch_tabs(app, &of)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tab_key() {
        assert_eq!(key_of("page:7"), Some(Key::Page(7)));
        assert_eq!(key_of("blank:2"), Some(Key::Blank(2)));
        assert_eq!(key_of("blank:new"), Some(Key::New));
        assert_eq!(key_of("chat"), None);
        assert_eq!(key_of("file:src/page.rs"), None);
    }

    #[test]
    fn lists_pages_then_blanks() {
        let mut w = Web::default();
        let tabs = json!([
            { "id": 1, "url": "https://a.dev/", "title": "A", "active": true, "background": "rgb(1, 2, 3)" },
            { "id": 2, "url": "https://b.dev/x", "title": "" },
        ]);
        w.know("s", tabs_from(&tabs), 0);
        w.record("s", Some(2), 0);
        w.add_blank("s", None);
        w.add_blank(
            "s",
            Some(ParkedPage {
                url: "https://c.dev/".into(),
                ..Default::default()
            }),
        );
        let row = row_tabs(&w, "s");
        let said: Vec<_> = row
            .iter()
            .map(|t| (t.key.as_str(), t.label.as_str(), t.active, t.closable))
            .collect();
        let want = [
            ("page:1", "A", true, true),
            ("page:2", "b.dev", false, false),
            ("blank:1", "New tab", false, true),
            ("blank:2", "c.dev", false, true),
        ];
        assert_eq!(said, want);
        assert_eq!(row[0].fill, Some(Color::srgb(0x010203)));
        // A blank up front leaves no page lit.
        w.pick_blank("s", 1);
        let lit: Vec<_> = row_tabs(&w, "s")
            .into_iter()
            .filter(|t| t.active)
            .map(|t| t.key)
            .collect();
        assert_eq!(lit, ["blank:1"]);
    }
}
