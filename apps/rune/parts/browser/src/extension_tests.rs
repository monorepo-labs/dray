//! The extensions in the bar and in Settings, driven with a pointer.

use std::sync::{Arc, Mutex};

use rune::{Runtime, TextEdit, col, el};
use serde_json::{Value, json};
use ui_base::{App, NEW_TASK_ROW, NewTaskBrowser, Page, Place, Reply, View};

use crate::extensions::Adding;
use crate::pane_tests::{ID, browser, settle, tabs, window};

const VAULT: &str = "nngceckbapebfimnlniiiahkandclblb";
const BLOCKER: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";
const PAGE: &str = "https://chromewebstore.google.com/detail/a-vault/nngceckbapebfimnlniiiahkandclblb?hl=en";

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

fn one(id: &str, name: &str, pinned: bool) -> Value {
    let options = (id == VAULT).then(|| format!("chrome-extension://{id}/options.html"));
    json!({
        "id": id, "name": name, "version": "1.2", "on": true, "options": options, "size": 1_000,
        "access": ["Read and change all your data on all websites"], "pinned": pinned,
    })
}

/// Has the browser's calls answered, `list` being what is installed, and keeps what was asked.
fn answered(window: &mut Runtime<App>, list: Value, refused: &'static [&'static str]) -> Calls {
    let calls = Calls::default();
    let kept = calls.clone();
    let cmds = [
        "browser_extensions",
        "browser_extension_fetch",
        "browser_extension_leave",
        "browser_extension_add",
        "browser_extension_set",
        "browser_extension_pin",
        "browser_extension_remove",
        "browser_extension_click",
        "browser_extension_options",
    ];
    window.state.answer_with(&cmds, move |cmd, args| {
        kept.lock().unwrap().push((cmd.into(), args.clone()));
        if refused.contains(&cmd) {
            return Reply::Err(json!("It said no"));
        }
        Reply::Ok(match cmd {
            "browser_extension_fetch" => json!({
                "token": "t", "name": "A vault", "version": "1.2", "works": true, "replaces": false,
                "access": ["Read and change all your data on all websites"],
            }),
            "browser_extension_leave" | "browser_extension_click" | "browser_extension_options" => Value::Null,
            _ => list.clone(),
        })
    });
    window.update(|app, _| crate::extensions::read(app));
    settle(window);
    calls.lock().unwrap().clear();
    calls
}

fn asked(calls: &Calls) -> Vec<(String, Value)> {
    std::mem::take(&mut calls.lock().unwrap())
}

