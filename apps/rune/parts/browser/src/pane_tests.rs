//! The pane driven with a pointer and keys, in a window nobody sees.

use rune::{El, Key, KeyEvent, Mods, Runtime, col};
use serde_json::json;
use ui_base::store::place::attach_pick;
use ui_base::{
    Action, App, Engine, NewTaskBrowser, Page, Part, Place, Start, TabAsk, TurnSlot, View, fixture, offscreen,
};

use crate::Browser;
use crate::calls::{self, web};
use crate::settings::Naming;
use crate::web::{Pane, Viewport, Web};

const ID: &str = "working";
static PARTS: &[&dyn Part] = &[&Browser];

fn window(view: fn(&App) -> El) -> Runtime<App> {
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

fn browser() -> Runtime<App> {
    window(|app| {
        let of = app.nav.session.clone().unwrap_or_default();
        let page = app.draw(Place::View(View::Browser, &of)).expect("it draws");
        col().w_full().h_full().child(page)
    })
}

fn tabs(window: &mut Runtime<App>, session: &str, tabs: serde_json::Value) {
    let payload = json!({ "sessionId": session, "tabs": tabs });
    window.update(move |app, tx| Browser.event("browser_tabs", &payload, app, tx));
    settle(window);
}

fn settle(window: &mut Runtime<App>) {
    for _ in 0..4 {
        window.frame(1.0 / 60.0);
    }
}

fn press(window: &mut Runtime<App>, key: Key) {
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

fn focused(window: &Runtime<App>) -> Option<String> {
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
fn a_page_gone_leaves_for_a_new_tab_before_the_chat() {
    let mut window = browser();
    window.update(|app, _| {
        web(app).add_blank(ID, None);
    });
    tabs(&mut window, ID, json!([]));
    assert_eq!(window.state.nav.view, View::Browser);
    assert!(web(&mut window.state).blanks(ID).active.is_some());
}

#[test]
fn a_closed_page_comes_back_by_its_key_and_waits() {
    let mut window = browser();
    window.update(|app, tx| {
        calls::close_page(app, ID, 1, tx);
        app.act(Action::Tab(ID.into(), "page:1".into(), TabAsk::Reopen), tx);
        app.act(Action::Tab(ID.into(), "page:1".into(), TabAsk::Reopen), tx);
    });
    let blanks = web(&mut window.state).blanks(ID).clone();
    assert_eq!((blanks.ids.len(), blanks.active), (2, None));
    let kept: Vec<_> = blanks
        .ids
        .iter()
        .map(|id| window.state.part::<Web>().and_then(|w| w.parked(ID, *id)))
        .collect();
    assert_eq!(kept[0].map(|p| p.url.as_str()), Some("http://localhost:3000/"));
    assert_eq!(kept[1], None);
}

#[test]
fn a_new_tab_closed_with_no_tabs_read_goes_back_to_the_chat() {
    let mut window = browser();
    window.update(|app, tx| {
        web(app).tabs.remove(ID);
        web(app).fetched.remove(ID);
        web(app).new_blank(ID);
        calls::close_shown(app, ID, tx);
    });
    assert_eq!(window.state.nav.view, View::Chat);
}

#[test]
fn the_new_task_page_opens_a_tab_before_anyone_else_has_asked() {
    let mut window = browser();
    window.update(|app, _| app.nav.page = Page::NewTask);
    new_tab(&mut window);
    assert!(window.state.part::<NewTaskBrowser>().is_some_and(|b| b.lit));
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
        app.part_mut::<NewTaskBrowser>();
        app.store.projects[0].space = Some("Client".into());
        app.store.projects[0].remote = Some("github.com/acme/web".into());
        app.part_mut::<Start>().project = Some(path);
    });
    settle(&mut window);
    assert_eq!(own(&window.state).as_deref(), Some("Client"));
    let pick = attach_pick("github.com/acme/web", "devbox");
    window.update(|app, _| app.part_mut::<Start>().project = Some(pick));
    settle(&mut window);
    assert_eq!(
        own(&window.state).as_deref(),
        Some("Client"),
        "a machine without it yet"
    );
    window.update(|app, _| app.part_mut::<Start>().project = None);
    settle(&mut window);
    assert_eq!(own(&window.state), None);
}

#[test]
fn a_task_sent_from_the_page_takes_its_tabs_and_a_failed_send_brings_them_back() {
    let mut window = browser();
    let own = |window: &Runtime<App>| {
        let b = window.state.part::<NewTaskBrowser>().expect("there");
        (b.id().to_string(), b.lit)
    };
    window.update(|app, _| app.nav.page = Page::NewTask);
    new_tab(&mut window);
    let (id, lit) = own(&window);
    assert!(lit);
    let say = |window: &mut Runtime<App>, action| window.update(|app, tx| app.act(action, tx));
    say(&mut window, Action::Sending("another".into()));
    assert_eq!(own(&window), (id.clone(), true), "one sent again has its own id");
    say(&mut window, Action::Sending(id.clone()));
    assert!(own(&window).0 != id && !own(&window).1);
    say(&mut window, Action::SendEnded(id.clone(), true));
    assert_ne!(own(&window).0, id, "the task has it now");
    window.update(|app, _| app.answers(&[("session_index_item", json!({ "sessionId": "made" }))]));
    say(&mut window, Action::SendEnded(id.clone(), false));
    settle(&mut window);
    assert_ne!(own(&window).0, id, "its row was written before it failed");
    window.update(|app, _| app.answers(&[("session_index_item", json!(null))]));
    let light = |window: &mut Runtime<App>| window.update(|app, _| app.part_mut::<NewTaskBrowser>().lit = true);
    light(&mut window);
    say(&mut window, Action::SendEnded(id.clone(), false));
    settle(&mut window);
    assert_eq!(own(&window), (id, true), "its new tab is still open");
    light(&mut window);
    say(&mut window, Action::SendEnded("bare".into(), false));
    settle(&mut window);
    assert_eq!(own(&window), ("bare".into(), false), "nothing to show over the text");
}

fn new_tab(window: &mut Runtime<App>) {
    let mods = Mods {
        cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    window.key(KeyEvent {
        key: Key::Text("t".into()),
        mods,
    });
    settle(window);
}

#[test]
fn an_icon_is_drawn_off_the_thread_once_its_tab_is_on_screen() {
    let square = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'/%3E";
    let mut window = window(|app| {
        let mark = app.draw(Place::TabMark(ID, "page:1"));
        col().children(mark.filter(|_| app.nav.page == Page::Task))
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
        app.part_mut::<NewTaskBrowser>().lit = true;
    });
    let drawn = |window: &Runtime<App>| Browser.draw(Place::Page(Page::NewTask), &window.state).is_some();
    assert!(drawn(&window) && calls::on_screen(&window.state).is_some());
    window.update(|app, _| {
        let bot = &mut app.store.bots[0];
        bot.greeting = vec!["Hi!".into()];
        app.nav.new_bot = Some(bot.id.clone());
        app.part_mut::<NewTaskBrowser>().lit = false;
    });
    new_tab(&mut window);
    assert!(!window.state.part::<NewTaskBrowser>().is_some_and(|b| b.lit));
    window.update(|app, _| app.part_mut::<NewTaskBrowser>().lit = true);
    assert!(!drawn(&window) && calls::on_screen(&window.state).is_none());
    assert_eq!(calls::row_browser(&window.state), None);
}

#[test]
fn no_new_tab_without_an_engine_to_open_one_in() {
    let mut window = browser();
    window.update(|app, tx| {
        app.part_mut::<Engine>().chromium = None;
        app.act(Action::Tab(ID.into(), "blank:new".into(), TabAsk::Pick), tx);
    });
    new_tab(&mut window);
    assert!(web(&mut window.state).blanks(ID).ids.is_empty());
}

#[test]
fn the_cards_wait_for_a_row_that_can_turn_the_tab() {
    let mut window = browser();
    tabs(&mut window, ID, json!([]));
    window.update(|app, _| app.nav.view = View::Browser);
    settle(&mut window);
    let card = format!("turn/{ID}/Terminal");
    assert!(window.find(&card).is_none());
    window.update(|app, _| {
        *app.part_mut::<TurnSlot>() = TurnSlot {
            session: ID.into(),
            views: vec![View::Changes, View::Files, View::Terminal],
            places: Vec::new(),
        };
    });
    settle(&mut window);
    assert!(window.find(&card).is_some());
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
