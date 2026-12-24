//! What the panel does on its own, driven through the app as the window drives it.

use ui_base::store::fixture::event_json;
use ui_base::{Value, fixture, json};

use super::*;

/// A pull request on "working", open.
struct Pulls;

impl Part for Pulls {
    fn id(&self) -> &'static str {
        "pulls"
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, _: &App) -> Option<ui_base::TabFacts> {
        let leads = ui_base::TabFacts {
            leads: true,
            ..Default::default()
        };
        (tab == PanelTab::Pull && session == "working").then_some(leads)
    }
}

fn app() -> App {
    let mut app = App::with_parts(&[&RightPanel, &Pulls]);
    fixture::world(&mut app);
    app
}

/// Opens `id` on a log of `payloads`, with older turns before byte `older`.
fn open(app: &mut App, id: &str, payloads: &[Value], older: Option<u64>) {
    let mut item = serde_json::to_value(app.store.session(id)).unwrap();
    let event = |(i, p): (usize, &Value)| event_json(id, &format!("{id}-{i}"), i as u64, p.clone());
    item["events"] = payloads.iter().enumerate().map(event).collect();
    item["olderBefore"] = json!(older);
    app.answers(&[("get_session_by_id", item), ("mark_session_read", Value::Null)]);
    app.open(id);
    settle(app);
}

fn act(app: &mut App, action: Action) {
    app.act(action, &mut Tx::default());
    settle(app);
}

fn view(app: &mut App, view: View) {
    app.nav.view = view;
    settle(app);
}

fn list(items: &[&str]) -> Value {
    let todos: Vec<_> = items
        .iter()
        .map(|t| json!({ "content": t, "status": "pending" }))
        .collect();
    json!({ "type": "tool_call_started", "callId": "t", "name": "TodoWrite", "toolType": "other",
        "input": { "todos": todos }, "rawInput": null, "title": null })
}

fn live(app: &mut App, id: &str, seq: u64, payload: Value) {
    let event = event_json(id, &format!("live-{seq}"), seq, payload);
    app.store.event("agent_event", &event);
    settle(app);
}

fn drawn(app: &App, id: &str) -> Vec<PanelTab> {
    tabs::tabs(app, app.part::<State>().unwrap(), id)
}

#[test]
fn it_is_shut_until_opened_and_each_session_keeps_its_own() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    assert_eq!(app.nav.panel, None);
    act(&mut app, Action::Panel(Some(PanelTab::Changes)));
    assert_eq!(app.nav.panel, Some(PanelTab::Changes));
    open(&mut app, "site", &[], None);
    assert_eq!(app.nav.panel, None);
    app.open("idle");
    settle(&mut app);
    assert_eq!(app.nav.panel, Some(PanelTab::Changes));
}

#[test]
fn an_open_pull_request_leads_until_the_reader_picks() {
    let mut app = app();
    open(&mut app, "working", &[], None);
    toggle(&mut app);
    settle(&mut app);
    assert_eq!(drawn(&app, "working"), [PanelTab::Pull, PanelTab::Changes]);
    assert_eq!(app.nav.panel, Some(PanelTab::Pull));
    pick(&mut app, PanelTab::Changes);
    settle(&mut app);
    assert_eq!(app.nav.panel, Some(PanelTab::Changes));
    // A pick naming a tab that is gone falls back, and is not forgotten.
    pick(&mut app, PanelTab::Docs);
    settle(&mut app);
    assert_eq!(app.nav.panel, Some(PanelTab::Pull));
}

#[test]
fn a_bots_chat_has_tasks_in_place_of_its_changes() {
    let mut app = app();
    open(&mut app, "bot-chat", &[list(&["a"])], None);
    assert_eq!(drawn(&app, "bot-chat"), [PanelTab::Tasks, PanelTab::More]);
    toggle(&mut app);
    settle(&mut app);
    assert_eq!(app.nav.panel, Some(PanelTab::Tasks));
    assert_eq!(app.nav.panel_foot, frame::FOOT);
}

#[test]
fn stepping_wraps_and_opens_a_shut_panel_on_its_first_tab() {
    let mut app = app();
    open(&mut app, "working", &[list(&["a"])], None);
    let mut at = |by| {
        step(&mut app, by);
        settle(&mut app);
        app.nav.panel.unwrap()
    };
    assert_eq!(at(-1), PanelTab::Pull, "shut, so either way opens the first");
    assert_eq!(at(-1), PanelTab::More);
    assert_eq!(at(1), PanelTab::Pull);
    assert_eq!(at(1), PanelTab::Changes);
}

#[test]
fn a_new_task_list_opens_more_and_a_tick_does_not() {
    let mut app = app();
    open(&mut app, "idle", &[list(&["a", "b"])], None);
    assert_eq!(app.nav.panel, None, "the first reading is no news");
    live(&mut app, "idle", 5, list(&["a", "b", "c"]));
    assert_eq!(app.nav.panel, None, "nor is a step added");
    live(&mut app, "idle", 6, list(&["x", "y"]));
    assert_eq!(app.nav.panel, Some(PanelTab::More));
}

