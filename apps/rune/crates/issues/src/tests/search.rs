//! The `#` menu, beside `hooks/useIssues.test.ts`'s one case of it.

use dray_core::issues::{Issue, IssueTracker};
use serde_json::{Value, json};

use super::{Bench, full, issue, names, page};
use crate::{ISSUE_PAGE, IssueQuery, RepoOf, SearchFor};

fn linear(text: &str) -> SearchFor {
    SearchFor {
        text: Some(text.into()),
        tracker: IssueTracker::Linear,
        repo: RepoOf::Nowhere,
    }
}

fn github(repo: RepoOf) -> SearchFor {
    SearchFor {
        text: Some(String::new()),
        tracker: IssueTracker::Github,
        repo,
    }
}

#[test]
fn hash_reads_a_list_as_deep_as_the_page_has_it() {
    let mut bench = Bench::page("linear");
    // What # asks for too.
    let query = IssueQuery {
        text: None,
        ..bench.page_now().query().clone()
    };
    bench.calls.clear();
    bench.act(|flow| flow.set_query(query));
    let call = bench.list(false);
    bench.ok(call, full(1));
    bench.act(|flow| flow.load_more(false));
    let call = bench.next_where("list_issues_page", |a| a["after"] == "2");
    bench.ok(call, page(&[issue(500)], None));
    assert_eq!(bench.names().len(), ISSUE_PAGE + 1);

    bench.tick(61_000);
    bench.calls.clear();
    bench.act(|flow| flow.search(linear("")));
    bench.tick(1_000);
    let call = bench.list(false);
    bench.ok(call, full(1));
    let call = bench.next_where("list_issues_page", |a| a["after"] == "2");
    bench.ok(call, page(&[issue(500)], None));

    // The page opened again, off what is held.
    bench.act(|flow| flow.data.page = None);
    bench.act(|flow| flow.show_page(true));
    assert_eq!(bench.names().len(), ISSUE_PAGE + 1);
}

// The rest is not among React's tests.

fn found(bench: &Bench) -> Vec<&str> {
    names(bench.data.search().issues())
}

#[test]
fn it_narrows_what_is_held_while_the_tracker_is_asked() {
    let mut bench = Bench::new();
    bench.act(|flow| flow.search(linear("")));
    assert!(bench.data.search().loading());
    let call = bench.next("list_issues_page");
    let titled = Issue {
        title: "Crash on launch".into(),
        ..issue(2)
    };
    bench.ok(call, page(&[issue(1), titled], None));
    assert_eq!(found(&bench), ["DRA-1", "DRA-2"]);

    bench.act(|flow| flow.search(linear("crash")));
    assert_eq!(found(&bench), ["DRA-2"]);
    // Something is on screen, so typing is waited out.
    bench.tick(150);
    assert!(bench.calls.is_empty());
    bench.act(|flow| flow.search(linear("crash on")));
    bench.tick(150);
    assert!(bench.calls.is_empty());
    let call = {
        bench.tick(60);
        bench.next("list_issues_page")
    };
    assert_eq!(call.args["query"]["text"], "crash on");
    bench.ok(call, page(&[], None));
    assert!(found(&bench).is_empty());
    assert_eq!(bench.data.search().empty_note(), Some("No issue matches that."));
}

#[test]
fn a_shut_menu_holds_nothing() {
    let mut bench = Bench::new();
    bench.act(|flow| flow.search(linear("")));
    let call = bench.next("list_issues_page");
    bench.ok(call, page(&[issue(1)], None));
    bench.act(|flow| flow.search(SearchFor::default()));
    let search = bench.data.search();
    assert!(search.issues().is_empty() && !search.loading() && search.empty_note().is_none());
    // Opened again, it paints with no read.
    bench.act(|flow| flow.search(linear("")));
    assert_eq!(found(&bench), ["DRA-1"]);
    bench.tick(1_000);
    assert!(bench.calls.is_empty());
}

#[test]
fn github_is_read_in_the_folders_own_repository() {
    let mut bench = Bench::new();
    bench.act(|flow| flow.search(github(RepoOf::Folder("/src/web".into()))));
    assert!(bench.data.search().loading());
    let call = bench.next("github_repo");
    assert_eq!(call.args, json!({ "cwd": "/src/web" }));
    bench.ok(call, json!("acme/web"));
    let call = bench.next("list_issues_page");
    let query = &call.args["query"];
    assert_eq!((&query["teamId"], &query["scope"]), (&json!("acme/web"), &json!("all")));
    bench.ok(call, page(&[], None));
    let note = bench.data.search().empty_note();
    assert_eq!(note, Some("No open issues in this repository."));
}

#[test]
fn a_folder_with_no_repository_says_so() {
    let mut bench = Bench::new();
    bench.act(|flow| flow.search(github(RepoOf::Folder("/tmp".into()))));
    let call = bench.next("github_repo");
    bench.ok(call, Value::Null);
    assert_eq!(bench.data.search().empty_note(), Some("No GitHub repository here."));
    assert!(bench.calls.is_empty());
    bench.act(|flow| flow.search(github(RepoOf::Picked(None))));
    assert!(bench.data.search().loading());
    bench.act(|flow| flow.search(github(RepoOf::Picked(Some(Some("acme/web".into()))))));
    bench.next("list_issues_page");
}

#[test]
fn another_trackers_rows_go_at_once() {
    let mut bench = Bench::new();
    bench.act(|flow| flow.search(linear("")));
    let call = bench.next("list_issues_page");
    bench.ok(call, page(&[issue(1)], None));
    assert!(bench.data.search().empty_note().is_none());
    bench.act(|flow| {
        flow.search(SearchFor {
            tracker: IssueTracker::Gitlab,
            ..linear("")
        })
    });
    assert!(found(&bench).is_empty() && bench.data.search().loading());
}
