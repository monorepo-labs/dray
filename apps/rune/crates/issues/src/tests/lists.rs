//! `hooks/useIssues.test.ts`: lists, picks, comments and panes.

use std::sync::mpsc::{Receiver, channel};

use dray_core::issues::{Issue, IssuePriority, IssueRef, IssueState, IssueTracker};
use serde_json::{Value, json};

use super::{Bench, detail, doing, done, full, issue, issue_at, no, offline, page, todo};
use crate::details::Spot;
use crate::model::{IssueName, IssuePatch, IssueQuery, IssueUnavailable};
use crate::{ISSUE_PAGE, NewIssue};
use dray_core::issues::IssueScope;

fn to(state: IssueState) -> IssuePatch {
    IssuePatch {
        state: Some(state),
        priority: None,
    }
}

fn level(priority: IssuePriority) -> IssuePatch {
    IssuePatch {
        state: None,
        priority: Some(priority),
    }
}

fn link(issue: &Issue) -> IssueRef {
    IssueRef {
        tracker: issue.tracker,
        id: issue.id.clone(),
        identifier: issue.identifier.clone(),
        title: issue.title.clone(),
        url: String::new(),
    }
}

impl Bench {
    fn update(&mut self, issue: &Issue, patch: IssuePatch) {
        let name = IssueName::from(issue);
        self.act(|flow| flow.update_issue(name, patch));
    }

    fn update_of(&mut self, id: &str) -> super::Call {
        self.next_where("update_issue", |a| a["id"] == id)
    }

    fn scope(&mut self, scope: IssueScope) {
        let query = IssueQuery {
            scope,
            ..self.page_now().query().clone()
        };
        self.act(|flow| flow.set_query(query));
    }

    fn listed(&mut self, issues: &[Issue]) {
        let call = self.list(false);
        self.ok(call, page(issues, None));
    }

    /// The issue's pane, its first read answered.
    fn pane() -> Bench {
        let mut bench = Bench::new();
        bench.show(1);
        let call = bench.next("get_issue");
        bench.ok(call, json!(detail(1, todo(), &[])));
        bench
    }

    fn show(&mut self, n: usize) {
        self.act(|flow| flow.show_pane(Spot::Task, vec![link(&issue(n))], true));
    }

    fn comments(&self, n: usize) -> Vec<&str> {
        let detail = self.data.pane(Spot::Task).detail(&format!("DRA-{n}"));
        let comments = &detail.expect("a body").comments;
        comments.iter().map(|c| c.body.as_str()).collect()
    }

    fn comment(&mut self, body: &str) -> Receiver<Result<(), IssueUnavailable>> {
        let (send, said) = channel();
        let body = body.to_string();
        self.act(|flow| flow.comment_issue((&issue(1)).into(), &body, Box::new(move |_, r| drop(send.send(r)))));
        said
    }
}

#[test]
fn a_pick_stays_up_while_another_issues_write_settles() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1), issue(2)]);
    bench.update(&issue(1), to(doing()));
    bench.update(&issue(2), to(doing()));
    let call = bench.update_of("id-1");
    bench.ok(call, json!(detail(1, doing(), &[])));
    // The tracker has not been told about the second pick yet.
    bench.listed(&[issue_at(1, doing()), issue(2)]);
    assert_eq!(bench.states(), ["DRA-1 Doing", "DRA-2 Doing"]);

    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(2, doing(), &[])));
    bench.listed(&[issue_at(1, doing()), issue_at(2, doing())]);
    assert_eq!(bench.states(), ["DRA-1 Doing", "DRA-2 Doing"]);
}

#[test]
fn a_pick_stays_up_over_a_refresh() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(doing()));
    bench.act(|flow| flow.refresh_page());
    bench.listed(&[issue(1)]);
    assert_eq!(bench.states(), ["DRA-1 Doing"]);
}

#[test]
fn a_failed_status_is_said_when_a_priority_was_picked_after_it() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(doing()));
    bench.update(&issue(1), level(IssuePriority::High));
    let call = bench.next("update_issue");
    assert_eq!(
        (&call.args["stateId"], &call.args["priority"]),
        (&json!("doing"), &Value::Null)
    );
    bench.fail(call, no());
    assert_eq!(bench.notices(), ["DRA-1: No."]);
    let call = bench.next("update_issue");
    assert_eq!(
        (&call.args["stateId"], &call.args["priority"]),
        (&Value::Null, &json!("high"))
    );
    bench.ok(call, json!(detail(1, todo(), &[])));
}

