//! `lib/issueTracker.test.ts`, and what `lib/trackerPlugins.test.ts` asks of it.

use dray_core::issues::IssueTracker::{self, Github, Gitlab, Linear, Plugin};
use serde_json::{Value, json};
use ui_base::Prefs;

use super::{login, plugins, view};
use crate::tracker::{carry_github, set_issue_repo, set_issue_tracker};
use crate::*;

fn on(trackers: &[IssueTracker]) -> Connected {
    let all = [Linear, Github, Gitlab, Plugin("jira")];
    Connected(all.into_iter().map(|t| (t, trackers.contains(&t))).collect())
}

fn connected(v: Value) -> Vec<IssueTracker> {
    connected_trackers(Some(&view(v))).on().collect()
}

#[test]
fn the_pick_is_honoured_where_something_is_behind_it() {
    let both = on(&[Linear, Github]);
    assert_eq!(both.effective(Github), Github);
    assert_eq!(both.effective(Linear), Linear);
}

#[test]
fn a_lost_pick_falls_to_whichever_is_connected() {
    assert_eq!(on(&[Github]).effective(Linear), Github);
    assert_eq!(on(&[Linear]).effective(Github), Linear);
    assert_eq!(on(&[Plugin("jira")]).effective(Linear), Plugin("jira"));
    assert_eq!(on(&[]).effective(Github), Github);
}

#[test]
fn there_is_a_switch_only_between_two() {
    assert!(on(&[Linear, Github]).can_switch());
    assert!(on(&[Github, Plugin("jira")]).can_switch());
    assert!(!on(&[Linear]).can_switch());
    assert!(!on(&[]).can_switch());
}

#[test]
fn a_missing_answer_is_nothing_connected() {
    assert_eq!(connected_trackers(None).on().count(), 0);
    let ids: Vec<_> = connected_trackers(None).0.iter().map(|t| t.0).collect();
    assert_eq!(ids, [Linear, Github, Gitlab]);
}

#[test]
fn each_account_is_read_by_itself() {
    let github = json!({ "linear": null, "github": login("github"), "plugins": [] });
    assert_eq!(connected(github), [Github]);
    // Signed in, and taken off Issues.
    let off = json!({ "linear": null, "github": login("github"), "plugins": [], "off": ["github"] });
    assert_eq!(connected(off), []);
    let gitlab = |on: Value| json!({ "gitlab": login("gitlab"), "on": on });
    assert_eq!(connected(gitlab(json!([]))), []);
    assert_eq!(connected(gitlab(json!(["gitlab"]))), [Gitlab]);
}

#[test]
fn a_plugin_is_connected_only_with_an_account() {
    let read = |account: Value| connected(json!({ "plugins": [{ "id": "jira", "name": "Jira", "account": account }] }));
    assert_eq!(read(login("jira")), [Plugin("jira")]);
    assert_eq!(read(Value::Null), []);
    let one = json!({ "plugins": [{ "id": "jira", "name": "Jira", "account": login("jira") }] });
    assert!(!connected_trackers(Some(&view(one))).can_switch());
}

#[test]
fn an_older_servers_answer_reads() {
    assert_eq!(connected(json!({ "linear": null, "github": null })), []);
}

fn listed(v: Value) -> Vec<OnIssues> {
    trackers_on_issues(Some(&view(v)))
}

fn ids(v: Value) -> Vec<IssueTracker> {
    listed(v).iter().map(|r| r.id).collect()
}

#[test]
fn a_new_reader_signed_in_to_gh_and_glab_sees_the_first_screen() {
    let v = json!({ "github": login("github"), "gitlab": login("gitlab"), "on": [], "off": [] });
    assert_eq!(ids(v), []);
}

#[test]
fn what_was_put_there_is_listed() {
    let v = json!({ "linear": login("linear"), "github": login("github"), "on": ["github"], "off": [] });
    assert_eq!(ids(v), [Linear, Github]);
}

#[test]
fn one_signed_out_since_stays_with_no_account() {
    let row = |id, reading| OnIssues {
        id,
        account: None,
        reading,
    };
    assert_eq!(listed(json!({ "on": ["github"], "off": [] })), [row(Github, false)]);
    assert_eq!(
        listed(json!({ "on": ["gitlab"], "off": [], "gitlab": null, "gitlabReading": true })),
        [row(Gitlab, true)]
    );
}

