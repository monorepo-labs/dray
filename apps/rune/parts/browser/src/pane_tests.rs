//! The pane driven with a pointer and keys, in a window nobody sees.

use rune::{El, Key, KeyEvent, Mods, Runtime, Tx, col};
use serde_json::json;
use ui_base::store::place::attach_pick;
use ui_base::store::{GiveBack, Prompt};
use ui_base::{
    Action, App, Engine, NEW_TASK_ROW, NewTaskBrowser, Page, Part, Place, TabAct, TerminalPlace, Turn, View, fixture,
    offscreen,
};

use crate::Browser;
use crate::calls::{self, web};
use crate::settings::Naming;
use crate::web::{Pane, Viewport, Web};

pub const ID: &str = "working";
static PARTS: &[&dyn Part] = &[&Browser, &Row];

/// Says what a new tab may become, as the titlebar's row does, and stands in for the page.
struct Row;

#[derive(Default)]
struct Turns(Vec<Turn>);

impl Part for Row {
    fn id(&self) -> &'static str {
        "row"
    }

    fn turns(&self, app: &App) -> Option<Vec<Turn>> {
        app.part::<Turns>().map(|t| t.0.clone())
    }

    fn draw(&self, place: Place, _: &App) -> Option<El> {
        matches!(place, Place::WebPage(..)).then(|| rune::el().key("the-page").grow(1.0))
    }
}

/// Acts on a tab as the row does.
fn tab(app: &mut App, row: &str, act: TabAct) -> Option<serde_json::Value> {
    app.tab(row, act, &mut Tx::default())
}

/// The row's tabs, and which is active. `None` until they are read.
fn row(app: &App, row: &str) -> Option<Vec<(String, bool)>> {
    let tabs = app.tabs(View::Browser, row)?;
    Some(tabs.into_iter().map(|t| (t.key, t.active)).collect())
}

fn on_page(app: &App) -> bool {
    app.view_of(NEW_TASK_ROW) == View::Browser
}

pub fn window(view: fn(&App) -> El) -> Runtime<App> {
    let mut app = App::with_parts(PARTS);
    fixture::world(&mut app);
    app.answers(&[
        (
            "browser_history",
            json!([{ "url": "https://example.com/", "title": "Example" }]),
        ),
        ("list_local_servers", json!([])),
        (
            "browser_profiles",
            json!({ "profiles": [{ "id": "default", "name": "Shared" }, { "id": "work", "name": "Work" }] }),
        ),
        ("chromium_status", ready()),
    ]);
    app.nav.page = Page::Task;
    app.nav.session = Some(ID.into());
    app.nav.view = View::Browser;
    Browser.connected(&mut app);
    app.stage((860.0, 640.0), view);
    let mut window = offscreen(app);
    tabs(
        &mut window,
        ID,
        json!([{ "id": 1, "url": "http://localhost:3000/", "active": true }]),
    );
    window
}

fn ready() -> serde_json::Value {
    json!({ "state": "ready", "version": "151.3.24", "sizeBytes": 327_000_000 })
}

pub fn browser() -> Runtime<App> {
    window(|app| {
        let of = app.nav.session.clone().unwrap_or_default();
        let page = app.draw(Place::View(View::Browser, &of)).expect("it draws");
        col().w_full().h_full().child(page)
    })
}

fn web_of(app: &App) -> &Web {
    app.part::<Web>().expect("there")
}

fn tabs_now(app: &mut App, tabs: serde_json::Value) {
    let payload = json!({ "sessionId": ID, "tabs": tabs });
    Browser.event("browser_tabs", &payload, app, &mut Tx::default());
}

pub fn tabs(window: &mut Runtime<App>, session: &str, tabs: serde_json::Value) {
    let payload = json!({ "sessionId": session, "tabs": tabs });
    window.update(move |app, tx| Browser.event("browser_tabs", &payload, app, tx));
    settle(window);
}