#[test]
fn a_failed_status_says_nothing_once_another_was_picked_over_it() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(done()));
    bench.update(&issue(1), to(doing()));
    let call = bench.next("update_issue");
    bench.fail(call, no());
    assert!(bench.notices().is_empty());
    assert_eq!(bench.states(), ["DRA-1 Doing"]);
    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(1, doing(), &[])));
}

#[test]
fn a_failed_pick_goes_back_to_what_the_tracker_last_said() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(done()));
    assert!(bench.states().is_empty());
    let call = bench.next("update_issue");
    bench.fail(call, offline());
    assert_eq!(bench.states(), ["DRA-1 Todo"]);
    assert_eq!(bench.notices(), ["DRA-1: Could not reach Linear."]);
}

#[test]
fn a_landed_pick_stays_up_when_the_read_behind_it_fails() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(doing()));
    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(1, doing(), &[])));
    let call = bench.list(false);
    bench.fail(call, offline());
    assert_eq!(bench.states(), ["DRA-1 Doing"]);
}

/// The page on `mine`, with Everything's list held too and up.
fn two_lists() -> (Bench, IssueQuery) {
    let mut bench = Bench::page("linear");
    let call = bench.list(false);
    bench.ok(call, full(1));
    let mine = bench.page_now().query().clone();
    bench.scope(IssueScope::All);
    let call = bench.list(false);
    bench.ok(call, full(201));
    bench.act(|flow| flow.load_more(false));
    (bench, mine)
}

#[test]
fn load_more_ends_when_the_reader_moves_to_a_list_already_held() {
    let (mut bench, mine) = two_lists();
    assert!(bench.page_now().list().loading_more());
    bench.act(|flow| flow.set_query(mine));
    assert!(!bench.page_now().list().loading_more());
    let call = bench.next("list_issues_page");
    bench.ok(call, page(&[issue(401)], None));
    let first: Vec<String> = (1..=ISSUE_PAGE).map(|n| format!("DRA-{n}")).collect();
    assert_eq!(bench.names(), first);
}

/// Not among React's tests.
#[test]
fn more_that_lands_after_the_page_closed_is_there_on_coming_back() {
    let mut bench = Bench::page("linear");
    let call = bench.list(false);
    bench.ok(call, full(1));
    bench.act(|flow| flow.load_more(false));
    bench.act(|flow| flow.data.page = None);
    let call = bench.next_where("list_issues_page", |a| a["after"] == "2");
    bench.ok(call, page(&[issue(401)], None));
    bench.act(|flow| flow.show_page(true));
    assert_eq!(bench.names().len(), ISSUE_PAGE + 1);
}

#[test]
fn a_page_that_failed_is_not_said_under_another_list() {
    let (mut bench, mine) = two_lists();
    let call = bench.next_where("list_issues_page", |a| a["after"] == "2");
    bench.fail(call, no());
    assert!(bench.page_now().list().more_failed().is_some());
    bench.act(|flow| flow.set_query(mine));
    assert!(bench.page_now().list().more_failed().is_none());
}

#[test]
fn the_spinner_ends_when_a_tracker_with_no_done_group_is_picked_mid_read() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.act(|flow| flow.want_settled());
    bench.list(true);
    assert!(bench.page_now().loading());
    bench.pick("github");
    bench.listed(&[]);
    assert!(!bench.page_now().loading());
}

#[test]
fn a_comment_is_read_again_when_only_a_read_from_before_it_came_back() {
    let mut bench = Bench::new();
    bench.show(1);
    let before = bench.next("get_issue");
    let posted = bench.comment("Hello");
    let call = bench.next("comment_issue");
    bench.ok(call, Value::Null);
    bench.ok(before, json!(detail(1, todo(), &[])));
    assert!(posted.try_recv().is_err());
    let call = bench.next("get_issue");
    bench.fail(call, offline());
    assert_eq!(posted.try_recv(), Ok(Ok(())));
    let call = bench.next("get_issue");
    bench.ok(call, json!(detail(1, todo(), &["Hello"])));
    assert_eq!(bench.comments(1), ["Hello"]);
}

