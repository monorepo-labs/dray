//! React's own tests, case for case, over the state with no app and no server.

mod integrations;
mod issue;
mod lists;
mod pages;
mod search;
mod tracker;

use std::sync::Arc;

use dray_core::issues::{Issue, IssueDetail, IssuePriority, IssueState, IssueStateKind, IssueTracker};
use serde_json::{Value, json};
use ui_base::{Action, App, Part, Prefs, Reply};

use crate::flow::{Ask, Flow, Then};
use crate::model::{IntegrationsView, Row, TrackerPlugin, read, tracker_id, tracker_of_id};
use crate::{Issues, Plugins};

/// A call nobody has answered.
pub(super) struct Call {
    cmd: &'static str,
    args: Value,
    land: Then<Reply>,
}

/// The state with its calls held to answer by hand, and a clock moved by hand.
pub(super) struct Bench {
    data: Issues,
    prefs: Prefs,
    now: i64,
    calls: Vec<Call>,
    waits: Vec<(i64, Then<()>)>,
    app: App,
}

/// Takes the notices, as the notices job's part will.
struct Heard;

impl Part for Heard {
    fn id(&self) -> &'static str {
        "heard"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut rune::Tx) -> bool {
        let Action::IssueFailed { identifier, why } = action else {
            return false;
        };
        app.part_mut::<Vec<String>>().push(format!("{identifier}: {why}"));
        true
    }
}

impl Bench {
    /// With nothing read of what is connected.
    fn new() -> Bench {
        Bench {
            data: Issues::default(),
            prefs: Prefs::default(),
            now: 1_000_000,
            calls: Vec::new(),
            waits: Vec::new(),
            app: App::with_parts(&[&Heard]),
        }
    }

    /// With every tracker a test names connected and on Issues, and the page on `tracker`.
    fn page(tracker: &str) -> Bench {
        let mut bench = Bench::new();
        bench.act(|flow| flow.set_view(everything()));
        bench.pick(tracker);
        bench.act(|flow| flow.show_page(true));
        bench
    }

    fn pick(&mut self, tracker: &str) {
        let tracker = tracker_of_id(tracker);
        self.act(|flow| crate::tracker::set_issue_tracker(flow.prefs, tracker));
    }

    fn act<R>(&mut self, change: impl FnOnce(&mut Flow) -> R) -> R {
        let mut flow = Flow {
            data: &mut self.data,
            prefs: &mut self.prefs,
            now: self.now,
        };
        let out = change(&mut flow);
        flow.settle();
        for ask in std::mem::take(&mut self.data.asks) {
            match ask {
                Ask::Call { cmd, args, land } => self.calls.push(Call { cmd, args, land }),
                Ask::Wait { ms, then } => self.waits.push((self.now + ms as i64, then)),
                Ask::Tell(tell) => tell(&mut self.app, &mut rune::Tx::default()),
            }
        }
        out
    }

    /// Moves the clock, running what falls due.
    fn tick(&mut self, ms: i64) {
        let until = self.now + ms;
        while let Some(at) = (0..self.waits.len())
            .filter(|&i| self.waits[i].0 <= until)
            .min_by_key(|&i| self.waits[i].0)
        {
            let (due, then) = self.waits.remove(at);
            self.now = self.now.max(due);
            self.act(|flow| then(flow, ()));
        }
        self.now = until;
    }

    /// The oldest call to `cmd` nobody has answered, waited for.
    fn next_where(&mut self, cmd: &str, wanted: impl Fn(&Value) -> bool) -> Call {
        self.tick(1);
        let at = self.calls.iter().position(|c| c.cmd == cmd && wanted(&c.args));
        let out = || self.calls.iter().map(|c| c.cmd).collect::<Vec<_>>().join(", ");
        match at {
            Some(at) => self.calls.remove(at),
            None => panic!("no {cmd} is out: {}", out()),
        }
    }

    fn next(&mut self, cmd: &str) -> Call {
        self.next_where(cmd, |_| true)
    }

    /// The first page of the open list, or the finished one.
    fn list(&mut self, settled: bool) -> Call {
        self.next_where("list_issues_page", |a| {
            a["query"]["settled"] == settled && a["after"].is_null()
        })
    }

    fn ok(&mut self, call: Call, answer: Value) {
        self.act(|flow| (call.land)(flow, Ok(answer)));
    }

    fn fail(&mut self, call: Call, error: Value) {
        self.act(|flow| (call.land)(flow, Err(error)));
    }

    fn page_now(&self) -> &crate::Page {
        self.data.page().expect("the page is open")
    }

