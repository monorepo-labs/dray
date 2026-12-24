use super::*;
use crate::highlight::{Kind, Known, Segment, highlight_segments, split_mention};

fn span(start: usize, end: usize, query: &str) -> Option<Span> {
    Some(Span {
        start,
        end,
        query: query.into(),
    })
}

fn at(text: &str, caret: usize) -> Span {
    mention_span(text, caret).expect("a mention")
}

#[test]
fn opens_on_the_at_that_starts_the_line() {
    assert_eq!(mention_span("@src/lib", 8), span(0, 8, "src/lib"));
    assert_eq!(mention_span("@", 1), span(0, 1, ""));
}

#[test]
fn finds_the_mention_the_caret_is_in() {
    assert_eq!(
        mention_span("look at @src/App.tsx please", 19),
        span(8, 20, "src/App.tsx")
    );
    let two = "@a/one.ts and @b/two.ts";
    assert_eq!(at(two, 3).query, "a/one.ts");
    assert_eq!(at(two, 20).query, "b/two.ts");
}

#[test]
fn ignores_the_at_inside_an_email_address() {
    assert_eq!(mention_span("mail me@example.com", 12), None);
    assert_eq!(mention_span("me@example.com", 5), None);
}

#[test]
fn stays_shut_when_the_caret_is_outside_any_mention() {
    assert_eq!(mention_span("@src/App.tsx please", 16), None);
    assert_eq!(mention_span("@src/App.tsx please", 0), None);
    assert_eq!(mention_span("@a", 9), None);
}

#[test]
fn reads_the_whole_token_when_the_caret_is_mid_path() {
    assert_eq!(at("@src/lib/slash.ts", 5).query, "src/lib/slash.ts");
}

#[test]
fn replaces_the_typed_mention_and_leaves_the_caret_past_a_space() {
    let next = apply_mention("@src/li", &at("@src/li", 7), "src/lib/slash.ts");
    assert_eq!(next.text, "@src/lib/slash.ts ");
    assert_eq!(next.caret, next.text.len());
}

#[test]
fn reuses_the_existing_space_rather_than_doubling_it() {
    let text = "read @src/li and report";
    let next = apply_mention(text, &at(text, 12), "src/lib/slash.ts");
    assert_eq!(next.text, "read @src/lib/slash.ts and report");
    assert_eq!(next.caret, "read @src/lib/slash.ts ".len());
}

#[test]
fn cuts_a_span_from_before_an_edit_to_the_text() {
    let old = Span {
        start: 1,
        end: 9,
        query: String::new(),
    };
    assert_eq!(apply_mention("éa", &old, "b.ts").text, "@b.ts ");
}

#[test]
fn leaves_an_earlier_mention_alone() {
    let text = "@a/one.ts and @b/tw";
    assert_eq!(
        apply_mention(text, &at(text, 19), "b/two.ts").text,
        "@a/one.ts and @b/two.ts "
    );
}

#[test]
fn a_name_that_needs_quoting_round_trips_chipped_whole() {
    for name in [
        "my file.ts",
        "Shot 1.54.58\u{202f}PM.png",
        "he said \"x\" now.md",
        "q\".md",
        "at @home [x] (1).txt",
        "файл",
        "end)",
    ] {
        let path = format!("docs/{name}");
        let mention = mention_of(&path);
        let runs = highlight_segments(&format!("see {mention} now"), &Known::default());
        assert_eq!(
            runs,
            [
                Segment::new(Kind::Text, "see "),
                Segment::new(Kind::Mention, mention.as_str()),
                Segment::new(Kind::Text, " now"),
            ]
        );
        assert_eq!(mention_path(&mention), path);
        assert_eq!(split_mention(&mention), ("@docs/".to_string(), name.to_string()));
    }
}

#[test]
fn leaves_an_ordinary_path_bare() {
    assert_eq!(mention_of("src/app/[id]/a@b.ts"), "@src/app/[id]/a@b.ts");
}

#[test]
fn searches_on_the_words_typed_inside_an_open_quote() {
    assert_eq!(mention_span("see @\"my fi", 11), span(4, 11, "my fi"));
}

#[test]
fn edits_a_placed_one_whole_and_lets_go_of_it_after() {
    let text = "@\"my file.ts\" and more";
    assert_eq!(mention_span(text, 6), span(0, 13, "my file.ts"));
    assert_eq!(mention_span(text, 17), None);
    assert_eq!(apply_mention(text, &at(text, 6), "b.ts").text, "@b.ts and more");
}

#[test]
fn is_plain_text_until_its_quote_closes() {
    let text = "see @\"docs/my notes.txt";
    assert_eq!(
        highlight_segments(text, &Known::default()),
        [Segment::new(Kind::Text, text)]
    );
}

#[test]
fn leaves_a_quote_that_opens_no_mention_alone() {
    assert_eq!(mention_span("me@\"x y", 7), None);
    let runs = highlight_segments("say \"@\" twice", &Known::default());
    assert!(runs.iter().all(|s| s.kind == Kind::Text));
}
