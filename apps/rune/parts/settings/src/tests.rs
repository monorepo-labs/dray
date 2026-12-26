use serde_json::json;

use super::*;

static PARTS: &[&dyn Part] = &[&Settings];

fn app() -> App {
    let mut app = App::with_parts(PARTS);
    app.answers(&[
        ("analytics_setting", json!({ "enabled": true, "locked": false })),
        ("prompt_suggestions", json!(true)),
        ("set_prompt_suggestions", json!(false)),
        ("list_open_apps", json!([])),
        ("chromium_status", json!({ "state": "absent" })),
        ("chromium_remove", json!(null)),
    ]);
    app
}

fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
}

fn escape(app: &mut App) -> bool {
    let key: KeyEvent = Key::Escape.into();
    Settings.key(&key, app, &mut Tx::default())
}

#[test]
fn it_closes_onto_what_was_there() {
    let mut app = app();
    app.nav.page = Page::Pulls;
    act(&mut app, Action::OpenSettings("about"));
    assert!(app.nav.settings_open());
    assert!(escape(&mut app));
    assert!(!app.nav.settings_open());
    assert_eq!(app.nav.page, Page::Pulls);
    assert!(!escape(&mut app), "closed, Escape is anyone's");
}

#[test]
fn opened_as_a_page_it_closes_onto_the_task() {
    let mut app = app();
    app.nav.page = Page::Settings;
    app.nav.session = Some("a".into());
    escape(&mut app);
    assert_eq!(app.nav.page, Page::Task);

    app.nav.page = Page::Settings;
    app.nav.session = None;
    escape(&mut app);
    assert_eq!(app.nav.page, Page::NewTask);
}

#[test]
fn a_tab_reads_what_it_draws_and_no_other() {
    let mut app = app();
    act(&mut app, Action::OpenSettings("composer"));
    assert_eq!(state(&app).suggestions, Some(true));
    assert_eq!(state(&app).analytics, None);
    pick(&mut app, "about");
    let analytics = Analytics {
        enabled: true,
        locked: false,
    };
    assert_eq!(state(&app).analytics, Some(analytics));
}

#[test]
fn leaving_a_tab_takes_its_questions_back() {
    let mut app = app();
    act(&mut app, Action::OpenSettings("about"));
    app.part_mut::<State>().channel = Some("beta");
    app.part_mut::<State>().removing = true;
    pick(&mut app, "integrations");
    assert_eq!(state(&app).channel, None);
    assert!(!state(&app).removing);
}

/// The browser's commands are the app's own, so a server refuses them.
#[test]
fn a_browser_nobody_answers_for_has_no_row() {
    let mut app = app();
    app.answers(&[]);
    act(&mut app, Action::OpenSettings("integrations"));
    assert!(!ui_base::Engine::here(&app));
    assert!(
        ui_open_with::apps(&app).is_none(),
        "unread, so nothing is said of editors"
    );
}

#[test]
fn picking_the_tab_already_up_keeps_what_it_asked() {
    let mut app = app();
    act(&mut app, Action::OpenSettings("about"));
    app.part_mut::<State>().channel = Some("beta");
    pick(&mut app, "about");
    assert_eq!(state(&app).channel, Some("beta"));
    assert!(state(&app).analytics.is_some());
}

#[test]
fn every_tab_leads_with_this_parts_cards() {
    let mut app = app();
    act(&mut app, Action::OpenSettings("appearance"));
    for (tab, cards) in [
        ("appearance", 3),
        ("composer", 1),
        ("integrations", 1),
        ("about", 4),
        ("servers", 0),
    ] {
        assert_eq!(page::cards(&app, tab).len(), cards, "{tab}");
    }
}

#[test]
fn moving_channel_tells_the_server() {
    let mut app = app();
    let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = told.clone();
    app.answer_with(&["set_dray_beta"], move |_, args| {
        heard.lock().unwrap().push(args.clone());
        Ok(json!(null))
    });
    app.part_mut::<State>().channel = Some("beta");
    about::move_channel(&mut app, &mut Tx::default());
    assert_eq!(app.prefs.str("ade.updateChannel"), Some("beta"));
    assert_eq!(*told.lock().unwrap(), [json!({ "on": true })]);
}
