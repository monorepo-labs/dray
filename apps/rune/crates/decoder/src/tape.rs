//! Where a player is: what was asked of it, what came, and what is due. It does
//! no work and knows no clock but what it is told, so a test can run it.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use rune::PlayerState;

use crate::wire::{About, Ask, Frame, RATE, What, micros, seconds};

/// Bytes of frames held ahead while it plays.
const AHEAD: i64 = 24 << 20;
/// Frames held ahead at rest: the one it is on may be in the second.
const AT_REST: i64 = 2;
const SOUND_AHEAD: i64 = RATE as i64 / 2;
/// A stamp is rounded, and a frame that much early is still the one due.
const EARLY: f64 = 0.001;
/// More than this is never held, whatever was asked for.
const MOST_FRAMES: usize = 64;
const MOST_SOUND: i64 = 30 * RATE as i64;

#[derive(Debug, PartialEq)]
enum Phase {
    Loading,
    Open,
    Ended,
    Failed(String),
}

enum Clock {
    /// As much of the sound as was heard.
    Sound,
    /// The time since `since`, for what has no sound, or none any more.
    Wall { at: f64, since: Option<Instant> },
}

pub struct Tape {
    phase: Phase,
    about: Option<About>,
    length: Option<f64>,
    plays: bool,
    /// Its sound has nowhere to go.
    deaf: bool,
    /// Goes up with all a view may show of it, its time aside.
    pub generation: u64,

    serial: u32,
    asked: Option<(f64, bool)>,
    /// A seek is on its way, and nothing of it is here yet.
    landing: bool,
    target: f64,
    start: f64,
    clock: Clock,

    frames: VecDeque<Frame>,
    /// Nothing is shown yet of where the last seek led.
    unseen: bool,
    last: f64,
    got: i64,
    taken: i64,
    sound: VecDeque<Vec<f32>>,
    /// Of the first of `sound`, the samples already given on.
    begun: usize,
    got_sound: i64,
    fed: i64,
    over_picture: bool,
    over_sound: bool,
    told: (i64, i64),
}

impl Tape {
    /// One that goes to `at` as soon as it is open.
    pub fn new(at: f64) -> Tape {
        Tape {
            phase: Phase::Loading,
            about: None,
            length: None,
            plays: false,
            deaf: false,
            generation: 1,
            serial: 0,
            asked: Some((at, true)),
            landing: false,
            target: at,
            start: 0.0,
            clock: Clock::Wall { at: 0.0, since: None },
            frames: VecDeque::new(),
            unseen: false,
            last: 0.0,
            got: 0,
            taken: 0,
            sound: VecDeque::new(),
            begun: 0,
            got_sound: 0,
            fed: 0,
            over_picture: false,
            over_sound: false,
            told: (0, 0),
        }
    }

    /// Where it is in its life. A failed one says why.
    pub fn state(&self) -> PlayerState {
        match &self.phase {
            Phase::Loading => PlayerState::Loading,
            Phase::Open if self.plays => PlayerState::Playing,
            Phase::Open => PlayerState::Ready,
            Phase::Ended => PlayerState::Ended,
            Phase::Failed(why) => PlayerState::Failed(why.clone()),
        }
    }

    /// Whether it was told to play and has not ended.
    pub fn is_playing(&self) -> bool {
        self.plays
    }

    /// Whether it is on its way to where it was last sent. Not before it is open.
    pub fn is_seeking(&self) -> bool {
        self.phase != Phase::Loading && (self.asked.is_some() || self.landing)
    }

    /// Open, and where it was sent, or never to be.
    pub fn is_settled(&self) -> bool {
        match self.phase {
            Phase::Loading => false,
            Phase::Failed(_) => true,
            _ => !self.is_seeking(),
        }
    }

    /// Whether it is over for good.
    pub fn has_failed(&self) -> bool {
        matches!(self.phase, Phase::Failed(_))
    }

    /// In seconds, where its file says.
    pub fn length(&self) -> Option<f64> {
        self.length
    }