#[test]
fn one_issues_failure_is_not_said_under_the_next() {
    let mut bench = Bench::new();
    bench.show(1);
    let call = bench.next("get_issue");
    bench.fail(call, no());
    assert!(bench.data.pane(Spot::Task).unavailable().is_some());
    bench.show(2);
    assert!(bench.data.pane(Spot::Task).unavailable().is_none());
}

#[test]
fn a_pick_leaves_another_trackers_issue_with_the_same_id_alone() {
    let of = |tracker, identifier: &str| Issue {
        tracker: IssueTracker::Plugin(tracker),
        identifier: identifier.into(),
        ..issue(1)
    };
    let (jira, trello) = (of("jira", "jira:WEB-1"), of("trello", "trello:1"));
    let mut bench = Bench::page("trello");
    bench.listed(std::slice::from_ref(&trello));
    bench.update(&jira, to(doing()));
    bench.update(&trello, level(IssuePriority::High));
    assert_eq!(bench.states(), ["trello:1 Todo"]);

    // Neither waits for the other.
    let answer = |issue: &Issue, state: IssueState| {
        let mut d = detail(1, state.clone(), &[]);
        d.issue = Issue { state, ..issue.clone() };
        json!(d)
    };
    let call = bench.next_where("update_issue", |a| a["identifier"] == "trello:1");
    bench.ok(call, answer(&trello, todo()));
    let call = bench.next("update_issue");
    bench.ok(call, answer(&jira, doing()));
    assert_eq!(bench.states(), ["trello:1 Todo"]);
}

#[test]
fn a_pick_that_lands_after_the_filter_changed_stays_on_the_rows_still_up() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.update(&issue(1), to(doing()));
    bench.scope(IssueScope::Created);
    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(1, doing(), &[])));
    assert_eq!(bench.states(), ["DRA-1 Doing"]);
}

#[test]
fn a_status_landing_after_a_comment_leaves_the_comment_up() {
    let mut bench = Bench::pane();
    bench.update(&issue(1), to(doing()));
    let write = bench.next("update_issue");
    let _posted = bench.comment("Looks right");
    let call = bench.next("comment_issue");
    bench.ok(call, Value::Null);
    let call = bench.next("get_issue");
    bench.ok(call, json!(detail(1, doing(), &["Looks right"])));
    bench.ok(write, json!(detail(1, doing(), &[])));
    assert_eq!(bench.comments(1), ["Looks right"]);
}

#[test]
fn an_issue_changed_from_the_list_opens_on_what_its_write_answered() {
    let mut bench = Bench::new();
    bench.update(&issue(1), to(doing()));
    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(1, doing(), &["Seen"])));
    bench.show(1);
    assert_eq!(bench.comments(1), ["Seen"]);
    assert!(bench.calls.is_empty());
}

#[test]
fn a_write_that_outlives_its_account_leaves_the_next_ones_issue_up() {
    let mut bench = Bench::pane();
    bench.update(&issue(1), to(doing()));
    bench.act(|flow| flow.data.forget());
    let mut theirs = detail(1, todo(), &[]);
    theirs.issue.id = "theirs".into();
    theirs.issue.title = "The next account's".into();
    let call = bench.next("get_issue");
    bench.ok(call, json!(theirs));
    let call = bench.next("update_issue");
    bench.ok(call, json!(detail(1, doing(), &[])));
    let detail = bench.data.pane(Spot::Task).detail("DRA-1").unwrap();
    assert_eq!(detail.issue.title, "The next account's");
}

// The rest is not among React's tests.

#[test]
fn typing_in_the_search_box_is_waited_out() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    for text in ["cr", "crash"] {
        let query = IssueQuery {
            text: Some(text.into()),
            ..bench.page_now().query().clone()
        };
        bench.act(|flow| flow.set_query(query));
        bench.tick(200);
    }
    let asked = |b: &Bench| b.calls.iter().filter(|c| c.cmd == "list_issues_page").count();
    assert_eq!(asked(&bench), 0);
    // The rows stay while the next answer is on its way.
    assert_eq!(bench.names(), ["DRA-1"]);
    assert!(bench.page_now().loading());
    bench.tick(100);
    assert_eq!(asked(&bench), 1);
    assert_eq!(bench.list(false).args["query"]["text"], "crash");
}

