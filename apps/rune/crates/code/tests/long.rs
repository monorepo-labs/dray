//! Diffs longer than the screen: what is built, and what still works across the rest.

use std::cell::RefCell;

use rune::runtime::ElementInfo;
use rune::{El, Runtime, ScrollSpec, Tx, col};
use ui_base::type_::CODE;
use ui_base::{App, Part, Place, offscreen};
use ui_code::{CodeLook, Opened, Press, Sides, Way, diff_view};

const SCROLL: &str = "scroller";
const WIDTH: f32 = 700.0;

struct Scene {
    sides: Sides,
    /// Split, one column, or neither for a card.
    pane: Option<bool>,
    width: f32,
}

thread_local! {
    static SCENE: RefCell<Option<Scene>> = const { RefCell::new(None) };
    static OPENED: RefCell<Opened> = RefCell::default();
}

struct Stage;

impl Part for Stage {
    fn id(&self) -> &'static str {
        "stage"
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let Place::Frame = place else { return None };
        SCENE.with_borrow(|scene| {
            let scene = scene.as_ref()?;
            let look = CodeLook::new(app.look(), None);
            let opened = OPENED.with_borrow(Clone::clone);
            let view = diff_view::<App>("a/diff.rs", &look, &scene.sides, &opened);
            let view = match scene.pane {
                Some(split) => view.pane(split),
                None => view,
            };
            let press = |app: &mut App, press: Press, _: &mut Tx| {
                OPENED.with_borrow_mut(|opened| opened.press(press));
                app.store.list_version += 1;
            };
            let page = col().key(SCROLL).w(scene.width).h(600.0).scroll(ScrollSpec::default());
            Some(page.child(view.on_press(press).build().shrink_by(0.0)))
        })
    }
}

type Window = Runtime<App>;

fn window(old: Option<String>, new: String, pane: Option<bool>, width: f32) -> Window {
    let sides = Sides {
        path: "diff.rs".into(),
        old,
        new,
    };
    SCENE.set(Some(Scene { sides, pane, width }));
    OPENED.set(Opened::default());
    let mut app = App::with_parts(&[&Stage]);
    app.nav.session = None;
    let mut window = offscreen(app);
    settle(&mut window);
    window
}

fn settle(window: &mut Window) {
    for _ in 0..40 {
        window.frame(1.0 / 60.0);
    }
}

fn to(window: &mut Window, y: f32) {
    window.update(move |_, tx| tx.scroll_to_instant(SCROLL, 0.0, y));
    settle(window);
}

/// `n` lines, the line `at` changed on the old side.
fn lines(n: usize) -> String {
    (0..n).map(|at| format!("let line_{at} = work({at});\n")).collect()
}

fn one_changed(n: usize, at: usize) -> (Option<String>, String) {
    let new = lines(n);
    (Some(new.replacen(&format!("line_{at} "), "was ", 1)), new)
}

fn finds(window: &Window, words: &str) -> Vec<ElementInfo> {
    let mut all = window.elements();
    all.retain(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)));
    all
}

fn tallest(window: &Window) -> f32 {
    window.elements().iter().map(|e| e.rect[3]).fold(0.0, f32::max)
}

#[test]
fn only_what_is_near_the_screen_is_built() {
    for pane in [None, Some(false), Some(true)] {
        let mut window = window(None, lines(6800), pane, WIDTH);
        assert!(
            tallest(&window) >= 6800.0 * CODE.line_height,
            "{pane:?}: the page holds every line"
        );
        for (y, near, far) in [
            (0.0, "line_3 ", "line_3400 "),
            (3400.0 * CODE.line_height, "line_3405 ", "line_3 "),
        ] {
            to(&mut window, y);
            assert_eq!(finds(&window, near).len(), 1, "{pane:?} at {y}");
            assert!(finds(&window, far).is_empty(), "{pane:?} at {y}");
            assert!(window.elements().len() < 1500, "{pane:?}: {}", window.elements().len());
        }
    }
}

/// A row that came out another height than was said would move the rest as it is scrolled to.
#[test]
fn rows_are_as_tall_as_they_are_said_to_be() {
    let odd = [
        "short",
        "\tif tabs\t{ are\there }",
        "",
        "漢字の行はもっと広い、そして折り返すこともある。漢字の行はもっと広い、そして折り返すこともある。漢字の行はもっと広い。",
        "an emoji 👩‍👩‍👧 and one more 🚀 in a line that goes on for long enough to break somewhere near its end, or before it",
        "a_word_with_no_break_in_it_at_all_that_is_wider_than_the_view_so_it_has_to_break_in_the_middle_of_the_word_somewhere",
        "é accents fit on one line",
        "a line of plain words that is just about as wide as the view, give or take",
    ];
    let mut new: String = (0..64).map(|at| format!("{}\n", odd[at % odd.len()])).collect();
    new += &"x ".repeat(6000);
    let old = new.replace("short", "shorter").replace("accents", "marks");
    for pane in [None, Some(false), Some(true)] {
        for width in [330.0, 611.0] {
            let mut window = window(Some(old.clone()), new.clone(), pane, width);
            let said = tallest(&window);
            let mut y = 0.0;
            while y < said {
                window.update(move |_, tx| tx.scroll_to_instant(SCROLL, 0.0, y));
                window.frame(1.0 / 60.0);
                window.frame(1.0 / 60.0);
                y += 500.0;
            }
            settle(&mut window);
            let is = tallest(&window);
            assert!((is - said).abs() < 0.1, "{pane:?} at {width}: said {said}, is {is}");
        }
    }
}

