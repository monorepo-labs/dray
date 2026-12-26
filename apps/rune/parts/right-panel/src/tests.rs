//! What the panel does on its own, driven through the app as the window drives it.

use rune::WheelEvent;
use ui_base::store::fixture::event_json;
use ui_base::{Value, fixture, json};

use super::*;

/// An open pull request on "working" and "idle".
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
        (tab == PanelTab::Pull && ["working", "idle"].contains(&session)).then_some(leads)
    }
}

fn app() -> App {
    let mut app = App::with_parts(&[&RightPanel, &Pulls, &ui_prs::PrData]);
    fixture::world(&mut app);
    app
}

/// Has the checkout's marks read, with one on "idle"'s branch.
fn marked(app: &mut App, mark: Value) {
    let mut own = json!({ "number": 7, "url": "https://github.com/o/r/pull/7", "headRefName": "fix",
        "isDraft": false, "state": "OPEN", "checksState": "CLEAR" });
    own.as_object_mut().unwrap().extend(mark.as_object().unwrap().clone());
    app.answers(&[("pr_marks", json!([own]))]);
    let watch = ui_prs::Watch {
        paths: vec![fixture::DRAY.into()],
        ..Default::default()
    };
    ui_prs::watch(app, watch);
    let mut item = serde_json::to_value(app.store.session("idle")).unwrap();
    item["branch"] = json!("fix");
    app.store.sessions.retain(|s| s.session_id != "idle");
    app.store.sessions.push(serde_json::from_value(item).unwrap());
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

/// The Issue tab, as the part that draws it answers for it.
struct Issue;

impl Part for Issue {
    fn id(&self) -> &'static str {
        "issue-panel"
    }

    fn panel_tab(&self, tab: PanelTab, _: &str, _: &App) -> Option<ui_base::TabFacts> {
        (tab == PanelTab::Issue).then(Default::default)
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        if let Action::ShowIssue { issue, .. } = action {
            app.part_mut::<Vec<String>>().push(issue.identifier.clone());
        }
        false
    }
}

#[test]
fn an_issue_shown_opens_its_tab_and_reaches_the_part_that_draws_it() {
    let mut app = App::with_parts(&[&RightPanel, &Issue]);
    fixture::world(&mut app);
    open(&mut app, "idle", &[], None);
    let issue = serde_json::from_value(
        json!({ "tracker": "github", "id": "1", "identifier": "o/r#1", "title": "One",
        "url": "https://github.com/o/r/issues/1" }),
    );
    let session = "idle".to_string();
    act(
        &mut app,
        Action::ShowIssue {
            session,
            issue: issue.unwrap(),
        },
    );
    assert_eq!(app.nav.panel, Some(PanelTab::Issue));
    assert_eq!(app.part::<Vec<String>>().unwrap(), &["o/r#1"]);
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
    app.answers(&[("get_session_page", page)]);
    app.read_older("idle");
    assert_eq!(app.store.chats["idle"].older_before, Some(40));
    settle(&mut app);
    assert!(app.part::<State>().unwrap().todos.is_some());
    assert_eq!(app.nav.panel, None);
}

