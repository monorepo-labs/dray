//! `lib/issue.test.ts`, and the half of `lib/trackerPlugins.test.ts` that reads tags.

use dray_core::byo_boat::plugin::Field;
use dray_core::issues::plugin::field_url;
use dray_core::issues::{Issue, IssueRef, IssueScope, IssueStateKind, IssueTracker};

use super::{issue, names, plugins, rows, state};
use crate::*;

fn span(text: &str, caret: usize) -> Option<(usize, usize, String)> {
    issue_span(text, caret).map(|s| (s.start, s.end, s.query))
}

fn parse(text: &str) -> Option<String> {
    plugins().parse_identifier(text)
}

fn is(identifier: &str) -> Option<String> {
    Some(identifier.into())
}

#[test]
fn opens_on_a_tag_the_caret_is_inside() {
    assert_eq!(span("fix #DRA-53 now", 11), Some((4, 11, "DRA-53".into())));
}

#[test]
fn opens_on_a_bare_hash() {
    assert_eq!(span("#", 1), Some((0, 1, String::new())));
}

#[test]
fn stays_shut_on_a_hash_that_opens_no_word() {
    assert!(span("border #fff", 11).is_some());
    assert_eq!(span("color:#fff", 10), None);
}

#[test]
fn reads_the_whole_token_not_the_half_before_the_caret() {
    assert_eq!(span("#DRA-53", 4).unwrap().2, "DRA-53");
}

#[test]
fn is_none_when_the_caret_is_in_no_token() {
    assert_eq!(span("plain words", 5), None);
    assert_eq!(span("#DRA-53 after", 13), None);
}

/// Not among React's: its offsets are UTF-16's and these are bytes.
#[test]
fn a_tag_opens_behind_a_bracket_and_past_wide_letters() {
    assert_eq!(span("(#DRA", 5), Some((1, 5, "DRA".into())));
    let text = "naïve\u{a0}#DRA";
    assert_eq!(span(text, text.len()).unwrap().2, "DRA");
    assert_eq!(span("é", 1), None);
}

#[test]
fn a_kept_open_pick_goes_in_front_of_the_token() {
    let text = "fix #DR";
    let (next, caret) = insert_issue(text, &issue_span(text, 7).unwrap(), 7, "DRA-53", "Fix it");
    assert_eq!(next, "fix #DRA-53 Fix it #DR");
    assert_eq!(span(&next, caret).unwrap().2, "DR");
}

#[test]
fn a_tag_comes_back_out_with_one_of_its_spaces() {
    let text = "fix #DRA-53 Fix it #DR";
    assert_eq!(cut_range(text, text.len(), 4, 18), ("fix #DR".into(), 7));
    assert_eq!(cut_range("fix #", 5, 4, 5), ("fix".into(), 3));
}

#[test]
fn a_pick_writes_the_identifier_and_title_and_steps_past_a_space() {
    let text = "fix #DRA";
    let (next, caret) = apply_issue(
        text,
        &issue_span(text, 8).unwrap(),
        "DRA-53",
        "Issue tracker integration",
    );
    assert_eq!(next, "fix #DRA-53 Issue tracker integration ");
    assert_eq!(caret, next.len());
}

#[test]
fn a_pick_keeps_the_rest_of_the_line_and_its_one_space() {
    let text = "fix #DR now";
    let (next, caret) = apply_issue(text, &issue_span(text, 7).unwrap(), "DRA-53", "Fix it");
    assert_eq!(next, "fix #DRA-53 Fix it now");
    assert_eq!(&next[caret..], "now");
}

#[test]
fn a_tag_has_the_shape_the_core_writes() {
    assert_eq!(issue_tag("DRA-53", "One"), "#DRA-53 One");
    assert_eq!(issue_tag("DRA-53", ""), "#DRA-53");
}

#[test]
fn an_identifier_is_a_key_and_a_number() {
    assert_eq!(parse("DRA-53"), is("DRA-53"));
    assert_eq!(parse("dra-53"), is("DRA-53"));
    assert_eq!(parse("DRA-53),"), is("DRA-53"));
    for not in ["fff", "53", "1-2", "DRA-"] {
        assert_eq!(parse(not), None, "{not}");
    }
}

#[test]
fn an_identifier_is_a_repository_and_a_number_as_written() {
    assert_eq!(parse("monorepo-labs/dray#121"), is("monorepo-labs/dray#121"));
    assert_eq!(parse("Owner/Repo.js#7"), is("Owner/Repo.js#7"));
    assert_eq!(parse("a/b#1),"), is("a/b#1"));
}

