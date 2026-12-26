//! `lib/resize.test.ts`, case for case, then the hook's own behaviour.

use super::*;

fn snap(raw: f32, min: f32, max: f32, to: f32) -> f32 {
    snap_width(raw, (min, max), to, None, Pull::Rest)
}

fn railed(raw: f32) -> f32 {
    snap_width(raw, (240.0, 480.0), 240.0, Some(56.0), Pull::Rest)
}

fn pulled(raw: f32, pull: Pull) -> f32 {
    snap_width(raw, (180.0, 480.0), 240.0, None, pull)
}

#[test]
fn clamps_to_the_panes_range() {
    assert_eq!(snap(40.0, 180.0, 480.0, 240.0), 180.0);
    assert_eq!(snap(900.0, 180.0, 480.0, 240.0), 480.0);
}

#[test]
fn holds_at_the_default_while_the_drag_is_near_it() {
    assert_eq!(snap(236.0, 180.0, 480.0, 240.0), 240.0);
    assert_eq!(snap(249.0, 180.0, 480.0, 240.0), 240.0);
}

#[test]
fn lets_the_drag_past_the_default() {
    assert_eq!(snap(260.0, 180.0, 480.0, 240.0), 260.0);
    assert_eq!(snap(220.0, 180.0, 480.0, 240.0), 220.0);
}

#[test]
fn snaps_a_default_sitting_on_the_ranges_edge() {
    assert_eq!(snap(174.0, 180.0, 480.0, 180.0), 180.0);
}

#[test]
fn never_holds_past_a_cap_below_the_default() {
    assert_eq!(snap(400.0, 180.0, 288.0, 512.0), 288.0);
    assert_eq!(snap(200.0, 180.0, 288.0, 512.0), 200.0);
}

#[test]
fn holds_at_the_floor_until_the_drag_crosses_halfway_to_the_rail() {
    assert_eq!(railed(239.0), 240.0);
    assert_eq!(railed(149.0), 240.0);
    assert_eq!(railed(147.0), 56.0);
    assert_eq!(railed(20.0), 56.0);
}

#[test]
fn leaves_the_range_above_the_floor_alone() {
    assert_eq!(railed(300.0), 300.0);
    assert_eq!(railed(246.0), 240.0);
}

#[test]
fn stretches_a_little_toward_a_drag_then_lets_go_past_the_detent() {
    assert_eq!(pulled(240.0, Pull::Drag), 240.0);
    let near = pulled(250.0, Pull::Drag);
    let far = pulled(278.0, Pull::Drag);
    assert!(near > 240.0);
    assert!(far > near);
    assert!(far <= 250.0);
    assert_eq!(pulled(280.0, Pull::Drag), 280.0);
}

#[test]
fn settles_a_release_inside_the_detent_on_the_default() {
    assert_eq!(pulled(278.0, Pull::Release), 240.0);
    assert_eq!(pulled(205.0, Pull::Release), 240.0);
    assert_eq!(pulled(290.0, Pull::Release), 290.0);
}

#[test]
fn never_stretches_under_the_floor() {
    let at = snap_width(220.0, (240.0, 480.0), 240.0, Some(56.0), Pull::Drag);
    assert_eq!(at, 240.0);
}

#[test]
fn follows_the_pointer_through_the_detent_once_it_has_let_go() {
    assert_eq!(pulled(255.0, Pull::Follow), 255.0);
}

/// Replays the frame loop: the spring chases `path`, one target per frame, and
/// the target's speed is read off the last frame as it is there.
fn chase(path: &[f64], hz: f64) -> Vec<f64> {
    let dt = 1.0 / hz;
    let end = *path.last().unwrap();
    let (mut x, mut v, mut prev) = (path[0], 0.0, path[0]);
    let mut drawn = Vec::new();
    for t in path.iter().copied().chain([end; 40]) {
        (x, v) = spring_frame(x, v, t, (t - prev) / dt, dt);
        prev = t;
        drawn.push(x);
    }
    drawn
}

#[test]
fn never_passes_a_pointer_that_slows_and_stops() {
    let mut path = vec![280.0];
    for speed in (1..=24).rev() {
        path.push(path.last().unwrap() + speed as f64);
    }
    let end = *path.last().unwrap();
    for hz in [60.0, 120.0] {
        let drawn = chase(&path, hz);
        assert!(drawn.iter().all(|x| *x <= end));
        assert!((drawn.last().unwrap() - end).abs() < 0.5);
    }
}

#[test]
fn settles_on_a_still_target_from_either_side_without_passing_it() {
    for from in [56.0, 400.0] {
        let (mut x, mut v) = (from, 0.0);
        for _ in 0..60 {
            (x, v) = spring_frame(x, v, 240.0, 0.0, 1.0 / 60.0);
            assert!(if from < 240.0 { x <= 240.0 } else { x >= 240.0 });
        }
        assert!((x - 240.0).abs() < 0.5);
    }
}

