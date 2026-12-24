use serde_json::Value;

use super::*;

fn close(ours: f32, theirs: &Value, within: f64, what: &str) {
    let theirs = theirs.as_f64().unwrap();
    assert!((ours as f64 - theirs).abs() < within, "{what}: {ours} for {theirs}");
}

/// What a browser computed for `BotFace` seeded `ghost-7`, every 170ms. Each frame is its
/// time, the breath, the glance, the lids, then each dot's height and opacity.
#[test]
fn moves_as_the_browser_does() {
    let faces: Value = serde_json::from_str(include_str!("../fixtures/motion.json")).unwrap();
    for face in faces.as_array().unwrap() {
        let pace = face["pace"].as_f64().map(|p| p as f32);
        let ours = Pace::new(face["subtle"].as_bool().unwrap(), pace, face["rare"].as_bool().unwrap());
        for frame in face["frames"].as_array().unwrap() {
            let t = frame[0].as_f64().unwrap();
            let since = t + phase("ghost-7");
            close(
                ours.breath(since),
                &frame[1],
                0.001,
                &format!("breath at {t}, {ours:?}"),
            );
            close(ours.glance(since), &frame[2], 0.05, &format!("glance at {t}, {ours:?}"));
            close(ours.lids(since), &frame[3], 0.02, &format!("lids at {t}, {ours:?}"));
            for i in 0..frame.as_array().unwrap().len().saturating_sub(4) / 2 {
                let (up, opacity) = typing_dot(i, t);
                close(up, &frame[4 + 2 * i], 0.005, &format!("dot {i} at {t}"));
                close(opacity, &frame[5 + 2 * i], 0.005, &format!("dot {i} at {t}"));
            }
        }
    }
}

#[test]
fn an_eye_looking_ahead_is_the_flat_drawing() {
    let m = eye_transform([36.3, 50.2], Pose::default());
    for (ours, flat) in m.iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) {
        assert!((ours - flat).abs() < 1e-3, "{m:?}");
    }
}

#[test]
fn a_look_stops_at_the_faces_edge() {
    assert_eq!(Pose::toward(4.0, -9.0), Pose::toward(1.0, -1.0));
    let corner = Pose::toward(1.0, -1.0);
    assert_eq!((corner.yaw, corner.pitch, corner.grow), (32.0, 32.0, 6.0));
}

#[test]
fn the_spring_is_half_way_in_35ms_and_never_overshoots() {
    let mut follow = Follow {
        target: Pose::toward(1.0, 0.0),
        ..Follow::default()
    };
    let mut before = 0.0;
    for ms in 1..=200 {
        follow.step(0.001);
        assert!(follow.pose.yaw >= before && follow.pose.yaw <= 32.0);
        before = follow.pose.yaw;
        if ms == 35 {
            assert!((before - 16.0).abs() < 0.6, "{before}");
        }
        if ms == 81 {
            assert!((before - 28.8).abs() < 0.3, "{before}");
        }
    }
    // One long frame, as from a window coming back, lands no further than 64ms would.
    let (mut long, mut capped) = (follow, follow);
    long.target = Pose::default();
    capped.target = Pose::default();
    long.step(5.0);
    capped.step(0.064);
    assert_eq!(long.pose, capped.pose);
}

#[test]
fn a_fade_turned_round_goes_back_from_where_it_is() {
    let mut fade = Fade::settled(false);
    fade.turn(true, 10.0);
    assert!((fade.at(10.15) - 0.5).abs() < 0.001);
    fade.turn(false, 10.15);
    assert!((fade.at(10.15) - 0.5).abs() < 0.001);
    assert_eq!((fade.at(10.31), fade.moving(10.31)), (0.0, false));
}
