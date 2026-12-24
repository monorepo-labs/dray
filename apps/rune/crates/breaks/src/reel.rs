use std::cell::Cell;
use std::rc::Rc;

use rune::{Color, El, LiveRev, canvas_with, canvas_with_live};

use crate::scenes::Scene;

/// A drawing that moves without the view being rebuilt.
pub struct Reel {
    scene: Scene,
    time: Rc<Cell<Option<f64>>>,
    started: Option<f64>,
    rev: LiveRev,
}

impl Reel {
    /// One that starts on its first [`Reel::step`].
    pub fn new(scene: Scene) -> Reel {
        Reel {
            scene,
            time: Rc::new(Cell::new(Some(0.0))),
            started: None,
            rev: LiveRev::default(),
        }
    }

    /// Moves it on to `clock`, or holds its best pose while `still`. Answers
    /// whether it wants the next frame.
    pub fn step(&mut self, clock: f64, still: bool) -> bool {
        if still {
            self.started = None;
        }
        let time = (!still).then(|| clock - *self.started.get_or_insert(clock));
        if self.time.replace(time) != time {
            self.rev.bump();
        }
        !still
    }

    /// The drawing in `ink`, to size like any element.
    pub fn draw(&self, ink: Color) -> El {
        let (scene, time) = (self.scene, self.time.clone());
        canvas_with_live(&self.rev, move |size, _, _| scene(time.get()).shape(size, ink))
    }

    /// `scene` held on its best pose.
    pub fn still(scene: Scene, ink: Color) -> El {
        canvas_with(move |size, _| scene(None).shape(size, ink))
    }
}