pub fn settle(window: &mut Runtime<App>) {
    for _ in 0..4 {
        window.frame(1.0 / 60.0);
    }
}

pub fn press(window: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    window.key(KeyEvent { key, mods });
    settle(window);
}

fn main() -> Pane {
    Pane {
        session: ID.into(),
        tab: None,
    }
}

fn address() -> String {
    crate::chrome::address_key(&main())
}

fn draft(window: &mut Runtime<App>) -> Option<String> {
    web(&mut window.state).draft(&main()).map(String::from)
}

pub fn focused(window: &Runtime<App>) -> Option<String> {
    window.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

#[test]
fn a_click_takes_the_whole_address() {
    let mut window = browser();
    window.click(&address());
    settle(&mut window);
    press(&mut window, Key::Text("z".into()));
    assert_eq!(draft(&mut window).as_deref(), Some("z"));
}

#[test]
fn escape_closes_the_suggestions_then_does_nothing() {
    let mut window = browser();
    window.click(&address());
    press(&mut window, Key::Text("e".into()));
    assert_eq!(web(&mut window.state).suggestions(&main()).len(), 1);
    for _ in 0..2 {
        press(&mut window, Key::Escape);
        assert!(web(&mut window.state).suggestions(&main()).is_empty());
        assert_eq!(focused(&window), Some(address()));
        assert_eq!(draft(&mut window).as_deref(), Some("e"));
    }
}

#[test]
fn a_new_tab_takes_the_keyboard_as_it_comes_on_screen() {
    let mut window = browser();
    tabs(&mut window, "idle", json!([]));
    window.update(|app, _| {
        web(app).new_blank("idle");
    });
    settle(&mut window);
    assert_eq!(focused(&window), None);
    window.update(|app, _| app.nav.session = Some("idle".into()));
    settle(&mut window);
    let field = crate::chrome::address_key(&Pane {
        session: "idle".into(),
        tab: None,
    });
    assert_eq!(focused(&window), Some(field));
}

#[test]
fn the_profile_and_size_in_use_are_not_picked_again() {
    let mut window = browser();
    window.click(&format!("browser/{ID}/profile"));
    settle(&mut window);
    // Nothing answers a pick here, so asking for one shows as an error.
    window.click(&format!("browser/{ID}/profile/0"));
    settle(&mut window);
    assert!(web(&mut window.state).errors.is_empty());

    let turned = Viewport {
        preset: "iphone-se".into(),
        width: 667,
        height: 375,
    };
    let held = turned.clone();
    window.update(move |app, _| web(app).set_viewport(ID, Some(held.clone())));
    settle(&mut window);
    window.click(&format!("browser/{ID}/device"));
    settle(&mut window);
    window.click(&format!("browser/{ID}/device/2"));
    settle(&mut window);
    assert_eq!(web(&mut window.state).viewport(ID), Some(&turned));
}

/// The recording's cover lies over the page, and an agent under it can't answer.
#[test]
fn a_page_being_recorded_still_asks_the_reader() {
    use crate::prompts::{Ask, Asked, DialogKind, told};

    let mut window = browser();
    window.update(|app, tx| {
        let recording = json!({ "sessionId": ID, "tab": 1 });
        Browser.event("browser_recording", &recording, app, tx);
        let ask = Ask::Dialog {
            kind: DialogKind::Confirm,
            origin: "https://acme.dev".into(),
            message: "Delete this project?".into(),
            given: String::new(),
            repeat: false,
        };
        told(app, [(1, Asked { id: 1, ask, live: true })].into(), tx);
    });
    settle(&mut window);
    assert!(web(&mut window.state).recorded(ID).is_some());
    window.click("ask/1/yes");
    settle(&mut window);
    assert!(web(&mut window.state).prompts.is_empty());
}

#[test]
fn a_delete_question_stays_with_its_task() {
    let mut window = browser();
    let size = Viewport {
        preset: "custom-1".into(),
        width: 600,
        height: 480,
    };
    let kiosk = json!([{ "id": "custom-1", "label": "Kiosk", "width": 600, "height": 480 }]);
    window.update(move |app, _| {
        app.prefs.set("ade.browserDevices", kiosk.clone());
        for session in [ID, "idle"] {
            web(app).set_viewport(session, Some(size.clone()));
        }
    });
    tabs(
        &mut window,
        "idle",
        json!([{ "id": 2, "url": "https://b.dev/", "active": true }]),
    );
    let asks = |window: &Runtime<App>| {
        let asks = |e: &rune::ElementInfo| e.text.as_deref() == Some("Delete “Kiosk”?");
        window.elements().iter().any(asks)
    };
    window.click(&format!("size/{ID}/delete"));
    settle(&mut window);
    assert!(asks(&window));
    for session in ["idle", ID] {
        window.update(move |app, _| app.nav.session = Some(session.into()));
        settle(&mut window);
        // Past the old row's way out.
        window.frame(1.0);
        window.frame(1.0);
        assert!(!asks(&window), "{session}");
    }
}

#[test]
fn a_size_steps_with_the_arrows() {
    let mut window = browser();
    window.update(|app, _| web(app).set_responsive(ID));
    settle(&mut window);
    let width = web(&mut window.state).sizes.width.text.clone();
    window.click(&format!("size/{ID}/Width/text"));
    press(&mut window, Key::Up);
    let next: u32 = web(&mut window.state).sizes.width.text.parse().expect("a number");
    assert_eq!(next, width.parse::<u32>().expect("a number") + 1);
}

#[test]
fn a_closed_page_comes_back_unlit_and_waits() {
    let mut window = browser();
    window.update(|app, _| {
        let page = tab(app, ID, TabAct::Close("page:1")).expect("it is the browser's");
        assert_eq!(page["url"], "http://localhost:3000/");
        tabs_now(app, json!([]));
        assert_eq!(tab(app, ID, TabAct::Reopen("page:1", &page)), Some(json!("blank:1")));
        assert_eq!(
            tab(app, ID, TabAct::Reopen("blank:9", &json!(null))),
            Some(json!("blank:2"))
        );
        let back = [("blank:1".to_string(), false), ("blank:2".to_string(), false)];
        assert_eq!(row(app, ID).as_deref(), Some(&back[..]));
        let parked = |id| web_of(app).parked(ID, id).map(|p| p.url.as_str());
        assert_eq!((parked(1), parked(2)), (Some("http://localhost:3000/"), None));
        // Closed again before it loaded, it still holds its page.
        let page = tab(app, ID, TabAct::Close("blank:1")).expect("it is the browser's");
        assert_eq!(page["url"], "http://localhost:3000/");
        tab(app, ID, TabAct::Reopen("blank:1", &page));
        app.answers(&[("browser_open", json!(null))]);
        tab(app, ID, TabAct::Pick("blank:3"));
        assert_eq!(web_of(app).opening(ID), Some("http://localhost:3000/"));
    });
}

#[test]
fn a_page_being_recorded_is_not_closed() {
    let mut window = browser();
    window.update(|app, _| {
        web(app).record(ID, Some(1), 0);
        assert!(app.tabs(View::Browser, ID).expect("read")[0].locked);
        assert_eq!(tab(app, ID, TabAct::Close("page:1")), None);
    });
}

#[test]
fn the_row_hears_nothing_of_tabs_still_being_read() {
    let mut window = browser();
    window.update(|app, _| {
        web(app).tabs.remove(ID);
        assert_eq!(row(app, ID), None);
        assert!(app.tabs(View::Files, ID).is_none());
        tab(app, ID, TabAct::NewPage);
        assert_eq!(row(app, ID), Some(vec![("blank:1".into(), true)]));
        assert_eq!(tab(app, ID, TabAct::Pick("file:/a.rs")), None);
        assert_eq!(tab(app, ID, TabAct::Pick("chat")), None);
    });
}

#[test]
fn the_new_task_rows_tabs_are_its_own_browsers() {
    let mut window = browser();
    window.update(|app, _| {
        app.nav.page = Page::NewTask;
        let key = tab(app, NEW_TASK_ROW, TabAct::NewPage).expect("opened");
        app.set_view(NEW_TASK_ROW, View::Browser);
        let own = app.part::<NewTaskBrowser>().expect("made in init").id().to_string();
        assert_eq!(calls::new_task_browser(app), Some(own.as_str()));
        assert_eq!(calls::row_browser(app), Some(own));
        let lit = [(key.as_str().expect("a key").to_string(), true)];
        assert_eq!(row(app, NEW_TASK_ROW).as_deref(), Some(&lit[..]));
        let shell = app.store.new_terminal(NEW_TASK_ROW, "local", false, None);
        app.store.terminals.light(NEW_TASK_ROW, &shell.key);
        app.store.terminals.add(NEW_TASK_ROW, shell);
        assert_eq!(calls::new_task_browser(app), None, "a terminal lit there wins");
    });
}

/// The window draws the page's browser by its row, and a page opened there has to
/// be the coming task's.
#[test]
fn the_new_task_row_draws_the_coming_tasks_browser() {
    let mut window = window(|app| {
        let page = app.draw(Place::View(View::Browser, NEW_TASK_ROW)).expect("it draws");
        col().w_full().h_full().child(page)
    });
    window.update(|app, _| app.nav.page = Page::NewTask);
    let own = Pane {
        session: window.state.part::<NewTaskBrowser>().expect("made").id().into(),
        tab: None,
    };
    window.click(&crate::chrome::address_key(&own));
    settle(&mut window);
    press(&mut window, Key::Text("z".into()));
    assert_eq!(web(&mut window.state).draft(&own), Some("z"));
}

/// `NewTaskTabs`: with no new tab and no page the row is empty, which is what
/// sends the page back to the composer.
#[test]
fn the_new_task_row_holds_one_new_tab_and_none_once_it_is_closed() {
    let mut window = browser();
    window.update(|app, _| {
        app.nav.page = Page::NewTask;
        let own = app.part::<NewTaskBrowser>().expect("made in init").id().to_string();
        app.part_mut::<Web>().know(&own, Vec::new(), 0);
        assert_eq!(row(app, NEW_TASK_ROW), Some(Vec::new()));
        tab(app, NEW_TASK_ROW, TabAct::NewPage);
        let key = tab(app, NEW_TASK_ROW, TabAct::NewPage).expect("opened");
        let key = key.as_str().expect("a key").to_string();
        assert_eq!(row(app, NEW_TASK_ROW), Some(vec![(key.clone(), true)]));
        tab(app, NEW_TASK_ROW, TabAct::Close(&key));
        assert_eq!(row(app, NEW_TASK_ROW), Some(Vec::new()));
    });
}

#[test]
fn a_link_in_a_bots_task_lands_in_the_bots_browser() {
    let mut window = browser();
    window.update(|app, tx| {
        app.answers(&[("browser_open", json!(null))]);
        app.nav.row = Some("bot-chat".into());
        calls::open_link(app, "https://a.dev/", tx);
    });
    let nav = &window.state.nav;
    assert_eq!(nav.session.as_deref(), Some("bot-chat"));
    assert_eq!(nav.view, View::Chat, "until the page is there");
    tabs(
        &mut window,
        "bot-chat",
        json!([{ "id": 5, "url": "https://a.dev/", "active": true }]),
    );
    assert_eq!(window.state.nav.view, View::Browser);
}

#[test]
fn the_new_task_pages_browser_is_filed_under_the_picked_projects_space() {
    let mut window = browser();
    let own = |app: &App| {
        let id = app.part::<NewTaskBrowser>().map(|b| b.id().to_string())?;
        app.part::<Web>()?.spaces.get(&id).cloned()
    };
    let path = window.state.store.projects[0].path.clone();
    window.update(|app, _| {
        let mut projects = app.store.projects.clone();
        projects[0].space = Some("Client".into());
        projects[0].remote = Some("github.com/acme/web".into());
        app.store.land_projects(json!(projects));
        app.store.project = Some(path);
    });
    settle(&mut window);
    assert_eq!(own(&window.state).as_deref(), Some("Client"));
    let pick = attach_pick("github.com/acme/web", "devbox");
    window.update(|app, _| app.store.project = Some(pick));
    settle(&mut window);
    assert_eq!(
        own(&window.state).as_deref(),
        Some("Client"),
        "a machine without it yet"
    );
    window.update(|app, _| app.store.project = None);
    settle(&mut window);
    assert_eq!(own(&window.state), None);
}

#[test]
fn a_settled_task_is_filed_under_its_space_too() {
    let mut window = browser();
    window.update(|app, _| {
        let at = app
            .store
            .sessions
            .iter()
            .position(|i| i.session_id == ID)
            .expect("listed");
        let item = app.store.sessions.remove(at);
        let project = app.store.projects.iter_mut().find(|p| p.path == item.project_path);
        project.expect("attached").space = Some("Client".into());
        app.store.settled = Some(vec![item]);
        calls::file_spaces(app);
        assert_eq!(web(app).spaces.get(ID).map(String::as_str), Some("Client"));
    });
}

fn prompt(id: &str) -> Prompt {
    Prompt {
        id: Some(id.into()),
        ..Prompt::default()
    }
}

fn back(id: &str) -> GiveBack {
    GiveBack {
        prompt: prompt(id),
        to: None,
        taken: false,
    }
}

#[test]
fn a_task_sent_from_the_page_takes_its_tabs_and_a_failed_send_brings_them_back() {
    let mut window = browser();
    let own = |window: &Runtime<App>| {
        let b = window.state.part::<NewTaskBrowser>().expect("there");
        (b.id().to_string(), on_page(&window.state))
    };
    window.update(|app, _| {
        app.nav.page = Page::NewTask;
        app.set_view(NEW_TASK_ROW, View::Browser);
        tab(app, NEW_TASK_ROW, TabAct::NewPage);
    });
    let (id, _) = own(&window);
    let count = |window: &Runtime<App>| row(&window.state, NEW_TASK_ROW).map(|tabs| tabs.len());
    let say = |window: &mut Runtime<App>, action| {
        window.update(|app, tx| app.act(action, tx));
        settle(window);
    };
    say(&mut window, Action::Sending("another".into()));
    assert_eq!(own(&window), (id.clone(), true), "one sent again has its own id");
    say(&mut window, Action::Sending(id.clone()));
    assert!(own(&window).0 != id && !own(&window).1);
    assert_ne!(count(&window), Some(1));
    say(&mut window, Action::PromptSent(prompt(&id)));
    assert_ne!(own(&window).0, id, "the task has it now");
    window.update(|app, _| app.answers(&[("session_index_item", json!({ "sessionId": "made" }))]));
    say(&mut window, Action::GiveBack(back(&id)));
    assert_ne!(own(&window).0, id, "its row was written before it failed");
    window.update(|app, _| app.answers(&[("session_index_item", json!(null))]));
    say(&mut window, Action::GiveBack(back(&id)));
    assert_eq!(own(&window).0, id);
    assert_eq!(count(&window), Some(1));
}

fn new_tab(window: &mut Runtime<App>) -> bool {
    let mods = Mods {
        cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let key = KeyEvent {
        key: Key::Text("t".into()),
        mods,
    };
    Browser.key(&key, &mut window.state, &mut Tx::default())
}

#[test]
fn an_icon_is_drawn_off_the_thread_once_its_tab_is_on_screen() {
    let square = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/%3E";
    let mut window = window(|app| {
        let tabs = app.tabs(View::Browser, ID).filter(|_| app.nav.page == Page::Task);
        col().children(tabs.into_iter().flatten().map(|t| t.icon))
    });
    window.update(|app, _| app.nav.page = Page::Pulls);
    tabs(
        &mut window,
        ID,
        json!([{ "id": 1, "url": "https://a.dev/", "favicon": square }]),
    );
    let held = |window: &Runtime<App>| {
        let w = window.state.part::<Web>().expect("there");
        (w.icons.holds(square), w.icons.is_ready(square))
    };
    assert_eq!(held(&window), (false, false), "nothing shows it");
    window.update(|app, _| app.nav.page = Page::Task);
    settle(&mut window);
    assert!(held(&window).0);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        settle(&mut window);
        if held(&window).1 {
            return;
        }
    }
    panic!("it never came");
}

#[test]
fn a_bots_welcome_is_never_covered() {
    let mut window = browser();
    window.update(|app, _| {
        app.nav.page = Page::NewTask;
        app.set_view(NEW_TASK_ROW, View::Browser);
    });
    let drawn = |window: &Runtime<App>| Browser.draw(Place::Page(Page::NewTask), &window.state).is_some();
    assert!(drawn(&window));
    window.update(|app, _| {
        let bot = &mut app.store.bots[0];
        bot.greeting = vec!["Hi!".into()];
        app.nav.new_bot = Some(bot.id.clone());
    });
    assert!(!drawn(&window));
    assert_eq!(calls::row_browser(&window.state), None);
}

#[test]
fn no_new_tab_without_an_engine_to_open_one_in() {
    let mut window = browser();
    assert!(!new_tab(&mut window), "the row's to take");
    window.update(|app, _| {
        app.part_mut::<Engine>().chromium = None;
        assert_eq!(tab(app, ID, TabAct::NewPage), None);
        assert_eq!(app.nav.view, View::Chat);
        app.set_view(NEW_TASK_ROW, View::Browser);
        assert_eq!(tab(app, NEW_TASK_ROW, TabAct::NewPage), None);
        assert!(!on_page(app));
    });
    assert!(new_tab(&mut window), "kept from the row");
    assert!(web(&mut window.state).blanks(ID).ids.is_empty());
}

#[test]
fn the_cards_wait_for_a_row_that_can_turn_the_tab() {
    let mut window = browser();
    tabs(&mut window, ID, json!([]));
    let there = |window: &Runtime<App>, card: &str| window.find(&format!("turn/{ID}/{card}")).is_some();
    assert!(!there(&window, "Terminal"));
    window.update(|app, _| {
        let own = TerminalPlace::Own { server: "local".into() };
        app.part_mut::<Turns>().0 = vec![Turn::Files, Turn::Terminal(own)];
    });
    settle(&mut window);
    assert!(there(&window, "Files") && there(&window, "Terminal") && !there(&window, "Diff"));
}

/// The page's dev server stopped, and `list_local_servers` answers `listed`.
fn stop(window: &mut Runtime<App>, listed: serde_json::Value) {
    window.update(move |app, _| app.answers(&[("list_local_servers", listed.clone())]));
    tabs(
        window,
        ID,
        json!([{ "id": 1, "url": "http://localhost:3000/", "active": true, "error": "net::ERR_CONNECTION_REFUSED" }]),
    );
}

#[test]
fn a_crashed_page_says_so_in_its_own_tab_alone() {
    let mut window = browser();
    let two = |crashed: bool, loading: bool, on: i64| {
        json!([
            { "id": 1, "url": "http://a.test/", "title": "A", "active": on == 1, "crashed": crashed,
              "loading": loading, "error": (crashed && !loading).then_some("page_crashed") },
            { "id": 2, "url": "http://b.test/", "title": "B", "active": on == 2 },
        ])
    };
    let up = |window: &Runtime<App>| {
        let there = |key: &str| window.find(key).is_some();
        assert_ne!(there(&format!("crashed/{ID}/1")), there("the-page"), "one or the other");
        there("stopped/reload")
    };
    let label = |window: &Runtime<App>, at: usize| {
        let row = window.state.tabs(View::Browser, ID).expect("read");
        row[at].label.clone()
    };
    tabs(&mut window, ID, two(false, false, 1));
    assert!(!up(&window));
    tabs(&mut window, ID, two(true, false, 1));
    assert!(up(&window));
    assert_eq!(
        (label(&window, 0), label(&window, 1)),
        ("This page crashed".into(), "B".into())
    );
    // Still there while it loads again, and gone with the next page.
    tabs(&mut window, ID, two(true, true, 1));
    assert!(up(&window));
    tabs(&mut window, ID, two(false, true, 1));
    assert!(!up(&window));
    // One that crashed behind the page on screen.
    tabs(&mut window, ID, two(true, false, 2));
    assert!(!up(&window));
    assert_eq!(label(&window, 0), "This page crashed");
    tabs(&mut window, ID, two(true, false, 1));
    assert!(up(&window));
}

fn listed(window: &Runtime<App>) -> Vec<(&str, usize)> {
    let pages = window.state.part::<Web>().expect("there").servers.iter();
    pages.map(|(page, s)| (page.as_str(), s.lists.len())).collect()
}

#[test]
fn a_page_lists_servers_from_its_own_visit_alone() {
    let mut window = browser();
    stop(&mut window, json!([{ "port": 5173, "process": "vite" }]));
    let page = format!("stopped/1/browser/{ID}");
    assert_eq!(listed(&window), [(page.as_str(), 1)]);
    // Away and back, with nobody answering this time.
    window.update(|app, _| {
        app.answers(&[]);
        app.nav.page = Page::Pulls;
        app.stage((860.0, 640.0), |_| col());
    });
    settle(&mut window);
    assert!(listed(&window).is_empty());
}

#[test]
fn a_read_from_before_the_last_one_is_dropped() {
    let mut window = browser();
    stop(&mut window, json!([]));
    let page = format!("stopped/1/browser/{ID}");
    let held = |window: &Runtime<App>| {
        let w = window.state.part::<Web>().expect("there");
        w.servers[&page].run
    };
    let first = held(&window);
    assert!(first.is_some());
    let at = page.clone();
    window.update(move |app, _| calls::reread(app, &at));
    assert_ne!(held(&window), first);
    // A watch already taken over from stops nothing.
    let at = page.clone();
    window.update(move |app, _| calls::stop_polling(app, &at, "an older one"));
    assert!(held(&window).is_some());
}

#[test]
fn a_server_back_reloads_its_page_once() {
    let mut window = browser();
    stop(&mut window, json!([]));
    let page = format!("stopped/1/browser/{ID}");
    let back = |window: &Runtime<App>| window.state.part::<Web>().expect("there").servers[&page].back;
    assert!(!back(&window));
    for (list, want) in [
        (json!([{ "port": 3000 }]), true),
        (json!([{ "port": 3000 }]), true),
        (json!([{ "port": 5173 }]), false),
    ] {
        let at = page.clone();
        window.update(move |app, _| {
            app.answers(&[("list_local_servers", list.clone())]);
            calls::reread(app, &at);
        });
        assert_eq!(back(&window), want);
    }
}

#[test]
fn a_half_typed_profile_goes_with_the_tab() {
    let mut window = window(|app| {
        let tab = matches!(app.nav.page, Page::Settings).then(|| app.draw(Place::SettingsTab("browser")));
        col().w_full().children(tab.flatten())
    });
    window.update(|app, _| {
        app.nav.page = Page::Settings;
        app.part_mut::<Naming>().of = Some(String::new());
    });
    settle(&mut window);
    window.update(|app, _| app.nav.page = Page::Task);
    settle(&mut window);
    assert!(window.state.part::<Naming>().is_some_and(|n| n.of.is_none()));
}

#[test]
fn a_bot_lists_live_tasks_alone() {
    let mut app = App::bare();
    fixture::world(&mut app);
    let under = |app: &mut App, id: &str, parent: Option<&str>, adopted: Option<&str>| {
        let all = &mut app.store.sessions;
        let item = all.iter_mut().find(|i| i.session_id == id).expect("in the fixture");
        item.parent_session_id = parent.map(String::from);
        item.adopted_by = adopted.map(String::from);
    };
    under(&mut app, "working", Some("bot-chat"), None);
    // Adopted, but its own parent still lives: it hangs there.
    under(&mut app, "idle", Some("gone"), Some("bot-chat"));
    let tasks = calls::tasks_of(&app, "bot-chat");
    let has = |tasks: &[String], id: &str| tasks.iter().any(|t| t == id);
    assert!(has(&tasks, "working") && has(&tasks, "idle"));
    let item = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
    item.expect("in the fixture").routine_run = Some("nightly".into());
    assert!(!has(&calls::tasks_of(&app, "bot-chat"), "idle"));
}

#[test]
fn a_bots_tasks_are_worked_out_once_a_list() {
    let mut app = App::bare();
    fixture::world(&mut app);
    web(&mut app);
    let task = |app: &mut App, parent: Option<&str>| {
        let item = app.store.sessions.iter_mut().find(|i| i.session_id == "working");
        item.expect("in the fixture").parent_session_id = parent.map(String::from);
    };
    task(&mut app, Some("bot-chat"));
    app.store.list_version += 1;
    let first = calls::tasks_of(&app, "bot-chat");
    assert!(first.iter().any(|t| t == "working"));
    assert!(std::rc::Rc::ptr_eq(&first, &calls::tasks_of(&app, "bot-chat")));
    task(&mut app, None);
    app.store.list_version += 1;
    assert!(!calls::tasks_of(&app, "bot-chat").iter().any(|t| t == "working"));
}

/// Takes every shortcut it is offered, and counts them.
struct Taker;

#[derive(Default)]
struct Taken(usize);

impl Part for Taker {
    fn id(&self) -> &'static str {
        "taker"
    }

    fn key(&self, _: &KeyEvent, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Taken>().0 += 1;
        true
    }
}