#[test]
fn a_list_ticked_before_its_turn_is_whole_opens_nothing() {
    let mut app = app();
    let said = json!({ "type": "assistant_text", "text": "on it" });
    open(&mut app, "idle", &[said], Some(100));
    live(&mut app, "idle", 5, list(&["a", "b"]));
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
fn leaving_the_task_takes_the_attachment_list_back_to_its_start_and_settings_does_not() {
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
    app.nav.settings = Some("general");
    settle(&mut app);
    app.nav.settings = None;
    act(&mut app, Action::Go(Page::Settings));
    assert_eq!(app.nav.panel, Some(PanelTab::More), "it only covers the panel");
    act(&mut app, Action::Go(Page::Task));
    assert_eq!(shown(&app), 14);
    assert!(app.part::<State>().unwrap().attachments.open.is_some());
    act(&mut app, Action::Go(Page::Issues));
    act(&mut app, Action::Go(Page::Task));
    assert_eq!(shown(&app), 10);
    assert_eq!(app.part::<State>().unwrap().attachments.open, None);
}

#[test]
fn the_toggle_stands_only_where_there_is_a_panel() {
    let mut app = app();
    assert!(titlebar::end(&app).is_none(), "no task open");
    open(&mut app, "idle", &[], None);
    assert!(titlebar::end(&app).is_some());
    for page in [Page::NewTask, Page::Settings, Page::Issues] {
        act(&mut app, Action::Go(page));
        assert!(titlebar::end(&app).is_none(), "{page:?}");
    }
}

#[test]
fn more_stays_while_an_ended_shell_is_open_in_it() {
    let mut app = app();
    let shell = json!({ "type": "tool_call_started", "callId": "s1", "name": "Bash", "toolType": "shell",
        "input": { "command": "pnpm dev", "run_in_background": true }, "rawInput": null, "title": null });
    let answer = json!({ "type": "tool_call_completed", "callId": "s1", "result": { "text": "", "isError": false,
        "structured": null, "exitCode": null, "durationMs": null, "images": [] } });
    open(&mut app, "idle", &[shell], None);
    let state = |kind: &str, more: Value| {
        let mut payload = json!({ "type": kind, "agentId": "t1" });
        payload
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        payload
    };
    let started = state(
        "subagent_started",
        json!({ "label": "local_bash", "description": "Serve", "prompt": null }),
    );
    let ended = state(
        "subagent_completed",
        json!({ "status": "completed", "summary": null, "usage": null }),
    );
    for (seq, own, payload) in [(1, true, started), (2, false, answer), (3, true, ended)] {
        let mut event = event_json("idle", &format!("run-{seq}"), seq, payload);
        if own {
            event["subagent"] = json!({ "id": "s1", "label": null });
        }
        app.store.event("agent_event", &event);
    }
    settle(&mut app);
    assert!(
        !drawn(&app, "idle").contains(&PanelTab::More),
        "ended, so it is not listed"
    );
    app.runs.expanded = Some("s1".into());
    assert!(drawn(&app, "idle").contains(&PanelTab::More));
}

#[test]
fn a_swipe_over_a_bots_panel_steps_it_once_and_a_scroll_never_does() {
    use rune::GesturePhase::{Began, Ended, Moved};
    let mut app = app();
    open(&mut app, "bot-chat", &[list(&["a"])], None);
    act(&mut app, Action::Panel(Some(PanelTab::Tasks)));
    let mut gesture = |moves: [(f32, f32); 3]| {
        let mut one = |phase, (dx, dy)| {
            let e = WheelEvent::new(dx, dy).phase(phase).precise(true);
            frame::swipe(&mut app, e, &mut Tx::default())
        };
        one(Began, (0.0, 0.0));
        let ours = moves.map(|by| one(Moved, by));
        one(Ended, (0.0, 0.0));
        settle(&mut app);
        (ours, app.nav.panel.unwrap())
    };
    let drift = [(-2.0, 9.0), (-40.0, 9.0), (-40.0, 0.0)];
    assert_eq!(gesture(drift), ([false; 3], PanelTab::Tasks));
    let across = [(-9.0, 2.0), (-40.0, 9.0), (-90.0, 0.0)];
    assert_eq!(gesture(across), ([true; 3], PanelTab::More));
}

/// The checkout moved to the pull request's branch after the task was made.
#[test]
fn a_pull_request_is_looked_up_by_the_branch_git_is_on() {
    let mut app = app();
    marked(&mut app, json!({}));
    let idle = app.store.sessions.iter_mut().find(|i| i.session_id == "idle").unwrap();
    idle.branch = Some("main".into());
    let cwd = idle.cwd.clone();
    open(&mut app, "idle", &[], None);
    assert!(titlebar::face(&app, "idle").is_none());
    app.answers(&[("work_status", json!({ "dirty": 0, "branch": "fix" }))]);
    ui_prs::read_work(&mut app, &cwd);
    assert_eq!(titlebar::face(&app, "idle").unwrap().number, 7);
}

#[test]
fn a_pull_request_stands_in_for_the_toggle_and_opens_on_itself() {
    let mut app = app();
    marked(&mut app, json!({}));
    open(&mut app, "site", &[], None);
    assert!(titlebar::face(&app, "site").is_none(), "none on its branch");
    open(&mut app, "idle", &[], None);
    assert_eq!(titlebar::face(&app, "idle").unwrap().number, 7);
    titlebar::open_pull(&mut app);
    assert!(is_open(&app));
    let picked = |app: &App| app.part::<State>().unwrap().picks.get("idle").copied();
    assert_eq!(picked(&app), Some(PanelTab::Pull));
    pick(&mut app, PanelTab::Changes);
    titlebar::open_pull(&mut app);
    assert!(!is_open(&app));
    assert_eq!(picked(&app), Some(PanelTab::Changes), "shutting it picks nothing");
}

/// The `files` part, with [`FILE`] in front.
struct Front;

const FILE: &str = "/r/NOTES.md";

impl Part for Front {
    fn id(&self) -> &'static str {
        "files"
    }

    fn files_shown(&self, app: &App) -> Option<(String, String)> {
        (app.nav.view == View::Files).then(|| ("idle".into(), "/r".into()))
    }
}

