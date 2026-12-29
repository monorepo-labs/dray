//! `lib/issuePages.test.ts` and `lib/issueServer.test.ts`.

use std::sync::mpsc::{Receiver, channel};

use dray_core::issues::{Issue, IssuePriority, IssueStateKind, IssueTracker};
use serde_json::{Value, json};

use super::{Bench, issue, issue_at, login, names, no, offline, page, rows, state, view};
use crate::model::{IssuePage, IssueQuery, IssueUnavailable, tracker_of_id};
use crate::pages::{PageRead, join_pages};
use crate::{FINISHING_UPDATE, group_issues, trackers_on_issues};

fn query(tracker: &str) -> IssueQuery {
    IssueQuery {
        tracker: tracker_of_id(tracker),
        ..IssueQuery::default()
    }
}

fn kind(n: usize, kind: IssueStateKind) -> Issue {
    issue_at(n, state("s", "s", kind))
}

fn priority(n: usize, priority: IssuePriority) -> Issue {
    Issue { priority, ..issue(n) }
}

fn day(n: usize, day: u32) -> Issue {
    Issue {
        created_at: format!("2026-01-{day:02}T00:00:00Z"),
        ..issue(n)
    }
}

#[test]
fn a_later_row_lands_in_its_own_group() {
    let joined = join_pages(
        &rows(vec![kind(1, IssueStateKind::Started), issue(2)]),
        rows(vec![
            kind(3, IssueStateKind::Started),
            kind(4, IssueStateKind::Backlog),
            issue(5),
        ]),
        &query("jira"),
    );
    let groups = group_issues(&joined);
    let got: Vec<_> = groups.iter().map(|g| (g.kind, names(&g.issues))).collect();
    assert_eq!(
        got,
        [
            (IssueStateKind::Started, vec!["DRA-1", "DRA-3"]),
            (IssueStateKind::Unstarted, vec!["DRA-2", "DRA-5"]),
            (IssueStateKind::Backlog, vec!["DRA-4"]),
        ]
    );
}

#[test]
fn an_issue_two_pages_hold_is_one_row() {
    let joined = join_pages(
        &rows(vec![issue(1), issue(2)]),
        rows(vec![issue(2), issue(3)]),
        &query("github"),
    );
    assert_eq!(names(&joined), ["DRA-1", "DRA-2", "DRA-3"]);
}

#[test]
fn linears_open_rows_go_by_priority_and_its_finished_ones_as_they_came() {
    let held = rows(vec![priority(1, IssuePriority::High), priority(2, IssuePriority::Low)]);
    let more = rows(vec![
        priority(3, IssuePriority::Urgent),
        priority(4, IssuePriority::Low),
    ]);
    let open = join_pages(&held, more.clone(), &query("linear"));
    assert_eq!(names(&open), ["DRA-3", "DRA-1", "DRA-2", "DRA-4"]);
    let settled = IssueQuery {
        settled: true,
        ..query("linear")
    };
    assert_eq!(
        names(&join_pages(&held, more, &settled)),
        ["DRA-1", "DRA-2", "DRA-3", "DRA-4"]
    );
}

#[test]
fn several_gitlab_hosts_pages_go_back_newest_first() {
    let joined = join_pages(
        &rows(vec![day(1, 9), day(2, 2)]),
        rows(vec![day(3, 5)]),
        &query("gitlab"),
    );
    assert_eq!(names(&joined), ["DRA-1", "DRA-3", "DRA-2"]);
}

fn reading(bench: &mut Bench, depth: usize) -> Receiver<PageRead> {
    let (send, read) = channel();
    bench.act(|flow| flow.read_issues(query("github"), depth, Box::new(move |_, page| drop(send.send(page)))));
    read
}

fn hundred(from: usize) -> Value {
    let issues: Vec<Issue> = (from..from + 100).map(issue).collect();
    page(&issues, Some(&(from + 100).to_string()))
}