    /// Its picture's, upright, or none for a sound.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.about?.size
    }

    /// None before it is open.
    pub fn has_sound(&self) -> Option<bool> {
        self.about.map(|about| about.sound)
    }

    fn has_picture(&self) -> bool {
        self.size().is_some()
    }

    /// Plays on, or from the beginning once it has ended.
    pub fn play(&mut self) {
        if self.plays || self.has_failed() {
            return;
        }
        if self.phase == Phase::Ended {
            self.phase = Phase::Open;
            self.asked = Some((0.0, true));
        }
        self.plays = true;
        self.generation += 1;
    }

    /// Stops the clock at `now`, with `heard` samples heard since the last seek.
    pub fn pause(&mut self, now: Instant, heard: u64) {
        if !self.plays {
            return;
        }
        self.stop_clock(now, heard);
        self.plays = false;
        self.generation += 1;
    }

    /// To `to` seconds, or the key frame before it unless `exact`. The last one asked wins.
    pub fn seek(&mut self, to: f64, exact: bool) {
        if self.has_failed() || !to.is_finite() {
            return;
        }
        if self.phase == Phase::Ended {
            self.phase = Phase::Open;
            self.generation += 1;
        }
        self.asked = Some((to.clamp(0.0, self.length.unwrap_or(f64::MAX)), exact));
    }

    /// Ends it for good. Only the first reason is kept.
    pub fn fail(&mut self, why: String) {
        if !self.has_failed() {
            self.phase = Phase::Failed(why);
            self.plays = false;
            self.generation += 1;
        }
    }

    /// Its sound can't be played, so it goes on without.
    pub fn deafen(&mut self, now: Instant, heard: u64) {
        self.deaf = true;
        self.onto_wall(now, heard);
    }

    /// Seconds in at `now`, or where it is being sent, with `heard` samples heard since the last seek.
    pub fn time(&self, now: Instant, heard: u64) -> f64 {
        let at = match (self.asked, &self.phase) {
            (Some((to, _)), _) => to,
            _ if self.landing => self.target,
            (None, Phase::Ended) => match self.length {
                Some(length) if (length - self.last).abs() < 1.0 => length,
                _ => self.last,
            },
            _ => self.position(now, heard),
        };
        at.clamp(0.0, self.length.unwrap_or(f64::MAX))
    }

    /// Where it is at `now`, with `heard` samples of its sound heard since the last seek.
    fn position(&self, now: Instant, heard: u64) -> f64 {
        match self.clock {
            Clock::Sound => self.start + heard as f64 / f64::from(RATE),
            Clock::Wall { at, since } => at + since.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64()),
        }
    }

    fn stop_clock(&mut self, now: Instant, heard: u64) {
        let here = self.position(now, heard);
        if let Clock::Wall { at, since } = &mut self.clock {
            (*at, *since) = (here, None);
        }
    }

    fn onto_wall(&mut self, now: Instant, heard: u64) {
        if matches!(self.clock, Clock::Sound) {
            self.clock = Clock::Wall {
                at: self.position(now, heard),
                since: None,
            };
        }
    }

    /// The seek to send on, if one waits. What came before it is let go, its sound too.
    pub fn next_seek(&mut self) -> Option<Ask> {
        if self.landing || self.has_failed() {
            return None;
        }
        let (to, exact) = self.asked.take()?;
        self.serial += 1;
        self.landing = true;
        self.target = to;
        self.told = (0, 0);
        self.forget();
        Some(Ask::Seek {
            serial: self.serial,
            at: micros(to),
            exact,
        })
    }

    fn forget(&mut self) {
        self.frames.clear();
        self.sound.clear();
        self.begun = 0;
        (self.got, self.taken, self.got_sound, self.fed) = (0, 0, 0, 0);
        (self.over_picture, self.over_sound) = (false, false);
        self.unseen = true;
    }

    /// How much more the program may send, when that is worth saying.
    pub fn next_want(&mut self) -> Option<Ask> {
        if self.serial == 0 || self.has_failed() {
            return None;
        }
        let ahead = match self.size() {
            Some((w, h)) if self.plays => (AHEAD / (i64::from(w) * i64::from(h) * 3 / 2).max(1)).clamp(3, 12),
            _ => AT_REST,
        };
        let sound_ahead = if self.plays { SOUND_AHEAD } else { SOUND_AHEAD / 4 };
        let (frames, samples) = (self.taken + ahead, self.fed + sound_ahead);
        let more = frames > self.told.0 && self.told.0 - self.got <= ahead / 2;
        let more_sound = samples > self.told.1 && self.told.1 - self.got_sound <= sound_ahead / 2;
        if !more && !more_sound {
            return None;
        }
        self.told = (frames.max(self.told.0), samples.max(self.told.1));
        Some(Ask::Want {
            serial: self.serial,
            frames: self.told.0,
            samples: self.told.1,
        })
    }

    /// Whether the program has something to send, and so is not just waiting.
    pub fn is_owed(&self) -> bool {
        let Some(about) = self.about else { return true };
        let picture = about.size.is_some() && !self.over_picture && self.told.0 > self.got;
        let sound = about.sound && !self.over_sound && self.told.1 > self.got_sound;
        self.landing || picture || sound
    }

    /// Takes in what the program said. True where the sound is to begin anew.
    pub fn take_in(&mut self, serial: u32, what: What) -> bool {
        let of_now = serial == self.serial;
        match what {
            What::Open(about) => {
                self.about = Some(about);
                self.length = about.length;
                if self.phase == Phase::Loading {
                    self.phase = Phase::Open;
                    self.generation += 1;
                }
            }
            What::Start(at) if of_now => {
                self.forget();
                self.start = seconds(at);
                self.last = self.start;
                self.clock = match self.about {
                    Some(about) if about.sound && !self.deaf => Clock::Sound,
                    _ => Clock::Wall {
                        at: self.start,
                        since: None,
                    },
                };
                return true;
            }
            What::Frame(frame) if of_now => {
                self.got += 1;
                self.frames.push_back(frame);
                self.landing = false;
                if self.frames.len() > MOST_FRAMES {
                    self.fail("more frames than were asked for".into());
                }
            }
            What::Sound(samples) if of_now => {
                self.got_sound += samples.len() as i64 / 2;
                if self.deaf {
                    self.fed = self.got_sound;
                } else {
                    self.sound.push_back(samples);
                }
                self.landing &= self.has_picture();
                if self.got_sound - self.fed > MOST_SOUND {
                    self.fail("more sound than was asked for".into());
                }
            }
            What::Over { picture } if of_now => {
                if picture {
                    self.over_picture = true;
                } else {
                    self.over_sound = true;
                }
                self.landing &= picture != self.has_picture();
            }
            What::Failed(why) => self.fail(why),
            _ => {}
        }
        false
    }

    /// Whether its sound should be playing.
    pub fn sounds(&self) -> bool {
        self.plays && !self.landing && self.asked.is_none() && matches!(self.clock, Clock::Sound)
    }

    /// Gives `out` the sound that waits, which takes as many samples as it has room for.
    pub fn feed(&mut self, mut out: impl FnMut(&[f32]) -> usize) {
        while let Some(first) = self.sound.front() {
            let rest = &first[self.begun..];
            let took = out(rest).min(rest.len());
            self.begun += took;
            self.fed += took as i64 / 2;
            if self.begun < first.len() {
                break;
            }
            self.sound.pop_front();
            self.begun = 0;
        }
    }

    /// Starts and stops the clock as there is something to show, and notes the end.
    pub fn keep(&mut self, now: Instant, heard: u64) {
        if self.phase != Phase::Open || self.landing || self.asked.is_some() {
            return;
        }
        // Heard to its last hundredth, which a device may keep to itself.
        if self.over_sound && self.sound.is_empty() && heard as i64 + i64::from(RATE) / 100 >= self.got_sound {
            self.onto_wall(now, heard);
        }
        let more = !self.frames.is_empty() || self.over_picture || !self.has_picture();
        let Clock::Wall { at, since } = &mut self.clock else {
            return;
        };
        if self.plays && more && since.is_none() {
            *since = Some(now);
        } else if !more && since.is_some() {
            return self.stop_clock(now, heard);
        }
        let at = at.max(self.start);
        let done = self.over_picture && self.frames.is_empty() || !self.has_picture();
        let quiet = self.over_sound || self.deaf || self.has_sound() != Some(true);
        let until = if self.has_picture() { self.last + 0.05 } else { at };
        if self.plays && done && quiet && self.position(now, heard) >= until {
            self.last = self.last.max(self.position(now, heard));
            self.stop_clock(now, heard);
            self.phase = Phase::Ended;
            self.plays = false;
            self.generation += 1;
        }
    }

    /// The frame to show at `now`, where it is another than the last. Those it is late for are let go.
    pub fn due(&mut self, now: Instant, heard: u64) -> Option<Frame> {
        if self.landing {
            return None;
        }
        let at = self.position(now, heard) + EARLY;
        let mut due = None;
        while let Some(frame) = self.frames.pop_front_if(|f| f.at <= at || self.unseen) {
            self.unseen = false;
            self.taken += 1;
            self.last = frame.at;
            due = Some(frame);
        }
        due
    }

    /// How long until the next frame is, or none where it stands still.
    pub fn next_due(&self, now: Instant, heard: u64) -> Option<Duration> {
        if !self.plays || self.landing {
            return None;
        }
        let next = self.frames.front()?.at - self.position(now, heard);
        Some(Duration::from_secs_f64(next.clamp(0.0, 1.0)))
    }
}

#[cfg(test)]
#[path = "tests/tape.rs"]
mod tests;
