//! What moves for as long as an agent works must be drawn without walking the window:
//! Rune says whether it could step a mark on its own, and whether that drew the same.

use rune::{Cx, El, Env, Runtime, row};
use ui_icons::checks_running;
use ui_kit::{Look, shimmer, shimmer_dot, todo_list};
use ui_theme::{Palette, type_};
use ui_turns::todos::{Status, Todo};

type Mark = fn(&Look) -> El;

/// How many of a second's 60 frames had to walk the window.
fn walks(mark: Mark) -> usize {
    fn view(mark: &Mark, _: &mut Cx<Mark>) -> El {
        let look = Look::new(Palette::Default, true, false);
        row()
            .w(1200.0)
            .h(200.0)
            .pl(400.0)
            .fill(look.c.background)
            // Down in a pane with round corners, as a chat is.
            .clip_rounded(8.0)
            .items_center()
            .child(mark(&look))
    }
    let mut rt = Runtime::new(mark, view, (1200.0, 200.0), Env::new(true, 2.0));
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    let step = |_: &usize| match rt.loop_step_checked_headless(1.0 / 60.0) {
        Ok(same) => {
            assert_eq!(same, (0, 0.0), "drawn unlike a whole frame");
            false
        }
        Err(_) => true,
    };
    (0..60).filter(step).count()
}

/// A light has to come and go, which are whole frames.
const COMES_AND_GOES: usize = 3;

#[test]
fn a_shimmer_moves_by_itself() {
    let walks = walks(|look| shimmer(look, "a", "Working on it", type_::CHAT));
    assert!(walks <= COMES_AND_GOES, "{walks}");
}

#[test]
fn cut_words_do_too() {
    let walks = walks(|look| {
        let words = "src/a/long/way/down/to/one/file.rs";
        row().w(60.0).child(shimmer(look, "a", words, type_::CHAT))
    });
    assert!(walks <= COMES_AND_GOES, "{walks}");
}

#[test]
fn a_dot_s_does_too() {
    let walks = walks(|look| {
        let dot = row().size(6.0, 6.0).radius(3.0).fill(look.c.muted_foreground);
        dot.child(shimmer_dot(look, 6.0))
    });
    assert!(walks <= COMES_AND_GOES, "{walks}");
}

#[test]
fn a_todo_being_worked_on_does_too() {
    let walks = walks(|look| {
        let todo = Todo {
            content: "Read every file the change touches, then say what each one is for".into(),
            status: Status::InProgress,
            id: None,
        };
        todo_list(look, &[todo], true)
    });
    assert!(walks <= COMES_AND_GOES, "{walks}");
}

#[test]
fn running_checks_do_too() {
    assert_eq!(walks(|look| checks_running(look, 14.0)), 0);
}