#[test]
fn a_new_width_is_a_new_length_at_once() {
    let new: String = (0..400)
        .map(|at| format!("{at} {}\n", "words that ".repeat(10)))
        .collect();
    let mut wide = window(None, new.clone(), Some(false), WIDTH);
    let said = tallest(&wide);
    let mut window = window(None, new, Some(false), 330.0);
    assert!(tallest(&window) > said + 1000.0);
    SCENE.with_borrow_mut(|scene| scene.as_mut().unwrap().width = WIDTH);
    for window in [&mut window, &mut wide] {
        window.update(|app, _| app.store.list_version += 1);
        settle(window);
        assert!(
            (tallest(window) - said).abs() < 0.1,
            "{} is not {said}",
            tallest(window)
        );
    }
}

#[test]
fn the_first_frame_is_as_tall_as_the_rest() {
    let long = "words that break ".repeat(20);
    let new: String = (0..300).map(|at| format!("{at} {long}\n")).collect();
    drop(window(None, new.clone(), Some(false), WIDTH));
    let mut app = App::with_parts(&[&Stage]);
    app.nav.session = None;
    let mut window = offscreen(app);
    window.frame(1.0 / 60.0);
    let first = tallest(&window);
    settle(&mut window);
    assert!(
        (tallest(&window) - first).abs() < 0.1,
        "{first} then {}",
        tallest(&window)
    );
}

#[test]
fn a_fold_opens_from_either_layout() {
    for split in [false, true] {
        let (old, new) = one_changed(2000, 1000);
        let mut window = window(old, new, Some(split), WIDTH);
        assert!(finds(&window, "line_990 ").is_empty());
        assert_eq!(
            finds(&window, "unmodified lines").len(),
            4,
            "two folds, each drawn twice"
        );
        let first = window.find_all_by_role("button", "Expand down");
        window.click(&first[0].path);
        settle(&mut window);
        let shown = finds(&window, "line_900 ").len() + finds(&window, "line_5 ").len();
        assert!(shown > 0, "split {split}: more lines are shown");
    }
}

/// The folds of a split view lie over its lines, in a list as tall as them.
#[test]
fn the_folds_over_a_split_view_let_the_lines_be_used() {
    let (old, new) = one_changed(2000, 1000);
    let wide = new.replacen("line_998 ", &format!("line_998_{} ", "w".repeat(300)), 1);
    let mut window = window(
        old.map(|_| wide.replacen("line_1000 ", "was ", 1)),
        wide,
        Some(true),
        WIDTH,
    );
    let line = finds(&window, "line_1002 ");
    let [x, y, ..] = line
        .iter()
        .map(|e| e.rect)
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .unwrap();
    // The second line of the block, left of its middle.
    let (x, y) = (x + 60.0, y + 1.5 * CODE.line_height);

    window.pointer_move(x, y);
    window.pointer_down(x, y);
    window.pointer_move(x + 60.0, y + CODE.line_height);
    window.pointer_up(x + 60.0, y + CODE.line_height);
    assert!(
        window.selected_text().is_some_and(|text| text.contains('\n')),
        "a drag selects"
    );

    window.wheel_xy(x, y, -80.0, 0.0);
    settle(&mut window);
    let sides = ["Old", "New"].map(|side| window.scroll_offset_f64(&format!("a:diff.rs-{side}")).unwrap().0);
    assert!(sides[0] > 0.0, "it scrolls sideways");
    assert!(
        (sides[0] - sides[1]).abs() < 0.5,
        "and the other side with it: {sides:?}"
    );
}

#[test]
fn a_copy_holds_the_lines_not_built() {
    let mut window = window(None, lines(3000), Some(false), WIDTH);
    let start = finds(&window, "line_0 ")[0].rect;
    window.pointer_move(start[0] + 1.0, start[1] + 8.0);
    window.pointer_down(start[0] + 1.0, start[1] + 8.0);
    window.pointer_move(start[0] + 40.0, start[1] + 30.0);
    to(&mut window, 2000.0 * CODE.line_height);
    window.pointer_move(start[0] + 40.0, 300.0);
    window.pointer_up(start[0] + 40.0, 300.0);
    let copied = window.selected_text().unwrap_or_default();
    for line in [
        "let line_0 = work(0);\nlet line_1 = work(1);\n",
        "\nlet line_1000 = work(1000);\nlet line_1001 ",
    ] {
        assert!(copied.contains(line), "{} bytes hold {line:?}", copied.len());
    }
}

