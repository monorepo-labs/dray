//! The field in Rune's own runtime: real keys, pastes, focus and composition.
//! What React's `RichInput` does here was read off the page it runs on.

#[path = "../fixtures/draft.rs"]
mod draft;

use std::rc::Rc;

use rune::{ClipboardContent, Cx, El, Env, Ime, Key, KeyEvent, Mods, PhysicalInput, Runtime, col, el};
use ui_editor::{Drawn, Editor, Field, Paste, hands_over, take_key};
use ui_theme::{Palette, Theme, type_};

const ID: &str = "0195f2a1-8c3d-7e4b-9f11-2ab7c0d3e5f6";

struct State {
    editor: Editor,
    look: Theme,
    changes: usize,
    carets: usize,
    asked: Vec<Paste>,
    asks: bool,
    /// Whether Escape hands focus to the other element.
    leaves: bool,
    drawn: Option<Drawn>,
    hidden: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let mut field = Field::new("editor", &s.editor, |s: &mut State| Some(&mut s.editor))
        .placeholder("Follow-up.")
        .on_change(|s, _| s.changes += 1)
        .on_caret(|s, _| s.carets += 1)
        .on_key(|s, ev, tx| {
            let leaves = s.leaves && ev.key == Key::Escape;
            if leaves {
                tx.focus("other", false);
            }
            leaves
        });
    if s.asks {
        field = field.on_paste(|s, paste, _| s.asked.push(paste));
    }
    col()
        .size(400.0, 300.0)
        .children((!s.hidden).then(|| field.build(&s.look)))
        .child(el().key("other").size(50.0, 50.0).focusable(true))
}

struct App(Runtime<State>, f64);

impl App {
    fn on(draft: &str) -> App {
        let state = State {
            editor: Editor::with(Rc::new(draft::parse), draft),
            look: Theme::new(Palette::Default, true, false),
            changes: 0,
            carets: 0,
            asked: Vec::new(),
            asks: false,
            leaves: false,
            drawn: None,
            hidden: false,
        };
        let mut app = App(Runtime::new(state, view, (400.0, 300.0), Env::new(true, 1.0)), 0.0);
        app.frame();
        app.focus("editor");
        app
    }

    fn frame(&mut self) {
        self.1 += 0.05;
        self.0.frame(self.1);
    }

    fn focus(&mut self, key: &'static str) {
        self.act(move |_, tx| tx.focus(key, false));
    }

    fn act(&mut self, f: impl FnOnce(&mut State, &mut rune::Tx) + 'static) {
        self.0.update(f);
        self.frame();
        self.frame();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.0.key(KeyEvent { key, mods });
        self.frame();
    }

    fn press(&mut self, key: Key) {
        self.key(key, Mods::default());
    }

    fn typed(&mut self, text: &str) {
        for c in text.chars() {
            self.press(Key::Text(c.to_string()));
        }
    }

    fn cmd(&mut self, c: char, shift: bool) {
        let mods = Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            shift,
            ..Mods::default()
        };
        self.key(Key::Command(c), mods);
    }

    fn paste(&mut self, text: &str) {
        self.0.paste(text);
        self.frame();
    }

    /// The middle of the field's `line`th line of three.
    fn line_y(&self, line: f32) -> f32 {
        let (_, middle) = self.0.find("editor").unwrap();
        middle + (line - 1.0) * type_::PROMPT.line_height
    }

    fn down(&mut self, x: f32, y: f32) {
        self.0.pointer_down(x, y);
        self.frame();
    }

    fn up(&mut self, x: f32, y: f32) {
        self.0.pointer_up(x, y);
        self.frame();
    }

    fn shift_down(&mut self, x: f32, y: f32) {
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        self.0.physical_input(PhysicalInput::Modifiers(shift));
        self.down(x, y);
        self.0.physical_input(PhysicalInput::Modifiers(Mods::default()));
    }

    fn drag(&mut self, x: f32, y: f32) {
        self.0.pointer_move(x, y);
        self.frame();
    }

    fn click(&mut self, x: f32) {
        let (_, y) = self.0.find("editor").unwrap();
        self.down(x, y);
        self.up(x, y);
        // Or the next one counts as a double click.
        self.1 += 5.0;
        self.frame();
    }

    fn measure(&mut self) -> Drawn {
        self.act(|_, tx| Editor::measure("editor", tx, |s: &mut State, drawn, _| s.drawn = Some(drawn)));
        self.0.state.drawn.take().expect("measured")
    }

    /// How wide `text` is drawn, in an editor of its own.
    fn measure_of(&self, text: &str) -> f32 {
        App::on(text).measure().width
    }

    fn value(&self) -> &str {
        self.0.state.editor.value()
    }

    /// Value, caret, and the chips' faces.
    fn now(&self) -> (&str, usize, Vec<&str>) {
        let editor = &self.0.state.editor;
        let faces = editor.placed().iter().filter_map(|p| p.label.as_deref()).collect();
        (editor.value(), editor.caret(), faces)
    }
}

