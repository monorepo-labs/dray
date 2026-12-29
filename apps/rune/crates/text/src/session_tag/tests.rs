use dray_core::store::SessionIndexItem;
use serde_json::json;

use super::*;
use crate::highlight::{Kind, Known, Segment, highlight_segments};

const ID: &str = "019a3f2c-7b41-7d3e-9f80-12ab34cd56ef";
const OTHER: &str = "019a3f2c-7b41-7d3e-9f80-12ab34cd56aa";

fn item(id: &str, title: &str, archived: bool) -> SessionIndexItem {
    serde_json::from_value(json!({
        "sessionId": id, "harness": "claude_code", "cwd": "/repo", "projectPath": "/repo",
        "branch": null, "worktreeName": null, "title": title, "model": "haiku",
        "created": "2026-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z",
        "archived": archived, "pinned": false,
    }))
    .expect("a session")
}

fn span(start: usize, end: usize, query: &str) -> Option<Span> {
    Some(Span {
        start,
        end,
        query: query.into(),
    })
}

fn tags(text: &str) -> Vec<Segment> {
    let mut runs = highlight_segments(text, &Known::default());
    assert_eq!(runs.iter().map(|s| s.text.as_str()).collect::<String>(), text);
    runs.retain(|s| s.kind == Kind::Session);
    runs
}

#[test]
fn opens_on_a_bare_ampersand_and_reads_the_token_to_its_end() {
    assert_eq!(session_span("&", 1), span(0, 1, ""));
    assert_eq!(session_span("tell &logi about it", 10), span(5, 10, "logi"));
}

#[test]
fn stays_shut_where_the_ampersand_does_not_open_a_word() {
    assert_eq!(session_span("A&B", 3), None);
    assert_eq!(session_span("nothing here", 4), None);
}

#[test]
fn does_not_reopen_inside_a_placed_tags_id() {
    let text = session_tag("Fix login", ID);
    assert_eq!(session_span(&text, text.len()), None);
}

#[test]
fn writes_the_title_and_the_id_with_one_trailing_space() {
    let text = "ask &log to check";
    let at = session_span(text, 8).expect("a tag");
    let placed = format!("ask &Fix the login redirect ({ID})");
    assert_eq!(
        apply_session(text, &at, "Fix the login redirect", ID),
        Edited {
            text: format!("{placed} to check"),
            caret: placed.len() + 1
        }
    );
}

#[test]
fn does_not_double_the_space_already_there() {
    let at = session_span("&l ok", 2).expect("a tag");
    assert_eq!(apply_session("&l ok", &at, "L", ID).text, format!("&L ({ID}) ok"));
}

#[test]
fn splits_a_tag_into_the_half_worth_reading_and_the_address() {
    let tag = session_tag("Fix the login redirect", ID);
    let text = format!("{tag} please");
    let parsed = parse_session_tag(&text, 0).expect("a tag");
    assert_eq!(
        parsed,
        Tag {
            text: &tag,
            head: "&Fix the login redirect",
            trail: &format!(" ({ID})"),
            id: ID
        }
    );
    assert_eq!(format!("{}{}", parsed.head, parsed.trail), parsed.text);
}

#[test]
fn closes_on_the_first_id_so_a_title_holding_brackets_survives() {
    let text = format!("&Fix (login) redirect ({ID})");
    let parsed = parse_session_tag(&text, 0).expect("a tag");
    assert_eq!((parsed.head, parsed.id), ("&Fix (login) redirect", ID));
}

#[test]
fn refuses_anything_that_is_not_a_real_id() {
    assert_eq!(parse_session_tag("&Fix login (nope)", 0), None);
    assert_eq!(parse_session_tag("&Fix login", 0), None);
}

#[test]
fn filters_sessions() {
    let sessions = [
        item(ID, "Fix the login redirect", false),
        item(OTHER, "Rewrite the parser", false),
        item("c", "Old login work", true),
    ];
    let ids = |self_id: Option<&str>, query: &str| {
        filter_sessions(&sessions, self_id, query)
            .iter()
            .map(|s| s.session_id.clone())
            .collect::<Vec<_>>()
    };
    // The session being typed in, and settled ones, are dropped.
    assert_eq!(ids(Some(ID), ""), [OTHER]);
    assert_eq!(ids(None, "login"), [ID]);
    assert!(ids(None, "nothing").is_empty());
}

