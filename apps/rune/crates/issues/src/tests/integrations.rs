//! `hooks/useIntegrations.test.ts`, and the paths it leaves to the eye.

use std::sync::mpsc::{Receiver, channel};

use dray_core::issues::{IssueRef, IssueTracker};
use serde_json::{Value, json};

use ui_base::{Action, App, Part};

use super::{Bench, login, no, offline, page};
use crate::flow::{Flow, Then};
use crate::integrations::Refused;
use crate::{FINISHING_UPDATE, tracker_of_id};

fn bench() -> Bench {
    let mut bench = Bench::new();
    bench.act(|flow| flow.read_trackers());
    bench
}

fn jira() -> Value {
    json!({ "id": "jira", "name": "Jira", "icon": null, "account": null, "fields": [], "scopes": [], "commands": [] })
}

fn view(linear: bool, plugins: Value) -> Value {
    json!({
        "linear": linear.then(|| login("linear")),
        "github": null, "gitlab": null, "gitlabReading": false, "off": [], "on": [],
        "plugins": plugins,
    })
}

fn shown(bench: &Bench) -> (bool, Vec<String>) {
    let trackers = bench.data.trackers();
    let plugins = trackers
        .view()
        .map(|v| v.plugins.iter().map(|p| p.id.clone()).collect());
    (
        trackers.connected().has(IssueTracker::Linear),
        plugins.unwrap_or_default(),
    )
}

fn waits() -> (Then<Refused>, Receiver<Refused>) {
    let (send, said) = channel();
    (Box::new(move |_: &mut Flow, r| drop(send.send(r))), said)
}

#[test]
fn a_plugin_installed_while_an_older_read_is_out_shows() {
    let mut bench = bench();
    let before = bench.next("get_integrations");
    bench.act(|flow| flow.trackers_moved(Box::new(|_, ()| {})));
    let call = bench.next("get_integrations");
    bench.ok(call, view(true, json!([jira()])));
    bench.ok(before, view(true, json!([])));
    assert_eq!(shown(&bench), (true, vec!["jira".into()]));
}

#[test]
fn a_plugin_installed_while_a_tracker_is_being_disconnected_shows() {
    let mut bench = bench();
    let call = bench.next("get_integrations");
    bench.ok(call, view(true, json!([])));
    let (done, said) = waits();
    bench.act(|flow| flow.disconnect(IssueTracker::Linear, done));
    assert!(bench.data.trackers().busy());
    let off = bench.next("disconnect_linear");
    bench.act(|flow| flow.trackers_moved(Box::new(|_, ()| {})));
    let call = bench.next("get_integrations");
    bench.ok(call, view(true, json!([jira()])));
    // From before the plugin was there.
    bench.ok(off, view(false, json!([])));
    let call = bench.next("get_integrations");
    bench.ok(call, view(false, json!([jira()])));
    assert_eq!(shown(&bench), (false, vec!["jira".into()]));
    assert_eq!(said.try_recv(), Ok(None));
    assert!(!bench.data.trackers().busy());
}

// The rest is not among React's tests.

#[test]
fn a_read_asked_before_a_write_puts_nothing_back() {
    let mut bench = bench();
    let before = bench.next("get_integrations");
    let (done, _said) = waits();
    bench.act(|flow| flow.disconnect(IssueTracker::Linear, done));
    let off = bench.next("disconnect_linear");
    bench.ok(off, view(false, json!([])));
    bench.ok(before, view(true, json!([])));
    assert_eq!(shown(&bench), (false, vec![]));
}

#[test]
fn a_failed_first_read_says_why_until_one_lands() {
    let mut bench = bench();
    let call = bench.next("get_integrations");
    bench.fail(call, json!("no server"));
    assert_eq!(bench.data.trackers().failed(), Some("no server"));
    bench.act(|flow| flow.read_trackers());
    let call = bench.next("get_integrations");
    bench.ok(call, view(true, json!([])));
    assert_eq!(bench.data.trackers().failed(), None);
    // A later failure leaves what is drawn alone.
    bench.act(|flow| flow.read_trackers());
    let call = bench.next("get_integrations");
    bench.fail(call, json!("gone"));
    assert!(shown(&bench).0);
}