    /// `DRA-1 Doing`, a row each.
    fn states(&self) -> Vec<String> {
        let rows = self.page_now().list().issues().iter();
        rows.map(|i| format!("{} {}", i.identifier, i.state.name)).collect()
    }

    fn notices(&self) -> Vec<String> {
        self.app.part::<Vec<String>>().cloned().unwrap_or_default()
    }

    fn names(&self) -> Vec<&str> {
        names(self.page_now().list().issues())
    }
}

pub(super) fn names(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|i| i.identifier.as_str()).collect()
}

pub(super) fn state(id: &str, name: &str, kind: IssueStateKind) -> IssueState {
    IssueState {
        id: id.into(),
        name: name.into(),
        kind,
        color: String::new(),
    }
}

pub(super) fn todo() -> IssueState {
    state("todo", "Todo", IssueStateKind::Unstarted)
}

pub(super) fn doing() -> IssueState {
    state("doing", "Doing", IssueStateKind::Started)
}

pub(super) fn done() -> IssueState {
    state("done", "Done", IssueStateKind::Completed)
}

pub(super) fn issue(n: usize) -> Issue {
    Issue {
        tracker: IssueTracker::Linear,
        id: format!("id-{n}"),
        identifier: format!("DRA-{n}"),
        title: format!("Issue {n}"),
        url: String::new(),
        state: todo(),
        priority: IssuePriority::None,
        assignee: None,
        author: None,
        labels: Vec::new(),
        team: None,
        project: None,
        updated_at: String::new(),
        created_at: String::new(),
        pull_requests: Vec::new(),
        issue_type: None,
    }
}

pub(super) fn issue_at(n: usize, state: IssueState) -> Issue {
    Issue { state, ..issue(n) }
}

pub(super) fn detail(n: usize, state: IssueState, comments: &[&str]) -> IssueDetail {
    let comment = |body: &&str| {
        let c = json!({ "author": { "name": "Ada", "avatar": null }, "body": body, "createdAt": "", "url": null });
        serde_json::from_value(c).expect("a comment")
    };
    IssueDetail {
        issue: issue_at(n, state),
        description: None,
        comments: comments.iter().map(comment).collect(),
        states: Vec::new(),
    }
}

pub(super) fn page(issues: &[Issue], next: Option<&str>) -> Value {
    json!({ "issues": issues, "next": next, "missing": [] })
}

/// A page as long as one read asks for, so the read stops there.
pub(super) fn full(from: usize) -> Value {
    let issues: Vec<Issue> = (0..crate::ISSUE_PAGE).map(|i| issue(from + i)).collect();
    page(&issues, Some("2"))
}

pub(super) fn rows(issues: Vec<Issue>) -> Vec<Row> {
    issues.into_iter().map(Arc::new).collect()
}

pub(super) fn offline() -> Value {
    json!({ "kind": "offline", "detail": "" })
}

pub(super) fn no() -> Value {
    json!({ "kind": "other", "detail": "No." })
}

pub(super) fn login(tracker: &str) -> Value {
    json!({ "tracker": tracker, "userId": "maya-k", "userName": "Maya", "orgName": "Acme" })
}

pub(super) fn plugin(id: &str, more: Value) -> TrackerPlugin {
    let mut p = json!({
        "id": id, "name": id.to_uppercase(), "icon": null, "listed": null, "maker": null,
        "account": { "tracker": id, "userId": "", "userName": "ada", "orgName": "Org" },
        "fields": [], "scopes": ["assigned", "all"], "commands": ["priority"],
    });
    if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
        p.extend(more);
    }
    read(p).expect("a plugin")
}

/// Jira, which has everything, and Trello, which has little.
pub(super) fn plugins() -> Plugins {
    let trello = json!({ "commands": [], "account": null, "scopes": ["all"] });
    Plugins(Some(vec![plugin("jira", Value::Null), plugin("trello", trello)]))
}

fn everything() -> IntegrationsView {
    let v = json!({ "linear": login("linear"), "github": login("github"), "on": ["github"], "off": [] });
    IntegrationsView {
        plugins: vec![plugin("jira", Value::Null), plugin("trello", Value::Null)],
        ..read(v).expect("a view")
    }
}

pub(super) fn view(v: Value) -> IntegrationsView {
    read(v).expect("a view")
}

/// [`tracker_id`] and back, which the wire and the stored pick lean on.
#[test]
fn a_tracker_is_named_by_its_id() {
    for id in ["linear", "github", "gitlab", "jira"] {
        assert_eq!(tracker_id(tracker_of_id(id)), id);
    }
}
