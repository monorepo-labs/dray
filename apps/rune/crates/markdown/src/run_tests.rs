use rune::{Color, InlineAlign, SpanBox, TextStyle, el};

use super::{Ink, Run};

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