#[test]
fn a_tag_becomes_a_chip_on_the_key_that_leaves_it() {
    let mut app = App::on("");
    app.typed("see @src/a.ts");
    assert_eq!(app.now(), ("see @src/a.ts", 13, vec![]));
    app.typed(" ");
    assert_eq!(app.now(), ("see @src/a.ts ", 14, vec!["a.ts"]));
    app.typed("now");
    assert_eq!(app.now(), ("see @src/a.ts now", 17, vec!["a.ts"]));
}

#[test]
fn a_chip_opens_when_the_caret_reaches_its_edge() {
    let mut app = App::on("a @src/a.ts b");
    app.press(Key::Left);
    assert_eq!(app.now().2, ["a.ts"]);
    app.press(Key::Left);
    assert_eq!(app.now(), ("a @src/a.ts b", 11, vec![]));
    app.press(Key::Backspace);
    assert_eq!(app.now(), ("a @src/a.t b", 10, vec![]));
}

#[test]
fn typing_before_a_chip_leaves_it_be() {
    let mut app = App::on("a @src/a.ts b");
    app.press(Key::Home);
    app.typed("x");
    assert_eq!(app.now(), ("xa @src/a.ts b", 1, vec!["a.ts"]));
}

#[test]
fn a_blurred_box_chips_everything_and_coming_back_opens_nothing() {
    let mut app = App::on("see @src/a.ts");
    app.typed("x");
    assert_eq!(app.now(), ("see @src/a.tsx", 14, vec![]));
    app.focus("other");
    assert_eq!(app.now().2, ["a.tsx"]);
    app.focus("editor");
    assert_eq!(app.now().2, ["a.tsx"]);
    // The caret is still past the chip, so this takes it whole.
    app.press(Key::Backspace);
    assert_eq!(app.now(), ("see ", 4, vec![]));
}

#[test]
fn coming_back_to_a_caret_inside_a_tag_opens_it_from_its_start() {
    let mut app = App::on("see @src/a.ts now");
    for _ in 0..7 {
        app.press(Key::Left);
    }
    assert_eq!(app.now(), ("see @src/a.ts now", 10, vec![]));
    app.focus("other");
    assert_eq!(app.now(), ("see @src/a.ts now", 10, vec!["a.ts"]));
    app.focus("editor");
    assert_eq!(app.now(), ("see @src/a.ts now", 4, vec![]));
}

#[test]
fn coming_back_drops_the_selection() {
    let mut app = App::on("hello world");
    app.cmd('a', false);
    app.focus("other");
    app.focus("editor");
    app.typed("x");
    assert_eq!(app.value(), "xhello world");
}

#[test]
fn a_click_says_where_the_caret_goes() {
    let mut app = App::on("hello world");
    app.focus("other");
    let (_, y) = app.0.find("editor").unwrap();
    app.0.pointer_down(1.0, y);
    app.0.pointer_up(1.0, y);
    app.frame();
    app.frame();
    assert!(app.0.state.editor.focused());
    assert_eq!(app.now().1, 0);
}

/// The caret React left inside a tag must not decide where a click lands.
#[test]
fn a_click_past_a_closed_tag_lands_where_it_is_drawn() {
    let draft = "see @src/components/a.ts and then some";
    let mut landed = Vec::new();
    for x in (0..=280).step_by(7) {
        let mut plain = App::on(draft);
        plain.focus("other");
        plain.click(x as f32);

        let mut inside = App::on(draft);
        inside.act(|s, _| s.editor.set("", 0));
        inside.act(move |s, _| s.editor.set(draft, 15));
        assert_eq!(inside.now(), (draft, 15, vec![]));
        inside.focus("other");
        assert_eq!(inside.now(), (draft, 15, vec!["a.ts"]));
        inside.click(x as f32);

        assert_eq!(inside.now(), plain.now(), "at {x}");
        assert!(inside.0.state.editor.focused());
        landed.push(inside.now().1);
    }
    assert!(landed.is_sorted(), "{landed:?}");
    assert_eq!((landed[0], landed[landed.len() - 1]), (0, draft.len()));
}