#[test]
fn another_tracker_drops_the_rows_in_the_same_step() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.pick("github");
    assert!(bench.names().is_empty());
    let list = bench.page_now().list();
    assert!(list.loading() && !list.loaded());
}

#[test]
fn a_hidden_page_reads_nothing_and_a_fresh_one_needs_no_read() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    bench.calls.clear();
    bench.act(|flow| flow.show_page(false));
    bench.act(|flow| flow.refresh_page());
    bench.tick(1);
    assert!(bench.calls.is_empty());
    bench.act(|flow| flow.show_page(true));
    bench.listed(&[issue(1), issue(2)]);
    bench.calls.clear();
    bench.act(|flow| flow.data.page = None);
    bench.act(|flow| flow.show_page(true));
    bench.tick(1);
    assert_eq!(bench.names(), ["DRA-1", "DRA-2"]);
    assert!(bench.calls.iter().all(|c| c.cmd == "list_issue_filters"));
}

#[test]
fn github_opens_on_what_involves_you_or_on_the_repository_last_picked() {
    let mut bench = Bench::page("github");
    let query = bench.page_now().query().clone();
    assert_eq!((query.scope, query.team_id.as_deref()), (IssueScope::Involved, None));
    bench.act(|flow| {
        flow.set_query(IssueQuery {
            team_id: Some("acme/web".into()),
            scope: IssueScope::Assigned,
            ..query
        })
    });
    assert_eq!(crate::issue_repo(&bench.prefs), Some("acme/web"));
    bench.act(|flow| (flow.data.page, flow.data.kept_query) = (None, None));
    bench.act(|flow| flow.show_page(true));
    let query = bench.page_now().query();
    assert_eq!(
        (query.scope, query.team_id.as_deref()),
        (IssueScope::Assigned, Some("acme/web"))
    );
}

#[test]
fn another_repositorys_labels_are_not_offered() {
    let mut bench = Bench::page("github");
    let call = bench.next("list_issue_filters");
    let label = json!({ "id": "l", "name": "bug", "color": "#ff0000" });
    let answer = json!({ "teams": [{ "id": "a", "name": "acme/web" }], "projects": [], "labels": [label], "issueTypes": [], "teamStates": {} });
    bench.ok(call, answer);
    let count = |b: &Bench| b.page_now().filters().map(|f| (f.teams.len(), f.labels.len()));
    assert_eq!(count(&bench), Some((1, 1)));
    let query = IssueQuery {
        team_id: Some("acme/web".into()),
        ..bench.page_now().query().clone()
    };
    bench.act(|flow| flow.set_query(query));
    assert_eq!(count(&bench), Some((1, 0)));
    let call = bench.next("list_issue_filters");
    assert_eq!(call.args, json!({ "tracker": "github", "repo": "acme/web" }));
}

#[test]
fn a_filed_issue_has_every_list_read_again() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    let (send, made) = channel();
    let new = NewIssue::default();
    bench.act(|flow| flow.create_issue(IssueTracker::Linear, &new, Box::new(move |_, r| drop(send.send(r)))));
    let call = bench.next("create_issue");
    assert_eq!(call.args["tracker"], "linear");
    bench.ok(call, json!(issue(2)));
    assert_eq!(made.try_recv().unwrap().unwrap().unwrap().identifier, "DRA-2");
    bench.listed(&[issue(1), issue(2)]);
    assert_eq!(bench.names(), ["DRA-1", "DRA-2"]);
}

/// Told it failed, the reader files it again and there are two.
#[test]
fn a_filed_issue_nobody_can_read_back_is_still_filed() {
    let mut bench = Bench::page("linear");
    bench.listed(&[issue(1)]);
    let (send, made) = channel();
    let new = NewIssue::default();
    bench.act(|flow| flow.create_issue(IssueTracker::Linear, &new, Box::new(move |_, r| drop(send.send(r)))));
    let call = bench.next("create_issue");
    bench.ok(call, json!({ "of": "another version" }));
    assert_eq!(made.try_recv().unwrap(), Ok(None));
    bench.listed(&[issue(1), issue(2)]);
    assert_eq!(bench.names(), ["DRA-1", "DRA-2"]);
}
