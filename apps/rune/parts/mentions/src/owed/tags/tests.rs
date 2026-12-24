//! The cases of `issue`'s tests that cover what is here.

use super::*;

fn span(start: usize, end: usize, query: &str) -> Option<Span> {
    Some(Span {
        start,
        end,
        query: query.into(),
    })
}

fn issue_tags(text: &str) -> Vec<Tag> {
    super::issue_tags(text, &|id| id == "0f8fad5b-d9cb-469f-a165-70867728950e", &|id| {
        id == "jira"
    })
}

#[test]
fn an_issue_tag_opens_on_a_hash_that_opens_a_word() {
    assert_eq!(issue_span("fix #DRA-53 now", 11), span(4, 11, "DRA-53"));
    assert_eq!(issue_span("#", 1), span(0, 1, ""));
    assert!(issue_span("border #fff", 11).is_some());
    assert_eq!(issue_span("color:#fff", 10), None);
    assert_eq!(issue_span("see (#DRA", 9), span(5, 9, "DRA"));
    assert_eq!(issue_span("#DRA-53", 4).unwrap().query, "DRA-53");
    assert_eq!(issue_span("plain words", 5), None);
    assert_eq!(issue_span("#DRA-53 after", 13), None);
}

#[test]
fn picking_several_keeps_the_query_open_and_takes_one_back_out() {
    let text = "fix #DR";
    let Edited { text, caret } = insert_issue(text, &issue_span(text, 7).unwrap(), 7, "DRA-53", "Fix it");
    assert_eq!(text, "fix #DRA-53 Fix it #DR");
    assert_eq!(issue_span(&text, caret).unwrap().query, "DR");
    let cut = Edited {
        text: "fix #DR".into(),
        caret: 7,
    };
    assert_eq!(cut_range(&text, text.len(), 4, 18), cut);
}

#[test]
fn an_issue_pick_writes_the_identifier_and_the_title() {
    let pick = |text: &str, caret, title| apply_issue(text, &issue_span(text, caret).unwrap(), "DRA-53", title);
    let Edited { text, caret } = pick("fix #DRA", 8, "Issue tracker integration");
    assert_eq!(text, "fix #DRA-53 Issue tracker integration ");
    assert_eq!(caret, text.len());
    let Edited { text, caret } = pick("fix #DR now", 7, "Fix it");
    assert_eq!(text, "fix #DRA-53 Fix it now");
    assert_eq!(&text[caret..], "now");
    assert_eq!(issue_tag("DRA-53", ""), "#DRA-53");
}

#[test]
fn a_placed_tag_runs_to_the_end_of_the_title_this_app_wrote() {
    remember_title("DRA-77", "Fix");
    let tags = issue_tags("(#DRA-77 Fix) and #DRA-77 Fixed, #fff #a/b#1.");
    let runs: Vec<_> = tags.iter().map(|t| (t.identifier.as_str(), t.start, t.end)).collect();
    assert_eq!(runs, [("dra-77", 1, 12), ("dra-77", 18, 25), ("a/b#1", 38, 44)]);
}

#[test]
fn a_row_drops_what_every_row_beside_it_shares() {
    assert_eq!(short_identifier("monorepo-labs/dray#121"), "#121");
    assert_eq!(short_identifier("DRA-53"), "DRA-53");
    assert_eq!(short_identifier("jira:WEB-12"), "WEB-12");
}

#[test]
fn an_issue_inside_another_run_is_no_tag() {
    let ids = |text: &str| -> Vec<String> { issue_tags(text).into_iter().map(|t| t.identifier).collect() };
    let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
    for text in [
        "`see #DRA-1`".to_string(),
        "**fix #DRA-1**".into(),
        "[a #DRA-1](https://example.com)".into(),
        format!("&Fix #DRA-1 thing ({id})"),
        format!("@Bot #DRA-1 ({id})"),
        "@\"a #DRA-1.md\"".into(),
        "call(#DRA-1)".into(),
    ] {
        assert!(ids(&text).is_empty(), "{text}");
    }
    for text in [
        "2 * 3 #DRA-1 * 4",
        "a ` #DRA-1",
        "see (#DRA-1),",
        "a_b #DRA-1 c_d",
        "&no #DRA-1",
        "[x] #DRA-1",
    ] {
        assert_eq!(ids(text), ["dra-1"], "{text}");
    }
    assert_eq!(ids("#jira:WEB-1 #trello:WEB-1"), ["jira:web-1"]);
    assert_eq!(ids("`a` #DRA-1 `b` #DRA-2"), ["dra-1", "dra-2"]);
}

#[test]
fn a_title_that_holds_a_mark_is_not_joined() {
    remember_title("DRA-7", "Fix `foo` crash");
    let tag = &issue_tags("#DRA-7 Fix `foo` crash")[0];
    assert_eq!((tag.start, tag.end), (0, 6));
}

#[test]
fn a_long_line_of_unpaired_marks_is_read_once() {
    let text = "*a ".repeat(40_000) + "#DRA-1";
    let start = std::time::Instant::now();
    assert_eq!(issue_tags(&text).len(), 1);
    assert!(start.elapsed().as_secs() < 5);
}
