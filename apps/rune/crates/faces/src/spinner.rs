//! The mark on a task whose subtasks work: six arms, one bright and the rest fading
//! behind it.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use rune::{El, LiveRev, canvas_with_live, el};
use ui_theme::Theme;

use crate::clock::{self, Mover, Seen};
use crate::face::dash;

/// How long each sixth of the turn stands: `subtask-spin 0.9s steps(6, end)`.
const STEP: f64 = 0.9 / 6.0;

const SIZE: f32 = 16.0;

/// `SubtaskIcons.tsx`'s arms, from the top round to the right.
const ARMS: [[[f32; 2]; 2]; 6] = [
    [[8.0, 6.5], [8.0, 2.0]],
    [[9.3, 7.25], [13.2, 5.0]],
    [[9.3, 8.75], [13.2, 11.0]],
    [[8.0, 9.5], [8.0, 14.0]],
    [[6.7, 8.75], [2.8, 11.0]],
    [[6.7, 7.25], [2.8, 5.0]],
];

/// How strong the bright arm is drawn, then each one round from it.
const INK: [f32; 6] = [1.0, 0.2, 1.0 / 3.0, 0.5, 2.0 / 3.0, 5.0 / 6.0];

/// On a task while any of its subtasks work, turned a sixth at a time, 16px
/// (`SubtaskIcons.tsx`). Holds still under reduced motion.
pub fn subtask_spinner(look: &Theme) -> El {
    let spin = Spin::shared();
    let (drawn, ink) = (spin.clone(), look.c.foreground);
    let paper = canvas_with_live(&spin.rev, move |_, _, mut drawing| {
        drawn.seen.paint();
        for (arm, line) in ARMS.into_iter().enumerate() {
            drawing = dash(
                drawing,
                line,
                1.25,
                ui_theme::fade(ink, strength(arm, drawn.step.get())),
            );
        }
        drawing.view_box(SIZE, SIZE)
    });
    el().size(SIZE, SIZE)
        .shrink_by(0.0)
        .role("img")
        .label("Subtasks working")
        .help("Subtasks working")
        .child(paper.size(SIZE, SIZE).a11y_hidden())
        .on_visible_any(move |on, tx| {
            if on {
                spin.seen.paint();
                tx.wake_at(tx.clock());
            }
            tx.live_only();
        })
}

/// How strong an arm is drawn once the bright one has moved on `step` places.
fn strength(arm: usize, step: usize) -> f32 {
    INK[(arm + 6 - step) % 6]
}

/// The turn every one of them is at.
struct Spin {
    rev: LiveRev,
    seen: Seen,
    step: Cell<usize>,
    due: Cell<f64>,
}

thread_local! {
    static SPIN: RefCell<Weak<Spin>> = const { RefCell::new(Weak::new()) };
}

impl Spin {
    fn shared() -> Rc<Spin> {
        SPIN.with_borrow_mut(|kept| {
            kept.upgrade().unwrap_or_else(|| {
                let spin = Rc::new(Spin {
                    rev: LiveRev::new(),
                    seen: Seen::default(),
                    step: Cell::new(0),
                    due: Cell::new(clock::now() + STEP),
                });
                clock::join(&(spin.clone() as Rc<dyn Mover>));
                *kept = Rc::downgrade(&spin);
                spin
            })
        })
    }
}

impl Mover for Spin {
    fn tick(&self, now: f64) -> Option<f64> {
        if clock::reduced() {
            return None;
        }
        if let Some(again) = self.seen.off(now) {
            return Some(again);
        }
        let late = now - self.due.get();
        if late >= 0.0 {
            // Every step missed at once, so a slow frame does not slow the turn.
            let steps = (late / STEP) as usize + 1;
            self.step.set((self.step.get() + steps) % 6);
            self.due.set(self.due.get() + steps as f64 * STEP);
            self.redraw();
        }
        Some(self.due.get())
    }

    fn redraw(&self) {
        if clock::reduced() {
            self.step.set(0);
        }
        self.seen.ask(clock::now());
        self.rev.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bright_arm_goes_round_clockwise() {
        for step in 0..6 {
            assert_eq!(strength(step, step), 1.0);
            assert_eq!(strength((step + 1) % 6, step), 0.2);
            assert_eq!(strength((step + 5) % 6, step), 5.0 / 6.0);
        }
    }

    #[test]
    fn it_stands_on_each_sixth_until_the_next() {
        let spin = Spin::shared();
        let from = spin.due.get();
        let at = |now: f64| {
            spin.seen.paint();
            let next = spin.tick(from + now).unwrap();
            (spin.step.get(), ((next - from) / STEP).round())
        };
        assert_eq!(at(-0.01), (0, 0.0));
        assert_eq!(at(0.0), (1, 1.0));
        assert_eq!(at(0.14), (1, 1.0));
        assert_eq!(at(0.16), (2, 2.0));
        assert_eq!(at(0.16 + 2.0 * STEP), (4, 4.0), "steps it missed");
    }
}
