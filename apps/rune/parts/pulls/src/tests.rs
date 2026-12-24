//! The page's behaviour against a server that answers from a table and keeps
//! what it was asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ui_base::rune::{TextEdit, Tx};
use ui_base::store::fixture::session_json;
use ui_base::{Action, App, Page, PanelTab, Part, Place, Reply, Value, Wire, fixture, json, offscreen};

use crate::inbox::InboxRow;
use crate::{Pulls, State, data, page, reads, start, state};

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

const URL: &str = "https://github.com/acme/dray/pull/412";

/// The app on the page, and every call made since.
fn app(own: &[(&str, Reply)]) -> (App, Asked) {
    let mut app = App::with_parts(&[&Pulls]);
    fixture::world(&mut app);
    let mut projects = serde_json::to_value(&app.store.projects).expect("projects");
    projects[0]["remote"] = json!("github.com/acme/dray");
    app.store.land_projects(projects);
    app.prefs.set(data::SCOPE, "all");
    let asked = answer(&mut app, own);
    reads::opened(&mut app);
    (app, asked)
}

fn answer(app: &mut App, own: &[(&str, Reply)]) -> Asked {
    let read = |text| serde_json::from_str::<Value>(text).expect("valid JSON");
    let mut replies = HashMap::from([
        ("pr_search", Ok(read(include_str!("../fixtures/search.json")))),
        ("prs_for_branch", Ok(read(include_str!("../fixtures/branch.json")))),
        ("repo_checkouts", Ok(json!({ "github.com/acme/dray": fixture::DRAY }))),
        ("list_session_index_items", Ok(json!([]))),
        ("list_models", Ok(json!([]))),
        (
            "start_pr_session",
            Ok(session_json("new", "New", "2026-01-01T12:00:00Z", json!({}))),
        ),
    ]);
    replies.extend(own.iter().cloned());
    let asked = Asked::default();
    let answers = replies.into_iter().map(|(cmd, reply)| {
        let (asked, cmd) = (asked.clone(), cmd.to_string());
        let name = cmd.clone();
        let answer = move |args: &Value| {
            asked.lock().expect("one thread").push((cmd.clone(), args.clone()));
            reply.clone()
        };
        (name, Arc::new(answer) as _)
    });
    app.fixture_wire(Wire::fixture(answers.collect()));
    asked
}

fn calls(asked: &Asked, cmd: &str) -> Vec<Value> {
    let all = asked.lock().expect("one thread");
    all.iter()
        .filter(|(c, _)| c == cmd)
        .map(|(_, args)| args.clone())
        .collect()
}

fn row(app: &App, number: u64) -> InboxRow {
    let mut rows = data::listing(app).rows.into_iter();
    rows.find(|r| r.mark.number == number).expect("a row")
}

/// The pane open on #412, with words written and a comment ticked.
fn picked(app: &mut App) {
    let row = row(app, 412);
    reads::pick(app, Some(row));
    *start::draft_mut(app, URL) = TextEdit::new("Look again.");
    app.act(Action::PickComments(vec!["c1".into()]), &mut Tx::default());
}

#[test]
fn a_start_sends_the_prompt_and_clears_the_box() {
    let (mut app, asked) = app(&[]);
    picked(&mut app);
    start::start(&mut app);
    let sent = calls(&asked, "start_pr_session").remove(0);
    assert_eq!(sent["cwd"], fixture::DRAY);
    assert_eq!(
        sent["prHead"],
        json!({ "branch": "sidebar-jump", "repo": "github.com/acme/dray" })
    );
    assert_eq!(sent["prNumber"], 412);
    assert_eq!(sent["bot"], "bot");
    assert_eq!(sent["permissionMode"], "auto");
    let prompt = sent["prompt"].as_str().expect("words");
    assert!(prompt.contains("Look again.") && prompt.contains("still jumps"));
    let state = state(&app);
    assert!(state.drafts[URL].text.is_empty() && state.pane.ticked.is_empty() && !state.pane.starting);
    assert!(app.store.session("new").is_some());
}

#[test]
fn a_plain_task_names_no_bot() {
    let (mut app, asked) = app(&[]);
    app.prefs.set("dray.prStartMode", "task");
    picked(&mut app);
    start::start(&mut app);
    assert_eq!(calls(&asked, "start_pr_session")[0]["bot"], Value::Null);
}

