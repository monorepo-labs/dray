//! Runs something that moves on a thread of its own, on [`Clock`]'s terms. At
//! rest the thread sleeps and nothing is redrawn; the window hears of a frame
//! only through the textures it was drawn to.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Instant;

use crate::clock::Clock;

pub trait Act: Send + 'static {
    type Say: Send + 'static;

    /// Something it goes by has changed.
    fn hear(&mut self, say: Self::Say);
    /// At most so many ticks a second.
    fn fps(&self) -> f64;
    /// Runs `dt` seconds on, and says whether anything still moves.
    fn step(&mut self, dt: f64) -> bool;
    fn draw(&mut self);
}

pub enum Word<S> {
    Say(S),
    Seen(bool),
    Hidden(bool),
}

/// An act at play. Dropped, its thread ends.
pub enum Runner<A: Act> {
    Live(Sender<Word<A::Say>>),
    /// In a snapshot nothing moves by itself: it is run to one moment and drawn.
    Held(Box<Mutex<Held<A>>>),
}

pub struct Held<A: Act> {
    act: A,
    pose: Pose<A>,
    played: bool,
}

type Said<A> = Box<dyn Fn(f64) -> Option<<A as Act>::Say>>;

/// The moment a snapshot shows: how many seconds in, and what is said on the way.
pub struct Pose<A: Act> {
    pub ready: fn(&A) -> bool,
    pub seconds: f64,
    pub said: Said<A>,
}

impl<A: Act> Runner<A> {
    pub fn live(act: A) -> Runner<A> {
        let (to, from) = channel();
        let spawned = std::thread::Builder::new()
            .name("holiday".into())
            .spawn(move || run(act, &from));
        if let Err(e) = spawned {
            log::warn!("holiday: no thread to draw on: {e}");
        }
        Runner::Live(to)
    }

    pub fn held(act: A, pose: Pose<A>) -> Runner<A> {
        Runner::Held(Box::new(Mutex::new(Held {
            act,
            pose,
            played: false,
        })))
    }

    pub fn say(&self, say: A::Say) {
        match self {
            Runner::Live(to) => drop(to.send(Word::Say(say))),
            Runner::Held(held) => held.lock().expect("one thread").say(say),
        }
    }

    /// Whether its page is on screen.
    pub fn see(&self, seen: bool) {
        self.tell(Word::Seen(seen));
    }

    /// Whether the window is hidden, or covered whole.
    pub fn hide(&self, hidden: bool) {
        self.tell(Word::Hidden(hidden));
    }

    fn tell(&self, word: Word<A::Say>) {
        if let Runner::Live(to) = self {
            drop(to.send(word));
        }
    }
}

impl<A: Act> Held<A> {
    fn say(&mut self, say: A::Say) {
        self.act.hear(say);
        if !(self.pose.ready)(&self.act) {
            return;
        }
        if !self.played {
            self.played = true;
            for n in 0..(self.pose.seconds * self.act.fps()) as usize {
                let dt = 1.0 / self.act.fps();
                if let Some(say) = (self.pose.said)(n as f64 * dt) {
                    self.act.hear(say);
                }
                self.act.step(dt);
            }
        }
        self.act.draw();
    }
}

fn run<A: Act>(mut act: A, from: &Receiver<Word<A::Say>>) {
    let mut clock = Clock::default();
    loop {
        let word = match clock.due(Instant::now(), act.fps()) {
            None => match from.recv() {
                Ok(word) => Some(word),
                Err(_) => return,
            },
            Some(wait) => match from.recv_timeout(wait) {
                Ok(word) => Some(word),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        match word {
            Some(Word::Say(say)) => {
                act.hear(say);
                clock.wake();
            }
            Some(Word::Seen(seen)) => clock.see(seen),
            Some(Word::Hidden(hidden)) => clock.hide(hidden),
            None => clock.tick(Instant::now(), act.fps(), |dt, _| {
                let busy = act.step(dt);
                act.draw();
                busy
            }),
        }
    }
}