#[test]
fn names_only_the_titles_carried_twice() {
    let mut sessions = vec![
        item(ID, "Fix the login redirect", false),
        item(OTHER, "Rewrite the parser", false),
    ];
    assert!(ambiguous_titles(&sessions).is_empty());
    sessions.push(item("d", "Rewrite the parser", false));
    assert_eq!(ambiguous_titles(&sessions), HashSet::from(["Rewrite the parser"]));
}

#[test]
fn paints_a_whole_tag_as_one_run() {
    let found = tags(&format!("ask {} to report back", session_tag("Fix login", ID)));
    assert_eq!(found[0].text, format!("&Fix login ({ID})"));
    assert_eq!(found[0].inner.as_deref(), Some("&Fix login"));
    assert_eq!(found[0].id.as_deref(), Some(ID));
}

#[test]
fn leaves_an_ampersand_in_prose_alone() {
    assert!(tags("Ben & Jerry (not a tag)").is_empty());
}

#[test]
fn keeps_two_tags_in_one_sentence_apart() {
    let (one, two) = (session_tag("Fix login", ID), session_tag("Rewrite parser", OTHER));
    let found = tags(&format!("ask {one} and {two} to compare"));
    let read: Vec<_> = found.iter().map(|s| (s.id.as_deref(), s.inner.as_deref())).collect();
    assert_eq!(
        read,
        [(Some(ID), Some("&Fix login")), (Some(OTHER), Some("&Rewrite parser"))]
    );
}

#[test]
fn writes_no_id_of_the_titles_own() {
    let found = tags(&session_tag(&format!("Investigate ({OTHER}) failure"), ID));
    assert_eq!(found[0].id.as_deref(), Some(ID));
    assert_eq!(found[0].inner.as_deref(), Some("&Investigate failure"));
}

#[test]
fn closes_early_on_a_title_that_carries_an_id_of_its_own() {
    let found = tags(&format!("&Investigate ({ID}) failure ({OTHER})"));
    assert_eq!(found[0].id.as_deref(), Some(ID));
    assert_eq!(found[0].inner.as_deref(), Some("&Investigate"));
}

#[test]
fn a_bot_tag_counts_only_for_a_known_bot() {
    let tag = bot_tag(&format!("Dray\n@Bot & ({OTHER}) co"), ID);
    assert_eq!(tag, format!("@Dray Bot co ({ID})"));
    let text = format!("see @src/a.ts and {tag} now");
    let known = Known {
        bot: &|id| id == ID,
        ..Known::default()
    };
    let runs = highlight_segments(&text, &known);
    let kinds: Vec<_> = runs.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [Kind::Text, Kind::Mention, Kind::Text, Kind::Bot, Kind::Text]);
    let run = &runs[3];
    assert_eq!((run.kind, run.inner.as_deref()), (Kind::Bot, Some("@Dray Bot co")));
    assert_eq!(run.id.as_deref(), Some(ID));
    // Or a file followed by some id would lose its mention.
    let run = &highlight_segments(&format!("@README.md ({ID})"), &Known::default())[0];
    assert_eq!((run.kind, run.text.as_str()), (Kind::Mention, "@README.md"));
}

#[test]
fn places_a_bot_over_the_token() {
    let text = "ask @Op please";
    let at = crate::mention::mention_span(text, 7).expect("a mention");
    let placed = format!("ask @Ops ({ID})");
    assert_eq!(
        apply_bot(text, &at, "Ops", ID),
        Edited {
            text: format!("{placed} please"),
            caret: placed.len() + 1
        }
    );
}

#[test]
fn lets_this_mac_tag_every_machine() {
    let none = HashSet::new();
    assert!(can_tag_from("local", ID, "dray://vps/repo", &none));
    assert!(can_tag_from("local", ID, "/repo", &none));
}

#[test]
fn lets_a_remote_tag_itself_and_only_what_it_reaches() {
    let (none, reached) = (HashSet::new(), HashSet::from([ID.to_string()]));
    assert!(can_tag_from("vps", ID, "dray://vps/repo", &none));
    assert!(!can_tag_from("vps", ID, "/repo", &none));
    assert!(!can_tag_from("vps", ID, "dray://box/repo", &none));
    assert!(can_tag_from("vps", ID, "/repo", &reached));
    assert!(!can_tag_from("vps", OTHER, "/repo", &reached));
}