#[test]
fn a_document_in_front_puts_its_save_and_its_mode_in_the_titlebar() {
    let mut app = App::with_parts(&[&RightPanel, &Front]);
    fixture::world(&mut app);
    app.nav.page = Page::Task;
    app.nav.session = Some("idle".into());
    app.nav.view = View::Files;
    app.store.files.open("idle", FILE, None);
    let store = ui_docs::files_key("idle");
    ui_docs::sync_doc(&mut app, &store, FILE, "one");
    ui_docs::edit(&mut app, &store, FILE).unwrap().replace_text("two");
    let view = |app: &App, _: &mut rune::Cx<App>| rune::row().children(titlebar::end(app));
    let mut rt = rune::Runtime::new(app, view, (600.0, 40.0), rune::Env::new(true, 1.0));
    let mut names = |view| {
        rt.update(move |app, _| app.nav.view = view);
        (0..10).for_each(|_| _ = rt.frame(0.1));
        let labels = rt.elements().into_iter().filter_map(|e| e.label);
        let known = ["Save", "Read", "Edit", "Toggle panel"];
        labels.filter(|l| known.contains(&l.as_str())).collect::<Vec<_>>()
    };
    assert_eq!(names(View::Files), ["Save", "Read", "Edit", "Toggle panel"]);
    assert_eq!(names(View::Chat), ["Toggle panel"]);
}

#[test]
fn a_pull_request_the_panel_cannot_read_still_stands_in() {
    let mut app = App::with_parts(&[&RightPanel, &ui_prs::PrData]);
    fixture::world(&mut app);
    marked(&mut app, json!({}));
    open(&mut app, "idle", &[], None);
    assert!(app.panel_tab(PanelTab::Pull, "idle").is_none());
    assert_eq!(titlebar::face(&app, "idle").unwrap().number, 7);
}

#[test]
fn a_block_that_takes_its_own_wheel_scrolls_and_leaves_the_tab_alone() {
    use rune::GesturePhase::{Began, Moved};
    use rune::{Cx, Env, Runtime, ScrollSpec, col, el, row};
    fn view(_: &App, _: &mut Cx<App>) -> El {
        let own = |_: &mut App, e: WheelEvent, tx: &mut Tx| {
            let across = e.dx.abs() > e.dy.abs();
            if across {
                tx.forward_wheel_to("block");
            }
            across
        };
        let wide = el().key("wide").size(900.0, 40.0);
        let block = row().key("block").w_full().scroll_x().on_wheel(own).child(wide);
        let list = col().size(300.0, 300.0).scroll(ScrollSpec::default()).child(block);
        list.on_wheel(frame::swipe)
    }
    let mut app = app();
    open(&mut app, "bot-chat", &[list(&["a"])], None);
    act(&mut app, Action::Panel(Some(PanelTab::Tasks)));
    let mut rt = Runtime::new(app, view, (300.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for (phase, dx) in [(Began, 0.0), (Moved, -20.0), (Moved, -40.0), (Moved, -40.0)] {
        let e = WheelEvent::new(dx, 0.0).at(50.0, 20.0).phase(phase);
        rt.wheel_event(e.precise(true));
        rt.frame(0.016);
    }
    let wide = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("wide"));
    assert!(wide.expect("drawn").rect[0] < 0.0);
    settle(&mut rt.state);
    assert_eq!(rt.state.nav.panel, Some(PanelTab::Tasks));
}
