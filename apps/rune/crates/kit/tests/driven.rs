//! The controls under a real pointer and keyboard, in a window nobody sees.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, PhysicalKeyCode as Code, Runtime, TextEdit, Tx, col, row};
use ui_kit::{Button, Dialog, Input, Layer, Look, Segment, Tip, Tips, Variant, segmented};
use ui_theme::Palette;

#[derive(Default)]
struct State {
    tips: Tips,
    dialog: Option<Kind>,
    field: TextEdit,
    off: bool,
    /// The first button is not there yet, only its room.
    late: bool,
    said: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Alert,
    Plain,
    Field,
    Held,
}

fn say(word: &'static str) -> impl Fn(&mut State, &mut Tx) + Clone + 'static {
    move |s, _| s.said.push(word)
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.web_focus();
    cx.press_on_space_release();
    let look = Look::new(Palette::Default, true, false);
    let mut layer = Layer::new();
    let refresh = Button::new("refresh")
        .label("Refresh")
        .build(&look)
        .on_press(say("refresh"));
    let refresh = Tip::new("Read it again").build(&look, &s.tips, &mut layer, "refresh", refresh, |s: &mut State| {
        &mut s.tips
    });
    let mut other = Button::new("other").label("Other").disabled(s.off).build(&look);
    if !s.off {
        other = other.on_press(say("other"));
    }
    let slow = Button::new("slow").label("Slow").build(&look);
    let slow = Tip::new("In a while")
        .delay(0.7)
        .build(&look, &s.tips, &mut layer, "slow", slow, |s: &mut State| &mut s.tips);
    let picks = ["One", "Two"].map(Segment::new).into();
    let picks = segmented(&look, "picks", "Picks", picks, Some(0), |i, e| {
        e.on_press(say(["one", "two"][i]))
    });
    let field = Input::new("name", &s.field, "Name").build(&look, |e| e.on_edit(|s: &mut State| &mut s.field));
    if let Some(kind) = s.dialog {
        let shut = |s: &mut State, _: &mut Tx| {
            s.dialog = None;
            s.said.push("shut");
        };
        let dialog = match kind {
            Kind::Alert => Dialog::alert("ask", "Sure?"),
            Kind::Held => Dialog::new("ask", "Working").held().no_cross(),
            _ => Dialog::new("ask", "Which?").description("One of the two."),
        };
        let dialog = match kind {
            Kind::Field => dialog.child(
                Input::new("ask/name", &s.field, "Name").build(&look, |e| e.on_edit(|s: &mut State| &mut s.field)),
            ),
            _ => dialog,
        };
        let yes = Button::action("ask/yes", "Yes").variant(Variant::Danger);
        let buttons = [
            Button::action("ask/other", "Other")
                .build(&look)
                .on_press(say("ask/other")),
            Button::cancel("ask/no", "No").build(&look).on_press(shut),
            yes.build(&look).on_press(say("yes")),
        ];
        let skip = usize::from(kind != Kind::Alert) * 2;
        dialog
            .footer(buttons.into_iter().skip(skip))
            .build(&look, &mut layer, shut);
    }
    let refresh = if s.late { rune::el().size(80.0, 32.0) } else { refresh };
    let bar = row().gap(40.0).child(refresh).child(other).child(picks);
    col()
        .size(800.0, 600.0)
        .padding(100.0)
        .gap(40.0)
        .child(bar)
        .child(field.w(200.0))
        .child(slow)
        .children(layer)
}

fn start(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, view, (800.0, 600.0), Env::new(true, 1.0));
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<State>) {
    (0..30).for_each(|_| {
        rt.frame(0.02);
    });
}

fn press(rt: &mut Runtime<State>, key: Key, code: Code) {
    rt.key_with(KeyEvent { key, mods: Mods::NONE }, code, None);
    rest(rt);
}

fn tab(rt: &mut Runtime<State>) {
    press(rt, Key::Tab, Code::Tab);
}

fn click_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rest(rt);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let at = rt.find(key).unwrap();
    click_at(rt, at);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn tip_up(rt: &Runtime<State>) -> bool {
    rt.find("refresh/tip").is_some()
}