#[test]
fn a_failed_start_keeps_the_words_and_ticks() {
    let (mut app, _) = app(&[("start_pr_session", Err(json!("no space left")))]);
    picked(&mut app);
    start::start(&mut app);
    let pane = &state(&app).pane;
    assert_eq!(pane.error.as_deref(), Some("no space left"));
    assert_eq!(pane.ticked.len(), 1);
    assert_eq!(state(&app).drafts[URL].text, "Look again.");
    assert!(start::can_start(&app, &row(&app, 412)));
}

#[test]
fn an_older_server_is_named_rather_than_its_error() {
    let (mut app, _) = app(&[("start_pr_session", Err(json!("unknown command: start_pr_session")))]);
    picked(&mut app);
    start::start(&mut app);
    let said = state(&app).pane.error.clone().expect("an error");
    assert!(said.ends_with("needs an update"), "{said}");
}

#[test]
fn a_retry_of_a_lost_start_asks_after_the_first() {
    let lost = [("start_pr_session", Err(json!("connection lost")))];
    let retry = |found: Value| {
        let (mut app, first) = app(&lost);
        picked(&mut app);
        start::start(&mut app);
        Pulls.connected(&mut app);
        let id = calls(&first, "start_pr_session")[0]["sessionId"].clone();
        let asked = answer(&mut app, &[("get_session_by_id", Ok(found))]);
        start::start(&mut app);
        assert_eq!(calls(&asked, "get_session_by_id")[0]["sessionId"], id);
        let again: Vec<_> = calls(&asked, "start_pr_session")
            .iter()
            .map(|s| s["sessionId"].clone())
            .collect();
        (app, id, again)
    };
    // It never landed, so the same id is safe to use.
    let (_, id, again) = retry(Value::Null);
    assert_eq!(again, [id]);
    // It did, so nothing more is sent.
    let (app, _, again) = retry(json!({ "events": [{ "payload": { "type": "user_message" } }] }));
    assert!(again.is_empty() && state(&app).drafts[URL].text.is_empty());
    // It is still on its way.
    // The second is too new to have written its prompt, whatever its status.
    for status in ["in_progress", "idle"] {
        let (app, _, again) = retry(json!({ "status": status, "events": [] }));
        assert!(again.is_empty());
        let said = state(&app).pane.error.as_deref();
        assert_eq!(said, Some("The task is still starting. Try again in a moment."));
    }
}

#[test]
fn a_refused_start_is_sent_again_as_a_new_one() {
    let (mut app, asked) = app(&[("start_pr_session", Err(json!("bad branch")))]);
    picked(&mut app);
    start::start(&mut app);
    start::start(&mut app);
    let sent = calls(&asked, "start_pr_session");
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0]["sessionId"], sent[1]["sessionId"]);
}

#[test]
fn a_repo_with_no_checkout_is_cloned_first() {
    let made = json!([{ "path": "/home/ada/dray/dray", "name": "dray", "space": null, "lastSelected": "", "remote": "github.com/acme/dray" }]);
    let (mut app, asked) = app(&[("repo_checkouts", Ok(json!({}))), ("clone_github_repo", Ok(made))]);
    app.store.land_projects(json!([]));
    picked(&mut app);
    start::start(&mut app);
    assert_eq!(calls(&asked, "clone_github_repo")[0]["slug"], "acme/dray");
    assert_eq!(calls(&asked, "start_pr_session")[0]["cwd"], "/home/ada/dray/dray");
    assert!(state(&app).pane.cloning.is_none());
}

#[test]
fn a_clone_that_fails_says_where_it_was_going() {
    let refused = ("clone_github_repo", Err(json!("no access")));
    let (mut app, asked) = app(&[("repo_checkouts", Ok(json!({}))), refused]);
    app.store.land_projects(json!([]));
    picked(&mut app);
    start::start(&mut app);
    let said = state(&app).pane.error.as_deref();
    assert_eq!(said, Some("Could not clone acme/dray into ~/dray: no access"));
    assert!(calls(&asked, "start_pr_session").is_empty());
}