#[test]
fn an_older_server_goes_on_showing_github() {
    assert_eq!(ids(json!({ "github": login("github") })), [Github]);
    assert_eq!(ids(json!({ "github": login("github"), "off": ["github"] })), []);
}

#[test]
fn the_page_is_on_the_pick_or_the_first_there_is() {
    let v = json!({ "linear": login("linear"), "github": login("github"), "on": ["github"], "off": [] });
    let rows = listed(v);
    assert_eq!(tracker_on_page(Github, &rows).unwrap().id, Github);
    assert_eq!(tracker_on_page(Plugin("jira"), &rows).unwrap().id, Linear);
    assert_eq!(tracker_on_page(Plugin("jira"), &[]), None);
}

#[test]
fn an_account_is_named_by_its_login_or_its_workspace() {
    let line = |tracker: &str, org: &str| {
        let mut account = login(tracker);
        account["orgName"] = org.into();
        account_line(&serde_json::from_value(account).unwrap())
    };
    assert_eq!(line("github", "Acme"), "maya-k");
    assert_eq!(line("linear", "Acme"), "Acme, as Maya");
    assert_eq!(line("trello", ""), "Maya");
}

fn carried(github: Value, off: Value) -> IntegrationsView {
    view(json!({ "github": github, "on": [], "off": off }))
}

#[test]
fn a_stored_pick_or_repository_is_carried_over_once() {
    let v = carried(login("github"), json!([]));
    let mut prefs = Prefs::default();
    set_issue_tracker(&mut prefs, Github);
    assert!(carry_github(&mut prefs, &v));
    assert!(!carry_github(&mut prefs, &v));
    let mut prefs = Prefs::default();
    set_issue_repo(&mut prefs, Some("acme/website"));
    assert!(carry_github(&mut prefs, &v));
}

#[test]
fn a_new_reader_and_one_who_answered_are_left_alone() {
    assert!(!carry_github(
        &mut Prefs::default(),
        &carried(login("github"), json!([]))
    ));
    let mut prefs = Prefs::default();
    set_issue_tracker(&mut prefs, Github);
    assert!(!carry_github(&mut prefs, &carried(login("github"), json!(["github"]))));
}

#[test]
fn it_waits_while_gh_is_signed_out() {
    let mut prefs = Prefs::default();
    set_issue_tracker(&mut prefs, Github);
    assert!(!carry_github(&mut prefs, &carried(Value::Null, json!([]))));
    assert!(carry_github(&mut prefs, &carried(login("github"), json!([]))));
}

/// Not among React's, which tests the rule only through its callers.
#[test]
fn a_stored_pick_is_kept_until_the_plugins_are_read() {
    let mut prefs = Prefs::default();
    let unread = Plugins::default();
    assert_eq!(issue_tracker(&prefs, &unread), Linear);
    for (stored, before, after) in [
        ("github", Github, Github),
        ("jira", Plugin("jira"), Plugin("jira")),
        ("gone", Plugin("gone"), Linear),
        ("Not One", Linear, Linear),
    ] {
        prefs.set("ade.issueTracker", stored);
        assert_eq!(issue_tracker(&prefs, &unread), before, "{stored}");
        assert_eq!(issue_tracker(&prefs, &plugins()), after, "{stored}");
    }
}

/// Not among React's: the keys are the React app's own, so its picks carry over.
#[test]
fn the_menus_picks_are_kept() {
    let mut prefs = Prefs::default();
    assert_eq!(mention_kind(&prefs), MentionKind::Issues);
    set_mention_kind(&mut prefs, MentionKind::Prs);
    assert_eq!(prefs.str("ade.mentionKind"), Some("prs"));
    assert_eq!(mention_kind(&prefs), MentionKind::Prs);
    assert_eq!(bot_repo(&prefs, "/bots/dev"), None);
    set_bot_repo(&mut prefs, "/bots/dev", "acme/web");
    set_bot_repo(&mut prefs, "/bots/ops", "acme/ops");
    assert_eq!(bot_repo(&prefs, "/bots/dev"), Some("acme/web"));
    set_issue_repo(&mut prefs, Some("acme/web"));
    assert_eq!(issue_repo(&prefs), Some("acme/web"));
    set_issue_repo(&mut prefs, None);
    assert_eq!(issue_repo(&prefs), None);
}