#[test]
fn a_drag_goes_on_when_the_press_closes_a_tag() {
    let mut app = App::on("one\ntwo\nsee @src/components/a.t");
    app.typed("s");
    assert_eq!(app.now().2, [""; 0]);
    let y = app.line_y(0.0);
    app.down(1.0, y);
    assert_eq!(app.now(), ("one\ntwo\nsee @src/components/a.ts", 0, vec!["a.ts"]));
    app.drag(390.0, y);
    assert_eq!(app.0.state.editor.selection(), (0, 3));
    app.up(390.0, y);
    app.typed("x");
    assert_eq!(app.value(), "x\ntwo\nsee @src/components/a.ts");
}

/// The text under the pointer moves as the tag closes, and the drag starts
/// where the press landed in it.
#[test]
fn a_drag_back_over_a_tag_the_press_closed_takes_all_of_it() {
    let draft = "see @src/components/a.ts and more";
    let mut app = App::on("");
    app.act(move |s, _| s.editor.set(draft, 15));
    let (_, y) = app.0.find("editor").unwrap();
    app.down(390.0, y);
    assert_eq!(app.now(), (draft, draft.len(), vec!["a.ts"]));
    // Reaching the tag opens it, under the pointer and mid-drag.
    let mut opened = false;
    for x in (1..390).rev().step_by(3) {
        app.drag(x as f32, y);
        opened |= app.now().2.is_empty();
    }
    assert!(opened);
    app.drag(1.0, y);
    app.up(1.0, y);
    assert_eq!(app.0.state.editor.selection(), (0, draft.len()));
    app.typed("x");
    assert_eq!(app.value(), "x");
}

#[test]
fn a_window_put_behind_closes_the_tag_being_typed() {
    let mut app = App::on("see @src/a.ts");
    app.typed("x");
    app.act(|s, _| s.editor.window_focused(false));
    assert_eq!(app.now().2, ["a.tsx"]);
    app.act(|s, _| s.editor.window_focused(true));
    assert!(app.0.state.editor.focused());
    app.focus("other");
    app.act(|s, _| s.editor.window_focused(true));
    assert!(!app.0.state.editor.focused());
    // Behind before the focus asked for has landed.
    app.act(|s, tx| {
        s.editor.focus("editor", tx);
        s.editor.window_focused(false);
        assert!(!s.editor.focused());
    });
}

#[test]
fn a_draft_put_in_as_focus_comes_opens_the_tag_it_ends_in() {
    let mut app = App::on("");
    app.focus("other");
    app.act(|s, tx| {
        s.editor.focus("editor", tx);
        s.editor.set("see @src/a", 10);
    });
    assert_eq!(app.now(), ("see @src/a", 10, vec![]));
    app.typed("b");
    app.press(Key::Backspace);
    assert_eq!(app.now(), ("see @src/a", 10, vec![]));
}

#[test]
fn a_draft_put_in_scrolls_to_its_caret_on_request() {
    let mut app = App::on("a");
    let long = "line\n".repeat(40);
    app.act(move |s, tx| {
        s.editor.write(long);
        s.editor.reveal("editor", tx);
    });
    for _ in 0..40 {
        app.frame();
    }
    let (_, middle) = app.0.find("editor").unwrap();
    assert!(middle < 0.0, "still at the top: {middle}");
}

#[test]
fn a_word_longer_than_the_line_breaks_onto_the_next() {
    let width = App::on(&"abcdefghij".repeat(12)).measure().width;
    assert!(width <= 400.0, "it runs {width} wide");
}

#[test]
fn escape_does_not_take_the_focus() {
    let mut app = App::on("see @src/a.ts");
    app.typed("x");
    app.press(Key::Escape);
    app.frame();
    app.typed("y");
    assert_eq!(app.now(), ("see @src/a.tsxy", 15, vec![]));
    app.focus("other");
    assert!(!app.0.state.editor.focused());
}

/// Rune picks a selection up to be dragged away only where nothing hears the press.
#[test]
fn a_press_on_the_selection_picks_it_up() {
    let mut app = App::on("hello world");
    app.cmd('a', false);
    let (_, y) = app.0.find("editor").unwrap();
    app.down(20.0, y);
    assert_eq!(app.0.state.editor.selection(), (0, 11));
}

