//! The in-app browser: a session's pages with their toolbar, start page, device
//! sizes and profiles, and Settings' Browser tab. The page itself is
//! `Place::WebPage`, whose engine answers the `browser_*` commands sent here.

mod address;
mod calls;
mod chrome;
mod device;
mod engine;
pub mod extensions;
mod glyphs;
mod icons;
mod marks;
mod page_menu;
#[cfg(test)]
mod pane_tests;
pub mod prompts;
pub mod settings;
mod start;
mod stopped;
pub mod web;

use rune::{Color, El, KeyEvent, Mods, Tx, col, el, row, text};
use serde::Deserialize;
use serde_json::{Value, json};
use ui_base::store::Read;
use ui_base::{
    Action, App, Engine, HostCall, NEW_TASK_ROW, NewTaskBrowser, Page, Part, Place, Shortcut, Tab as RowTab, TabAct,
    View, Work, pressed, type_,
};

use crate::calls::web;
// By the name `profiles.rs` knows it.
use crate::engine::headless;
use crate::web::{Pane, Web, tabs_from};

pub struct Browser;

impl Part for Browser {
    fn id(&self) -> &'static str {
        "browser"
    }

    fn init(&self, app: &mut App) {
        app.part_mut::<NewTaskBrowser>();
        engine::start(app);
        app.call("machine_name", json!({}), |app, reply, _| {
            let name = reply.ok().and_then(|n| n.as_str().map(String::from));
            web(app).host = name.filter(|n| !n.is_empty());
        });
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
            Place::WebPage(session, tab) => engine::view(app, session, tab),
            Place::Page(Page::NewTask) => Some(pane(app, &main(calls::new_task_browser(app)?))),
            Place::SettingsTab("browser") => Some(settings::tab(app)),
            Place::Overlay => {
                page_menu::float(app);
                Some(watchers(app))
            }
            _ => None,
        }
    }

    fn tabs(&self, view: View, row: &str, app: &App) -> Option<Vec<RowTab>> {
        if view != View::Browser {
            return None;
        }
        let browser = browser_in(app, row)?;
        let w = app.part::<Web>()?;
        // Not read yet, unless a new tab came first.
        let known = w.tabs.contains_key(&browser) || !w.blanks(&browser).ids.is_empty();
        known.then(|| match row {
            NEW_TASK_ROW => coming_tabs(app, w, &browser),
            _ => row_tabs(app, w, &browser),
        })
    }

    fn tab(&self, row: &str, act: TabAct, app: &mut App, tx: &mut Tx) -> Option<Value> {
        let browser = browser_in(app, row)?;
        let (TabAct::Pick(key) | TabAct::Close(key) | TabAct::Duplicate(key) | TabAct::Reopen(key, _)) = act else {
            return new_page(app, row, &browser, tx);
        };
        let coming = row == NEW_TASK_ROW;
        match (act, key_of(key)?) {
            (TabAct::Pick(_), Key::Page(id)) => {
                if coming {
                    web(app).leave_blank(&browser);
                }
                calls::pick_page(app, &browser, id);
            }
            (TabAct::Pick(_), Key::Blank(id)) => calls::pick_blank(app, &browser, id, coming, tx),
            (TabAct::Close(_), Key::Page(id)) => return calls::close_page(app, &browser, id),
            // For good, or it would turn up as a tab of the task sent from here.
            (TabAct::Close(_), Key::Blank(id)) if coming => _ = web(app).close_blank(&browser, id),
            (TabAct::Close(_), Key::Blank(id)) => return Some(json!(web(app).close_blank(&browser, id))),
            (TabAct::Duplicate(_), Key::Page(id)) => calls::duplicate(app, &browser, id),
            (TabAct::Reopen(_, was), _) => {
                let page = Option::deserialize(was).ok().flatten();
                return Some(json!(blank_key(web(app).add_blank(&browser, page))));
            }
            _ => {}
        }
        Some(Value::Null)
    }

    fn browses(&self) -> bool {
        ui_pages::has_source()
    }

    /// A step may come before the engine's first look, and `browser-control`,
    /// which is asked next, wants the engine.
    fn host(&self, call: HostCall, app: &mut App, tx: &mut Tx) -> Option<HostCall> {
        engine::lend(app, tx);
        Some(call)
    }

    fn connected(&self, app: &mut App) {
        // An answer an event overtook is older than what it would replace.
        Engine::ask(app);
        let seen = web(app).heard;
        app.call("browser_profiles", json!({}), move |app, reply, _| {
            let read = reply.ok().and_then(|p| Deserialize::deserialize(&p).ok());
            if read.is_some() && web(app).heard == seen {
                web(app).profiles = read;
            }
        });
        extensions::read(app);
        if let Some(browser) = calls::row_browser(app) {
            calls::fetch_tabs(app, &browser);
        }
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, tx: &mut Tx) {
        let session = payload["sessionId"].as_str().unwrap_or_default();
        let tab = payload["tab"].as_i64();
        let now = calls::now(app);
        match name {
            "browser_tabs" | "session_created" | "session_changed" | "session_status" => {
                engine::look_for_settled(app, session);
            }
            "servers_changed" => engine::look_for_all_settled(app),
            _ => {}
        }
        match name {
            "browser_tabs" => {
                let tabs = tabs_from(&payload["tabs"]);
                web(app).land(session, tabs, now);
                calls::show_wanted(app, tx);
            }
            "browser_driven" => {
                let run = payload["run"].as_u64().unwrap_or_default();
                web(app).drive(run, tab, payload["verb"].as_str(), now);
                calls::arm(app);
                prompts::settle(app);
            }
            "browser_recording" => {
                web(app).record(session, tab, now);
                calls::tick(app);
            }
            "browser_profiles" => {
                web(app).heard += 1;
                web(app).profiles = Deserialize::deserialize(payload).ok();
            }
            "browser_extensions_moved" => extensions::read(app),
            "chromium_status" => {
                // Rune lands what no input caused, and the download's bar slides.
                tx.animated();
                Engine::told(app, payload);
                // A read that failed as the engine started is asked again.
                if let Some(browser) = calls::row_browser(app) {
                    calls::fetch_tabs(app, &browser);
                }
            }
            "session_deleted" => {
                web(app).forget(session);
                engine::close_session(app, session);
            }
            _ => {}
        }
    }

    fn landed(&self, read: &Read, app: &mut App, _: &mut Tx) {
        if *read == Read::Sessions {
            engine::sweep(app);
            engine::look_for_all_settled(app);
        }
    }

    fn answer(&self, cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
        engine::answer(cmd, args, app)
    }

    fn frame(&self, _: f64, app: &mut App, tx: &mut Tx) -> bool {
        engine::frame(app, tx);
        page_menu::tidy(app);
        false
    }

    fn quit(&self, app: &mut App) {
        engine::quit(app);
    }

    fn keeps_key(&self, key: &KeyEvent, tx: &Tx) -> bool {
        engine::has_keys(tx) && !ui_pages::goes_to_app(key)
    }

    fn modifiers(&self, held: Mods, app: &mut App) {
        engine::hold(app, held);
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |app: &App, s, tx: &Tx| pressed(app, s, key, tx);
        // The row opens the tab, once there is something to open it in.
        if is(app, Shortcut::BrowserNewTab, tx) {
            return !Engine::here(app);
        }
        let Some(Pane { session, .. }) = calls::on_screen(app) else {
            return false;
        };
        let blank = web(app).blanks(&session).active.is_some();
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
            Action::WindowShown(seen) => {
                engine::seen(app, *seen);
                return false;
            }
            // Both are `new-task`'s to take. One sent again keeps its first id,
            // which this page no longer holds.
            Action::Sending(id) => {
                let own = app.part_mut::<NewTaskBrowser>();
                if own.id() == id {
                    own.take();
                    app.set_view(NEW_TASK_ROW, View::Chat);
                }
                return false;
            }
            Action::GiveBack(back) => {
                if let Some(id) = &back.prompt.id {
                    calls::give_back(app, id);
                }
                return false;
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
}

fn key_of(key: &str) -> Option<Key> {
    match key.split_once(':')? {
        ("page", id) => id.parse().ok().map(Key::Page),
        ("blank", id) => id.parse().ok().map(Key::Blank),
        _ => None,
    }
}

fn blank_key(id: u32) -> String {
    format!("blank:{id}")
}

/// The browser whose tabs a titlebar row lists.
fn browser_in(app: &App, row: &str) -> Option<String> {
    if row != NEW_TASK_ROW {
        return Some(row.into());
    }
    app.part::<NewTaskBrowser>().map(|b| b.id().into())
}

/// The row has put the browser up by now, so with no engine it is taken down again.
fn new_page(app: &mut App, row: &str, browser: &str, tx: &mut Tx) -> Option<Value> {
    if Engine::here(app) {
        // The new task page's own is shown again, never another beside it.
        let open = web(app).blanks(browser).active.filter(|_| row == NEW_TASK_ROW);
        if let Some(open) = open {
            calls::focus_address(app, browser, tx);
            return Some(json!(blank_key(open)));
        }
        return Some(json!(blank_key(calls::new_tab(app, browser, tx))));
    }
    if row == NEW_TASK_ROW {
        app.set_view(row, View::Chat);
    } else {
        app.act(Action::Show(View::Chat), tx);
    }
    None
}

/// The browser's tabs for the titlebar's row: its pages, then the blanks.
fn row_tabs(app: &App, w: &Web, browser: &str) -> Vec<RowTab> {
    let look = app.look();
    let ink = look.c.foreground;
    let blanks = w.blanks(browser);
    let up = calls::on_screen(app).is_some_and(|p| p.session == browser);
    let recorded = w.recorded(browser).map(|(tab, _)| tab);
    let pages = w.pages(browser).iter().map(|t| {
        let key = format!("page:{}", t.id);
        let doing = w.driven(t.id);
        let active = t.active && blanks.active.is_none();
        let fill = w.colour(t);
        // A lit tab wears its page's colour, so its mark takes ink that reads on it.
        let worn = fill.filter(|_| up && active).map(|rgb| chrome::tint(look, rgb));
        let worn = worn.as_ref().unwrap_or(look);
        let icon = match doing {
            Some(doing) => marks::orb(worn, &key, doing),
            None => icons::of_tab(app, t, worn.c.foreground),
        };
        RowTab {
            active,
            locked: recorded == Some(t.id),
            duplicates: !t.url.is_empty(),
            fill: fill.map(|[r, g, b]| Color::srgb(u32::from_be_bytes([0, r, g, b]))),
            overlay: doing.map(|_| marks::beam(look)),
            ..RowTab::new(key, icon, w.label(t))
        }
    });
    let empty = blanks.ids.iter().map(|id| {
        let (icon, label) = match w.parked(browser, *id) {
            Some(page) => {
                let label = match page.title.as_str() {
                    "" => address::host_of(&page.url),
                    title => title.into(),
                };
                (icons::favicon(app, &page.favicon, ink), label)
            }
            None => (marks::globe(look), "New tab".into()),
        };
        RowTab {
            active: blanks.active == Some(*id),
            ..RowTab::new(blank_key(*id), icon, label)
        }
    });
    pages.chain(empty).collect()
}

/// The New task row's, which React draws plainer: no page's colour, glow or menu.
fn coming_tabs(app: &App, w: &Web, browser: &str) -> Vec<RowTab> {
    let look = app.look();
    let blanks = w.blanks(browser);
    let pages = w.pages(browser).iter().map(|t| RowTab {
        active: t.active && blanks.active.is_none(),
        ..RowTab::new(
            format!("page:{}", t.id),
            icons::of_tab(app, t, look.c.foreground),
            w.label(t),
        )
    });
    let empty = blanks.ids.iter().map(|id| RowTab {
        active: blanks.active == Some(*id),
        ..RowTab::new(blank_key(*id), marks::globe(look), "New tab")
    });
    pages.chain(empty).collect()
}

/// Elements nobody sees: what has to happen when the session, or where one is
/// filed, changes under the browser.
fn watchers(app: &App) -> El {
    let fetch = calls::row_browser(app).map(|browser| {
        start::unseen(format!("fetch/{browser}")).on_mount(move |app: &mut App, _| calls::fetch_tabs(app, &browser))
    });
    let new = app
        .part::<NewTaskBrowser>()
        .map(|b| format!("{}/{:?}", b.id(), app.store.project));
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
    let shown = tab.filter(|t| gone.is_none() && !t.crashed);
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
        (Some(tab), None) if tab.crashed => stage.child(stopped::crashed(app, pane, tab)),
        (Some(tab), None) => {
            let page = app
                .draw(Place::WebPage(&pane.session, tab.id))
                .unwrap_or_else(|| el().grow(1.0));
            match w.viewport(&pane.session).filter(|_| main) {
                Some(size) => stage.child(device::framed(look, size, app.zoom() as f32, page)),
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
    // Over a recording's cover too: nobody but the reader answers it.
    let question = shown.and_then(|t| prompts::over(app, t.id));
    let bar = shown.filter(|_| main).and_then(|_| device::bar(app, &pane.session));
    let of = pane.session.clone();
    col()
        .key(format!("browser/{}", pane.tab.map_or("main".into(), |t| t.to_string())))
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(chrome::chrome(app, pane, tab))
        .children(bar)
        .child(device::measured(stage.children(notice).children(question), pane))
        .children(main.then(|| calls::typing(w, &pane.session)))
        .child(start::unseen(format!("fetch/{of}")).on_mount(move |app: &mut App, _| calls::fetch_tabs(app, &of)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::ParkedPage;

    #[test]
    fn reads_a_tab_key() {
        assert_eq!(key_of("page:7"), Some(Key::Page(7)));
        assert_eq!(key_of("blank:2"), Some(Key::Blank(2)));
        assert_eq!(key_of("chat"), None);
        assert_eq!(key_of("file:src/page.rs"), None);
    }

    #[test]
    fn lists_pages_then_blanks() {
        let app = App::bare();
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
        let row = row_tabs(&app, &w, "s");
        let said: Vec<_> = row
            .iter()
            .map(|t| (t.key.as_str(), t.label.as_str(), t.active, t.locked))
            .collect();
        let want = [
            ("page:1", "A", true, false),
            ("page:2", "b.dev", false, true),
            ("blank:1", "New tab", false, false),
            ("blank:2", "c.dev", false, false),
        ];
        assert_eq!(said, want);
        assert_eq!(row[0].fill, Some(Color::srgb(0x010203)));
        // A blank up front leaves no page lit.
        w.pick_blank("s", 1);
        let lit: Vec<_> = row_tabs(&app, &w, "s")
            .into_iter()
            .filter(|t| t.active)
            .map(|t| t.key)
            .collect();
        assert_eq!(lit, ["blank:1"]);
    }
}
