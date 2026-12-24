//! What the panel holds beside `ui_prs`: rows, buttons and the ends of turns.

use serde_json::Value;
use ui_base::snapshot::WAITING;
use ui_base::{Part, Reply, TabFacts, fixture};
use ui_prs::{MergeMethod, PrActing, PrData};

use super::*;
use crate::PrPanel;

const URL: &str = "https://github.com/o/r/pull/7";
const OTHER: &str = "https://github.com/o/r/pull/8";
const PARTS: &[&dyn Part] = &[&PrData, &PrPanel];

fn pr(url: &str, state: &str) -> Value {
    json!({
        "number": 7, "title": "t", "url": url, "state": state, "isDraft": false, "author": "ada",
        "baseRefName": "main", "headRefName": "feature", "headRefExists": true, "isCrossRepository": false,
        "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "reviewDecision": null, "checks": [],
        "comments": [], "additions": 1, "deletions": 1, "changedFiles": 1, "updatedAt": "2026-01-01T00:00:00Z",
    })
}

fn on() -> Option<Branch> {
    Some(("/r".into(), "feature".into()))
}

/// The task's panel on a branch that answers `prs`.
fn shown(prs: Reply) -> App {
    let mut app = App::with_parts(PARTS);
    app.replies(&[("prs_for_branch", prs)]);
    aim(&mut app, Seat::Task, on());
    app
}

fn task(app: &mut App) -> &mut SeatState {
    panel(app).seat_mut(Seat::Task)
}

#[test]
fn the_first_row_is_open_and_the_rest_are_shut() {
    let mut app = shown(Ok(json!([pr(URL, "OPEN"), pr(OTHER, "MERGED")])));
    let rows = &task(&mut app).rows;
    assert_eq!((rows[URL].collapsed, rows[OTHER].collapsed), (false, true));
}

#[test]
fn a_row_keeps_what_it_has_open_through_a_read_and_loses_it_with_the_row() {
    let mut app = shown(Ok(json!([pr(URL, "OPEN"), pr(OTHER, "OPEN")])));
    for url in [URL, OTHER] {
        let row = panel(&mut app).row_mut(Seat::Task, url);
        row.map(|row| row.comments.insert("c".into()));
    }
    app.answers(&[("prs_for_branch", json!([pr(OTHER, "OPEN")]))]);
    ui_prs::refresh_prs(&mut app, TASK_VIEW);
    let rows = &task(&mut app).rows;
    assert_eq!(rows.len(), 1);
    assert!(rows[OTHER].collapsed && rows[OTHER].comments.contains("c"));
}

#[test]
fn an_armed_delete_is_dropped_once_there_is_no_branch_to_delete() {
    let mut app = shown(Ok(json!([pr(URL, "MERGED")])));
    let arm = |app: &mut App| {
        if let Some(row) = panel(app).row_mut(Seat::Task, URL) {
            row.deleting = true;
        }
    };
    arm(&mut app);
    ui_prs::refresh_prs(&mut app, TASK_VIEW);
    assert!(task(&mut app).rows[URL].deleting);
    app.answers(&[("prs_for_branch", json!([pr(URL, "OPEN")]))]);
    ui_prs::refresh_prs(&mut app, TASK_VIEW);
    assert!(!task(&mut app).rows[URL].deleting);
}

#[test]
fn another_branch_starts_clean() {
    let mut app = shown(Ok(json!([pr(URL, "OPEN")])));
    task(&mut app).missing.still = true;
    app.replies(&[("prs_for_branch", WAITING)]);
    aim(&mut app, Seat::Task, Some(("/r".into(), "other".into())));
    let state = task(&mut app);
    assert!(state.rows.is_empty() && !state.missing.still);
}

#[test]
fn a_merge_turns_the_panel_to_it() {
    let mut app = shown(Ok(json!([pr(URL, "OPEN")])));
    app.replies(&[("merge_pr", WAITING)]);
    let merge = PrAction::Merge(MergeMethod::Squash);
    act(&mut app, Seat::Task, 7, merge, &mut Tx::default());
    assert_eq!(app.nav.panel, Some(PanelTab::Pull));
    let acting = PrActing {
        number: 7,
        action: merge,
    };
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).acting, Some(acting));
}

