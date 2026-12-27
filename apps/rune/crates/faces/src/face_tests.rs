use std::cell::Cell;

use rune::{Cx, Env, Runtime, col};
use ui_theme::Palette;

use super::*;
use crate::orb::tests::moved;
use crate::{Orb, OrbState, hide, reduce_motion, tick};

/// What a test's window shows, and what it saw.
#[derive(Default)]
struct App {
    draw: Option<fn(&App) -> Vec<El>>,
    mood: Mood,
    calm: bool,
    presses: u32,
    over: bool,
    views: Cell<u32>,
}

fn look() -> Theme {
    Theme::new(Palette::Default, true, false)
}

fn window(draw: fn(&App) -> Vec<El>) -> Runtime<App> {
    fn view(app: &App, cx: &mut Cx<App>) -> El {
        app.views.set(app.views.get() + 1);
        cx.reduced_motion(app.calm);
        reduce_motion(cx.is_reduced_motion());
        let drawn = app.draw.map(|draw| draw(app)).unwrap_or_default();
        col().w_full().h_full().children(drawn)
    }
    let app = App {
        draw: Some(draw),
        ..App::default()
    };
    let mut rt = Runtime::new(app, view, (200.0, 200.0), Env::new(true, 2.0));
    rt.poll = Some(|_, clock, tx| {
        tick(clock, tx);
        false
    });
    rt.check_live_only(false);
    rt
}

fn face(app: &App) -> Vec<El> {
    let face = Face::new("a", None).size(32.0).mood(app.mood);
    vec![face.el(&look())]
}

/// The one face drawn, whatever its key.
fn only() -> Rc<Alive> {
    FACES.with_borrow(|all| all.values().find_map(Weak::upgrade)).unwrap()
}

