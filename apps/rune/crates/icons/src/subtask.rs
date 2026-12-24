use std::f32::consts::TAU;

use rune::{Beat, Easing, El, LoopSpec, Sequence, icon};
use ui_theme::Theme;

use crate::dray;

/// How long each sixth of the turn stands: `subtask-spin 0.9s steps(6, end)`.
const STEP: f64 = 0.9 / 6.0;
/// A jump between two poses, since a keyframe can't be in two at once.
const JUMP: f64 = 0.000_1;

/// Looks at the turn this often: a spinner that never ends would otherwise have
/// the window draw every frame for a picture that changes seven times a second.
const SAMPLED: f32 = 20.0;

/// When each beat falls and which sixth it stands on: every pose twice, at the
/// start of its step and just before the next.
const fn beat(i: usize) -> (f64, usize) {
    let step = i / 2;
    (
        if i.is_multiple_of(2) {
            step as f64 * STEP
        } else {
            (step + 1) as f64 * STEP - JUMP
        },
        step,
    )
}

static TURN: [Beat; 12] = {
    let mut beats = [Beat::new(0.0); 12];
    let mut i = 0;
    while i < 12 {
        let (at, step) = beat(i);
        beats[i] = Beat::new(at).rotate(step as f32 * TAU / 6.0).easing(Easing::LINEAR);
        i += 1;
    }
    beats
};

/// On a task while any of its subtasks work: one bright arm with the rest
/// fading behind it, turned a sixth at a time, 16px (`SubtaskIcons.tsx`). Holds
/// still under reduced motion.
pub fn subtask_spinner(look: &Theme) -> El {
    icon(&dray::SUBTASKS, 16.0)
        .color(look.c.foreground)
        .shrink_by(0.0)
        .role("img")
        .label("Subtasks working")
        .help("Subtasks working")
        .looping(LoopSpec::sequence(Sequence::new(&TURN).repeating().fps(SAMPLED)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stands_on_each_sixth_until_the_next() {
        for step in 0..6 {
            let ((from, a), (until, b)) = (beat(step * 2), beat(step * 2 + 1));
            assert_eq!((a, b), (step, step));
            assert!((from - step as f64 * 0.15).abs() < 1e-9);
            assert!(until > from && 0.15 - (until - from) < 0.001);
        }
        assert!((beat(11).0 - 0.9).abs() < 0.001);
    }
}