mod tooltip {
    use super::*;

    fn hovering() -> Runtime<State> {
        let mut rt = start(State::default());
        let (x, y) = rt.find("refresh").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.0);
        assert!(tip_up(&rt), "it opens with no delay");
        rest(&mut rt);
        rt
    }

    #[test]
    fn stays_while_the_pointer_crosses_onto_it_and_shuts_when_it_leaves() {
        let mut rt = hovering();
        let (from, to) = (rt.find("refresh").unwrap(), rt.find("refresh/tip").unwrap());
        for step in 1..=20 {
            rt.pointer_move(from.0, from.1 + (to.1 - from.1) * step as f32 / 20.0);
            rt.frame(0.016);
            assert!(tip_up(&rt), "step {step}");
        }
        rt.pointer_move(700.0, 500.0);
        rest(&mut rt);
        assert!(!tip_up(&rt));
    }

    #[test]
    fn a_press_shuts_it_and_still_presses() {
        let mut rt = hovering();
        click(&mut rt, "refresh");
        assert!(!tip_up(&rt));
        assert_eq!(rt.state.said, ["refresh"]);
    }

    #[test]
    fn one_under_a_still_pointer_waits_for_a_move_and_no_click_is_one() {
        let mut rt = start(State {
            late: true,
            ..State::default()
        });
        let (x, y) = (120.0, 110.0);
        rt.pointer_move(x, y);
        rest(&mut rt);
        rt.update(|s, _| s.late = false);
        rest(&mut rt);
        assert!(!tip_up(&rt), "it came under the pointer");
        rt.pointer_down(x, y);
        rest(&mut rt);
        rt.pointer_up(x, y);
        rest(&mut rt);
        assert_eq!(rt.state.said, ["refresh"]);
        assert!(!tip_up(&rt), "a release is no move");
        rt.pointer_move(x + 1.0, y);
        rest(&mut rt);
        assert!(tip_up(&rt));
    }

    #[test]
    fn escape_shuts_it() {
        let mut rt = hovering();
        press(&mut rt, Key::Escape, Code::Escape);
        assert!(!tip_up(&rt));
    }

    #[test]
    fn return_shuts_it_and_still_presses() {
        let mut rt = start(State::default());
        tab(&mut rt);
        assert!(tip_up(&rt));
        press(&mut rt, Key::Enter, Code::Enter);
        assert!(!tip_up(&rt));
        assert_eq!(rt.state.said, ["refresh"]);
    }

    #[test]
    fn a_delayed_one_waits_unless_another_was_just_up() {
        let slow_up = |rt: &mut Runtime<State>| {
            let (x, y) = rt.find("slow").unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.0);
            rt.frame(0.1);
            rt.find("slow/tip").is_some()
        };
        assert!(!slow_up(&mut start(State::default())));
        let mut rt = hovering();
        assert!(slow_up(&mut rt), "straight from another");
        let mut rt = hovering();
        rt.pointer_move(700.0, 500.0);
        rest(&mut rt);
        assert!(!slow_up(&mut rt), "0.6s after another");
    }

    #[test]
    fn the_keyboard_opens_it_and_a_click_elsewhere_does_not() {
        let mut rt = start(State::default());
        click(&mut rt, "other");
        rt.update(|_, tx| tx.focus("refresh", false));
        rest(&mut rt);
        assert!(!tip_up(&rt), "focus nobody can see");
        rt.update(|_, tx| tx.focus("name/text", false));
        rest(&mut rt);
        let mut rt = start(State::default());
        tab(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("refresh"));
        assert!(tip_up(&rt));
        tab(&mut rt);
        assert!(!tip_up(&rt));
    }
}

mod button {
    use super::*;

    #[test]
    fn return_and_space_press_the_focused_one() {
        let mut rt = start(State::default());
        tab(&mut rt);
        tab(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("other"));
        press(&mut rt, Key::Enter, Code::Enter);
        assert_eq!(rt.state.said, ["other"]);
    }

