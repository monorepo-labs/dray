use super::*;
use rune::native_surface::{ByteFrame, ColorInfo, Format, Orient};

const FILM: About = About {
    length: Some(2.0),
    size: Some((4, 2)),
    sound: true,
};

/// A tape with its own time, and a program that sends at once all it may.
struct Run {
    tape: Tape,
    now: Instant,
    heard: u64,
}

impl Run {
    fn of(about: About) -> Run {
        let mut run = Run {
            tape: Tape::new(0.0),
            now: Instant::now(),
            heard: 0,
        };
        run.tape.take_in(0, What::Open(about));
        run.land(0.0);
        run
    }

    /// Carries out the seek asked for, up to where it starts.
    fn land(&mut self, at: f64) -> u32 {
        let Some(Ask::Seek { serial, .. }) = self.tape.next_seek() else {
            panic!("no seek")
        };
        self.heard = 0;
        self.say(serial, What::Start(micros(at)));
        serial
    }

    fn say(&mut self, serial: u32, what: What) {
        self.tape.take_in(serial, what);
    }

    fn frames(&mut self, ats: &[f64]) {
        for at in ats {
            self.say(self.tape.serial, What::Frame(frame(*at)));
        }
    }

    fn sound(&mut self, seconds: f64) {
        let samples = vec![0.0; (seconds * f64::from(RATE)) as usize * 2];
        self.say(self.tape.serial, What::Sound(samples));
        self.tape.feed(|s| s.len());
    }

    /// Lets time go by, with the sound heard as it does.
    fn go(&mut self, seconds: f64) -> Option<f64> {
        if self.tape.sounds() {
            let more = (seconds * f64::from(RATE)) as u64;
            self.heard = (self.heard + more).min(self.tape.fed as u64);
        }
        self.now += Duration::from_secs_f64(seconds);
        self.tape.keep(self.now, self.heard);
        let due = self.tape.due(self.now, self.heard).map(|f| f.at);
        self.tape.keep(self.now, self.heard);
        due
    }

    fn time(&self) -> f64 {
        (self.tape.time(self.now, self.heard) * 1000.0).round() / 1000.0
    }
}

fn frame(at: f64) -> Frame {
    let planes = [vec![0; 8], vec![0; 4]];
    Frame {
        at,
        orient: Orient::UP,
        bytes: ByteFrame::new(4, 2, Format::Nv12Video, ColorInfo::default(), planes),
    }
}

#[test]
fn the_first_frame_is_up_before_it_plays() {
    let mut run = Run::of(FILM);
    assert!(!run.tape.is_settled());
    run.frames(&[0.1, 0.2]);
    assert!(run.tape.is_settled());
    assert_eq!(run.go(0.0), Some(0.1));
    assert_eq!(run.go(5.0), None);
    assert_eq!(run.time(), 0.0);
}

#[test]
fn the_picture_keeps_to_the_sound() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0, 0.1, 0.2, 0.3]);
    run.sound(0.15);
    run.tape.play();
    run.go(0.0);
    assert_eq!(run.go(0.1), Some(0.1));
    // The sound ran out at 0.15, so the picture waits with it.
    assert_eq!(run.go(0.1), None);
    assert_eq!(run.time(), 0.15);
    run.sound(0.2);
    assert_eq!(run.go(0.1), Some(0.2));
}

#[test]
fn frames_it_is_late_for_are_let_go() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0, 0.1, 0.2, 0.3]);
    run.sound(1.0);
    run.tape.play();
    assert_eq!(run.go(0.25), Some(0.2));
    assert_eq!(run.tape.next_due(run.now, run.heard).map(|d| d.as_millis()), Some(50));
}

#[test]
fn one_with_no_sound_waits_for_its_frames() {
    let mut run = Run::of(About { sound: false, ..FILM });
    run.frames(&[0.0, 0.1]);
    run.tape.play();
    run.go(0.0);
    assert_eq!(run.go(0.1), Some(0.1));
    // None came for a second, and none is skipped when they do.
    run.go(1.0);
    let stood = run.time();
    run.frames(&[0.2, 0.3]);
    run.go(0.0);
    assert_eq!(run.time(), stood);
    assert_eq!(run.go(0.1), Some(0.2));
}

