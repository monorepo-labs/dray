//! How long a frame takes while a long diff scrolls:
//! `cargo run --release -p ui-code --example frames`. Each frame is drawn in three
//! windows and the quickest counts, so a stall of the machine's own does not.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use rune::{El, Runtime, ScrollSpec, Tx, col};
use ui_base::{App, Part, Place, offscreen};
use ui_code::{CodeLook, Opened, Press, Sides, Way, diff_view};

const LINES: usize = 6800;
const SCROLL: &str = "scroll";

#[derive(Clone, Copy)]
enum How {
    Card,
    Bare,
    Pane(bool),
}

struct Scene {
    how: How,
    sides: Sides,
    opened: Opened,
    /// Moves so the diff's own code runs again, as an outer memo's would.
    redrawn: usize,
}

thread_local! {
    static SCENE: RefCell<Option<Scene>> = const { RefCell::new(None) };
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
            let view = diff_view("diff", &look, &scene.sides, &scene.opened);
            let view = match scene.how {
                How::Card => view,
                How::Bare => view.bare(),
                How::Pane(split) => view.pane(split),
            };
            let diff = view.on_press(|_: &mut App, _: Press, _: &mut Tx| {}).build();
            let list = col()
                .key(SCROLL)
                .w_full()
                .h_full()
                .scroll(ScrollSpec::default())
                .child(diff.shrink_by(0.0));
            Some(list)
        })
    }
}

/// Every ninth line of the old side is another; every fiftieth is long enough to wrap.
fn text(old: bool) -> String {
    let line = |at: usize| match at {
        _ if at.is_multiple_of(50) => format!("    // {}\n", format!("a comment of some words {at} ").repeat(9)),
        _ if old && at.is_multiple_of(9) => format!("    let old_{at} = work({at}, \"x\");\n"),
        _ => format!("    let line_{at} = work({at}, \"some words here\"); // {at}\n"),
    };
    (0..LINES).map(line).collect()
}

fn main() {
    let (new, old) = (text(false), text(true));
    // One changed line, and all it hides opened.
    let one = new.replacen("line_4001", "was_4001", 1);
    let prose = |word: &str| -> String {
        let line = |at| format!("{at} {}\n", format!("{word} of a long paragraph ").repeat(8));
        (0..LINES).map(line).collect()
    };
    let (prose, old_prose) = (prose("words"), prose("words").replacen("400 words", "400 word", 1));
    let cases = [
        ("one column, new file", How::Pane(false), None),
        ("one column, edits", How::Pane(false), Some(&old)),
        ("one column, unfolded", How::Pane(false), Some(&one)),
        ("one column, all wrapped", How::Pane(false), Some(&old_prose)),
        ("panel, edits", How::Bare, Some(&old)),
        ("card, edits", How::Card, Some(&old)),
        ("split, new file", How::Pane(true), None),
        ("split, edits", How::Pane(true), Some(&old)),
        ("split, unfolded", How::Pane(true), Some(&one)),
    ];
    println!("{LINES} lines, median / worst ms\n");
    println!("| | first frame | scroll | fast scroll | jump | redraw |\n|---|---|---|---|---|---|");
    for (name, how, old) in cases {
        let sides = Sides {
            path: format!("{name}.rs"),
            old: old.cloned(),
            new: if name.ends_with("wrapped") { &prose } else { &new }.clone(),
        };
        let mut opened = Opened::default();
        if name.ends_with("unfolded") || name.ends_with("wrapped") {
            opened.press(Press::Fold(0, Way::All));
            opened.press(Press::Fold(1, Way::All));
        }
        let redrawn = 0;
        SCENE.set(Some(Scene {
            how,
            sides,
            opened,
            redrawn,
        }));
        let runs = [(); 3].map(|()| run());
        // What the first compares and colours, the rest find done.
        let first = runs[0][0][0];
        let phases = (1..runs[0].len()).map(|phase| {
            let frames = runs[0][phase].len();
            let quickest = |at: usize| runs.iter().map(|run| run[phase][at]).fold(f64::MAX, f64::min);
            let mut all: Vec<f64> = (0..frames).map(quickest).collect();
            all.sort_by(f64::total_cmp);
            format!(" {:.1} / {:.1} |", all[frames / 2], all[frames - 1])
        });
        println!("| {name} | {first:.1} |{}", phases.collect::<String>());
    }
}

/// How long each frame took: the first, then every phase the table names.
fn run() -> [Vec<f64>; 5] {
    let mut app = App::with_parts(&[&Stage]);
    app.nav.session = None;
    let before = ui_code::version();
    let mut window = offscreen(app);
    let first = timed(&mut window, 1, |_, _| {});
    let from = Instant::now();
    while ui_code::version() == before && from.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(5));
    }
    timed(&mut window, 30, |w, _| w.update(|app, _| app.store.list_version += 1));
    let wheel = |by: f32| move |w: &mut Runtime<App>, _: usize| w.wheel(600.0, 400.0, by);
    let slow = timed(&mut window, 300, wheel(-60.0));
    let fast = timed(&mut window, 60, wheel(-900.0));
    let jump = timed(&mut window, 40, |w, at| {
        let to = ((at * 7919) % 100) as f32 / 100.0;
        w.update(move |_, tx| tx.scroll_to_instant(SCROLL, 0.0, to * LINES as f32 * 19.0));
    });
    let redraw = timed(&mut window, 60, |w, _| {
        SCENE.with_borrow_mut(|scene| scene.as_mut().unwrap().redrawn += 1);
        w.update(|app, _| app.store.list_version += 1);
    });
    [first, slow, fast, jump, redraw]
}

/// Each of `n` frames after `step`, in milliseconds.
fn timed(window: &mut Runtime<App>, n: usize, step: impl Fn(&mut Runtime<App>, usize)) -> Vec<f64> {
    let frame = |at| {
        let from = Instant::now();
        step(window, at);
        window.frame(1.0 / 60.0);
        from.elapsed().as_secs_f64() * 1e3
    };
    (0..n).map(frame).collect()
}