#[test]
fn a_gitlab_host_is_lowercased_and_its_path_kept() {
    for (typed, read) in [
        ("Git.Corp:8443/g/p#5", "git.corp:8443/g/p#5"),
        ("GitLab.com/Acme/App#3", "gitlab.com/Acme/App#3"),
        ("Acme/Platform/App#2", "Acme/Platform/App#2"),
        ("My.Group/Sub/App#1", "my.group/Sub/App#1"),
        ("My.Org/Repo#1", "My.Org/Repo#1"),
    ] {
        assert_eq!(parse(typed), is(read));
    }
}

#[test]
fn a_saved_mixed_case_host_still_names_its_issue() {
    let p = plugins();
    let tag = parse("Git.Corp:8443/g/p#5").unwrap();
    assert!(p.same_issue("Git.Corp:8443/g/p#5", &tag));
    assert!(p.same_issue("git.corp:8443/g/p#5", &tag));
    assert!(!p.same_issue("Git.Corp:8443/g/p#6", &tag));
    assert!(!p.same_issue("Git.Corp:8443/g/P#5", &tag));
    assert!(p.same_issue("dra-53", "DRA-53"));
}

#[test]
fn a_number_with_no_repository_is_refused() {
    for not in ["123", "/repo#1", "owner/#1", "owner/repo#", "src/lib/issue.ts"] {
        assert_eq!(parse(not), None, "{not}");
    }
}

#[test]
fn the_tracker_is_read_off_the_spelling() {
    assert_eq!(tracker_of("monorepo-labs/dray#121"), IssueTracker::Github);
    assert_eq!(tracker_of("DRA-53"), IssueTracker::Linear);
    assert_eq!(tracker_of("acme/platform/app#307"), IssueTracker::Gitlab);
    assert_eq!(tracker_of("gitlab.example.com/someone/app#3"), IssueTracker::Gitlab);
}

/// The core holds the same rule, and the two decide for one tag what it opens and what is read.
#[test]
fn the_core_reads_the_same_tracker() {
    for id in [
        "monorepo-labs/dray#121",
        "DRA-53",
        "acme/platform/app#307",
        "localhost:8929/group/project#12",
        "jira:WEB-3",
        "gone:WEB-3",
    ] {
        assert_eq!(tracker_of(id), IssueTracker::of(id), "{id}");
    }
}

#[test]
fn a_gitlab_reference_keeps_its_nested_groups() {
    assert_eq!(parse("acme/platform/app#307)."), is("acme/platform/app#307"));
    assert_eq!(parse("acme//app#3"), None);
    assert_eq!(
        parse("localhost:8929/acme/web-app#3"),
        is("localhost:8929/acme/web-app#3")
    );
}

#[test]
fn a_row_drops_the_repository_every_row_shares() {
    assert_eq!(short_identifier("monorepo-labs/dray#121"), "#121");
    assert_eq!(short_identifier("DRA-53"), "DRA-53");
}

fn of(identifier: &str, kind: IssueStateKind) -> Issue {
    Issue {
        identifier: identifier.into(),
        title: identifier.into(),
        state: state("s", "Whatever this team calls it", kind),
        ..issue(0)
    }
}

#[test]
fn groups_by_kind_in_the_pages_own_order() {
    let groups = group_issues(&rows(vec![
        of("DRA-1", IssueStateKind::Completed),
        of("DRA-2", IssueStateKind::Started),
        of("DRA-3", IssueStateKind::Backlog),
        of("DRA-4", IssueStateKind::Started),
    ]));
    let labels: Vec<_> = groups.iter().map(|g| g.label).collect();
    assert_eq!(labels, ["In Progress", "Backlog", "Done"]);
    assert_eq!(names(&groups[0].issues), ["DRA-2", "DRA-4"]);
}

#[test]
fn gathers_teams_that_name_one_state_differently() {
    let mut ops = of("OPS-1", IssueStateKind::Started);
    ops.state = state("state-shipping", "Shipping", IssueStateKind::Started);
    let both = rows(vec![of("DRA-1", IssueStateKind::Started), ops]);
    assert_eq!(group_issues(&both).len(), 1);
}

#[test]
fn drops_empty_groups_and_names_the_rest_in_linears_words() {
    assert!(group_issues(&[]).is_empty());
    let both = rows(vec![
        of("DRA-1", IssueStateKind::Unstarted),
        of("DRA-2", IssueStateKind::Completed),
    ]);
    let labels: Vec<_> = group_issues(&both).iter().map(|g| g.label).collect();
    assert_eq!(labels, ["Todo", "Done"]);
}