#[test]
fn a_clones_progress_is_gits_last_line() {
    let (mut app, _) = app(&[]);
    picked(&mut app);
    app.part_mut::<State>().pane.cloning = Some(("acme/dray".into(), String::new()));
    let mut hear = |slug: &str, line: &str| {
        start::clone_progress(&mut app, &json!({ "slug": slug, "line": line }));
        state(&app).pane.cloning.clone().expect("cloning").1
    };
    assert_eq!(hear("acme/dray", "Cloning into '/x'..."), "");
    assert_eq!(hear("acme/other", "Receiving objects: 9%"), "");
    assert_eq!(hear("acme/dray", "Receiving objects: 41%"), "Receiving objects: 41%");
}

#[test]
fn a_forks_pull_request_starts_nothing() {
    let (mut app, asked) = app(&[]);
    let fork = row(&app, 398);
    reads::pick(&mut app, Some(fork));
    start::start(&mut app);
    assert!(calls(&asked, "start_pr_session").is_empty());
}

#[test]
fn the_panel_key_puts_back_the_one_last_open() {
    let (mut app, _) = app(&[]);
    let open = |app: &App| data::listing(app).picked.map(|p| p.mark.number);
    page::toggle_pane(&mut app);
    assert_eq!(open(&app), Some(412));
    let other = row(&app, 409);
    reads::pick(&mut app, Some(other));
    page::toggle_pane(&mut app);
    assert_eq!(open(&app), None);
    page::toggle_pane(&mut app);
    assert_eq!(open(&app), Some(409));
}

#[test]
fn picking_another_starts_the_pane_afresh_and_keeps_its_words() {
    let (mut app, _) = app(&[]);
    picked(&mut app);
    let other = row(&app, 409);
    reads::pick(&mut app, Some(other));
    assert!(state(&app).pane.ticked.is_empty());
    assert_eq!(state(&app).drafts[URL].text, "Look again.");
}

#[test]
fn a_search_held_fresh_is_not_asked_again() {
    let (mut app, asked) = app(&[]);
    reads::sync(&mut app);
    assert_eq!(calls(&asked, "pr_search").len(), 1);
    reads::refresh(&mut app);
    assert_eq!(calls(&asked, "pr_search").len(), 2);
}

#[test]
fn a_failed_refresh_keeps_the_rows() {
    let (mut app, _) = app(&[]);
    let before = data::listing(&app).rows.len();
    answer(
        &mut app,
        &[("pr_search", Err(json!({ "kind": "other", "detail": "rate limited" })))],
    );
    reads::refresh(&mut app);
    let after = data::listing(&app);
    assert_eq!(after.rows.len(), before);
    assert_eq!(after.errors.len(), 1);
}

#[test]
fn all_reads_each_projects_marks_once() {
    let marks = json!([{
        "number": 7, "url": "https://github.com/acme/dray/pull/7", "headRefName": "x", "isDraft": false,
        "state": "OPEN", "checksState": "CLEAR", "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
    }]);
    let (mut app, asked) = app(&[("pr_marks", Ok(marks))]);
    app.prefs.set(data::PEOPLE, "all");
    reads::sync(&mut app);
    let first = calls(&asked, "pr_marks");
    assert!(first.iter().all(|a| a["listing"] == true));
    reads::sync(&mut app);
    assert_eq!(calls(&asked, "pr_marks").len(), first.len());
}

/// One of the marks `pr_marks` answers with, on branch `sidebar-jump`.
fn mark(over: Value) -> Value {
    let mut mark = json!({
        "number": 412, "url": URL, "headRefName": "sidebar-jump", "isDraft": false,
        "state": "OPEN", "checksState": "CLEAR", "mergeable": null, "mergeStateStatus": null, "reviewDecision": null,
        "listing": {
            "title": "Keep the sidebar still", "author": "ada", "createdAt": "", "updatedAt": "2026-01-01T00:00:00Z",
            "additions": 1, "deletions": 1, "commentCount": 0, "labels": [], "isCrossRepository": false,
            "viewerDidAuthor": true, "reviewRequested": false,
        },
    });
    for (key, value) in over.as_object().expect("fields") {
        mark[key] = value.clone();
    }
    mark
}

