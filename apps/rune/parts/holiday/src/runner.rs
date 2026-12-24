//! Runs something that moves on a thread of its own, on [`Clock`]'s terms. At
//! rest the thread sleeps and nothing is redrawn; the window hears of a frame
//! only through the textures it was drawn to.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Instant;

use crate::clock::Clock;

/// Slow work, and what to say of it once it is done.
pub type Job<S> = Box<dyn FnOnce() -> S + Send>;

pub trait Act: Send + 'static {
    type Say: Send + 'static;

    /// Work it now waits for, done on another thread so that it can play on.
    fn job(&mut self) -> Option<Job<Self::Say>> {
        None
    }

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
    Over,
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
        let done = to.clone();
        let spawned = std::thread::Builder::new()
            .name("holiday".into())
            .spawn(move || run(act, &from, &done));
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

impl<A: Act> Drop for Runner<A> {
    fn drop(&mut self) {
        self.tell(Word::Over);
    }
}

impl<A: Act> Held<A> {
    fn say(&mut self, say: A::Say) {
        self.act.hear(say);
        while let Some(job) = self.act.job() {
            self.act.hear(job());
        }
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

fn run<A: Act>(mut act: A, from: &Receiver<Word<A::Say>>, done: &Sender<Word<A::Say>>) {
    let mut clock = Clock::default();
    loop {
        let word = match clock.due(Instant::now()) {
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
                while let Some(job) = act.job() {
                    let done = done.clone();
                    std::thread::spawn(move || drop(done.send(Word::Say(job()))));
                }
                clock.wake();
            }
            Some(Word::Seen(seen)) => clock.see(seen),
            Some(Word::Hidden(hidden)) => clock.hide(hidden),
            Some(Word::Over) => return,
            None => clock.tick(Instant::now(), act.fps(), |dt, _| {
                let busy = act.step(dt);
                act.draw();
                busy
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Ticks for good, and tells of each tick and of its own end.
    struct Ticks(Sender<&'static str>, Option<Job<()>>);

    impl Act for Ticks {
        type Say = ();

        fn job(&mut self) -> Option<Job<()>> {
            self.1.take()
        }
        fn hear(&mut self, (): ()) {
            let _ = self.0.send("heard");
        }
        fn fps(&self) -> f64 {
            60.0
        }
        fn step(&mut self, _: f64) -> bool {
            true
        }
        fn draw(&mut self) {
            let _ = self.0.send("drawn");
        }
    }

    impl Drop for Ticks {
        fn drop(&mut self) {
            let _ = self.0.send("over");
        }
    }

    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn stopped_its_thread_ends() {
        let (to, from) = channel();
        let run = Runner::live(Ticks(to, None));
        run.see(true);
        assert_eq!(from.recv_timeout(SOON), Ok("drawn"));
        drop(run);
        assert!(from.iter().any(|said| said == "over"));
    }

    #[test]
    fn a_job_is_done_once_and_heard_while_it_plays() {
        let (to, from) = channel();
        let (go, wait) = channel::<()>();
        let job: Job<()> = Box::new(move || wait.recv().unwrap_or_default());
        let run = Runner::live(Ticks(to, Some(job)));
        run.see(true);
        run.say(());
        assert_eq!(from.iter().find(|said| *said == "heard"), Some("heard"));
        assert_eq!(from.recv_timeout(SOON), Ok("drawn"));
        go.send(()).unwrap();
        assert_eq!(from.iter().find(|said| *said == "heard"), Some("heard"));
        run.say(());
        assert_eq!(from.iter().find(|said| *said == "heard"), Some("heard"));
        drop(run);
        assert!(from.iter().all(|said| said != "heard"));
    }
}
