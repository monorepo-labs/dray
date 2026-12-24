//! `lib/richText.test.ts`, case for case.

#[path = "../fixtures/draft.rs"]
mod draft;

use draft::parse;
use ui_editor::{Entry, Placed, chip_label, diff_range, push_entry};
use ui_text::highlight::{Kind, Segment};

const ID: &str = "0195f2a1-8c3d-7e4b-9f11-2ab7c0d3e5f6";

fn place(text: &str, caret: Option<usize>) -> Vec<Placed> {
    ui_editor::place(parse(text), caret)
}

fn label(text: &str) -> Option<String> {
    chip_label(&parse(text)[0])
}

fn labels(placed: &[Placed]) -> Vec<Option<&str>> {
    placed.iter().map(|p| p.label.as_deref()).collect()
}

/// Where the chips are and what they say, which is all that redraws the field.
fn chips(placed: &[Placed]) -> Vec<(usize, usize, String)> {
    let chip = |p: &Placed| Some((p.start, p.run.text.len(), p.label.clone()?));
    placed.iter().filter_map(chip).collect()
}

mod chip_labels {
    use super::*;

    #[test]
    fn keeps_a_mentions_filename_and_drops_the_path() {
        assert_eq!(
            label("@src/harness/claude_code/mapper.rs").as_deref(),
            Some("mapper.rs")
        );
    }

    #[test]
    fn keeps_a_bare_filename_whole() {
        assert_eq!(label("@README.md").as_deref(), Some("README.md"));
    }

    #[test]
    fn keeps_a_sessions_title_and_drops_the_id() {
        assert_eq!(
            label(&format!("&Fix the auth loop ({ID})")).as_deref(),
            Some("Fix the auth loop")
        );
    }

    #[test]
    fn falls_back_to_the_identifier_where_no_title_was_written() {
        assert_eq!(label("#DRA-269").as_deref(), Some("#DRA-269"));
    }

    #[test]
    fn elides_a_filename_too_long_to_fit_the_box() {
        let face = label(&format!("@src/{}.ts", "a".repeat(60))).unwrap();
        assert_eq!(face.chars().count(), 40);
        assert!(face.ends_with('…'));
    }

    #[test]
    fn never_cuts_an_emoji_in_half() {
        let face = label(&format!("@src/{}.ts", "😀".repeat(60))).unwrap();
        assert_eq!(face, format!("{}…", "😀".repeat(39)));
    }

    #[test]
    fn refuses_a_command_a_url_and_plain_prose() {
        assert_eq!(label("/caveman"), None);
        assert_eq!(label("https://drayhq.com"), None);
        assert_eq!(label("just words"), None);
    }

    #[test]
    fn reads_a_quoted_path_and_a_bot() {
        assert_eq!(label("@\"docs/my file.ts\"").as_deref(), Some("my file.ts"));
        let bot = Segment {
            inner: Some("@Scout".into()),
            ..Segment::new(Kind::Bot, format!("@Scout ({ID})"))
        };
        assert_eq!(chip_label(&bot).as_deref(), Some("Scout"));
    }
}

/// A tag is a tag to the parser after one character, so the caret decides.
mod placing {
    use super::*;

    #[test]
    fn leaves_a_mention_as_text_while_the_caret_is_inside_it() {
        assert_eq!(place("@src/lib", Some(4))[0].label, None);
    }

    #[test]
    fn leaves_it_as_text_with_the_caret_at_either_end() {
        assert_eq!(place("@src/lib", Some(8))[0].label, None);
        assert_eq!(place("@src/lib", Some(0))[0].label, None);
    }

    #[test]
    fn chips_it_once_the_caret_has_left() {
        assert_eq!(place("@src/lib.ts x", Some(13))[0].label.as_deref(), Some("lib.ts"));
    }

    #[test]
    fn chips_everything_when_nothing_is_focused() {
        assert_eq!(place("@src/lib", None)[0].label.as_deref(), Some("lib"));
    }

    #[test]
    fn chips_one_tag_while_the_other_is_being_edited() {
        let text = format!("&Task ({ID}) and @src/a.ts");
        assert_eq!(labels(&place(&text, Some(text.len()))), [Some("Task"), None, None]);
    }