/// The page on All, with `marks` in every repo.
fn on_all(marks: Reply) -> (App, Asked) {
    let (mut app, _) = app(&[]);
    app.prefs.set(data::PEOPLE, "all");
    app.store.projects.truncate(1);
    app.store.sessions.clear();
    let asked = answer(&mut app, &[("pr_marks", marks)]);
    reads::sync(&mut app);
    (app, asked)
}

fn hear(app: &mut App, name: &str, payload: Value) {
    Pulls.event(name, &payload, app, &mut Tx::default());
}

#[test]
fn a_filter_flipped_back_asks_for_its_checkouts_again() {
    let (mut app, asked) = app(&[]);
    app.prefs.set(data::OWNER, "acme");
    answer(
        &mut app,
        &[(
            "pr_search",
            Ok(json!({ "viewer": "ada", "orgs": [], "prs": [], "failed": [] })),
        )],
    );
    reads::sync(&mut app);
    app.prefs.set(data::OWNER, Value::Null);
    let again = answer(&mut app, &[]);
    reads::sync(&mut app);
    let first = calls(&asked, "repo_checkouts");
    assert!(!first.is_empty());
    assert_eq!(calls(&again, "repo_checkouts"), first);
}

#[test]
fn an_agents_pull_request_is_read_at_once() {
    let (mut app, asked) = on_all(Ok(json!([])));
    assert_eq!(calls(&asked, "pr_marks").len(), 1);
    app.store.sessions.push(
        serde_json::from_value(session_json(
            "s",
            "S",
            "2026-01-01T00:00:00Z",
            json!({ "projectPath": fixture::DRAY }),
        ))
        .expect("a session"),
    );
    let said = |of: bool| json!({ "sessionId": "s", "payload": { "type": "repo_changed", "pullRequest": of } });
    hear(&mut app, "agent_event", said(false));
    assert_eq!(calls(&asked, "pr_marks").len(), 1);
    hear(&mut app, "agent_event", said(true));
    assert_eq!(calls(&asked, "pr_marks").len(), 2);
}

#[test]
fn the_open_tasks_turn_ending_reads_the_list() {
    let (mut app, asked) = on_all(Ok(json!([])));
    app.nav.session = Some("s".into());
    let mut status = |id: &str, status: &str| {
        hear(&mut app, "session_status", json!({ "sessionId": id, "status": status }));
        calls(&asked, "pr_marks").len()
    };
    // Marking an old turn read is no turn ending.
    assert_eq!(status("s", "idle"), 1);
    status("other", "in_progress");
    assert_eq!(status("other", "completed"), 1);
    status("s", "in_progress");
    assert_eq!(status("s", "completed"), 2);
}

#[test]
fn a_cli_gone_after_a_good_read_waits_out_the_poll() {
    let (mut app, _) = on_all(Ok(json!([mark(json!({}))])));
    app.now += 60_000;
    answer(&mut app, &[("pr_marks", Err(json!({ "kind": "no_cli" })))]);
    reads::refresh(&mut app);
    assert_eq!(reads::mark_due(&app, fixture::DRAY), Some(app.now + 29_000));
}

#[test]
fn coming_back_leaves_a_failed_repo_to_its_back_off() {
    let failed = Err(json!({ "kind": "other", "detail": "rate limited" }));
    let (mut app, asked) = on_all(failed);
    app.now += 5_000;
    reads::returned(&mut app);
    assert_eq!(calls(&asked, "pr_marks").len(), 1);
    // The server back is news, though.
    Pulls.connected(&mut app);
    assert_eq!(calls(&asked, "pr_marks").len(), 2);
}

#[test]
fn coming_back_reads_what_can_have_moved() {
    let (mut app, asked) = on_all(Ok(json!([mark(json!({}))])));
    reads::returned(&mut app);
    assert_eq!(calls(&asked, "pr_marks").len(), 1);
    app.now += 30_000;
    reads::returned(&mut app);
    assert_eq!(calls(&asked, "pr_marks").len(), 2);
}