#[test]
fn a_picture_longer_than_its_sound_plays_out() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0, 0.5, 1.0, 1.5]);
    run.sound(0.5);
    run.say(1, What::Over { picture: false });
    run.tape.play();
    assert_eq!(run.go(0.5), Some(0.5));
    assert_eq!(run.go(0.5), Some(1.0));
    run.say(1, What::Over { picture: true });
    assert_eq!(run.go(0.5), Some(1.5));
    assert_eq!(run.tape.state(), PlayerState::Playing);
    run.go(0.1);
    assert_eq!(run.tape.state(), PlayerState::Ended);
    assert_eq!(run.time(), 2.0);
}

#[test]
fn a_sound_alone_ends_when_it_is_heard() {
    let mut run = Run::of(About { size: None, ..FILM });
    run.sound(1.0);
    run.say(1, What::Over { picture: false });
    assert!(run.tape.is_settled());
    run.tape.play();
    run.go(0.9);
    assert_eq!((run.time(), run.tape.state()), (0.9, PlayerState::Playing));
    run.go(0.2);
    assert_eq!(run.tape.state(), PlayerState::Ended);
}

#[test]
fn a_seek_plays_on_from_where_it_led() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0, 0.1]);
    run.sound(1.0);
    run.tape.play();
    run.go(0.1);
    run.tape.seek(1.5, false);
    assert!(run.tape.is_seeking() && !run.tape.sounds());
    assert_eq!(run.time(), 1.5);
    // The key frame before it.
    let serial = run.land(1.2);
    run.say(serial - 1, What::Frame(frame(0.2)));
    assert!(run.tape.is_seeking());
    run.frames(&[1.2, 1.3]);
    run.sound(0.5);
    assert_eq!(run.go(0.0), Some(1.2));
    assert_eq!((run.time(), run.tape.state()), (1.2, PlayerState::Playing));
    assert_eq!(run.go(0.1), Some(1.3));
}

#[test]
fn of_many_seeks_only_the_last_follows_the_first() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0]);
    for at in [0.5, 0.6, 0.7] {
        run.tape.seek(at, false);
    }
    run.land(0.7);
    run.tape.seek(0.9, false);
    run.tape.seek(1.0, true);
    assert_eq!(run.tape.next_seek(), None);
    run.frames(&[0.7]);
    let Some(Ask::Seek { at, exact, .. }) = run.tape.next_seek() else {
        panic!()
    };
    assert_eq!((at, exact), (1_000_000, true));
}

#[test]
fn play_after_the_end_begins_again() {
    let mut run = Run::of(About { sound: false, ..FILM });
    run.frames(&[0.0]);
    run.say(1, What::Over { picture: true });
    run.tape.play();
    run.go(0.0);
    run.go(0.1);
    assert_eq!(run.tape.state(), PlayerState::Ended);
    run.tape.play();
    assert_eq!(run.time(), 0.0);
    assert!(matches!(run.tape.next_seek(), Some(Ask::Seek { at: 0, .. })));
    assert!(run.tape.is_playing());
}

#[test]
fn it_goes_on_without_a_sound_device() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0, 0.1]);
    run.sound(1.0);
    run.tape.play();
    run.tape.deafen(run.now, 0);
    run.go(0.0);
    assert_eq!(run.go(0.1), Some(0.1));
}

#[test]
fn it_asks_for_a_little_ahead_and_no_more() {
    let mut run = Run::of(FILM);
    let want = |run: &mut Run| match run.tape.next_want() {
        Some(Ask::Want { frames, .. }) => Some(frames),
        _ => None,
    };
    assert_eq!(want(&mut run), Some(AT_REST));
    assert_eq!(want(&mut run), None);
    run.frames(&[0.0, 0.1]);
    run.go(0.0);
    assert_eq!(want(&mut run), Some(AT_REST + 1));
    run.tape.play();
    assert_eq!(want(&mut run), Some(13));
}

#[test]
fn a_program_that_sends_without_end_is_stopped() {
    let mut run = Run::of(FILM);
    run.frames(&[0.0; MOST_FRAMES + 1]);
    assert!(run.tape.has_failed());
    let mut run = Run::of(FILM);
    for _ in 0..31 {
        run.say(1, What::Sound(vec![0.0; RATE as usize * 2]));
    }
    assert!(run.tape.has_failed());
}