/// One tag closes and another opens, either side of where the drag starts.
#[test]
fn a_drag_from_the_edge_of_a_tag_takes_the_whole_tag() {
    let draft = "@src/a.ts x @src/b.ts";
    let mut app = App::on("");
    app.act(move |s, _| s.editor.set(draft, 4));
    assert_eq!(app.now(), (draft, 4, vec!["b.ts"]));
    let (_, y) = app.0.find("editor").unwrap();
    // The first place from the left that is the chip's own edge.
    let edge = (0..390).map(|x| x as f32).find(|&x| {
        let mut probe = App::on("");
        probe.act(move |s, _| s.editor.set(draft, 4));
        probe.down(x, y);
        probe.now().1 == 12
    });
    let edge = edge.expect("an edge");
    app.down(edge, y);
    assert_eq!(app.now(), (draft, 12, vec!["a.ts"]));
    app.drag(390.0, y);
    app.up(390.0, y);
    assert_eq!(app.0.state.editor.selection(), (12, 21));
}

#[test]
fn a_shift_click_takes_from_the_caret_there_was() {
    for (caret, x, want) in [(11, 390.0, (11, 11)), (0, 0.0, (0, 0)), (5, 390.0, (5, 11))] {
        let mut app = App::on("hello world");
        for _ in caret..11 {
            app.press(Key::Left);
        }
        assert_eq!(app.now().1, caret);
        app.focus("other");
        let (_, y) = app.0.find("editor").unwrap();
        app.shift_down(x, y);
        app.up(x, y);
        assert_eq!(app.0.state.editor.selection(), want);
    }
}

/// The tag the caret was left in opens, as by any other way back.
#[test]
fn a_shift_click_on_the_caret_opens_its_tag() {
    let draft = "see @src/a.ts now";
    let mut app = App::on("");
    app.act(move |s, _| s.editor.set(draft, 10));
    app.focus("other");
    let edge = app.measure_of("see ") + 1.0;
    let (_, y) = app.0.find("editor").unwrap();
    app.shift_down(edge, y);
    app.up(edge, y);
    assert_eq!(app.now(), (draft, 4, vec![]));
    assert_eq!(app.0.state.editor.selection(), (4, 4));
}

/// The field went as Escape was pressed, and the focus asked back never came.
#[test]
fn a_click_after_one_that_never_came_back_lands_where_it_is_drawn() {
    let draft = "see @src/components/a.ts and then some";
    let mut plain = App::on(draft);
    plain.focus("other");
    plain.click(150.0);

    let mut app = App::on("");
    app.act(move |s, _| s.editor.set(draft, 15));
    app.0.state.hidden = true;
    app.press(Key::Escape);
    app.act(|_, _| {});
    app.0.state.hidden = false;
    // Every tag is a chip again, as nothing has focus.
    app.act(|s, _| s.editor.window_focused(false));
    app.click(150.0);
    assert_eq!(app.now(), plain.now());
    assert_eq!(app.now().2, ["a.ts"]);
}

/// The field went as Escape was pressed, so the focus asked back never came.
#[test]
fn a_focus_after_one_that_never_came_back_still_pastes() {
    let mut app = App::on("ab");
    app.0.state.hidden = true;
    app.press(Key::Escape);
    app.frame();
    app.frame();
    app.0.state.hidden = false;
    app.act(|s, tx| {
        let mods = Mods {
            cmd: true,
            ..Mods::default()
        };
        let key = KeyEvent {
            key: Key::Command('v'),
            mods,
        };
        assert!(take_key(&mut s.editor, "editor", &key, tx));
    });
    assert_eq!(app.0.take_paste_requests().len(), 1);
}

#[test]
fn escape_does_not_drop_the_selection() {
    let mut app = App::on("hello world");
    app.cmd('a', false);
    app.press(Key::Escape);
    app.frame();
    assert_eq!(app.0.state.editor.selection(), (0, 11));
    app.typed("x");
    assert_eq!(app.now(), ("x", 1, vec![]));
    // Only that one time.
    app.cmd('a', false);
    app.focus("other");
    app.focus("editor");
    assert_eq!(app.0.state.editor.selection(), (0, 0));
}