    #[test]
    fn carries_a_file_glyph_on_a_mention_and_on_nothing_else() {
        let placed = place(&format!("@src/a.ts and #DRA-1 and &T ({ID})"), None);
        let files: Vec<_> = placed.iter().filter_map(Placed::file).collect();
        assert_eq!(files, ["src/a.ts"]);
        // A bot's tag opens with `@` too.
        let bot = Segment {
            inner: Some("@Scout".into()),
            ..Segment::new(Kind::Bot, format!("@Scout ({ID})"))
        };
        let placed = ui_editor::place(vec![bot], None);
        assert!(placed[0].label.is_some());
        assert_eq!(placed[0].file(), None);
    }

    #[test]
    fn reports_offsets_that_index_back_into_the_string() {
        let text = "read @a/b.ts and #DRA-269";
        for p in place(text, None) {
            assert_eq!(&text[p.start..p.end()], p.run.text);
        }
    }
}

/// What decides whether the field is drawn again. Ordinary typing must not.
mod redrawing {
    use super::*;

    #[test]
    fn does_not_move_as_prose_is_typed_beside_a_chip() {
        assert_eq!(
            chips(&place("@a/b.ts hello", Some(13))),
            chips(&place("@a/b.ts hello!", Some(14)))
        );
    }

    #[test]
    fn moves_when_a_tag_finishes_being_typed() {
        assert_ne!(chips(&place("@a/b.ts", Some(7))), chips(&place("@a/b.ts ", Some(8))));
    }

    #[test]
    fn moves_when_text_before_a_chip_shifts_it_along() {
        assert_ne!(
            chips(&place("x @a/b.ts y", Some(11))),
            chips(&place("xx @a/b.ts y", Some(12)))
        );
    }
}

mod issue_titles {
    use super::*;

    #[test]
    fn shows_the_title_keeping_the_hash_and_dropping_the_identifier() {
        let chip = &place("#DRA-269 Composer chips please", None)[0];
        assert_eq!(chip.label.as_deref(), Some("#Composer chips"));
        assert_eq!(chip.run.text, "#DRA-269 Composer chips");
    }

    #[test]
    fn leaves_the_rest_of_the_sentence_alone() {
        let text = "#DRA-269 Composer chips please";
        let back: String = place(text, None).into_iter().map(|p| p.run.text).collect();
        assert_eq!(back, text);
    }

    #[test]
    fn elides_a_title_too_long_to_sit_in_a_line_of_prose() {
        let placed = place("#DRA-900 Replace the mirrored overlay with real inline chips", None);
        let face = placed[0].label.as_deref().unwrap();
        assert_eq!(face, "#Replace the mirrored overla…");
        assert!(face.chars().count() <= 30);
    }

    #[test]
    fn refuses_a_title_that_is_only_the_start_of_a_longer_word() {
        let chip = &place("#DRA-1 Fixed the login", None)[0];
        assert_eq!(
            (chip.label.as_deref(), chip.run.text.as_str()),
            (Some("#DRA-1"), "#DRA-1")
        );
    }

    #[test]
    fn takes_a_title_the_sentence_carries_on_after_with_punctuation() {
        let chip = &place("#DRA-2 Fix, then ship", None)[0];
        assert_eq!(
            (chip.label.as_deref(), chip.run.text.as_str()),
            (Some("#Fix"), "#DRA-2 Fix")
        );
    }

    #[test]
    fn gives_the_title_back_once_the_reader_edits_it() {
        let chip = &place("#DRA-269 Composer chops", None)[0];
        assert_eq!(
            (chip.label.as_deref(), chip.run.text.as_str()),
            (Some("#DRA-269"), "#DRA-269")
        );
    }

    #[test]
    fn handles_a_tag_that_ends_the_prompt() {
        assert_eq!(
            labels(&place("#DRA-269 Composer chips", None)),
            [Some("#Composer chips")]
        );
    }
}

mod diff_ranges {
    use super::*;

