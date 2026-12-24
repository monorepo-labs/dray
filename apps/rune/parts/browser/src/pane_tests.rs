//! The pane driven with a pointer and keys, in a window nobody sees.

use rune::{El, Key, KeyEvent, Mods, Runtime, col};
use serde_json::json;
use ui_base::{Action, App, NewTaskBrowser, Page, Part, Place, TabAsk, View, fixture, offscreen};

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
        ("chromium_status", json!({ "state": "ready" })),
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
    let mods = Mods {
        cmd: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    window.key(KeyEvent {
        key: Key::Text("t".into()),
        mods,
    });
    settle(&mut window);
    assert!(window.state.part::<NewTaskBrowser>().is_some_and(|b| b.lit));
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
    let mut tasks = calls::tasks_of(&app, "bot-chat");
    tasks.sort();
    let has = |tasks: &[String], id: &str| tasks.iter().any(|t| t == id);
    assert!(has(&tasks, "working") && has(&tasks, "idle"));
    let item = app.store.sessions.iter_mut().find(|i| i.session_id == "idle");
    item.expect("in the fixture").routine_run = Some("nightly".into());
    assert!(!has(&calls::tasks_of(&app, "bot-chat"), "idle"));
}