#[test]
fn reads_as_deep_as_the_list_already_was() {
    let mut bench = Bench::new();
    let read = reading(&mut bench, 250);
    for (from, after) in [(0, Value::Null), (100, json!("100")), (200, json!("200"))] {
        let call = bench.next("list_issues_page");
        assert_eq!(call.args["after"], after);
        assert_eq!(call.args["limit"], 100);
        bench.ok(call, hundred(from));
    }
    let held: IssuePage = read.try_recv().unwrap().unwrap();
    assert_eq!(held.issues.len(), 300);

    let (send, read) = channel();
    bench.act(|flow| flow.read_more(query("github"), held, Box::new(move |_, page| drop(send.send(page)))));
    let call = bench.next("list_issues_page");
    bench.ok(call, hundred(300));
    let more = read.try_recv().unwrap().unwrap();
    assert_eq!((more.issues.len(), more.tail.next.as_deref()), (400, Some("400")));
}

#[test]
fn falls_back_to_the_plain_list_on_a_server_from_before_pages() {
    let mut bench = Bench::new();
    let read = reading(&mut bench, 100);
    let call = bench.next("list_issues_page");
    bench.fail(call, json!("unknown command: list_issues_page"));
    let call = bench.next("list_issues");
    bench.ok(call, json!([issue(1)]));
    let got = read.try_recv().unwrap().unwrap();
    assert_eq!((names(&got.issues), got.tail.next), (vec!["DRA-1"], None));
    assert!(got.tail.missing.is_empty());
}

#[test]
fn a_trackers_own_failure_passes_through() {
    let mut bench = Bench::new();
    let read = reading(&mut bench, 100);
    let call = bench.next("list_issues_page");
    bench.fail(call, json!({ "kind": "not_connected" }));
    assert_eq!(read.try_recv().unwrap(), Err(IssueUnavailable::NotConnected));
    assert!(bench.calls.is_empty());
}

/// Not among React's, which draws whatever it is sent.
#[test]
fn a_row_this_build_cant_spell_costs_only_itself() {
    let mut bench = Bench::new();
    let read = reading(&mut bench, 100);
    let call = bench.next("list_issues_page");
    let answer = json!({ "issues": [{ "id": "odd" }, issue(1)], "next": null, "missing": ["acme: 404"] });
    bench.ok(call, answer);
    let got = read.try_recv().unwrap().unwrap();
    assert_eq!(
        (names(&got.issues), got.tail.missing),
        (vec!["DRA-1"], vec!["acme: 404".to_string()])
    );
}

/// What the server before tracker plugins answers `get_integrations` with, whole.
fn before() -> crate::IntegrationsView {
    view(json!({ "linear": null, "github": login("github") }))
}

#[test]
fn an_older_server_is_an_update_under_way() {
    let mut bench = Bench::new();
    let (send, said) = channel();
    bench.act(|flow| flow.call_issues("create_issue", json!({}), move |_, reply| drop(send.send(reply))));
    let call = bench.next("create_issue");
    bench.fail(call, json!("unknown command create_issue"));
    assert_eq!(said.try_recv().unwrap(), Err(json!(FINISHING_UPDATE)));
}

#[test]
fn an_issue_commands_own_failure_passes_through() {
    let mut bench = Bench::new();
    let (send, said) = channel();
    bench.act(|flow| flow.call_issues("comment_issue", json!({}), move |_, reply| drop(send.send(reply))));
    let call = bench.next("comment_issue");
    bench.fail(call, offline());
    assert_eq!(said.try_recv().unwrap(), Err(offline()));
}

fn putting(bench: &mut Bench, answer: Value) -> Result<crate::IntegrationsView, IssueUnavailable> {
    let (send, got) = channel();
    bench.act(|flow| {
        let done = Box::new(move |_: &mut crate::flow::Flow, v| drop(send.send(v)));
        flow.put_on_issues(IssueTracker::Github, before(), done);
    });
    let call = bench.next("set_issue_tracker");
    assert_eq!(call.args, json!({ "tracker": "github", "on": true }));
    bench.fail(call, answer);
    got.try_recv().unwrap()
}

#[test]
fn an_older_server_has_github_on_the_page_once_signed_in() {
    let got = putting(&mut Bench::new(), json!("unknown command set_issue_tracker")).unwrap();
    let on: Vec<_> = trackers_on_issues(Some(&got)).iter().map(|t| t.id).collect();
    assert_eq!(on, [IssueTracker::Github]);
}

#[test]
fn putting_a_tracker_on_passes_its_failure_through() {
    let mut bench = Bench::new();
    assert_eq!(
        putting(&mut bench, offline()),
        Err(IssueUnavailable::Offline(String::new()))
    );
    assert_eq!(putting(&mut bench, no()), Err(IssueUnavailable::Other("No.".into())));
}