#[test]
fn an_escape_kept_to_move_the_focus_leaves_the_editor() {
    let mut app = App::on("see @src/a.ts");
    app.typed("x");
    app.0.state.leaves = true;
    app.press(Key::Escape);
    app.frame();
    assert!(!app.0.state.editor.focused());
    assert_eq!(app.now().2, ["a.tsx"]);
}

/// React mounts a box per session, and each keeps its own focus.
#[test]
fn an_editor_swapped_for_another_leaves_its_focus_behind() {
    struct Two {
        editors: [Editor; 2],
        on: usize,
        look: Theme,
    }
    const KEYS: [&str; 2] = ["editor/one", "editor/two"];
    fn view(s: &Two, _: &mut Cx<Two>) -> El {
        let on = s.on;
        let field = Field::new(KEYS[on], &s.editors[on], move |s: &mut Two| Some(&mut s.editors[on]));
        col().size(400.0, 300.0).child(field.build(&s.look))
    }
    let editor = |draft: &str| Editor::with(Rc::new(draft::parse), draft);
    let state = Two {
        editors: [editor("see @src/a.ts"), editor("and @src/b.ts")],
        on: 0,
        look: Theme::new(Palette::Default, true, false),
    };
    let mut app = Runtime::new(state, view, (400.0, 300.0), Env::new(true, 1.0));
    let mut time = 0.0;
    let mut go = |app: &mut Runtime<Two>, on: usize| {
        app.update(move |s, tx| {
            s.on = on;
            s.editors[on].focus(KEYS[on], tx);
        });
        for _ in 0..3 {
            time += 0.05;
            app.frame(time);
        }
    };
    go(&mut app, 0);
    assert!(app.state.editors[0].focused());
    go(&mut app, 1);
    let focused = |app: &Runtime<Two>| app.state.editors.each_ref().map(Editor::focused);
    assert_eq!(focused(&app), [false, true]);
    app.paste("!");
    go(&mut app, 1);
    // A window coming back tells every editor, and only one is being typed in.
    app.update(|s, _| s.editors.iter_mut().for_each(|e| e.window_focused(true)));
    assert_eq!(focused(&app), [false, true]);
    assert_eq!(
        app.state.editors.each_ref().map(Editor::value),
        ["see @src/a.ts", "and @src/b.ts!"]
    );
    go(&mut app, 0);
    assert_eq!(focused(&app), [true, false]);
}

/// What the composer needs to choose between one line and two rows.
#[test]
fn says_how_much_room_the_draft_takes() {
    let mut app = App::on("");
    assert_eq!(app.measure(), Drawn::default());

    app.typed("hello");
    let word = app.measure();
    assert_eq!(word.lines, 1);
    app.typed(" hello");
    let both = app.measure();
    assert!(both.width > 2.0 * word.width, "{word:?} {both:?}");

    app.press(Key::Enter);
    let broken = app.measure();
    assert_eq!(broken.lines, 2);
    app.typed("a");
    let two = app.measure();
    assert_eq!(two.lines, 2);
    assert!(two.width >= both.width, "{both:?} {two:?}");

    app.act(|s, _| s.editor.write("word ".repeat(40)));
    let wrapped = app.measure();
    assert!(wrapped.lines > 2 && wrapped.width <= 400.0, "{wrapped:?}");

    // A chip counts with the room around its face.
    app.act(|s, _| s.editor.write(format!("&a.ts ({ID})")));
    app.focus("other");
    assert_eq!(app.now().2, ["a.ts"]);
    let chip = app.measure();
    app.focus("editor");
    app.act(|s, _| s.editor.write("a.ts"));
    let face = app.measure();
    assert_eq!(chip.lines, 1);
    // Four points either side, and its text a notch smaller.
    let want = face.width * 0.94 + 8.0;
    assert!((chip.width - want).abs() <= 1.0, "{chip:?} {face:?}");
}

#[test]
fn return_and_shift_return_break_the_line() {
    let mut app = App::on("a");
    app.press(Key::Enter);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    app.key(Key::Enter, shift);
    app.typed("b");
    assert_eq!(app.now(), ("a\n\nb", 4, vec![]));
}