    fn diff<'a>(prev: &str, next: &'a str) -> (usize, usize, &'a str) {
        let d = diff_range(prev, next);
        (d.start, d.end, d.text)
    }

    #[test]
    fn names_the_inserted_run_alone() {
        assert_eq!(diff("hello world", "hello brave world"), (6, 6, "brave "));
    }

    #[test]
    fn names_a_deletion_as_an_empty_replacement() {
        assert_eq!(diff("hello brave world", "hello world"), (6, 12, ""));
    }

    #[test]
    fn reduces_a_pick_to_the_tag_rather_than_the_prompt() {
        let (before, after) = (
            "look at @src/li and tell me",
            "look at @src/lib/richText.ts and tell me",
        );
        let (start, end, text) = diff(before, after);
        assert_eq!([&before[..start], text, &before[end..]].concat(), after);
        assert_eq!(&before[..start], "look at @src/li");
    }

    #[test]
    fn answers_an_empty_range_where_the_strings_match() {
        assert_eq!(diff("same", "same"), (4, 4, ""));
    }

    #[test]
    fn round_trips_whatever_it_is_given() {
        let cases = [
            ("", "hello"),
            ("hello", ""),
            ("abc", "abd"),
            ("aaa", "aa"),
            ("", ""),
            ("one\ntwo", "one\n\ntwo"),
            ("a😀b", "a😁b"),
            ("é", "e"),
        ];
        for (before, after) in cases {
            let (start, end, text) = diff(before, after);
            assert_eq!([&before[..start], text, &before[end..]].concat(), after);
        }
    }
}

mod undo_history {
    use super::*;

    fn entry(text: &str, caret: usize) -> Entry {
        Entry {
            text: text.into(),
            caret,
            run: None,
        }
    }

    fn texts(history: &[Entry]) -> Vec<&str> {
        history.iter().map(|e| e.text.as_str()).collect()
    }

    fn typed(text: &str) -> (Vec<Entry>, usize) {
        let mut history = vec![entry("", 0)];
        let at = (1..=text.len()).fold(0, |at, i| push_entry(&mut history, at, &text[..i], i));
        (history, at)
    }

    #[test]
    fn collapses_a_typed_word_into_one_entry() {
        let (history, at) = typed("hello");
        assert_eq!(texts(&history), ["", "hello"]);
        assert_eq!(at, 1);
    }

    #[test]
    fn breaks_the_run_at_a_space() {
        assert_eq!(texts(&typed("hello there").0), ["", "hello", "hello ", "hello there"]);
    }

    #[test]
    fn keeps_deletes_in_their_own_run() {
        let mut history = vec![entry("", 0)];
        let mut at = push_entry(&mut history, 0, "ab", 2);
        at = push_entry(&mut history, at, "a", 1);
        at = push_entry(&mut history, at, "", 0);
        assert_eq!(texts(&history), ["", "ab", ""]);
        assert_eq!(at, 2);
    }

    #[test]
    fn opens_a_new_entry_for_a_character_typed_somewhere_else() {
        let mut history = vec![entry("ab", 2)];
        let at = push_entry(&mut history, 0, "abc", 3);
        push_entry(&mut history, at, "xabc", 1);
        assert_eq!(texts(&history), ["ab", "abc", "xabc"]);
    }

    #[test]
    fn files_a_pick_as_its_own_entry() {
        let mut history = vec![entry("", 0)];
        let at = push_entry(&mut history, 0, "s", 1);
        push_entry(&mut history, at, "see @src/lib/richText.ts ", 24);
        assert_eq!(history.len(), 3);
        assert_eq!(history[2].run, None);
    }

    #[test]
    fn drops_the_redo_tail_once_an_edit_lands_on_an_undone_state() {
        let (mut history, _) = typed("hi");
        let at = push_entry(&mut history, 0, "x", 1);
        assert_eq!(texts(&history), ["", "x"]);
        assert_eq!(at, 1);
    }

    #[test]
    fn moves_the_caret_on_the_newest_entry_rather_than_filing_a_state() {
        let (mut history, at) = typed("hi");
        assert_eq!(push_entry(&mut history, at, "hi", 0), at);
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].caret, 0);
    }

    #[test]
    fn keeps_two_hundred_states() {
        let mut history = vec![entry("", 0)];
        let mut at = 0;
        for i in 0..300 {
            at = push_entry(&mut history, at, &format!("draft {i}"), 0);
        }
        assert_eq!((history.len(), at), (200, 199));
        assert_eq!(history[199].text, "draft 299");
    }
}