#[test]
fn gitlab_still_reading_is_asked_again() {
    let mut bench = bench();
    let call = bench.next("get_integrations");
    let mut reading = view(false, json!([]));
    reading["gitlabReading"] = true.into();
    bench.ok(call, reading);
    bench.tick(4_900);
    assert!(bench.calls.is_empty());
    bench.tick(200);
    let call = bench.next("get_integrations");
    bench.ok(call, view(false, json!([])));
    bench.tick(60_000);
    assert!(bench.calls.is_empty());
}

#[test]
fn a_reader_of_github_issues_keeps_it_on_the_page() {
    let mut bench = Bench::new();
    bench.pick("github");
    bench.act(|flow| flow.read_trackers());
    let call = bench.next("get_integrations");
    let mut signed_in = view(false, json!([]));
    signed_in["github"] = login("github");
    bench.ok(call, signed_in.clone());
    // Nothing is drawn before it is on, or the first screen would flash.
    assert!(bench.data.trackers().view().is_none());
    let call = bench.next("set_issue_tracker");
    signed_in["on"] = json!(["github"]);
    bench.ok(call, signed_in);
    assert_eq!(bench.data.trackers().on_issues()[0].id, IssueTracker::Github);
}

#[test]
fn check_again_puts_a_signed_in_tracker_on_the_page() {
    let mut bench = bench();
    let call = bench.next("get_integrations");
    bench.ok(call, view(false, json!([])));

    let (done, said) = waits();
    bench.act(|flow| flow.recheck(IssueTracker::Github, done));
    let call = bench.next("recheck_gh");
    bench.ok(call, Value::Null);
    let call = bench.next("get_integrations");
    bench.ok(call, view(false, json!([])));
    assert_eq!(said.try_recv(), Ok(Some("Not signed in to GitHub yet.".into())));

    let (done, said) = waits();
    bench.act(|flow| flow.recheck(IssueTracker::Github, done));
    let call = bench.next("recheck_gh");
    bench.fail(call, json!("unknown command recheck_gh"));
    let mut signed_in = view(false, json!([]));
    signed_in["github"] = login("github");
    let call = bench.next("get_integrations");
    bench.ok(call, signed_in.clone());
    signed_in["on"] = json!(["github"]);
    let call = bench.next("set_issue_tracker");
    bench.ok(call, signed_in);
    assert_eq!(said.try_recv(), Ok(None));
    assert_eq!(bench.data.trackers().on_issues().len(), 1);
}

#[test]
fn check_again_waits_for_a_slow_gitlab_four_times() {
    let mut bench = Bench::new();
    let (done, said) = waits();
    bench.act(|flow| flow.recheck(IssueTracker::Gitlab, done));
    let call = bench.next("recheck_gh");
    bench.ok(call, Value::Null);
    let mut reading = view(false, json!([]));
    reading["gitlabReading"] = true.into();
    for _ in 0..4 {
        let call = bench.next("get_integrations");
        bench.ok(call, reading.clone());
        assert!(said.try_recv().is_err());
        bench.tick(3_000);
    }
    let call = bench.next("get_integrations");
    bench.ok(call, reading);
    assert_eq!(said.try_recv(), Ok(Some("Not signed in to GitLab yet.".into())));
}

#[test]
fn a_server_from_before_gitlab_is_named_as_an_update() {
    let mut bench = Bench::new();
    let (done, said) = waits();
    bench.act(|flow| flow.recheck(IssueTracker::Gitlab, done));
    let call = bench.next("recheck_gh");
    bench.ok(call, Value::Null);
    let call = bench.next("get_integrations");
    bench.ok(call, json!({ "linear": null, "github": null }));
    assert_eq!(said.try_recv(), Ok(Some(FINISHING_UPDATE.into())));
}

#[test]
fn signing_in_sends_each_tracker_its_own_command() {
    let mut bench = Bench::new();
    let given = |k: &str| [(k.to_string(), "abc".to_string())].into();
    let (done, said) = waits();
    bench.act(|flow| flow.connect(IssueTracker::Linear, given("key"), done));
    let call = bench.next("connect_linear");
    assert_eq!(call.args, json!({ "key": "abc" }));
    bench.fail(call, json!("Linear refused that key."));
    assert_eq!(said.try_recv(), Ok(Some("Linear refused that key.".into())));

    let (done, _said) = waits();
    bench.act(|flow| flow.connect(IssueTracker::Plugin("jira"), given("token"), done));
    let call = bench.next("connect_tracker");
    assert_eq!(call.args, json!({ "id": "jira", "fields": { "token": "abc" } }));
}