#[test]
fn a_recheck_that_finds_nothing_says_so_and_one_that_does_reads_again() {
    let mut app = App::with_parts(PARTS);
    app.replies(&[
        ("prs_for_branch", Err(json!({ "kind": "no_cli" }))),
        ("recheck_gh", Ok(json!(false))),
    ]);
    aim(&mut app, Seat::Task, on());
    recheck(&mut app, Seat::Task);
    assert!(task(&mut app).missing.still);
    app.answers(&[
        ("prs_for_branch", json!([pr(URL, "OPEN")])),
        ("recheck_gh", json!(true)),
    ]);
    recheck(&mut app, Seat::Task);
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).prs.len(), 1);
    assert!(!task(&mut app).missing.still);
}

#[test]
fn a_login_is_rechecked_with_the_forge_alone() {
    let mut app = shown(Err(json!({ "kind": "not_authenticated" })));
    app.answers(&[("prs_for_branch", json!([pr(URL, "OPEN")]))]);
    recheck(&mut app, Seat::Task);
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).prs.len(), 1);
}

/// An app on the fixture's running task, its branch answering no pull request.
fn beside_a_turn() -> App {
    let mut app = App::with_parts(PARTS);
    fixture::world(&mut app);
    (app.nav.session, app.nav.page) = (Some("working".into()), Page::Task);
    app.answers(&[
        ("prs_for_branch", json!([])),
        ("work_status", json!({ "branch": "feature" })),
    ]);
    look_turn(&mut app);
    look_head(&mut app);
    aim(&mut app, Seat::Task, on());
    app.answers(&[
        ("prs_for_branch", json!([pr(URL, "OPEN")])),
        ("work_status", json!({ "branch": "moved" })),
    ]);
    app
}

fn hear(app: &mut App, name: &str, payload: Value) {
    app.store.event(name, &payload);
    PrPanel.event(name, &payload, app, &mut Tx::default());
}

fn head(app: &App) -> Option<&str> {
    let cwd = &selected(app)?.cwd;
    app.part::<Panel>()?.head(cwd)
}

#[test]
fn a_turn_that_ends_with_the_tab_shut_still_finds_its_pull_request() {
    let mut app = beside_a_turn();
    assert!(ui_prs::prs(&app, TASK_VIEW).prs.is_empty());
    let done = json!({ "sessionId": "working", "status": "completed" });
    hear(&mut app, "session_status", done);
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).prs.len(), 1);
    assert_eq!(head(&app), Some("moved"));
}

#[test]
fn a_turn_that_ended_while_the_link_was_down_counts() {
    let mut app = beside_a_turn();
    app.store.event("live_state", &json!({}));
    let list = app.store.sessions.iter().map(|i| json!(i)).map(|mut i| {
        i["status"] = json!("completed");
        i
    });
    app.store.land_sessions(json!(list.collect::<Vec<_>>()));
    look_turn(&mut app);
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).prs.len(), 1);
}

#[test]
fn a_repo_that_moved_mid_turn_is_read_for_its_own_task_alone() {
    let mut app = beside_a_turn();
    let moved = |id: &str, pull: bool| {
        json!({
            "id": "e", "sessionId": id, "seq": 90, "ts": "2026-01-01T00:00:00Z",
            "payload": { "type": "repo_changed", "pullRequest": pull },
        })
    };
    hear(&mut app, "agent_event", moved("other", true));
    assert_eq!(head(&app), Some("feature"));
    hear(&mut app, "agent_event", moved("working", false));
    assert_eq!(head(&app), Some("moved"));
    assert!(ui_prs::prs(&app, TASK_VIEW).prs.is_empty());
    hear(&mut app, "agent_event", moved("working", true));
    assert_eq!(ui_prs::prs(&app, TASK_VIEW).prs.len(), 1);
}

#[test]
fn a_switch_to_an_idle_task_is_no_turn_ending() {
    let now = |id: &str, busy| Some((id.to_string(), busy));
    let mut panel = Panel::default();
    assert!(!panel.turn(now("a", false)) && !panel.turn(now("a", true)));
    assert!(!panel.turn(now("b", false)));
    assert!(!panel.turn(now("b", true)) && panel.turn(now("b", false)));
    assert!(!panel.turn(now("b", false)));
}

fn arm(app: &mut App, seat: Seat) {
    if let Some(row) = panel(app).row_mut(seat, URL) {
        row.deleting = true;
    }
}