/// Runs `secs` of 60 frames a second, and says how many changed the window.
fn run(rt: &mut Runtime<App>, secs: f64) -> usize {
    (0..(secs * 60.0) as u32)
        .filter(|_| {
            let due = rt.wake_deadline().is_some_and(|at| at <= rt.clock() + 1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            due
        })
        .count()
}

#[test]
fn an_idle_face_asks_for_no_frames() {
    let mut rt = window(face);
    run(&mut rt, 0.5);
    let rev = only().rev.get();
    assert_eq!(run(&mut rt, 3.0), 0);
    assert_eq!(only().rev.get(), rev);
}

#[test]
fn a_waking_face_moves_every_frame_without_building_a_view() {
    let mut rt = window(face);
    run(&mut rt, 0.5);
    rt.update(|app, _| app.mood = Mood::Alive(1.0));
    run(&mut rt, 0.1);
    let (rev, views) = (only().rev.get(), rt.state.views.get());
    run(&mut rt, 2.0);
    assert!(only().rev.get() - rev >= 115, "{}", only().rev.get() - rev);
    assert_eq!(rt.state.views.get(), views);
    assert!(only().scale.get() >= 1.0);

    rt.update(|app, _| app.mood = Mood::Idle);
    run(&mut rt, 0.1);
    assert_eq!(only().scale.get(), 1.0);
    assert_eq!(run(&mut rt, 1.0), 0);
}

#[test]
fn nothing_moves_while_the_window_is_off_screen() {
    let mut rt = window(face);
    rt.update(|app, _| app.mood = Mood::Alive(1.0));
    run(&mut rt, 0.5);
    rt.update(|_, tx| hide(true, tx));
    run(&mut rt, 0.1);
    let rev = only().rev.get();
    assert_eq!(run(&mut rt, 3.0), 0);
    assert_eq!(only().rev.get(), rev);
    rt.update(|_, tx| hide(false, tx));
    run(&mut rt, 1.0);
    assert!(only().rev.get() - rev >= 55, "{}", only().rev.get() - rev);
}

#[test]
fn work_turns_the_eyes_to_dots_and_back() {
    let mut rt = window(face);
    run(&mut rt, 0.2);
    assert_eq!(only().at(rt.clock()).typing, 0.0);
    rt.update(|app, _| app.mood = Mood::Working);
    run(&mut rt, 0.17);
    let half = only().at(rt.clock()).typing;
    assert!(half > 0.1 && half < 0.9, "{half}");
    run(&mut rt, 0.3);
    assert_eq!(only().at(rt.clock()).typing, 1.0);
    rt.update(|app, _| app.mood = Mood::Idle);
    run(&mut rt, 0.5);
    assert_eq!(only().at(rt.clock()).typing, 0.0);
    assert_eq!(run(&mut rt, 1.0), 0);
}

#[test]
fn a_still_face_types_without_moving() {
    let mut rt = window(|app| vec![Face::new("a", None).still().mood(app.mood).el(&look())]);
    run(&mut rt, 0.2);
    rt.update(|app, _| app.mood = Mood::Working);
    run(&mut rt, 0.5);
    let now = only().at(rt.clock());
    assert_eq!((now.typing, now.scale, now.dots), (1.0, 1.0, [(0.0, 1.0); 3]));
    assert_eq!(run(&mut rt, 1.0), 0);
}

#[test]
fn the_eyes_follow_the_pointer_and_glide_home() {
    let mut rt = window(face);
    run(&mut rt, 0.2);
    rt.pointer_move(31.0, 1.0);
    run(&mut rt, 0.5);
    let look = only().at(rt.clock()).look.unwrap();
    assert!(
        (look.yaw - 30.0).abs() < 0.1 && (look.pitch - 30.0).abs() < 0.1,
        "{look:?}"
    );
    assert!((only().scale.get() - 1.06).abs() < 0.001);
    // Settled on a still pointer: no frames until it moves or leaves.
    assert_eq!(run(&mut rt, 1.0), 0);
    rt.pointer_move(150.0, 150.0);
    run(&mut rt, 0.5);
    assert!(only().at(rt.clock()).look.is_none());
    assert_eq!(only().scale.get(), 1.0);
}

#[test]
fn the_pointer_holds_a_breath_where_it_is() {
    let mut rt = window(|_| vec![Face::new("a", None).size(32.0).mood(Mood::Alive(0.5)).el(&look())]);
    run(&mut rt, 1.0);
    rt.pointer_move(16.0, 16.0);
    run(&mut rt, 0.5);
    let held = only().at(rt.clock());
    run(&mut rt, 1.0);
    let still = only().at(rt.clock());
    assert_eq!((held.scale, held.glance), (still.scale, still.glance));
    rt.pointer_move(150.0, 150.0);
    run(&mut rt, 0.5);
    let away = only().state.borrow().held;
    assert!(away > 1.5 && away < 1.8, "{away}");
}

#[test]
fn a_face_leaves_its_rows_press_and_hover_to_the_row() {
    let mut rt = window(|_| {
        let row = rune::row()
            .key("row")
            .size(100.0, 32.0)
            .on_press(|app: &mut App| app.presses += 1)
            .on_hover_change(|app: &mut App, over: bool, _| app.over = over);
        vec![row.child(Face::new("a", None).size(32.0).el(&look()))]
    });
    run(&mut rt, 0.1);
    rt.pointer_move(16.0, 16.0);
    run(&mut rt, 0.1);
    assert!(rt.state.over);
    rt.pointer_down(16.0, 16.0);
    rt.pointer_up(16.0, 16.0);
    run(&mut rt, 0.1);
    assert_eq!(rt.state.presses, 1);
}

#[test]
fn a_still_face_ignores_the_pointer() {
    let mut rt = window(|_| vec![Face::new("a", None).size(32.0).still().el(&look())]);
    run(&mut rt, 0.2);
    rt.pointer_move(31.0, 1.0);
    run(&mut rt, 0.3);
    assert!(only().at(rt.clock()).look.is_none());
}

#[test]
fn less_motion_stops_faces_and_orbs() {
    let mut rt = window(|_| {
        let orb = Orb::new(OrbState::Working).el(&look());
        vec![Face::new("a", None).mood(Mood::Working).el(&look()), orb]
    });
    rt.update(|app, _| app.calm = true);
    run(&mut rt, 0.5);
    assert_eq!(run(&mut rt, 1.0), 0);
    rt.pointer_move(8.0, 8.0);
    run(&mut rt, 0.2);
    let now = only().at(rt.clock());
    assert_eq!((now.scale, now.lids, now.typing, now.look), (1.0, 1.0, 1.0, None));
    reduce_motion(false);
}

#[test]
fn off_screen_it_all_but_rests() {
    let mut rt = window(|_| {
        let face = Face::new("a", None).mood(Mood::Alive(0.5)).el(&look());
        vec![
            col()
                .key("list")
                .h(100.0)
                .scroll(rune::ScrollSpec::default())
                .child(el().h(400.0))
                .child(face),
        ]
    });
    run(&mut rt, 0.5);
    let rev = only().rev.get();
    run(&mut rt, 3.0);
    let drawn = only().rev.get() - rev;
    assert!(drawn <= 4, "{drawn}");
}

#[test]
fn an_orb_draws_20_times_a_second() {
    let mut rt = window(|_| vec![Orb::new(OrbState::Working).el(&look())]);
    run(&mut rt, 0.5);
    let drawn = (0..120).filter(|_| {
        let was = moved(OrbState::Working);
        run(&mut rt, 1.0 / 60.0);
        moved(OrbState::Working) != was
    });
    let drawn = drawn.count();
    assert!((39..=41).contains(&drawn), "{drawn}");
}

#[test]
fn a_blinking_orb_sleeps_between_blinks() {
    let mut rt = window(|_| vec![Orb::new(OrbState::Blink).el(&look())]);
    run(&mut rt, 1.0);
    assert_eq!(run(&mut rt, 1.0), 0);
    assert!(run(&mut rt, 1.0) > 4);
}

#[test]
fn a_chat_shows_what_it_is_doing() {
    assert_eq!(face_of(true, true, true), Mood::Working);
    assert_eq!(face_of(false, true, true), Mood::Alive(0.5));
    assert_eq!(face_of(false, false, true), Mood::Alive(0.0));
    assert_eq!(face_of(false, false, false), Mood::Idle);
}

#[test]
fn a_still_face_and_a_moving_one_of_the_same_bot_keep_apart() {
    let mut rt = window(|app| {
        let working = Face::new("a", None).mood(Mood::Working).el(&look());
        let mention = Face::new("a", None).still().el(&look());
        let same = |key: &str| Face::new("b", None).mood(app.mood).key(key).el(&look());
        vec![working, mention, same("1"), same("2")]
    });
    run(&mut rt, 0.5);
    let faces = || FACES.with_borrow(|all| all.values().filter_map(Weak::upgrade).collect::<Vec<_>>());
    assert_eq!(faces().len(), 4);
    for (y, follows) in [(8.0, 1), (24.0, 0)] {
        rt.pointer_move(8.0, y);
        run(&mut rt, 1.0);
        let now: Vec<Now> = faces().iter().map(|a| a.at(rt.clock())).collect();
        assert_eq!(now.iter().filter(|n| n.typing == 1.0).count(), 1);
        assert_eq!(now.iter().filter(|n| n.look.is_some()).count(), follows, "over {y}");
    }
}

#[test]
fn a_breath_is_drawn_and_not_scaled() {
    let mut rt = window(face);
    rt.update(|app, _| app.mood = Mood::Alive(1.0));
    let mut widest = 1f32;
    for _ in 0..120 {
        run(&mut rt, 1.0 / 30.0);
        assert_eq!(only().scale.get(), 1.0);
        widest = widest.max(only().at(rt.clock()).scale);
    }
    assert!(widest > 1.02, "{widest}");
    let mut sizes = std::collections::HashSet::new();
    for _ in 0..30 {
        run(&mut rt, 1.0 / 30.0);
        let own = only();
        let body = own.body.borrow();
        let (w, h, _) = body.as_ref().unwrap().picture().0.to_rgba().unwrap();
        sizes.insert((w, h));
    }
    assert_eq!(sizes.len(), 1);
    rt.update(|app, _| app.mood = Mood::Idle);
    run(&mut rt, 0.1);
    assert!(only().body.borrow().is_none(), "asleep it shares its body's picture");
}

/// Rune swaps a shape alone only while it keeps its number of parts.
#[test]
fn a_breath_never_changes_how_many_parts_the_eyes_have() {
    use rune::shape::Op;
    let mut rt = window(face);
    run(&mut rt, 0.1);
    let mut now = only().at(rt.clock());
    now.lids = 1.0;
    for (dark, name) in [(true, "blue"), (false, "blue"), (false, "yellow")] {
        let avatar = Avatar {
            colour: Some(name.into()),
            ..Avatar::default()
        };
        let ink = paint::ink(&avatar, dark, Finish::Gradient);
        for size in [16.0, 24.0, 32.0, 96.0] {
            for typing in [0.0, 1.0] {
                now.typing = typing;
                let mut parts = std::collections::HashSet::new();
                for step in 0..=50 {
                    let scale = 1.0 + 0.105 * step as f32 / 50.0;
                    let drawn = draw_eyes(Drawing::new(), size, avatar.shape(), ink, &now, scale);
                    let of = |op: &Op| match op {
                        Op::Tris(tris) => tris.points.len(),
                        _ => 1,
                    };
                    parts.insert(drawn.ops.iter().map(of).collect::<Vec<_>>());
                }
                assert_eq!(parts.len(), 1, "{size} {typing} {ink:?}");
            }
        }
    }
}
