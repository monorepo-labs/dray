use serde_json::Value;

use super::dots::Dots;
use super::*;

/// When the one orb of this look on screen last moved.
pub(crate) fn moved(state: OrbState) -> f64 {
    let all = LOOKS.with_borrow(|all| all.get(&(state, 1f32.to_bits())).and_then(Weak::upgrade));
    all.unwrap().last.get()
}

/// The npm library's own frames, from `fixtures/orbs.mjs`.
#[test]
fn draws_the_librarys_dots() {
    let looks: Value = serde_json::from_str(include_str!("../../fixtures/orbs.json")).unwrap();
    for look in looks.as_array().unwrap() {
        let state = match (look["state"].as_str().unwrap(), look["variant"].as_str()) {
            ("working", Some("gyro")) => OrbState::Gyro,
            ("working", _) => OrbState::Working,
            ("idle", _) => OrbState::Blink,
            ("searching", Some("lighthouse")) => OrbState::Lighthouse,
            ("searching", _) => OrbState::Searching,
            ("background", _) => OrbState::Background,
            ("waiting", _) => OrbState::Waiting,
            ("retrying", _) => OrbState::Retrying,
            ("reasoning", _) => OrbState::Reasoning,
            ("compacting", _) => OrbState::Compacting,
            other => panic!("no such look: {other:?}"),
        };
        let size = look["size"].as_f64().unwrap();
        let mut dots = Dots::new(state, size);
        let frames = look["frames"].as_array().unwrap();
        let last = frames.last().unwrap()["at"].as_f64().unwrap();
        let mut t = 0.0;
        // Every frame between, since reasoning walks on from the last one drawn.
        for step in 0..=(last / 90.0).round() as u32 {
            let at = step as f64 * 90.0;
            if step > 0 {
                t = advance(state, t, 90.0, 1.0);
            }
            let mut drawn = Vec::new();
            dots.at(t, |d| drawn.push([d.x, d.y, d.r, d.a]));
            let Some(frame) = frames.iter().find(|f| f["at"].as_f64() == Some(at)) else {
                continue;
            };
            let want = frame["dots"].as_array().unwrap();
            assert_eq!(drawn.len(), want.len(), "{state:?} at {size}");
            for (i, (ours, theirs)) in drawn.iter().zip(want).enumerate() {
                for (lane, v) in ours.iter().enumerate() {
                    let off = (v - theirs[lane].as_f64().unwrap()).abs();
                    assert!(off < 0.002, "{state:?} {size} at {at}: dot {i}, {ours:?} for {theirs}");
                }
            }
        }
    }
}

/// Rune swaps a shape alone only while it keeps its number of parts.
#[test]
fn draws_as_many_dots_every_frame() {
    use OrbState::*;
    for state in [
        Working, Gyro, Blink, Searching, Lighthouse, Background, Waiting, Retrying, Reasoning, Compacting,
    ] {
        let orbs = Orbs::of(state, 1.0);
        let seen: std::collections::HashSet<_> = (0..90)
            .map(|frame| {
                orbs.t.set(frame as f64 * 45.0);
                let mut seen = 0;
                orbs.dots(16.0, |_, _, r, a| seen += (r > 0.0 && a > 0.0005) as usize);
                seen
            })
            .collect();
        assert_eq!(seen.len(), 1, "{state:?} drew {seen:?}");
    }
}

/// What Rune paints of a dot: full inside, and an edge fading over the pixel about its rim.
fn painted(r: f32) -> f32 {
    let steps = 4000;
    let to = r + 0.5;
    let ring = |i: usize| {
        let d = to * (i as f32 + 0.5) / steps as f32;
        std::f32::consts::TAU * d * (r + 0.5 - d).clamp(0.0, 1.0) * to / steps as f32
    };
    (0..steps).map(ring).sum()
}

#[test]
fn a_dot_lays_down_its_own_area_of_ink_at_any_scale() {
    for scale in [1.0f32, 1.25, 2.0, 3.0] {
        for r in [0.45f32, 0.6, 1.0, 1.8] {
            let area = std::f32::consts::PI * (r * scale).powi(2);
            let ours = painted(inked(r, scale) * scale);
            assert!((ours - area).abs() < 0.01 * area, "{r} at {scale}: {ours} for {area}");
        }
    }
}

/// While something else has the window drawing at every refresh, it moves on each third
/// one, though that comes a hair early as often as late.
#[test]
fn keeps_its_pace_in_a_window_that_draws_at_every_refresh() {
    let orbs = Orbs::of(OrbState::Working, 1.0);
    let off = [-2e-4, 2e-4, 1e-4, -1e-4, 0.0];
    let moves = (0..120).filter(|n| {
        let was = orbs.last.get();
        orbs.seen.paint();
        orbs.tick(clock::now() + 1.0 + *n as f64 / 60.0 + off[n % off.len()]);
        orbs.last.get() != was
    });
    assert_eq!(moves.count(), 40);
}

/// One frame out of step must not hurry it for good.
#[test]
fn a_frame_between_leaves_its_pace_alone() {
    let orbs = Orbs::of(OrbState::Working, 1.0);
    let from = clock::now() + 1.0;
    let mut wakes = vec![from, from + 0.02];
    let mut moves = 0;
    while let Some(at) = wakes.iter().copied().filter(|at| *at < from + 2.0).reduce(f64::min) {
        wakes.retain(|w| *w != at);
        let was = orbs.last.get();
        orbs.seen.paint();
        wakes.extend(orbs.tick(at));
        moves += usize::from(orbs.last.get() != was);
    }
    assert!((39..=41).contains(&moves), "{moves}");
}
