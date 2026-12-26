use rune::{Color, InlineAlign, SpanBox, TextStyle, el};
use ui_text::highlight::{Known, highlight_segments};
use ui_theme::{Palette, Theme};

use super::{Ink, Run, Underline};
use crate::inline_mark::inline_mark;

fn ink() -> Ink {
    Ink::new(TextStyle::new(15.0, 400.0), Color::BLACK)
}

#[test]
fn white_space_collapses_across_pieces() {
    let mut run = Run::default();
    run.push(" \n one ", &ink());
    run.push(" two\tthree", &ink());
    assert_eq!(run.text, "one two three");
}

#[test]
fn a_space_after_a_picture_still_parts_it() {
    let mut run = Run::default();
    run.push("a ", &ink());
    run.slot((10.0, 10.0), InlineAlign::Middle, el());
    run.push("  in the line", &ink());
    assert_eq!(run.text, "a  in the line");
}

#[test]
fn emphasis_leans_and_the_words_round_it_do_not() {
    let mut run = Run::default();
    let look = Theme::new(Palette::Default, true, false);
    for segment in highlight_segments("a *b* c", &Known::default()) {
        if !inline_mark(&mut run, &segment, &ink(), &look) {
            run.push(&segment.text, &ink());
        }
    }
    let leans = |s: &rune::Span| s.italic.then(|| &run.text[s.start as usize..s.end as usize]);
    assert_eq!(run.text, "a b c");
    assert_eq!(run.spans.iter().filter_map(leans).collect::<Vec<_>>(), ["b"]);
}

#[test]
fn a_mark_inside_a_mark_is_both() {
    let mut run = Run::default();
    let look = Theme::new(Palette::Default, true, false);
    for segment in highlight_segments("[**a ~~*b* `c`~~**](https://a.com)", &Known::default()) {
        assert!(inline_mark(&mut run, &segment, &ink(), &look));
    }
    let said = |s: &rune::Span| (s.weight, s.italic, s.color.map(|c| c.a));
    let spans: Vec<_> = run.spans.iter().map(said).collect();
    assert_eq!(run.text, "a b c");
    let faint = Some(0.6);
    let heavy = Some(600.0);
    assert_eq!(
        spans,
        [
            (heavy, false, Some(1.0)),
            (heavy, true, faint),
            (heavy, false, faint),
            (heavy, false, faint)
        ]
    );
    assert_eq!((run.links.len(), run.boxes.len()), (1, 1));
}

#[test]
fn code_in_emphasis_stays_upright() {
    let mut run = Run::default();
    let mono = true;
    run.push(
        "d",
        &Ink {
            slant: true,
            mono,
            ..ink()
        },
    );
    assert!(run.spans.iter().all(|s| !s.italic));
}

#[test]
fn a_marker_takes_no_space_after_it() {
    let mut run = Run::default();
    run.bullet((10.0, 10.0), el());
    run.push("\n one", &ink());
    assert_eq!(run.text, "\u{2060}one");

    let mut run = Run::default();
    run.mark("1.\u{a0}", &ink());
    run.push("\n one", &ink());
    assert_eq!(run.text, "1.\u{a0}one");
}

#[test]
fn a_marker_stands_before_the_room_of_code_that_follows() {
    let mut run = Run::default();
    run.bullet((10.0, 10.0), el());
    let start = run.at();
    run.push("code", &ink());
    run.boxed(start, SpanBox::new().pad(4.0));
    assert!(run.boxes[0].0.start > run.slots[0].at);
}

#[test]
fn a_line_break_drops_the_spaces_round_it() {
    let mut run = Run::default();
    run.push("one ", &ink());
    run.line_break();
    run.push(" two", &ink());
    assert_eq!(run.text, "one\ntwo");
}

#[test]
fn a_break_with_nothing_after_it_makes_no_line() {
    let ends = |breaks: usize| {
        let mut run = Run::default();
        run.push("one ", &ink());
        (0..breaks).for_each(|_| run.line_break());
        run.finish();
        run.text
    };
    assert_eq!((ends(1), ends(2)), ("one".into(), "one\n".into()));
}