#[test]
fn leaves_the_chat_column_exactly_its_floor() {
    for (viewport, taken) in [
        (1440.0, 0.0),
        (1440.0, 240.0),
        (1440.0, 400.0),
        (2560.0, 0.0),
        (2560.0, 240.0),
        (3840.0, 480.0),
    ] {
        let (_, max) = pane_bounds(320.0, viewport, taken, CHAT_MIN);
        assert_eq!(viewport - taken - max, CHAT_MIN);
    }
}

#[test]
fn takes_the_other_panes_off_exactly() {
    assert_eq!(pane_bounds(320.0, 1440.0, 0.0, CHAT_MIN).1, 1080.0);
    assert_eq!(pane_bounds(320.0, 1440.0, 240.0, CHAT_MIN).1, 840.0);
    assert_eq!(pane_bounds(320.0, 1440.0, 400.0, CHAT_MIN).1, 680.0);
}

#[test]
fn lifts_the_floor_for_a_split() {
    assert_eq!(pane_bounds(320.0, 1440.0, 240.0, 0.0).1, 1200.0);
}

#[test]
fn drops_the_panes_minimum_rather_than_the_chat_columns_floor() {
    assert_eq!(pane_bounds(320.0, 720.0, 240.0, CHAT_MIN), (120.0, 120.0));
}

#[test]
fn never_reports_a_floor_above_its_ceiling_or_a_negative_one() {
    for viewport in [375.0, 720.0, 800.0, 1440.0, 2560.0] {
        for taken in [0.0, 240.0, 480.0, 900.0] {
            let (min, max) = pane_bounds(320.0, viewport, taken, CHAT_MIN);
            assert!(max >= 0.0);
            assert!(min <= max);
        }
    }
}

#[test]
fn takes_only_the_panes_ahead_of_this_one() {
    let widths = [Some(240.0), Some(512.0)];
    assert_eq!(taken_by(&widths, Some(0)), 0.0);
    assert_eq!(taken_by(&widths, Some(1)), 240.0);
}

#[test]
fn takes_every_pane_where_the_caller_is_on_another_row() {
    assert_eq!(taken_by(&[Some(240.0), Some(512.0)], None), 752.0);
}

#[test]
fn counts_an_absent_pane_as_nothing() {
    assert_eq!(taken_by(&[None, Some(512.0)], Some(1)), 0.0);
}

#[test]
fn settles_rather_than_oscillating_on_widths_too_wide_for_the_window() {
    let stored = [480.0, 600.0];
    let min = [240.0, 320.0];
    let pass = |widths: [Option<f32>; 2]| {
        [0, 1].map(|at| {
            let (_, max) = pane_bounds(min[at], 1200.0, taken_by(&widths, Some(at)), CHAT_MIN);
            Some(f32::min(stored[at], max))
        })
    };
    let settled = pass(stored.map(Some));
    let mut widths = stored.map(Some);
    for _ in 0..10 {
        widths = pass(widths);
    }
    assert_eq!(widths, settled);
    assert_eq!(1200.0 - taken_by(&widths, None), CHAT_MIN);
}

// The hook, from here.

fn sidebar() -> Resizable {
    let mut pane = Panes::default().sidebar;
    pane.bound(1200.0, 0.0, CHAT_MIN);
    pane.tick(0.0, false);
    pane
}

/// Runs its spring out from `at`, answering every width drawn.
fn settle(pane: &mut Resizable, mut at: f64) -> Vec<f32> {
    let mut drawn = Vec::new();
    while pane.tick(at, false) {
        drawn.push(pane.shown());
        at += 1.0 / 60.0;
        assert!(at < 100.0, "it never settles");
    }
    drawn
}

#[test]
fn a_press_with_no_move_keeps_nothing() {
    let mut pane = sidebar();
    pane.stored = 236.0;
    pane.press();
    assert_eq!(pane.release(), None);
    assert_eq!(pane.stored, 236.0);
}

#[test]
fn a_drag_breaks_free_of_the_default_and_stays_free() {
    let mut pane = sidebar();
    pane.press();
    pane.pull(30.0);
    pane.tick(0.1, false);
    assert!(pane.width() > 240.0 && pane.width() <= 250.0);
    assert_eq!(pane.snap(), None);
    pane.pull(80.0);
    pane.tick(0.2, false);
    assert_eq!(pane.width(), 320.0);
    assert_eq!(pane.snap(), Some(Snap::Detent));
    // Back inside the hold, it follows the pointer now.
    pane.pull(20.0);
    settle(&mut pane, 0.3);
    assert_eq!(pane.shown(), 260.0);
    assert_eq!(pane.release(), Some(260.0));
}

#[test]
fn a_release_inside_the_hold_springs_back_to_the_default() {
    let mut pane = sidebar();
    pane.press();
    pane.pull(30.0);
    pane.tick(0.1, false);
    assert_eq!(pane.release(), Some(240.0));
    let drawn = settle(&mut pane, 0.2);
    assert!(!drawn.is_empty() && drawn.iter().all(|w| *w >= 240.0));
    assert_eq!(pane.shown(), 240.0);
}