#[test]
fn older_turns_landing_open_nothing() {
    let mut app = app();
    open(&mut app, "idle", &[], Some(100));
    let older = event_json("idle", "old", 0, list(&["a"]));
    let page = json!({ "events": [older], "olderBefore": 40 });
    app.store.land_older("idle", Ok(page));
    settle(&mut app);
    assert!(app.part::<State>().unwrap().todos.is_some());
    assert_eq!(app.nav.panel, None);
}

#[test]
fn a_full_width_view_borrows_the_panels_room() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    act(&mut app, Action::Panel(Some(PanelTab::Changes)));
    view(&mut app, View::Browser);
    assert_eq!(app.nav.panel, None);
    view(&mut app, View::Files);
    assert_eq!(app.nav.panel, None);
    view(&mut app, View::Chat);
    assert_eq!(app.nav.panel, Some(PanelTab::Changes));

    // Opened by hand beside the page, then shut by hand: no longer the view's.
    view(&mut app, View::Browser);
    toggle(&mut app);
    toggle(&mut app);
    view(&mut app, View::Chat);
    assert_eq!(app.nav.panel, None);
}

#[test]
fn a_page_puts_the_panel_away_and_keeps_it() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    act(&mut app, Action::Panel(Some(PanelTab::Changes)));
    act(&mut app, Action::Go(Page::Issues));
    assert_eq!(app.nav.panel, None);
    act(&mut app, Action::Panel(Some(PanelTab::Issue)));
    assert_eq!(app.nav.panel, Some(PanelTab::Issue), "the page's own row");
    act(&mut app, Action::Go(Page::Task));
    assert_eq!(app.nav.panel, Some(PanelTab::Changes));
}

#[test]
fn a_group_shares_one_panel_and_leaves_each_session_its_last_state() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    act(&mut app, Action::Panel(Some(PanelTab::Changes)));
    app.nav.group = Some("g".into());
    settle(&mut app);
    assert!(app.nav.panel.is_some(), "it takes the session's own");
    open(&mut app, "site", &[], None);
    assert!(app.nav.panel.is_some(), "whichever pane has focus");
    act(&mut app, Action::Panel(None));
    app.nav.group = None;
    settle(&mut app);
    assert_eq!(app.nav.panel, None);
    app.open("idle");
    settle(&mut app);
    assert!(app.nav.panel.is_some());
}

#[test]
fn a_plan_outlives_its_card() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    let ask = json!({ "type": "permission_requested", "requestId": "p", "toolUseId": "p",
        "toolName": "exit_plan_mode", "input": { "plan": "# Do it" }, "options": [] });
    live(&mut app, "idle", 5, ask);
    let answered = json!({ "type": "permission_decided", "requestId": "p", "toolUseId": "p",
        "behavior": "allow", "label": "Approve" });
    live(&mut app, "idle", 6, answered);
    assert!(drawn(&app, "idle").contains(&PanelTab::Plan));
    assert_eq!(app.part::<State>().unwrap().plans["idle"], "# Do it");
}

#[test]
fn a_plan_is_kept_whatever_covers_the_chat() {
    let mut app = app();
    open(&mut app, "idle", &[], None);
    view(&mut app, View::Files);
    let ask = json!({ "type": "permission_requested", "requestId": "p", "toolUseId": "p",
        "toolName": "ExitPlanMode", "input": { "plan": "# Do it" }, "options": [] });
    live(&mut app, "idle", 5, ask);
    assert!(drawn(&app, "idle").contains(&PanelTab::Plan));
}

#[test]
fn leaving_the_task_takes_the_attachment_list_back_to_its_start() {
    let mut app = app();
    let sent = |i: u32| {
        let image = json!({ "path": format!("/shots/{i}.png"), "url": null, "mimeType": "image/png" });
        json!({ "type": "user_message", "text": "", "images": [image] })
    };
    open(&mut app, "idle", &(0..14).map(sent).collect::<Vec<_>>(), None);
    act(&mut app, Action::Panel(Some(PanelTab::More)));
    let shown = |app: &App| app.part::<State>().unwrap().attachments.list().visible.len();
    assert_eq!(shown(&app), 10);
    attachments::load_more(&mut app, &mut Tx::default());
    assert_eq!(shown(&app), 14);
    app.part_mut::<State>().attachments.open = Some("/shots/3.png".into());
    act(&mut app, Action::Go(Page::Issues));
    act(&mut app, Action::Go(Page::Task));
    assert_eq!(shown(&app), 10);
    assert_eq!(app.part::<State>().unwrap().attachments.open, None);
}

#[test]
fn the_toggle_stands_only_where_there_is_a_panel() {
    let mut app = app();
    assert!(frame::toggle_button(&app).is_none(), "no task open");
    open(&mut app, "idle", &[], None);
    assert!(frame::toggle_button(&app).is_some());
    for page in [Page::NewTask, Page::Settings, Page::Issues] {
        act(&mut app, Action::Go(page));
        assert!(frame::toggle_button(&app).is_none(), "{page:?}");
    }
}
