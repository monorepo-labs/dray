//! The cases of `mention`, `sessionTag`, `issue` and `prMention`'s tests that
//! cover what is here.

use dray_core::store::SessionIndexItem;
use ui_base::json;
use ui_base::store::fixture::session_json;

use super::*;

const ID: &str = "019a5c2e-7f3b-7c41-9d20-3b1f0e6a8c55";
const OTHER: &str = "019a5c2e-7f3b-7c41-9d20-3b1f0e6a8c66";

fn span(start: usize, end: usize, query: &str) -> Option<Span> {
    Some(Span {
        start,
        end,
        query: query.into(),
    })
}

#[test]
fn a_mention_opens_on_its_own_word_and_reads_it_whole() {
    assert_eq!(mention_span("@src/lib", 8), span(0, 8, "src/lib"));
    assert_eq!(mention_span("@", 1), span(0, 1, ""));
    assert_eq!(
        mention_span("look at @src/App.tsx please", 19),
        span(8, 20, "src/App.tsx")
    );
    let two = "@a/one.ts and @b/two.ts";
    assert_eq!(mention_span(two, 3).unwrap().query, "a/one.ts");
    assert_eq!(mention_span(two, 20).unwrap().query, "b/two.ts");
    assert_eq!(mention_span("@src/lib/slash.ts", 5).unwrap().query, "src/lib/slash.ts");
}

#[test]
fn a_mention_ignores_an_email_address_and_a_caret_elsewhere() {
    assert_eq!(mention_span("mail me@example.com", 12), None);
    assert_eq!(mention_span("me@example.com", 5), None);
    assert_eq!(mention_span("@src/App.tsx please", 16), None);
    assert_eq!(mention_span("@src/App.tsx please", 0), None);
}

#[test]
fn a_quoted_mention_is_one_token() {
    let text = r#"read @"my file.ts" now"#;
    assert_eq!(mention_span(text, 10), span(5, 18, "my file.ts"));
    assert_eq!(mention_span(text, 22), None);
    assert_eq!(mention_span(r#"read @"my fi"#, 12), span(5, 12, "my fi"));
}

#[test]
fn a_file_pick_leaves_one_space_and_the_rest_alone() {
    let pick = |text: &str, caret, path| apply_mention(text, &mention_span(text, caret).unwrap(), path);
    assert_eq!(
        pick("@src/li", 7, "src/lib/slash.ts"),
        ("@src/lib/slash.ts ".into(), 18)
    );
    let (text, caret) = pick("read @src/li and report", 12, "src/lib/slash.ts");
    assert_eq!(text, "read @src/lib/slash.ts and report");
    assert_eq!(caret, "read @src/lib/slash.ts ".len());
    assert_eq!(
        pick("@a/one.ts and @b/tw", 19, "b/two.ts").0,
        "@a/one.ts and @b/two.ts "
    );
}

#[test]
fn a_path_a_bare_mention_would_cut_short_is_quoted() {
    assert_eq!(mention_of("src/a.ts"), "@src/a.ts");
    assert_eq!(mention_of("my file.ts"), "@\"my file.ts\"");
    assert_eq!(mention_of("notes (1)"), "@\"notes (1)\"");
    assert_eq!(mention_of("a\"b c"), "@\"a\\\"b c\"");
}

#[test]
fn a_task_tag_opens_on_a_word_and_not_inside_a_placed_one() {
    assert_eq!(session_span("&", 1), span(0, 1, ""));
    assert_eq!(session_span("tell &logi about it", 10), span(5, 10, "logi"));
    assert_eq!(session_span("A&B", 3), None);
    assert_eq!(session_span("nothing here", 4), None);
    let placed = session_tag("Fix login", ID);
    assert_eq!(session_span(&placed, placed.len()), None);
}

#[test]
fn a_task_pick_writes_the_title_and_the_id() {
    let text = "ask &log to check";
    let next = apply_session(text, &session_span(text, 8).unwrap(), "Fix the login redirect", ID);
    let written = format!("ask &Fix the login redirect ({ID}) to check");
    let caret = format!("ask &Fix the login redirect ({ID}) ").len();
    assert_eq!(next, (written, caret));
    let text = "&l ok";
    let next = apply_session(text, &session_span(text, 2).unwrap(), "L", ID);
    assert_eq!(next.0, format!("&L ({ID}) ok"));
}

#[test]
fn a_tag_writes_no_id_of_its_titles_own() {
    let title = format!("Ask &Fix login ({OTHER}) to stop (now)");
    assert_eq!(session_tag(&title, ID), format!("&Ask &Fix login to stop (now) ({ID})"));
    assert_eq!(bot_tag("R&D  @home\nbot", ID), format!("@RD home bot ({ID})"));
}

fn item(id: &str, title: &str, archived: bool) -> SessionIndexItem {
    let row = session_json(id, title, "2026-01-01T09:00:00Z", json!({}));
    let mut item: SessionIndexItem = serde_json::from_value(row).unwrap();
    item.archived = archived;
    item
}

#[test]
fn the_task_list_drops_its_own_and_settled_ones_and_narrows_on_the_title() {
    let sessions = [
        item(ID, "Fix the login redirect", false),
        item(OTHER, "Rewrite the parser", false),
        item("c", "Old login work", true),
    ];
    let ids = |own, query| -> Vec<_> {
        let found = filter_sessions(&sessions, own, query);
        found.into_iter().map(|s| s.session_id.clone()).collect()
    };
    assert_eq!(ids(Some(ID), ""), [OTHER]);
    assert_eq!(ids(None, "login"), [ID]);
    assert!(ids(None, "nothing").is_empty());

    let twin = item("d", "Rewrite the parser", false);
    let all: Vec<_> = sessions.iter().collect();
    assert!(ambiguous_titles(&all).is_empty());
    let all: Vec<_> = all.into_iter().chain([&twin]).collect();
    assert_eq!(ambiguous_titles(&all), HashSet::from(["Rewrite the parser"]));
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
    let (text, caret) = insert_issue(text, &issue_span(text, 7).unwrap(), 7, "DRA-53", "Fix it");
    assert_eq!(text, "fix #DRA-53 Fix it #DR");
    assert_eq!(issue_span(&text, caret).unwrap().query, "DR");
    assert_eq!(cut_range(&text, text.len(), 4, 18), ("fix #DR".into(), 7));
}

#[test]
fn an_issue_pick_writes_the_identifier_and_the_title() {
    let pick = |text: &str, caret, title| apply_issue(text, &issue_span(text, caret).unwrap(), "DRA-53", title);
    let (text, caret) = pick("fix #DRA", 8, "Issue tracker integration");
    assert_eq!(text, "fix #DRA-53 Issue tracker integration ");
    assert_eq!(caret, text.len());
    let (text, caret) = pick("fix #DR now", 7, "Fix it");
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

#[test]
fn a_quote_with_only_an_escaped_one_after_it_closes_there() {
    let text = r#"@"a\" b"#;
    assert_eq!(quoted_end(text, 0), Some(5));
    assert_eq!(quoted_end(r#"@"a\"b" c"#, 0), Some(7));
    assert_eq!(quoted_end(r#"@"" x""#, 0), None);
}