#[test]
fn a_disconnected_trackers_issue_leaves_the_pane() {
    let mut bench = Bench::page("github");
    let open = IssueRef {
        tracker: IssueTracker::Github,
        id: "I_1".into(),
        identifier: "acme/web#1".into(),
        title: "One".into(),
        url: String::new(),
    };
    bench.act(|flow| flow.pick(Some(open)));
    let (done, _said) = waits();
    bench.act(|flow| flow.disconnect(tracker_of_id("github"), done));
    let call = bench.next("set_issue_tracker");
    assert_eq!(call.args, json!({ "tracker": "github", "on": false }));
    bench.fail(call, no());
    assert!(bench.data.picked().is_some());

    let (done, _said) = waits();
    bench.act(|flow| flow.disconnect(tracker_of_id("github"), done));
    let call = bench.next("set_issue_tracker");
    bench.ok(call, view(true, json!([])));
    assert!(bench.data.picked().is_none());
}

#[test]
fn a_refused_sign_in_is_marked_until_a_read_lands() {
    let mut bench = Bench::page("linear");
    let call = bench.list(false);
    bench.fail(call, json!({ "kind": "unauthorized" }));
    assert!(bench.data.is_refused(IssueTracker::Linear));
    bench.act(|flow| flow.refresh_page());
    let call = bench.list(false);
    bench.fail(call, offline());
    assert!(bench.data.is_refused(IssueTracker::Linear));
    bench.act(|flow| flow.refresh_page());
    let call = bench.list(false);
    bench.ok(call, page(&[], None));
    assert!(!bench.data.is_refused(IssueTracker::Linear));
}

/// Counts the answers told of, as a part holding plugin marks would.
struct Told;

impl Part for Told {
    fn id(&self) -> &'static str {
        "told"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut rune::Tx) -> bool {
        if matches!(action, Action::TrackersRead) {
            *app.part_mut::<usize>() += 1;
        }
        false
    }
}

#[test]
fn the_trackers_are_read_again_when_a_plugin_moves_and_told_of() {
    let mut app = App::with_parts(&[&crate::IssueData, &Told]);
    let connected = |app: &App| crate::data(app).trackers().connected().has(IssueTracker::Linear);
    app.answers(&[("get_integrations", view(true, json!([])))]);
    app.server_event("plugins_changed", Value::Null, &mut rune::Tx::default());
    assert!(connected(&app));
    app.answers(&[("get_integrations", view(false, json!([])))]);
    crate::trackers_moved(&mut app, |app, _| {
        assert_eq!(*app.part_mut::<usize>(), 2, "told before it is done");
        *app.part_mut::<usize>() = 9;
    });
    assert!(!connected(&app));
    assert_eq!(app.part::<usize>(), Some(&9));
}

#[test]
fn a_reconnect_reads_what_moved_while_the_link_was_down() {
    let mut app = App::with_parts(&[&crate::IssueData]);
    for linear in [true, false] {
        app.answers(&[("get_integrations", view(linear, json!([])))]);
        crate::IssueData.connected(&mut app);
        assert_eq!(
            crate::data(&app).trackers().connected().has(IssueTracker::Linear),
            linear
        );
    }
}

#[test]
fn a_read_that_is_refused_or_overtaken_still_ends() {
    let mut bench = bench();
    let (send, ended) = channel();
    let old = bench.next("get_integrations");
    for n in 0..2 {
        let send = send.clone();
        bench.act(|flow| {
            flow.trackers_moved(Box::new(move |_, ()| {
                let _ = send.send(n);
            }))
        });
    }
    let (first, second) = (bench.next("get_integrations"), bench.next("get_integrations"));
    bench.ok(second, view(true, json!([])));
    bench.fail(first, json!("gone"));
    bench.ok(old, view(false, json!([])));
    assert_eq!(ended.try_iter().collect::<Vec<_>>(), [1, 0]);
    assert!(shown(&bench).0);
}