#[test]
fn an_opened_fold_leaves_the_lines_above_it_in_place() {
    let (old, new) = one_changed(3000, 1000);
    let mut window = window(old, new, Some(false), WIDTH);
    let place = |window: &Window| finds(window, "was ")[0].rect[1];
    let before = place(&window);
    OPENED.with_borrow_mut(|opened| opened.press(Press::Fold(1, Way::All)));
    window.update(|app, _| app.store.list_version += 1);
    settle(&mut window);
    assert!((place(&window) - before).abs() < 0.1);
    assert!(tallest(&window) > 1900.0 * CODE.line_height);
    assert!(finds(&window, "line_2000 ").is_empty());
}

/// Rune holds the first row on screen that outlives a change. A pressed fold does
/// not, and the code after it is not what the reader was on.
#[test]
fn a_fold_at_the_top_of_the_screen_opens_downward() {
    for split in [false, true] {
        for fold in 0..3 {
            let (old, new) = one_changed(3000, 1000);
            let old = old.map(|old| old.replacen("line_2000 ", "was ", 1));
            let mut window = window(old, new, Some(split), WIDTH);
            let mut tops: Vec<_> = finds(&window, "unmodified lines").iter().map(|e| e.rect[1]).collect();
            tops.sort_by(f32::total_cmp);
            tops.dedup();
            assert_eq!(tops.len(), 3, "split {split}");
            to(&mut window, tops[fold]);
            let offset = |window: &Window| window.scroll_offset_f64(SCROLL).unwrap().1;
            let (before, tall) = (offset(&window), tallest(&window));
            OPENED.with_borrow_mut(|opened| opened.press(Press::Fold(fold, Way::All)));
            window.update(|app, _| app.store.list_version += 1);
            settle(&mut window);
            assert!(
                tallest(&window) > tall + 900.0 * CODE.line_height,
                "split {split}, fold {fold}: it opened"
            );
            let after = offset(&window);
            assert!(
                (after - before).abs() < 0.1,
                "split {split}, fold {fold}: {before} then {after}"
            );
        }
    }
}

/// A file whose mode alone changed reads the same on both sides.
#[test]
fn two_sides_that_read_the_same_take_no_room() {
    let height = |old: String| {
        let mut heights = [Some(false), Some(true)].map(|pane| {
            let window = window(Some(old.clone()), lines(3), pane, WIDTH);
            window.find("a/diff.rs").map_or(0.0, |_| tallest_diff(&window))
        });
        heights.sort_by(f32::total_cmp);
        heights
    };
    assert_eq!(height(lines(3)), [0.0, 0.0]);
    assert!(height(lines(2))[0] > 3.0 * 22.0);
}

fn tallest_diff(window: &Window) -> f32 {
    let of = window.elements().into_iter().filter(|e| e.path.contains("diff.rs"));
    of.map(|e| e.rect[3]).fold(0.0, f32::max)
}

/// The bar lies in the gap under the code, and either side's moves both.
#[test]
fn a_split_is_dragged_sideways_by_the_bar_under_it() {
    let wide = lines(2) + &"wide ".repeat(80);
    let mut window = window(Some(wide.replace("line_1", "was")), wide, Some(true), WIDTH);
    window.pointer_move(200.0, 30.0);
    settle(&mut window);
    let thumb = |window: &Window| {
        let all = window.elements().into_iter();
        let mut all = all.filter(|e| e.path.contains("Old-scroll-area/scroll-bar") && e.path.ends_with("/thumb"));
        all.next().expect("a bar").rect
    };
    let [x, y, w, h] = thumb(&window);
    let bottom = tallest_diff(&window);
    assert_eq!((h, y + h), (4.0, bottom - 1.0));
    let code = |window: &Window| finds(window, "wide wide").iter().map(|e| e.rect[0]).collect::<Vec<_>>();
    let was = code(&window);
    window.pointer_down(x + w / 2.0, y + 2.0);
    window.pointer_move(x + w / 2.0 + 40.0, y + 2.0);
    settle(&mut window);
    window.pointer_up(x + w / 2.0 + 40.0, y + 2.0);
    settle(&mut window);
    let now = code(&window);
    assert_eq!((was.len(), now.len()), (2, 2));
    assert!(
        was.iter().zip(&now).all(|(was, now)| now + 30.0 < *was),
        "{was:?} then {now:?}"
    );
}
