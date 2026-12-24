//! The page's behaviour against a server that answers from a table and keeps
//! what it was asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ui_base::rune::{TextEdit, Tx};
use ui_base::store::fixture::session_json;
use ui_base::{Action, App, Part, Reply, Value, Wire, fixture, json};

use crate::inbox::InboxRow;
use crate::{Pulls, State, data, page, reads, start, state};

type Asked = Arc<Mutex<Vec<(String, Value)>>>;

const URL: &str = "https://github.com/acme/dray/pull/412";

/// The app on the page, and every call made since.
fn app(own: &[(&str, Reply)]) -> (App, Asked) {
    let mut app = App::with_parts(&[&Pulls]);
    fixture::world(&mut app);
    app.store.projects[0].remote = Some("github.com/acme/dray".into());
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
    assert!(state.drafts.is_empty() && state.pane.ticked.is_empty() && !state.pane.starting);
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
    assert!(again.is_empty() && state(&app).drafts.is_empty());
    // It is still on its way.
    let (app, _, again) = retry(json!({ "status": "in_progress", "events": [] }));
    assert!(again.is_empty());
    let said = state(&app).pane.error.as_deref();
    assert_eq!(said, Some("The task is still starting. Try again in a moment."));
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
    app.store.projects.clear();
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
    app.store.projects.clear();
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