#[test]
fn undo_goes_back_a_word_and_puts_chips_back() {
    let mut app = App::on("");
    app.typed("hello there");
    app.cmd('z', false);
    assert_eq!(app.value(), "hello ");
    app.cmd('z', false);
    assert_eq!(app.value(), "hello");
    app.cmd('z', true);
    app.cmd('z', true);
    assert_eq!(app.value(), "hello there");
    // Nowhere left to go, and the field's own stack is not asked either.
    app.cmd('z', true);
    assert_eq!(app.value(), "hello there");
    for _ in 0..5 {
        app.cmd('z', false);
    }
    assert_eq!(app.now(), ("", 0, vec![]));

    let mut app = App::on("see @src/a.ts now");
    app.typed("x");
    app.act(|s, _| s.editor.set("gone", 4));
    app.cmd('z', false);
    assert_eq!(app.now(), ("see @src/a.ts nowx", 18, vec!["a.ts"]));
}

#[test]
fn typing_after_an_undo_joins_the_word_it_landed_on() {
    let mut app = App::on("");
    app.typed("abc");
    app.press(Key::Left);
    app.press(Key::Delete);
    app.cmd('z', false);
    assert_eq!(app.now(), ("abc", 3, vec![]));
    app.typed("d");
    app.cmd('z', false);
    assert_eq!(app.value(), "");
}

#[test]
fn a_selection_is_replaced_whole_chips_and_all() {
    let mut app = App::on("see @src/a.ts now");
    app.cmd('a', false);
    assert_eq!(app.0.state.editor.selection(), (0, 17));
    app.typed("x");
    assert_eq!(app.now(), ("x", 1, vec![]));
}

#[test]
fn a_selection_starting_at_a_chip_outlives_it_opening() {
    let mut app = App::on("@src/a.ts now");
    app.cmd('a', false);
    assert_eq!(app.now(), ("@src/a.ts now", 0, vec![]));
    assert_eq!(app.0.state.editor.selection(), (0, 13));
    app.press(Key::Backspace);
    assert_eq!(app.value(), "");
}

#[test]
fn a_dragged_tag_moves_whole_to_where_it_is_let_go() {
    let mut app = App::on("see @src/a.ts");
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    app.key(Key::Left, shift);
    assert_eq!(app.0.state.editor.selection(), (4, 13));
    let (_, y) = app.0.find("editor").unwrap();
    app.down(app.measure_of("see ") + 10.0, y);
    app.drag(20.0, y);
    app.drag(1.0, y);
    app.up(1.0, y);
    app.frame();
    assert_eq!(app.now(), ("@src/a.ts see ", 9, vec![]));
    assert_eq!(app.0.state.changes, 1);
}

#[test]
fn a_chip_copies_what_it_stands_for() {
    let mut app = App::on("see @src/a.ts now");
    app.cmd('a', false);
    app.cmd('c', false);
    assert_eq!(app.0.take_copy_request().as_deref(), Some("see @src/a.ts now"));
    app.cmd('x', false);
    assert_eq!(app.0.take_copy_request().as_deref(), Some("see @src/a.ts now"));
    assert_eq!(app.now(), ("", 0, vec![]));
}

#[test]
fn a_paste_is_plain_text_over_the_selection() {
    let mut app = App::on("see that now");
    app.cmd('a', false);
    app.paste("one\r\ntwo @b/c.rs ");
    assert_eq!(app.now(), ("one\ntwo @b/c.rs ", 16, vec!["c.rs"]));
    assert_eq!(app.0.state.changes, 1);
}

#[test]
fn a_paste_waits_to_hear_about_files_and_keeps_its_order() {
    let mut app = App::on("ab");
    app.0.state.asks = true;
    app.press(Key::Left);
    app.paste("1");
    app.paste("2");
    let first = app.0.state.asked[0];
    assert_eq!((app.value(), app.0.state.asked.len()), ("ab", 1));

    app.act(move |s, _| {
        let next = s.editor.answer_paste(first, false).expect("the second waits");
        assert_eq!(s.editor.value(), "a1b");
        // The draft has moved on, so this one lands at the caret of now.
        assert_eq!(s.editor.answer_paste(next, false), None);
        assert_eq!((s.editor.value(), s.editor.caret()), ("a12b", 3));
        // Answered already.
        assert_eq!(s.editor.answer_paste(first, false), None);
        assert_eq!(s.editor.value(), "a12b");
    });

    app.paste("a file's name");
    let files = app.0.state.asked[1];
    app.act(move |s, _| {
        s.editor.answer_paste(files, true);
        assert_eq!(s.editor.value(), "a12b");
    });
}

#[test]
fn a_paste_lands_where_it_was_made_while_the_draft_holds_still() {
    let mut app = App::on("abc");
    app.0.state.asks = true;
    app.press(Key::Home);
    app.paste("x");
    app.press(Key::End);
    let paste = app.0.state.asked[0];
    app.act(move |s, _| {
        s.editor.answer_paste(paste, false);
        assert_eq!((s.editor.value(), s.editor.caret()), ("xabc", 1));
    });
}