#[test]
fn the_room_round_inline_code_counts_on_its_own_line() {
    let font = TextStyle::new(15.0, 400.0);
    let lines = |count: usize, pad: f32| {
        let mut run = Run::default();
        for i in 0..count {
            if i > 0 {
                run.line_break();
            }
            let start = run.at();
            run.push("some_code", &ink());
            run.boxed(start, SpanBox::new().pad(pad));
        }
        run
    };
    let (plain, one) = (lines(1, 0.0).natural_width(font), lines(1, 4.0).natural_width(font));
    assert!((one - plain - 8.0).abs() < 0.6, "{one} from {plain}");
    assert!(
        (lines(9, 4.0).natural_width(font) - one).abs() < 0.6,
        "nine are no wider"
    );

    let mut wide = Run::default();
    for i in 0..6 {
        wide.push(if i > 0 { " " } else { "" }, &ink());
        let start = wide.at();
        wide.push("word", &ink());
        wide.boxed(start, SpanBox::new().pad(4.0));
    }
    let width = wide.natural_width(font);
    let height = |w: f32| wide.height(font, w);
    assert_eq!(height(width + 1.0), height(9999.0));
    assert!(
        height(width - 20.0) > height(9999.0),
        "it wraps where it is drawn wrapping"
    );
}

/// What is drawn of `said` cut to three lines as wide as `room`.
fn clamped(said: &str, room: &str) -> String {
    let font = TextStyle::new(15.0, 400.0);
    let ink = Ink { keeps: true, ..ink() };
    let mut run = Run::default();
    run.push(room, &ink);
    let width = run.natural_width(font).ceil();
    let mut run = Run::default();
    run.push(said, &ink);
    if let Some(at) = run.clamp_at(font, 3, width) {
        run.hide(at);
    }
    assert_eq!(run.text, said, "a copy has all of it");
    run.drawn().0
}

#[test]
fn a_clamp_cuts_where_the_last_line_wraps() {
    let room = "some words here …";
    let four = "some words here extraordinary some words here extraordinary";
    assert_eq!(clamped(four, room), "some words here extraordinary some words here …");
    assert_eq!(clamped("one\ntwo\n\nthree", room), "one\ntwo\n…");
    assert_eq!(clamped("one\ntwo\nthree", room), "one\ntwo\nthree");
    // A word with no room beside it for the mark gives up its end.
    let full = clamped("a\nb\nsome words here ii extraordinary", "some words here ii");
    assert!(
        full.starts_with("a\nb\nsome words here") && full.ends_with('…'),
        "{full}"
    );
    assert!(!full.contains("ii"), "{full}");
}

#[test]
fn a_clamp_never_cuts_a_face_in_two() {
    let font = TextStyle::new(15.0, 400.0);
    let mut run = Run {
        text: "a\nb\n@src/deep/file.rs c\nd".into(),
        ..Run::default()
    };
    run.faces.push((4..21, "@file.rs".into()));
    let at = run.clamp_at(font, 3, 400.0).expect("a line is left over");
    run.hide(at);
    assert_eq!(run.drawn().0, "a\nb\n@file.rs c…");
}

#[test]
fn a_piece_that_ends_a_line_leaves_nothing_inside_its_mark() {
    let ink = Ink::new(TextStyle::new(15.0, 400.0), Color::BLACK);
    let mut run = Run::default();
    run.push("foo", &Ink { mono: true, ..ink });
    run.line_break();
    run.boxed(0, SpanBox::new().pad(6.0));
    run.link(0, "url:x".into(), None, Underline::Always(Color::BLACK));
    let end = run.at();
    run.push("two", &ink);
    let (first, ends) = run.cut(&[end]).swap_remove(0);
    assert!(ends);
    assert_eq!(first.text, "foo\u{2060}");
    assert_eq!(first.boxes[0].0, 0..3);
    assert_eq!(first.links[0].end, 3);
    assert!(first.spans.iter().all(|s| first.text.is_char_boundary(s.end as usize)));
}
