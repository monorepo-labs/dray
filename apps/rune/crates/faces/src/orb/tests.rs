use serde_json::Value;

use super::dots::Dots;
use super::*;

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