#[test]
fn composing_is_left_alone_until_it_lands() {
    let mut app = App::on("see @src/a.ts ");
    app.0.ime(Ime::Preedit("に".into(), Some((3, 3)), Vec::new()));
    app.frame();
    assert_eq!(app.value(), "see @src/a.ts ");
    assert_eq!(app.0.state.editor.composed(), ("see @src/a.ts に".into(), 17));
    assert!(app.0.state.editor.composing());
    app.0.ime(Ime::Preedit(String::new(), None, Vec::new()));
    app.0.ime(Ime::Commit("日本".into()));
    app.frame();
    assert_eq!(app.now(), ("see @src/a.ts 日本", 20, vec!["a.ts"]));
    app.cmd('z', false);
    assert_eq!(app.value(), "see @src/a.ts ");
}

#[test]
fn a_draft_put_in_lands_the_caret() {
    let mut app = App::on("look at @src/li and");
    // A pick says where.
    app.act(|s, _| s.editor.set("look at @src/lib.ts and", 20));
    assert_eq!(app.now(), ("look at @src/lib.ts and", 20, vec!["lib.ts"]));
    // Dictation can't, and it goes after what was said.
    app.act(|s, _| s.editor.write("look at @src/lib.ts and tell me"));
    assert_eq!(app.now().1, 31);
    app.act(|s, _| s.editor.set("", 0));
    assert_eq!(app.now(), ("", 0, vec![]));
    assert_eq!(app.0.state.changes, 0, "only the reader's own edits are told");
}

#[test]
fn a_folders_chip_has_no_name_and_still_reads_back() {
    let mut app = App::on("in @src/ and");
    assert_eq!(app.now(), ("in @src/ and", 12, vec![""]));
    app.cmd('a', false);
    app.cmd('c', false);
    assert_eq!(app.0.take_copy_request().as_deref(), Some("in @src/ and"));
    app.press(Key::End);
    app.typed("!");
    assert_eq!(app.value(), "in @src/ and!");
}

#[test]
fn two_of_one_tag_stay_two() {
    let app = App::on("@a.ts @a.ts x");
    assert_eq!(app.now().2, ["a.ts", "a.ts"]);
}

#[test]
fn typing_elsewhere_moves_to_the_end_of_the_draft() {
    let mut app = App::on("ab");
    app.press(Key::Home);
    app.focus("other");
    app.act(|s, tx| {
        let key = KeyEvent {
            key: Key::Text("c".into()),
            mods: Mods::default(),
        };
        assert!(take_key(&mut s.editor, "editor", &key, tx));
    });
    app.typed("d");
    assert_eq!(app.now(), ("abcd", 4, vec![]));
}

#[test]
fn typing_elsewhere_after_a_tag_goes_on_with_it() {
    let mut app = App::on("see @src/a");
    app.focus("other");
    assert_eq!(app.now().2, ["a"]);
    app.act(|s, tx| {
        let key = KeyEvent {
            key: Key::Text("b".into()),
            mods: Mods::default(),
        };
        assert!(take_key(&mut s.editor, "editor", &key, tx));
    });
    assert_eq!(app.now(), ("see @src/ab", 11, vec![]));
    app.press(Key::Backspace);
    assert_eq!(app.now(), ("see @src/a", 10, vec![]));
}

#[test]
fn a_paste_elsewhere_lands_in_the_editor() {
    let mut app = App::on("ab");
    app.press(Key::Home);
    app.focus("other");
    app.act(|s, tx| {
        let mods = Mods {
            cmd: true,
            ..Mods::default()
        };
        let key = KeyEvent {
            key: Key::Command('v'),
            mods,
        };
        assert!(take_key(&mut s.editor, "editor", &key, tx));
    });
    let asked = app.0.take_paste_requests();
    app.0.complete_paste(asked[0].id, Some(ClipboardContent::new("c")));
    app.frame();
    assert_eq!(app.now(), ("abc", 3, vec![]));
}

/// `lib/composerFocus.test.ts`. Which modifier is the platform's own is Rune's
/// to say: `cmd` is ⌘ on a Mac and Ctrl elsewhere, and only it makes a `Command`.
mod handing_over {
    use super::*;