#[test]
fn a_mark_that_moved_reads_the_pane_again() {
    let (mut app, _) = on_all(Ok(json!([mark(json!({}))])));
    let row = row(&app, 412);
    reads::pick(&mut app, Some(row));
    let same = answer(&mut app, &[("pr_marks", Ok(json!([mark(json!({}))])))]);
    reads::refresh(&mut app);
    assert!(calls(&same, "prs_for_branch").is_empty());
    let moved = mark(json!({ "checksState": "RUNNING" }));
    let asked = answer(&mut app, &[("pr_marks", Ok(json!([moved])))]);
    reads::refresh(&mut app);
    assert_eq!(calls(&asked, "prs_for_branch").len(), 1);
}

#[test]
fn a_pane_that_disagrees_reads_its_repo_once() {
    let merged = mark(json!({ "mergeStateStatus": "DIRTY" }));
    let (mut app, _) = on_all(Ok(json!([merged.clone()])));
    let row = row(&app, 412);
    // The answer still disagrees, and that must not have the two ask each other for ever.
    let asked = answer(&mut app, &[("pr_marks", Ok(json!([merged])))]);
    reads::pick(&mut app, Some(row));
    assert_eq!(calls(&asked, "prs_for_branch").len(), 1);
    assert_eq!(calls(&asked, "pr_marks").len(), 1);
}

#[test]
fn a_refresh_that_outlives_its_scope_stops_the_spinner() {
    let (mut app, _) = on_all(Ok(json!([mark(json!({}))])));
    // Another checkout of the repo, from a scope since switched away from.
    let read = app.part_mut::<State>().marks.remove(fixture::DRAY).expect("read");
    let state = app.part_mut::<State>();
    state.marks.insert("/home/ada/elsewhere".into(), read);
    state.refreshing.insert("/home/ada/elsewhere".into());
    assert!(data::listing(&app).loading);
    reads::refresh(&mut app);
    assert!(!data::listing(&app).loading);
}

#[test]
fn a_late_answer_leaves_a_reopened_pane_alone() {
    let (mut app, _) = app(&[]);
    picked(&mut app);
    let first = state(&app).pane.id;
    let row = row(&app, 412);
    reads::pick(&mut app, None);
    reads::pick(&mut app, Some(row));
    assert_ne!(state(&app).pane.id, first);
}

#[test]
fn the_latest_task_seeds_the_picks_once() {
    let (mut app, _) = app(&[]);
    let on = json!({ "projectPath": fixture::DRAY, "cwd": fixture::DRAY, "branch": "sidebar-jump" });
    let task = session_json("task", "Task", "2026-01-01T00:00:00Z", on);
    app.store
        .sessions
        .push(serde_json::from_value(task).expect("a session"));
    picked(&mut app);
    let row = row(&app, 412);
    let id = data::sessions_for(&app, &row)[0].session_id.clone();
    assert_eq!(state(&app).pane.seeded.as_ref(), Some(&id));
    let before = start::picks(&app);
    let mut all = app
        .store
        .sessions
        .iter_mut()
        .chain(app.store.settled.iter_mut().flatten());
    let task = all.find(|i| i.session_id == id).expect("held");
    task.fast = !task.fast;
    start::seed(&mut app);
    assert_eq!(start::picks(&app), before);
}

#[test]
fn a_picked_agent_has_its_models_read_each_time() {
    let (mut app, asked) = app(&[]);
    app.prefs.set("dray.prStartMode", "task");
    picked(&mut app);
    let before = calls(&asked, "list_models").len();
    let mut pick = start::picks(&app);
    pick.fast = true;
    app.nav.page = ui_base::Page::Pulls;
    app.act(Action::PickStartModel(pick.clone()), &mut Tx::default());
    assert_eq!(calls(&asked, "list_models").len(), before + 1);
    assert_eq!(start::picks(&app), pick);
}

#[test]
fn a_missing_cli_keeps_the_pane_beside_its_card() {
    let (mut app, _) = on_all(Ok(json!([mark(json!({}))])));
    let row = row(&app, 412);
    reads::pick(&mut app, Some(row));
    app.part_mut::<State>().marks.clear();
    answer(&mut app, &[("pr_marks", Err(json!({ "kind": "no_cli" })))]);
    reads::refresh(&mut app);
    let listing = data::listing(&app);
    assert!(listing.missing.is_some() && listing.picked.is_some());
}

mod marks {
    use super::*;
    use crate::prs::{PullRequest, mark_disagrees, same_mark};
    use ui_base::dray_core::github::PrMark;