fn has(window: &Runtime<App>, key: &str) -> bool {
    window.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn click(window: &mut Runtime<App>, key: &str) {
    assert!(has(window, key), "{key} isn't there");
    window.click(key);
    settle(window);
}

fn go(window: &mut Runtime<App>, url: &str) {
    tabs(window, ID, json!([{ "id": 1, "url": url, "active": true }]));
}

fn settings() -> Runtime<App> {
    let mut window = window(|app| {
        let up = app.nav.settings.is_some();
        let page = up.then(|| app.draw(Place::SettingsTab("browser"))).flatten();
        col().w_full().h_full().child(page.unwrap_or_else(el))
    });
    window.state.nav.settings = Some("browser");
    settle(&mut window);
    window
}

#[test]
fn a_store_page_offers_only_what_is_not_installed() {
    let mut window = browser();
    let add = format!("browser/{ID}/add-extension");
    let _calls = answered(&mut window, json!([]), &[]);
    assert!(!has(&window, &add));
    go(&mut window, PAGE);
    assert!(has(&window, &add));
    for elsewhere in [
        "https://chromewebstore.google.com/category/extensions",
        "https://chromewebstore.google.com.a.test/detail/a-vault/nngceckbapebfimnlniiiahkandclblb",
        "https://a.test/detail/a-vault/nngceckbapebfimnlniiiahkandclblb",
    ] {
        go(&mut window, elsewhere);
        assert!(!has(&window, &add), "{elsewhere}");
    }
    go(&mut window, PAGE);
    let _calls = answered(&mut window, json!([one(VAULT, "A vault", false)]), &[]);
    assert!(!has(&window, &add));
}

#[test]
fn adding_from_the_store_asks_first() {
    let mut window = browser();
    let calls = answered(&mut window, json!([one(VAULT, "A vault", false)]), &[]);
    window.update(|app, _| crate::calls::web(app).extensions.clear());
    go(&mut window, PAGE);
    click(&mut window, &format!("browser/{ID}/add-extension"));
    let link = json!({ "link": ui_pages::extensions::page_in_store(VAULT) });
    assert_eq!(asked(&calls), [("browser_extension_fetch".into(), link)]);
    click(&mut window, "extensions/ask/confirm");
    assert_eq!(
        asked(&calls),
        [("browser_extension_add".into(), json!({ "token": "t" }))]
    );
    let adding = window.state.part::<Adding>().unwrap();
    assert_eq!((&adding.review, &adding.at, adding.busy), (&None, &None, false));
}

#[test]
fn a_question_goes_with_its_page_and_so_does_the_download() {
    let mut window = browser();
    let calls = answered(&mut window, json!([]), &[]);
    go(&mut window, PAGE);
    click(&mut window, &format!("browser/{ID}/add-extension"));
    assert!(has(&window, "extensions/ask/confirm"));
    asked(&calls);
    go(&mut window, "https://a.test/");
    assert!(!has(&window, "extensions/ask/confirm"));
    assert_eq!(asked(&calls), [("browser_extension_leave".into(), json!({}))]);
    go(&mut window, PAGE);
    assert!(!has(&window, "extensions/ask/confirm"));
}

#[test]
fn what_went_wrong_is_said_in_the_bar_that_asked() {
    let mut window = browser();
    let _calls = answered(&mut window, json!([]), &["browser_extension_fetch"]);
    go(&mut window, PAGE);
    click(&mut window, &format!("browser/{ID}/add-extension"));
    let said = crate::calls::web(&mut window.state).errors.get(ID).cloned();
    assert_eq!(said.as_deref(), Some("It said no"));
    assert_eq!(window.state.part::<Adding>().unwrap().error, None);
}

#[test]
fn a_pin_puts_the_icon_in_the_bar_and_the_menu_stays() {
    let mut window = browser();
    let list = json!([one(VAULT, "A vault", true), one(BLOCKER, "A blocker", false)]);
    let calls = answered(&mut window, list, &[]);
    let icon = |id: &str| format!("browser/{ID}/extension/{id}");
    assert!(has(&window, &icon(VAULT)) && !has(&window, &icon(BLOCKER)));
    let menu = format!("browser/{ID}/extensions");
    click(&mut window, &menu);
    click(&mut window, &format!("{}/pin", icon(BLOCKER)));
    let pin = json!({ "id": BLOCKER, "on": true });
    assert_eq!(asked(&calls), [("browser_extension_pin".into(), pin)]);
    assert!(window.state.menu(&menu).is_some());
}

#[test]
fn a_pinned_icon_opens_its_own() {
    let mut window = browser();
    let calls = answered(&mut window, json!([one(VAULT, "A vault", true)]), &[]);
    click(&mut window, &format!("browser/{ID}/extension/{VAULT}"));
    let clicked = json!({ "sessionId": ID, "id": VAULT });
    assert_eq!(asked(&calls), [("browser_extension_click".into(), clicked)]);
    assert_eq!(crate::calls::web(&mut window.state).popup_of.as_deref(), Some(VAULT));
}

#[test]
fn details_pins_and_removes_and_goes_with_its_extension() {
    let mut window = settings();
    let calls = answered(&mut window, json!([one(VAULT, "A vault", false)]), &[]);
    window.update(|app, _| app.part_mut::<Adding>().details = Some(VAULT.into()));
    settle(&mut window);
    let key = |what: &str| format!("extensions/{VAULT}/{what}");
    assert!(has(&window, &key("options")) && !has(&window, "extensions/paste"));
    click(&mut window, &key("pinned"));
    let pin = json!({ "id": VAULT, "on": true });
    assert_eq!(asked(&calls), [("browser_extension_pin".into(), pin)]);
    click(&mut window, &key("remove"));
    assert!(asked(&calls).is_empty());
    click(&mut window, &key("ask/confirm"));
    assert_eq!(
        asked(&calls),
        [("browser_extension_remove".into(), json!({ "id": VAULT }))]
    );
    window.update(|app, _| crate::calls::web(app).extensions.clear());
    settle(&mut window);
    assert!(has(&window, "extensions/paste"));
}

#[test]
fn an_extension_that_is_off_has_no_options_to_open() {
    let mut window = settings();
    let mut off = one(VAULT, "A vault", false);
    off["on"] = json!(false);
    let _calls = answered(&mut window, json!([off]), &[]);
    window.update(|app, _| app.part_mut::<Adding>().details = Some(VAULT.into()));
    settle(&mut window);
    assert!(has(&window, &format!("extensions/{VAULT}/store")));
    assert!(!has(&window, &format!("extensions/{VAULT}/options")));
}

#[test]
fn a_link_is_pasted_in_a_dialog_which_then_asks() {
    let mut window = settings();
    let calls = answered(&mut window, json!([]), &[]);
    click(&mut window, "extensions/paste");
    assert!(has(&window, "extensions/link"));
    window.update(|app, _| app.part_mut::<Adding>().link = TextEdit::new(PAGE));
    settle(&mut window);
    click(&mut window, "extensions/fetch");
    assert_eq!(
        asked(&calls),
        [("browser_extension_fetch".into(), json!({ "link": PAGE }))]
    );
    assert!(!has(&window, "extensions/link"));
    click(&mut window, "extensions/ask/confirm");
    assert_eq!(
        asked(&calls),
        [("browser_extension_add".into(), json!({ "token": "t" }))]
    );
    assert!(!window.state.part::<Adding>().unwrap().pasting);
    click(&mut window, "extensions/paste");
    assert_eq!(window.state.part::<Adding>().unwrap().link.text, "");
    click(&mut window, "extensions/cancel");
    assert!(!window.state.part::<Adding>().unwrap().pasting);
}

#[test]
fn what_went_wrong_with_a_link_is_said_in_its_dialog() {
    let mut window = settings();
    let _calls = answered(&mut window, json!([]), &["browser_extension_fetch"]);
    click(&mut window, "extensions/paste");
    window.update(|app, _| app.part_mut::<Adding>().link = TextEdit::new(PAGE));
    settle(&mut window);
    click(&mut window, "extensions/fetch");
    let adding = window.state.part::<Adding>().unwrap();
    assert_eq!((adding.pasting, adding.error.as_deref()), (true, Some("It said no")));
    assert!(has(&window, "extensions/link"));
}

#[test]
fn a_row_that_opens_a_page_does_from_anywhere_on_it() {
    let rows = [
        (false, "extensions/store".to_string()),
        (true, format!("extensions/{VAULT}/store")),
        (true, format!("extensions/{VAULT}/options")),
    ];
    for (details, key) in rows {
        for along in [0.02, 0.25, 0.5, 0.75, 0.98] {
            let mut window = settings();
            let _calls = answered(&mut window, json!([one(VAULT, "A vault", false)]), &[]);
            window.update(|app, _| app.part_mut::<Adding>().details = details.then(|| VAULT.into()));
            settle(&mut window);
            let all = window.elements();
            let [x, y, w, h] = all.iter().find(|e| e.key.as_deref() == Some(&key)).unwrap().rect;
            window.pointer_move(x + w * along, y + h / 2.0);
            window.pointer_down(x + w * along, y + h / 2.0);
            window.pointer_up(x + w * along, y + h / 2.0);
            settle(&mut window);
            assert_eq!(window.state.nav.settings, None, "{key} at {along}");
        }
    }
}

#[test]
fn a_switch_goes_back_where_it_was_refused() {
    let mut window = settings();
    let list = json!([one(VAULT, "A vault", false)]);
    let calls = answered(&mut window, list, &["browser_extension_set"]);
    let on = |window: &Runtime<App>| window.state.part::<crate::web::Web>().unwrap().extensions[0].on;
    window.click(&format!("extensions/{VAULT}/on"));
    settle(&mut window);
    assert!(on(&window), "read again");
    let flipped = json!({ "id": VAULT, "on": false });
    assert_eq!(asked(&calls)[0], ("browser_extension_set".into(), flipped));
    assert_eq!(
        window.state.part::<Adding>().unwrap().error.as_deref(),
        Some("It said no")
    );
}

/// With no page yet, a Browser view put up at once would be taken down again as
/// empty, and the store would open behind the chat.
#[test]
fn the_store_comes_up_under_settings_once_its_page_is_there() {
    for page in [Page::Task, Page::NewTask] {
        let mut window = settings();
        let _calls = answered(&mut window, json!([]), &[]);
        window.state.nav.page = page;
        window.state.nav.view = View::Chat;
        let (row, own) = match page {
            Page::Task => (ID, ID.to_string()),
            _ => (
                NEW_TASK_ROW,
                window.state.part::<NewTaskBrowser>().unwrap().id().to_string(),
            ),
        };
        tabs(&mut window, &own, json!([]));
        click(&mut window, "extensions/store");
        assert_eq!((window.state.nav.settings, window.state.nav.page), (None, page));
        assert_eq!(window.state.view_of(row), View::Chat, "{page:?}, no page yet");
        tabs(&mut window, &own, json!([{ "id": 1, "url": PAGE, "active": true }]));
        assert_eq!(window.state.view_of(row), View::Browser, "{page:?}");
    }
}