#[test]
fn the_rail_springs_both_ways_and_a_drag_out_stops_at_the_default() {
    let mut pane = sidebar();
    pane.press();
    pane.pull(-150.0);
    assert!(pane.tick(0.1, false));
    assert_eq!(pane.snap(), Some(Snap::ToRail));
    // The frame that starts the spring draws where the edge was.
    assert_eq!(pane.shown(), 240.0);
    let drawn = settle(&mut pane, 0.1);
    assert!(drawn.windows(2).all(|w| w[1] <= w[0]) && drawn.iter().all(|w| *w >= 56.0));
    assert_eq!(pane.release(), Some(56.0));
    pane.press();
    pane.pull(400.0);
    assert!(pane.tick(3.0, false));
    assert_eq!(pane.snap(), Some(Snap::FromRail));
    settle(&mut pane, 3.0);
    assert_eq!(pane.release(), Some(240.0));
}

#[test]
fn one_arrow_press_crosses_between_the_floor_and_the_rail() {
    let mut pane = sidebar();
    assert_eq!(pane.step(&Key::Left), Some(56.0));
    assert_eq!(pane.step(&Key::Left), Some(56.0));
    assert_eq!(pane.step(&Key::Right), Some(240.0));
    assert_eq!(pane.step(&Key::Right), Some(256.0));
    assert_eq!(pane.step(&Key::Right), Some(272.0));
    assert_eq!(pane.step(&Key::Home), Some(240.0));
    assert_eq!(pane.step(&Key::Up), None);
}

#[test]
fn a_panel_on_the_right_widens_leftward() {
    let mut pane = Panes::default().panel;
    pane.bound(1440.0, 240.0, CHAT_MIN);
    assert_eq!(pane.step(&Key::Left), Some(528.0));
    pane.edge = Edge::Right;
    assert_eq!(pane.step(&Key::Left), Some(512.0));
}

#[test]
fn narrowing_the_window_leaves_the_stored_width_alone() {
    let mut pane = Panes::default().panel;
    pane.stored = 700.0;
    pane.bound(1000.0, 240.0, CHAT_MIN);
    assert_eq!(pane.width(), 400.0);
    pane.bound(1600.0, 240.0, CHAT_MIN);
    assert_eq!(pane.width(), 700.0);
}

#[test]
fn reduced_motion_lands_at_once() {
    let mut pane = sidebar();
    pane.step(&Key::Left);
    assert!(!pane.tick(0.1, true));
    assert_eq!(pane.shown(), 56.0);
}

#[test]
fn a_rail_opens_out_for_search_and_keeps_its_stored_width() {
    let mut pane = sidebar();
    pane.step(&Key::Left);
    pane.tick(0.1, true);
    pane.widen = true;
    assert_eq!((pane.width(), pane.held()), (240.0, 56.0));
    pane.widen = false;
    assert_eq!(pane.width(), 56.0);
}

#[test]
fn a_moved_key_reads_that_keys_width() {
    let mut prefs = Prefs::default();
    prefs.set("w.b", 600.0);
    let mut pane = Panes::default().panel;
    pane.read(&prefs, "w.a");
    assert_eq!(pane.stored, 512.0);
    pane.read(&prefs, "w.b");
    assert_eq!(pane.stored, 600.0);
}

/// The share drawn of what the rail has no room for, at each of these ages of a snap.
fn faded<const N: usize>(pane: &mut Resizable, at: f64, ages: [f64; N]) -> [Option<f32>; N] {
    ages.map(|age| {
        pane.tick(at + age, false);
        pane.folding()
    })
}

#[test]
fn what_the_rail_drops_goes_in_a_tenth_and_comes_back_in_three() {
    let mut pane = sidebar();
    assert_eq!(pane.folding(), None);
    pane.step(&Key::Left);
    let [start, half, gone] = faded(&mut pane, 1.0, [0.0, 0.05, 0.1]);
    assert_eq!((start, gone), (Some(1.0), Some(0.0)));
    assert!(half.is_some_and(|share| share > 0.1 && share < 0.4));
    settle(&mut pane, 1.1);
    assert_eq!(pane.folding(), None);
    pane.step(&Key::Right);
    let [start, soon, later] = faded(&mut pane, 5.0, [0.0, 0.05, 0.15]);
    assert_eq!(start, Some(0.0));
    assert!(soon < later && later < Some(1.0));
    settle(&mut pane, 5.2);
    assert_eq!(pane.folding(), None);
}

#[test]
fn a_fold_turned_about_comes_back_from_nothing() {
    let mut pane = sidebar();
    pane.step(&Key::Left);
    faded(&mut pane, 1.0, [0.0, 0.02, 0.04, 0.06]);
    pane.step(&Key::Right);
    pane.tick(1.08, false);
    assert_eq!((pane.snap(), pane.folding()), (Some(Snap::FromRail), Some(0.0)));
    assert_eq!(pane.leaving(), Some(1.0), "the rail's foot goes as the rest comes");
    pane.tick(1.28, false);
    assert_eq!(pane.leaving(), Some(0.0));
}

#[test]
fn the_default_letting_go_fades_nothing() {
    let mut pane = sidebar();
    pane.press();
    pane.pull(80.0);
    pane.tick(0.2, false);
    assert_eq!((pane.snap(), pane.folding()), (Some(Snap::Detent), None));
}