#[test]
fn what_is_armed_stays_behind_another_tab_and_goes_with_the_task() {
    let mut app = shown(Ok(json!([pr(URL, "MERGED")])));
    seen(&mut app, Seat::Task, true);
    arm(&mut app, Seat::Task);
    seen(&mut app, Seat::Task, false);
    turned_to(&mut app, Page::Settings);
    turned_to(&mut app, Page::Task);
    assert!(task(&mut app).rows[URL].deleting);

    app.answers(&[("prs_for_branch", json!([]))]);
    aim(&mut app, Seat::Task, Some(("/r".into(), "other".into())));
    aim(&mut app, Seat::Task, on());
    assert!(!task(&mut app).rows[URL].deleting);

    arm(&mut app, Seat::Task);
    turned_to(&mut app, Page::Pulls);
    assert!(!task(&mut app).rows[URL].deleting);
}

#[test]
fn what_is_armed_goes_with_the_pull_request_the_page_shuts() {
    let mut app = App::with_parts(PARTS);
    app.nav.page = Page::Pulls;
    app.answers(&[("prs_for_branch", json!([pr(URL, "MERGED")]))]);
    let open = |app: &mut App, name| open_pull(app, name, ("/r".into(), "feature".into()));
    let armed = |app: &mut App| panel(app).seat(Seat::Page).rows[URL].deleting;
    open(&mut app, "/r#7");
    arm(&mut app, Seat::Page);
    // The next one mounts before the last unmounts, or after.
    open(&mut app, "/r#8");
    close_pull(&mut app, "/r#7");
    assert_eq!(panel(&mut app).pull, "/r#8");
    assert!(!armed(&mut app));

    arm(&mut app, Seat::Page);
    app.nav.page = Page::Settings;
    close_pull(&mut app, "/r#8");
    open(&mut app, "/r#8");
    assert!(armed(&mut app));

    app.nav.page = Page::Pulls;
    close_pull(&mut app, "/r#8");
    assert!(!armed(&mut app));
}

#[test]
fn the_tab_is_there_for_a_pull_request_or_a_missing_cli() {
    let mut app = beside_a_turn();
    let facts = |app: &App| app.panel_tab(PanelTab::Pull, "working");
    aim_here(&mut app);
    let one = TabFacts {
        count: None,
        leads: true,
        refreshing: Some(false),
    };
    assert_eq!(facts(&app), Some(one));
    assert_eq!(app.panel_tab(PanelTab::Pull, "other"), None);
    assert_eq!(app.panel_tab(PanelTab::Changes, "working"), None);

    app.answers(&[("prs_for_branch", json!([]))]);
    app.act(Action::RefreshPanel(PanelTab::Pull), &mut Tx::default());
    assert_eq!(facts(&app), None);

    app.replies(&[("prs_for_branch", Err(json!({ "kind": "no_cli" })))]);
    refresh(&mut app);
    assert_eq!(facts(&app), Some(TabFacts { leads: false, ..one }));

    app.replies(&[("prs_for_branch", WAITING)]);
    refresh(&mut app);
    assert_eq!(facts(&app).and_then(|f| f.refreshing), Some(true));
}

/// Points the panel at the selected task's branch, as the window's first draw does.
fn aim_here(app: &mut App) {
    let on = selected(app).and_then(|i| crate::branch_of(app, i));
    aim(app, Seat::Task, on);
}

#[test]
fn a_recheck_answers_the_branch_it_was_pressed_on() {
    let mut app = shown(Err(json!({ "kind": "no_cli" })));
    app.replies(&[
        ("prs_for_branch", Err(json!({ "kind": "no_cli" }))),
        ("recheck_gh", WAITING),
    ]);
    recheck(&mut app, Seat::Task);
    assert!(task(&mut app).missing.checking);
    aim(&mut app, Seat::Task, Some(("/r".into(), "other".into())));
    assert!(!task(&mut app).missing.checking);
}

#[test]
fn only_a_seat_on_screen_polls() {
    let mut app = shown(Ok(json!([pr(URL, "OPEN")])));
    seen(&mut app, Seat::Task, true);
    seen(&mut app, Seat::Task, true);
    seen(&mut app, Seat::Task, false);
    assert_eq!(panel(&mut app).seat(Seat::Task).drawn, 1);
    seen(&mut app, Seat::Task, false);
    assert_eq!(panel(&mut app).seat(Seat::Task).drawn, 0);
}