#[test]
fn a_page_with_the_keyboard_keeps_its_own_chords() {
    let mut app = App::with_parts(&[&Browser, &Taker]);
    app.stage((200.0, 100.0), |_| {
        let field = |key: &'static str| rune::el().key(key).size(80.0, 30.0).focusable(true);
        col().child(field("web-page-7-page")).child(field("elsewhere"))
    });
    let mut rt = ui_base::snapshot::runtime(app, (200.0, 100.0));
    rt.frame(0.0);
    let mut offered = |on: &'static str, key: Key, shift: bool| {
        rt.update(move |_, tx| tx.focus(on, true));
        rt.frame(0.1);
        let before = rt.state.part_mut::<Taken>().0;
        let accel = key != Key::Tab;
        let mods = Mods {
            shift,
            cmd: accel,
            ctrl: accel && !cfg!(target_os = "macos"),
            ..Mods::default()
        };
        rt.key(KeyEvent { key, mods });
        rt.frame(0.1);
        rt.state.part_mut::<Taken>().0 > before
    };
    // Zoom, reload and stepping back through the page.
    for (key, shift) in [
        (Key::Command('='), false),
        (Key::Command('0'), false),
        (Key::Command('r'), false),
        (Key::Tab, true),
    ] {
        assert!(!offered("web-page-7-page", key.clone(), shift), "{key:?}");
        assert!(offered("elsewhere", key.clone(), shift), "{key:?}");
    }
    assert!(offered("web-page-7-page", Key::Command('k'), false), "the app's still");
}