    #[test]
    fn a_disabled_one_is_deaf_and_no_tab_stop() {
        let mut rt = start(State {
            off: true,
            ..State::default()
        });
        click(&mut rt, "other");
        assert!(rt.state.said.is_empty());
        rt.update(|_, tx| tx.focus("refresh", true));
        rest(&mut rt);
        tab(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("picks/0"));
    }

    #[test]
    fn a_press_on_a_fields_padding_goes_to_its_text() {
        let mut rt = start(State::default());
        let (x, y) = rt.find("name").unwrap();
        for at in [(x, y - 13.0), (x, y + 13.0), (x - 95.0, y)] {
            let mut rt = start(State::default());
            click_at(&mut rt, at);
            assert_eq!(focused(&rt).as_deref(), Some("name/text"), "{at:?}");
        }
        click(&mut rt, "name/text");
        click_at(&mut rt, (x, y - 13.0));
        assert_eq!(focused(&rt).as_deref(), Some("name/text"), "nor does it blur");
    }

    #[test]
    fn a_segment_leaves_the_field_its_focus() {
        let mut rt = start(State::default());
        click(&mut rt, "name/text");
        assert_eq!(focused(&rt).as_deref(), Some("name/text"));
        click(&mut rt, "picks/1");
        assert_eq!(rt.state.said, ["two"]);
        assert_eq!(focused(&rt).as_deref(), Some("name/text"));
    }
}

mod dialog {
    use super::*;

    fn open(kind: Kind) -> Runtime<State> {
        let mut rt = start(State::default());
        rt.update(move |s, _| s.dialog = Some(kind));
        rest(&mut rt);
        rt
    }

    const OUTSIDE: (f32, f32) = (20.0, 20.0);

    #[test]
    fn an_alert_opens_on_cancel_wherever_it_sits() {
        assert_eq!(focused(&open(Kind::Alert)).as_deref(), Some("ask/no"));
    }

    #[test]
    fn another_opens_on_its_field_else_its_first_button() {
        assert_eq!(focused(&open(Kind::Field)).as_deref(), Some("ask/name/text"));
        assert_eq!(focused(&open(Kind::Plain)).as_deref(), Some("ask/yes"));
    }

    #[test]
    fn a_press_outside_shuts_a_plain_one_alone() {
        for (kind, open_after) in [(Kind::Plain, false), (Kind::Alert, true), (Kind::Held, true)] {
            let mut rt = open(kind);
            click_at(&mut rt, OUTSIDE);
            assert_eq!(rt.state.dialog.is_some(), open_after);
        }
    }

    #[test]
    fn a_press_on_the_card_shuts_nothing() {
        let mut rt = open(Kind::Plain);
        let (x, y) = rt.find("ask/yes").unwrap();
        click_at(&mut rt, (x - 150.0, y));
        assert!(rt.state.dialog.is_some());
    }

    #[test]
    fn its_words_can_be_selected() {
        let mut rt = open(Kind::Plain);
        // From the title's start to past the end of the line under it.
        let (_, y) = rt.find("ask/close").unwrap();
        rt.pointer_move(222.0, y);
        rt.pointer_down(222.0, y);
        rt.pointer_move(500.0, y + 24.0);
        rt.pointer_up(500.0, y + 24.0);
        rest(&mut rt);
        assert_eq!(rt.selected_text().as_deref(), Some("Which?\nOne of the two."));
        assert!(rt.state.dialog.is_some());
    }

    #[test]
    fn escape_shuts_any_but_a_held_one() {
        for (kind, open_after) in [(Kind::Plain, false), (Kind::Alert, false), (Kind::Held, true)] {
            let mut rt = open(kind);
            press(&mut rt, Key::Escape, Code::Escape);
            assert_eq!(rt.state.dialog.is_some(), open_after);
        }
    }

    #[test]
    fn the_cross_shuts_it() {
        let mut rt = open(Kind::Plain);
        click(&mut rt, "ask/close");
        assert_eq!(rt.state.said, ["shut"]);
        assert!(open(Kind::Alert).find("ask/close").is_none());
        assert!(open(Kind::Held).find("ask/close").is_none());
    }
}
