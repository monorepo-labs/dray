use rune::{Color, InlineAlign, TextStyle, el};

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
    assert_eq!(run.text, "one");

    let mut run = Run::default();
    run.mark("1.\u{a0}", &ink());
    run.push("\n one", &ink());
    assert_eq!(run.text, "1.\u{a0}one");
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