    fn text(key: &str, mods: Mods) -> bool {
        let key = Key::Text(key.into());
        hands_over(&KeyEvent { key, mods })
    }

    fn command(key: char, mods: Mods) -> bool {
        let key = Key::Command(key);
        hands_over(&KeyEvent { key, mods })
    }

    const NONE: Mods = Mods::NONE;
    const CMD: Mods = Mods { cmd: true, ..NONE };
    const SHIFT: Mods = Mods { shift: true, ..NONE };

    #[test]
    fn takes_printable_keys_shifted_or_not() {
        assert!(text("a", NONE));
        assert!(text("A", SHIFT));
        assert!(text("7", NONE));
    }

    #[test]
    fn leaves_space_named_keys_and_modified_keys() {
        assert!(!text(" ", NONE));
        assert!(!hands_over(&KeyEvent::from(Key::Enter)));
        assert!(!hands_over(&KeyEvent::from(Key::Down)));
        assert!(!command('k', CMD));
        assert!(!text("o", Mods { alt: true, ..NONE }));
    }

    #[test]
    fn takes_the_platforms_paste_chord_alone() {
        assert!(command('v', CMD));
        assert!(!text("v", Mods { ctrl: true, ..NONE }));
        assert!(!text("v", Mods { logo: true, ..NONE }));
    }

    #[test]
    fn leaves_paste_and_match_style_and_option_paste() {
        assert!(!command('v', Mods { shift: true, ..CMD }));
        assert!(!command('v', Mods { alt: true, ..CMD }));
    }
}

/// A slow frame, and the keys that came in while it drew.
#[test]
fn keys_that_share_a_frame_land_in_order() {
    let words = "Look at @src/lib/a.ts and tell me";
    for run in 1..8 {
        let mut app = App::on("");
        let keys: Vec<char> = words.chars().collect();
        for burst in keys.chunks(run) {
            for c in burst {
                let mods = Mods::default();
                app.0.key(KeyEvent {
                    key: Key::Text(c.to_string()),
                    mods,
                });
            }
            app.frame();
        }
        assert_eq!(app.0.state.editor.value(), words, "{run} keys to a frame");
    }
}

#[test]
fn a_word_wider_than_the_box_goes_on_over_the_next_line() {
    let mut app = App::on("");
    app.act(|s, _| s.editor.write("x".repeat(200)));
    let drawn = app.measure();
    assert!(drawn.lines > 2 && drawn.width <= 400.0, "{drawn:?}");
}

#[test]
fn the_scroll_bar_takes_its_width_from_a_draft_too_long_for_the_box() {
    let mut app = App::on("");
    let width = |app: &mut App, lines| {
        app.act(move |s, _| s.editor.write("line\n".repeat(lines)));
        app.frame();
        let field = app
            .0
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("editor"));
        field.expect("drawn").rect[2]
    };
    assert_eq!([width(&mut app, 3), width(&mut app, 40)], [400.0, 392.0]);
    assert_eq!(width(&mut app, 3), 400.0);
}

/// Read off the page, over the same draft.
#[cfg(target_os = "linux")]
#[test]
fn word_keys_stop_where_the_pages_do() {
    let draft = "one, two @src/theme.ts  three";
    let ctrl = Mods {
        ctrl: true,
        cmd: true,
        ..Mods::NONE
    };
    let mut app = App::on(draft);
    let mut walk = |key: Key, times: usize| -> Vec<usize> {
        (0..times)
            .map(|_| {
                app.key(key.clone(), ctrl);
                app.now().1
            })
            .collect()
    };
    assert_eq!(walk(Key::Left, 5), [24, 9, 5, 3, 0]);
    assert_eq!(walk(Key::Right, 5), [3, 4, 8, 22, 29]);

    let mut app = App::on(draft);
    let mut cut = |key: Key, times: usize| -> Vec<String> {
        (0..times)
            .map(|_| {
                app.key(key.clone(), ctrl);
                app.value().to_string()
            })
            .collect()
    };
    let back = ["one, two @src/theme.ts  ", "one, two ", "one, "];
    assert_eq!(cut(Key::Backspace, 3), back);
    let mut app = App::on(draft);
    app.key(Key::Home, ctrl);
    for left in [", two", " two", ""] {
        app.key(Key::Delete, ctrl);
        assert_eq!(app.value(), format!("{left} @src/theme.ts  three"));
    }
    app.key(Key::Delete, ctrl);
    assert_eq!(app.value(), "  three");
}