#[test]
fn filters_by_identifier_and_title() {
    let titled = |id: &str, title: &str| Issue {
        title: title.into(),
        ..of(id, IssueStateKind::Started)
    };
    let all = rows(vec![
        titled("DRA-53", "Add issue tracker integration"),
        titled("DRA-9", "Worktree cleanup"),
    ]);
    assert_eq!(names(&filter_issues(&all, "dra-5")), ["DRA-53"]);
    assert_eq!(names(&filter_issues(&all, "cleanup")), ["DRA-9"]);
    assert_eq!(filter_issues(&all, "  "), all);
    assert!(filter_issues(&all, "zzz").is_empty());
}

#[test]
fn a_plugins_address_is_read_where_it_is_installed() {
    assert_eq!(parse("jira:WEB-3),"), is("jira:WEB-3"));
    assert_eq!(parse("Jira:WEB-3."), is("jira:WEB-3"));
    assert_eq!(parse("trello:aB3dE6gH"), is("trello:aB3dE6gH"));
    assert_eq!(parse("jira:WEB-3/x"), None);
    assert_eq!(plugins().parse_address("note:WEB-3"), None);
}

#[test]
fn a_plugin_leaves_the_other_spellings_alone() {
    assert_eq!(
        parse("localhost:8929/group/project#12"),
        is("localhost:8929/group/project#12")
    );
    assert_eq!(tracker_of("localhost:8929/group/project#12"), IssueTracker::Gitlab);
    assert_eq!(tracker_of("jira:WEB-3"), IssueTracker::Plugin("jira"));
    assert_eq!(tracker_of("gone:WEB-3"), IssueTracker::Plugin("gone"));
}

#[test]
fn a_plugins_issue_is_short_on_a_row_and_the_same_in_any_case() {
    let p = plugins();
    assert_eq!(short_identifier("jira:WEB-3"), "WEB-3");
    assert!(p.same_issue("jira:web-3", "jira:WEB-3"));
    assert!(p.tag_names("jira:WEB-3", "WEB-3"));
    assert!(!p.tag_names("jira:WEB-3", "WEB-4"));
    assert!(p.tag_names("DRA-3", "DRA-3"));
}

#[test]
fn a_bare_tag_finds_the_one_spelled_exactly_first() {
    let link = |identifier: &str| IssueRef {
        tracker: tracker_of(identifier),
        id: String::new(),
        identifier: identifier.into(),
        title: String::new(),
        url: String::new(),
    };
    let both = [link("jira:WEB-3"), link("WEB-3")];
    let p = plugins();
    assert_eq!(p.tagged_issue(&both[..1], "WEB-3"), Some(&both[0]));
    assert_eq!(p.tagged_issue(&both, "WEB-3"), Some(&both[1]));
    assert_eq!(p.tagged_issue(&both[..1], "WEB-4"), None);
}

#[test]
fn plugins_and_built_ins_answer_the_same_questions() {
    let p = plugins();
    let [jira, trello] = [IssueTracker::Plugin("jira"), IssueTracker::Plugin("trello")];
    assert_eq!([p.name(IssueTracker::Linear), p.name(jira)], ["Linear", "JIRA"]);
    assert_eq!([is_plugin(IssueTracker::Gitlab), is_plugin(jira)], [false, true]);
    let ranked = [IssueTracker::Linear, IssueTracker::Github, jira, trello].map(|t| p.has_priority(t));
    assert_eq!(ranked, [true, false, true, false]);
    assert_eq!(p.scopes(trello), [(IssueScope::All, "All")]);
}

/// The core's `field_url` is the one used, over the cases React holds its own copy to.
#[test]
fn a_field_names_its_page_with_what_is_filled_in() {
    let field = |url: &str| Field {
        id: "token".into(),
        label: "Token".into(),
        secret: true,
        optional: false,
        url: Some(url.into()),
    };
    let given = |k: &str, v: &str| [(k.to_string(), v.to_string())].into_iter().collect();
    assert_eq!(
        field_url(&field("{site}/keys"), &given("site", "acme.example.com/")),
        is("https://acme.example.com/keys")
    );
    assert_eq!(
        field_url(&field("https://t.co/a?key={key}"), &given("key", "a b&c")),
        is("https://t.co/a?key=a%20b%26c")
    );
    assert_eq!(field_url(&field("{site}/keys"), &Default::default()), None);
    assert_eq!(field_url(&field("javascript:alert(1)"), &Default::default()), None);
}

/// A span from before an edit is cut to the text there is now, as `slice` does.
#[test]
fn a_span_past_the_text_is_cut_to_it() {
    let span = IssueSpan {
        start: 9,
        end: 14,
        query: String::new(),
    };
    assert_eq!(apply_issue("ab", &span, "DRA-1", "").0, "ab#DRA-1 ");
    assert_eq!(insert_issue("ab", &span, 2, "DRA-1", "").0, "ab#DRA-1 ");
    assert_eq!(cut_range("é", 2, 1, 9), (String::new(), 0));
}
