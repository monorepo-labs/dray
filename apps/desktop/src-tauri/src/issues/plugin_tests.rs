use super::check::{check, Verdict};
use super::*;
use crate::byo_boat::plugin::pin;

/// The fake tracker under `id`, signed in to behave as `mode`.
struct Fake {
    id: &'static str,
    dir: std::path::PathBuf,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fake(id: &'static str, mode: &str) -> Fake {
    fake_from(id, mode, include_str!("fake_tracker/plugin.json"))
}

fn fake_from(id: &'static str, mode: &str, manifest: &str) -> Fake {
    let dir = std::env::temp_dir().join(format!("dray-tracker-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = manifest.replace("\"faketracker\"", &format!("{id:?}"));
    std::fs::write(dir.join("plugin.py"), include_str!("fake_tracker/plugin.py")).unwrap();
    std::fs::write(dir.join(envelope::MANIFEST), &manifest).unwrap();
    pin(serde_json::from_str(&manifest).unwrap(), dir.clone());
    SIGNED_IN.lock().unwrap().insert(id.into(), signed(mode));
    Fake { id, dir }
}

fn signed(mode: &str) -> Auth {
    [("token", "fake-token"), ("mode", mode)].map(|(k, v)| (k.to_string(), v.to_string())).into()
}

impl Fake {
    fn calls(&self) -> usize {
        std::fs::read_to_string(self.dir.join("calls")).map_or(0, |c| c.lines().count())
    }
}

/// The first `limit` rows, as `list_issues` answers them.
async fn listed(id: &str, query: &IssueQuery, limit: usize) -> Result<Vec<Issue>, Fault> {
    list(id, query, None, limit).await.map(|page| page.issues.into_iter().take(limit).collect())
}

fn query(scope: IssueScope) -> IssueQuery {
    IssueQuery { scope, ..Default::default() }
}

#[test]
fn an_address_is_a_plugins_id_and_its_key() {
    assert_eq!(split_address("jira:WEB-12"), Some(("jira", "WEB-12")));
    assert_eq!(split_address("trello:aB3dE6gH"), Some(("trello", "aB3dE6gH")));
    for not in ["DRA-53", "owner/repo#12", "localhost:8929/group/project#12", "Jira:WEB-1", "jira:", "jira:-1", "jira:a b", "12:30", "x:y"] {
        assert_eq!(split_address(not), None, "{not}");
    }
}

#[tokio::test]
async fn an_address_in_prose_needs_its_plugin_installed() {
    let _f = fake("fakeprose", "good");
    assert_eq!(parse_address("fakeprose:WEB-3),").as_deref(), Some("fakeprose:WEB-3"));
    assert_eq!(parse_address("FakeProse:WEB-3.").as_deref(), Some("fakeprose:WEB-3"));
    assert_eq!(parse_address("fakeprose:WEB-3/x"), None);
    assert_eq!(parse_address("note:WEB-3"), None);
    assert_eq!(crate::issues::issue_tags("see #fakeprose:WEB-3, and #note:this"), vec!["fakeprose:WEB-3"]);
    let tags = crate::issues::expand_tags("see #fakeprose:WEB-3", &[]).await;
    assert_eq!(tags.mentioned[0].title, "Fix the billing, case 3");
}

#[tokio::test]
async fn a_tracker_answers_everything_the_model_asks() {
    let f = fake("fakewhole", "good");
    let rows = listed(f.id, &query(IssueScope::All), 100).await.unwrap();
    assert_eq!(rows.len(), 100, "pages of 40 are read until the page is full");
    assert_eq!((rows[0].identifier.as_str(), rows[0].team.as_deref()), ("fakewhole:API-3000", Some("API")));
    assert!(rows.windows(2).all(|w| w[0].created_at >= w[1].created_at));
    assert_eq!(rows[0].tracker, IssueTracker::Plugin("fakewhole"));

    let closed = listed(f.id, &IssueQuery { settled: true, ..query(IssueScope::All) }, 10).await.unwrap();
    assert!(closed.iter().all(|i| i.state.kind == IssueStateKind::Completed));
    let found = listed(f.id, &IssueQuery { text: Some("case 2998".into()), ..query(IssueScope::All) }, 50).await.unwrap();
    assert_eq!(found.len(), 1);

    let made = create(f.id, NewIssue { title: "New one".into(), body: Some("Its *body*".into()), project: Some("website".into()), ..Default::default() }).await.unwrap();
    let key = made.identifier.strip_prefix("fakewhole:").unwrap().to_string();
    assert!(key.starts_with("WEB-"));
    let nowhere = create(f.id, NewIssue { title: "x".into(), project: Some("Nope".into()), ..Default::default() }).await.unwrap_err();
    assert!(nowhere.message.contains("Website, Backend"), "{}", nowhere.message);
    let odd = create(f.id, NewIssue { title: "x".into(), priority: Some("soon".into()), ..Default::default() }).await.unwrap_err();
    assert!(odd.message.contains("isn't urgent, high"), "{}", odd.message);
    comment(f.id, &key, None, "Looks right").await.unwrap();
    update(f.id, &key, &made.id, Some("s-done"), Some(IssuePriority::High)).await.unwrap();
    let read = get(f.id, &key, Some(&made.id)).await.unwrap();
    assert_eq!((read.issue.state.name.as_str(), read.issue.priority), ("Done", IssuePriority::High));
    assert_eq!(read.description.as_deref(), Some("Its *body*"));
    assert_eq!(read.comments.iter().map(|c| c.body.as_str()).collect::<Vec<_>>(), ["Seen on **Safari** too.", "Looks right"]);
    assert_eq!(get(f.id, "WEB-999999", None).await.unwrap_err().code, "not_found");
}

/// A card heads itself, since a phone that never opened Issues knows no
/// tracker's name. An app from before plugins opens its rows as `<id>#<n>`,
/// and is told why it can't.
#[tokio::test]
async fn a_card_names_its_tracker_and_an_old_app_is_told_to_update() {
    let f = fake("fakecard", "good");
    let card = serde_json::from_value(serde_json::json!({ "sessionId": "s", "repo": "fakecard", "keys": ["API-3000", "fakecard:API-2998"] })).unwrap();
    let (payload, _) = crate::issues::card::keys_card(card).await.unwrap();
    let sent = serde_json::to_value(&payload).unwrap();
    assert_eq!((sent["repo"].as_str(), sent["trackerName"].as_str()), (Some(f.id), Some("Fake Tracker")));
    assert_eq!((sent["issues"][1]["number"].as_u64(), sent["issues"][1]["identifier"].as_str()), (Some(2), Some("fakecard:API-2998")));

    let old = crate::issues::get_issue("fakecard#1".into(), None).await.unwrap_err();
    assert!(matches!(old, IssueUnavailable::Other(said) if said == "Update Dray on this device to open Fake Tracker issues."));
}

/// Every row once, whatever size the plugin's own pages come in.
#[tokio::test]
async fn a_long_list_is_read_to_its_end_a_page_at_a_time() {
    let f = fake("fakepaged", "good");
    let q = query(IssueScope::All);
    let (mut keys, mut after, mut longest) = (Vec::new(), None, 0);
    for _ in 0..6 {
        let page = list(f.id, &q, after.as_deref(), 100).await.unwrap();
        longest = longest.max(page.issues.len());
        keys.extend(page.issues.into_iter().map(|i| i.identifier));
        after = page.next;
    }
    // Three of the plugin's forties make a page, or fewer where it was too
    // slow for them all: the cursor goes on from there, none lost, none twice.
    assert_eq!(longest, 120);
    let unique: HashSet<&String> = keys.iter().collect();
    assert_eq!((keys.len(), Some(unique.len().to_string())), (unique.len(), after));

    let last = list(f.id, &q, Some("2480"), 100).await.unwrap();
    assert_eq!((last.issues.len(), last.next), (20, None));
}

/// A tag picked off a list is resolved off it, so the send waits on nothing.
#[tokio::test]
async fn a_listed_issue_is_tagged_without_asking_again() {
    let f = fake("fakeseen", "good");
    listed(f.id, &query(IssueScope::All), 40).await.unwrap();
    let before = f.calls();
    assert_eq!(resolve(f.id, "api-3000").await.unwrap().identifier, "fakeseen:API-3000");
    assert_eq!(f.calls(), before);
}

/// A plugin that dies mid-write may have sent it. One that failed before the
/// write, reading its projects, has not, and never says it might.
#[tokio::test]
async fn a_write_says_it_may_have_landed_only_once_it_was_sent() {
    let new = || NewIssue { title: "x".into(), project: Some("Website".into()), ..Default::default() };
    let drops = fake("fakedrops", "drops");
    let who = envelope::find_tracker(drops.id).unwrap().label;
    let said = |done: &str| format!("The {who} plugin answered nothing Dray reads: ConnectionResetError: Connection reset by peer. This may have been {done}. Look in {who} before you try again.");
    assert_eq!(create(drops.id, new()).await.unwrap_err().message, said("created"));
    assert_eq!(comment(drops.id, "WEB-1", None, "Same here").await.unwrap_err().message, said("posted"));

    let unreached = fake("fakeunreached", "unreached");
    let fault: IssueUnavailable = create(unreached.id, new()).await.unwrap_err().into();
    assert!(matches!(&fault, IssueUnavailable::Other(said) if said.contains("couldn't be reached")), "{fault:?}");
}

/// The whole point of a process per call: one that hangs costs its own list
/// alone, and is gone with what it started once Dray gives up on it.
#[tokio::test]
async fn a_hung_plugin_never_holds_up_another() {
    let slow = fake("fakeslowlist", "slow");
    let good = fake("fakequick", "good");
    let started = Instant::now();
    let q = query(IssueScope::All);
    let hung = tokio::join!(
        async { futures_util::future::join_all((0..12).map(|_| listed(slow.id, &q, 40))).await },
        async {
            assert_eq!(listed(good.id, &q, 40).await.unwrap().len(), 40);
            started.elapsed()
        }
    );
    assert!(hung.1 < READ, "the other tracker answered in {:?}", hung.1);
    assert!(hung.0.iter().all(|r| r.as_ref().unwrap_err().code == "unreachable"));
    assert!(started.elapsed() < READ * 3, "a dozen waited their turn past the deadline: {:?}", started.elapsed());
}

#[tokio::test]
async fn a_broken_plugin_says_so_and_never_the_secret() {
    for (id, mode, says) in [
        ("fakecrash", "crash", "it fell over"),
        ("fakehtml", "notjson", "nothing Dray reads"),
        ("fakeendless", "endless", "more than 8 MB"),
        ("fakeshape", "wrongshape", "ok.issues is missing"),
        ("fakenone", "none/at/all", ""),
    ] {
        let f = fake(id, mode);
        let got = listed(f.id, &query(IssueScope::All), 40).await;
        if says.is_empty() {
            got.unwrap();
            continue;
        }
        let e = got.unwrap_err();
        assert!(e.message.contains(says), "{mode}: {}", e.message);
        assert!(!e.message.contains("fake-token"), "{mode}: {}", e.message);
    }
}

#[tokio::test]
async fn a_dropped_key_asks_to_connect_again() {
    let f = fake("fakedropped", "dropped");
    let e = listed(f.id, &query(IssueScope::All), 40).await.unwrap_err();
    assert!(!e.message.contains("fake-token"), "{}", e.message);
    assert!(matches!(IssueUnavailable::from(e), IssueUnavailable::Unauthorized));
}

/// One bad row costs that row, and what can't be trusted on a good one goes.
#[tokio::test]
async fn a_bad_row_never_costs_the_good_ones() {
    let f = fake("fakebadrows", "badrows");
    let rows = listed(f.id, &query(IssueScope::All), 40).await.unwrap();
    assert_eq!(rows.iter().map(|r| r.identifier.as_str()).collect::<Vec<_>>(), ["fakebadrows:WEB-3", "fakebadrows:WEB-9"]);
    let odd = &rows[1];
    assert_eq!((odd.url.as_str(), odd.priority, odd.created_at.as_str(), odd.labels.len()), ("", IssuePriority::None, "", 0));
}

#[tokio::test]
async fn a_rate_limit_is_waited_out_without_asking() {
    let f = fake("fakelimited", "limited");
    let e = listed(f.id, &query(IssueScope::All), 40).await.unwrap_err();
    assert!(e.message.contains("40s"), "{}", e.message);
    let asked = f.calls();
    assert_eq!(listed(f.id, &query(IssueScope::All), 40).await.unwrap_err().code, "rate_limited");
    assert_eq!(f.calls(), asked, "nothing is asked until it is over");
}

#[tokio::test]
async fn a_cursor_that_never_moves_ends_the_read() {
    let f = fake("fakeloop", "loop");
    assert_eq!(listed(f.id, &query(IssueScope::All), 40).await.unwrap().len(), 1);
    assert_eq!(f.calls(), 2);
    let again = list(f.id, &query(IssueScope::All), Some("same"), 40).await.unwrap();
    assert_eq!(again.next, None, "the cursor it was handed is not a new one");
}

#[test]
fn a_field_names_its_page_with_what_is_filled_in() {
    let field = |url: &str| Field { id: "token".into(), label: "Token".into(), secret: true, optional: false, url: Some(url.into()) };
    let given: Auth = [("site", "acme.example.com/"), ("key", "a b&c")].map(|(k, v)| (k.to_string(), v.to_string())).into();
    assert_eq!(field_url(&field("{site}/keys"), &given).as_deref(), Some("https://acme.example.com/keys"));
    assert_eq!(field_url(&field("https://t.co/a?key={key}"), &given).as_deref(), Some("https://t.co/a?key=a%20b%26c"));
    assert_eq!(field_url(&field("{none}/keys"), &given), None);
}

#[tokio::test]
async fn a_missing_field_is_named_with_where_it_is() {
    let _f = fake("fakefields", "good");
    let a = envelope::find_tracker("fakefields").unwrap();
    let e = filled(a, &Auth::new()).unwrap_err();
    assert_eq!(e, "Fake Tracker needs its Token. Find it at https://example.com/token");
    let kept = filled(a, &[("token".to_string(), " t \n".to_string()), ("other".into(), "x".into())].into()).unwrap();
    assert_eq!(kept.into_iter().collect::<Vec<_>>(), [("token".to_string(), "t".to_string())]);
}

/// The checker passes the fake where it behaves, writes and all.
#[tokio::test]
async fn the_check_passes_a_good_plugin() {
    let f = fake("fakechecked", "good");
    let report = check(f.dir.to_str().unwrap(), signed("good"), Some("Website")).await.unwrap();
    let bad: Vec<_> = report.lines.iter().filter(|l| l.verdict != Verdict::Pass).collect();
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(report.lines.iter().any(|l| l.step == "update" && l.said.contains("Done")));
}

/// A tracker whose issues have no priority isn't sent one.
#[tokio::test]
async fn a_new_issue_names_a_priority_only_where_there_are_some() {
    let f = fake_from("fakenopriority", "good", &include_str!("fake_tracker/plugin.json").replace(r#", "priority"]"#, "]"));
    let new = |priority: &str| NewIssue { title: "x".into(), project: Some("website".into()), priority: Some(priority.into()), ..Default::default() };
    assert_eq!(create(f.id, new("high")).await.unwrap_err().code, "unsupported");
    create(f.id, new("none")).await.unwrap();
}

/// A tracker with no list of everything is never asked for one.
#[tokio::test]
async fn the_check_asks_only_the_scopes_named() {
    let f = fake("fakenoall", "noall");
    let at = f.dir.join(envelope::MANIFEST);
    let manifest = std::fs::read_to_string(&at).unwrap().replace(r#"["assigned", "created", "all"]"#, r#"["created", "assigned"]"#);
    std::fs::write(&at, manifest).unwrap();
    let report = check(f.dir.to_str().unwrap(), signed("noall"), None).await.unwrap();
    let bad: Vec<_> = report.lines.iter().filter(|l| l.verdict != Verdict::Pass && l.step != "writes").collect();
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(report.lines.iter().any(|l| l.step == "list one project") && report.lines.iter().any(|l| l.step == "search"));
}

/// Picking a project brings its own labels and keeps the others to pick.
#[tokio::test]
async fn one_projects_filters_still_name_every_project() {
    let f = fake("fakefilters", "good");
    let all = filters(f.id, None).await.unwrap();
    let own = filters(f.id, Some("p-api")).await.unwrap();
    let ids = |f: &IssueFilters| f.projects.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!((ids(&all), ids(&own)), (vec!["p-web".into(), "p-api".into()], vec!["p-web".to_string(), "p-api".into()]));
    assert_eq!(own.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["bug", "only API"]);
    assert_eq!(own.team_states.len(), 2);
}

#[tokio::test]
async fn the_check_names_what_is_wrong() {
    for (mode, step, says) in [
        ("badrows", "list assigned open", "issues[0].key is missing"),
        ("wrongshape", "list assigned open", "ok.issues is missing"),
        ("crash", "whoami", "printed a secret"),
        ("loop", "list assigned open", "came back twice"),
    ] {
        let f = fake("fakefailing", mode);
        let report = check(f.dir.to_str().unwrap(), signed(mode), None).await.unwrap();
        assert!(report.lines.iter().any(|l| l.verdict == Verdict::Fail && l.step == step && l.said.contains(says)), "{mode}: {:#?}", report.lines);
    }
}

#[test]
fn a_crash_is_told_by_the_line_that_names_it() {
    let python = "Traceback (most recent call last):\n  File \"/home/ada/p.py\", line 4, in <module>\n    go()\nKeyError: 'id'\n";
    assert_eq!(error_line(python), "KeyError: 'id'");
    let node = "file:///home/ada/p.mjs:3\nthrow new Error()\n\nTypeError: x is not a function\n    at file:///home/ada/p.mjs:3:7\n\nNode.js v24.1.0\n";
    assert_eq!(error_line(node), "TypeError: x is not a function");
    assert_eq!(error_line("sh: 1: jq: not found\n"), "sh: 1: jq: not found");
    assert_eq!(error_line(""), "");
}