    fn of(over: Value) -> PrMark {
        serde_json::from_value(mark(over)).expect("a mark")
    }

    fn pull(over: Value) -> PullRequest {
        let mut pull = json!({ "number": 412, "state": "OPEN", "checks": [] });
        for (key, value) in over.as_object().expect("fields") {
            pull[key] = value.clone();
        }
        serde_json::from_value(pull).expect("a pull request")
    }

    #[test]
    fn agree_on_every_field_a_row_reads() {
        let mark = of(json!({}));
        assert!(same_mark(Some(&mark), Some(&mark)));
        for moved in [
            json!({ "checksState": "RUNNING" }),
            json!({ "mergeStateStatus": "BLOCKED" }),
            json!({ "reviewDecision": "CHANGES_REQUESTED" }),
        ] {
            assert!(!same_mark(Some(&mark), Some(&of(moved))));
        }
        assert!(!same_mark(Some(&mark), None));
        assert!(same_mark(None, None));
    }

    #[test]
    fn disagree_with_the_pane_on_the_fields_both_carry() {
        let mark = of(json!({}));
        assert!(!mark_disagrees(Some(&mark), &[pull(json!({}))]));
        for moved in [
            json!({ "state": "MERGED" }),
            json!({ "mergeStateStatus": "BLOCKED" }),
            json!({ "isDraft": true }),
        ] {
            assert!(mark_disagrees(Some(&mark), &[pull(moved)]));
        }
        assert!(mark_disagrees(Some(&mark), &[]));
        assert!(mark_disagrees(None, &[pull(json!({}))]));
        assert!(!mark_disagrees(None, &[pull(json!({ "state": "CLOSED" }))]));
    }

    #[test]
    fn disagree_on_checks_only_where_a_reader_sees_it() {
        let checks = |state: &str| pull(json!({ "checks": [{ "state": state }] }));
        let says = |mark: &str, pane: &str| mark_disagrees(Some(&of(json!({ "checksState": mark }))), &[checks(pane)]);
        assert!(!says("RUNNING", "pending") && says("RUNNING", "success"));
        assert!(!says("FAILING", "failure") && says("FAILING", "success"));
        assert!(!says("CLEAR", "pending") && says("CLEAR", "failure"));
    }

    #[test]
    fn tie_on_the_newest_of_two_open() {
        let both = [
            pull(json!({ "number": 412, "updatedAt": "2026-01-01T00:00:00Z" })),
            pull(json!({ "number": 9, "updatedAt": "2026-01-02T00:00:00Z" })),
        ];
        assert!(mark_disagrees(Some(&of(json!({}))), &both));
        assert!(!mark_disagrees(Some(&of(json!({ "number": 9 }))), &both));
    }
}

#[test]
fn the_list_comes_back_where_it_was_and_the_panel_follows_the_pick() {
    let (mut app, _) = app(&[]);
    app.nav.page = Page::Pulls;
    app.stage((860.0, 200.0), |app| match app.nav.page {
        Page::Pulls => app.draw(Place::Page(Page::Pulls)).expect("the page"),
        _ => ui_base::rune::col(),
    });
    let mut window = offscreen(app);
    let go = |window: &mut ui_base::rune::Runtime<App>, page| {
        window.update(move |app, tx| {
            app.nav.page = page;
            Pulls.frame(0.0, app, tx);
        });
        for _ in 0..5 {
            window.frame(0.02);
        }
    };
    go(&mut window, Page::Pulls);
    window.update(|app, tx| {
        tx.scroll_to_y(page::LIST, 40.0);
        let row = row(app, 412);
        reads::pick(app, Some(row));
    });
    go(&mut window, Page::Pulls);
    assert_eq!(window.state.nav.panel, Some(PanelTab::Pull));
    assert!(window.state.draw(Place::Detail(Page::Pulls)).is_some());
    for page in [Page::NewTask, Page::Pulls] {
        go(&mut window, page);
    }
    assert_eq!(window.scroll_offset_f64(page::LIST), Some((0.0, 40.0)));

    window.update(|app, tx| app.act(Action::Panel(None), tx));
    go(&mut window, Page::Pulls);
    assert!(state(&window.state).picked.is_none());
    assert_eq!(window.state.nav.panel, None);
}
