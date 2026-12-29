//! The shimmer under the logo's light, made in code (`playWelcomeSound` in
//! `welcomeSounds.ts`): high soft sines drifting in like light on glass, heard
//! only through a large soft room.
//!
//! The browser's audio graph is worked out ahead of time here. Its compressor
//! never sees anything loud enough to press on, so all it adds is its make-up gain.

use std::f64::consts::TAU;
use std::time::{Duration, Instant};

use rune::{AudioClip, AudioClipPlayer, AudioOutputState};
use ui_base::App;

const RATE: usize = 48_000;
const VOICES: [f64; 4] = [880.0, 1174.66, 1318.51, 1760.0];
/// Between one voice's start and the next's, in seconds.
const STEP: f64 = 0.12;
/// How long a voice sounds.
const VOICE: f64 = 3.1;
/// How long the room rings.
const HALL: f64 = 4.0;
/// The first voice sets off this long before the moment they land on.
const LEAD: f32 = 0.2;
const WET: f64 = 0.45;
/// `(1 / full-range gain) ^ 0.6` of a compressor at -20dB and 2.5 to 1, as
/// Chromium and WebKit both work it out.
const MAKE_UP: f64 = 1.125;

/// Plays it so that it lands `moment` seconds from now. Never in a snapshot.
pub fn play(app: &App, moment: f32) {
    if app.handle().is_none() {
        return;
    }
    let began = Instant::now();
    std::thread::spawn(move || {
        if let Err(e) = sound(began + Duration::from_secs_f32((moment - LEAD).max(0.0))) {
            log::warn!("no welcome sound: {e}");
        }
    });
}

fn sound(at: Instant) -> Result<(), String> {
    let clip = AudioClip::from_pcm_f32(RATE as u32, 2, shimmer()).map_err(|e| e.to_string())?;
    let player = AudioClipPlayer::open(clip).map_err(|e| e.to_string())?;
    std::thread::sleep(at.saturating_duration_since(Instant::now()));
    player.play();
    // Held until it is over: dropping the player stops it.
    let over = Instant::now() + Duration::from_secs(9);
    while Instant::now() < over && !matches!(player.state(), AudioOutputState::Ended) {
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// The whole of it, in stereo.
fn shimmer() -> Vec<f32> {
    let dry = voices();
    let (left, right) = (hall(1), hall(2));
    let gain = room_gain(&left, &right) * WET * MAKE_UP;
    let wet = through(&dry, &left, &right);
    wet.into_iter()
        .flat_map(|(l, r)| [(l * gain) as f32, (r * gain) as f32])
        .collect()
}

fn voices() -> Vec<f64> {
    let length = STEP * (VOICES.len() - 1) as f64 + VOICE;
    (0..(length * RATE as f64) as usize)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let heard = VOICES.iter().enumerate().map(|(n, hz)| {
                let t = t - STEP * n as f64;
                let on = (0.0..VOICE).contains(&t);
                if on { envelope(t) * (TAU * hz * t).sin() } else { 0.0 }
            });
            heard.sum()
        })
        .collect()
}

/// Two exponential ramps: up in half a second, and away by three.
fn envelope(t: f64) -> f64 {
    const QUIET: f64 = 0.0001;
    const LOUD: f64 = 0.05;
    match t {
        t if t < 0.5 => QUIET * (LOUD / QUIET).powf(t / 0.5),
        t if t < 3.0 => LOUD * (QUIET / LOUD).powf((t - 0.5) / 2.5),
        _ => QUIET,
    }
}

/// Decaying noise as an impulse: a large soft room.
fn hall(seed: u64) -> Vec<f64> {
    let length = (HALL * RATE as f64) as usize;
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    (0..length)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let noise = state as f64 / u64::MAX as f64 * 2.0 - 1.0;
            noise * (1.0 - i as f64 / length as f64).powi(3)
        })
        .collect()
}

/// What a browser scales a room by, so any impulse comes out about as loud.
fn room_gain(left: &[f64], right: &[f64]) -> f64 {
    const CALIBRATED: f64 = 0.00125;
    const CALIBRATED_AT: f64 = 44_100.0;
    let power: f64 = left.iter().chain(right).map(|s| s * s).sum();
    let rms = (power / (left.len() + right.len()) as f64).sqrt();
    CALIBRATED / rms * (CALIBRATED_AT / RATE as f64)
}

/// `dry` through both sides of a room at once: the right one rides as the
/// imaginary half, which a real input leaves apart from the left.
fn through(dry: &[f64], left: &[f64], right: &[f64]) -> Vec<(f64, f64)> {
    let length = dry.len() + left.len() - 1;
    let size = length.next_power_of_two();
    let mut heard: Vec<_> = dry.iter().map(|s| (*s, 0.0)).collect();
    let mut room: Vec<_> = left.iter().copied().zip(right.iter().copied()).collect();
    heard.resize(size, (0.0, 0.0));
    room.resize(size, (0.0, 0.0));
    fft(&mut heard, false);
    fft(&mut room, false);
    for (a, b) in heard.iter_mut().zip(&room) {
        *a = times(*a, *b);
    }
    fft(&mut heard, true);
    heard.truncate(length);
    heard
        .into_iter()
        .map(|(l, r)| (l / size as f64, r / size as f64))
        .collect()
}

type Complex = (f64, f64);

fn times(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// The textbook radix-2 transform, in place and unscaled. The length is a power of two.
fn fft(data: &mut [Complex], back: bool) {
    let n = data.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            data.swap(i, j);
        }
    }
    let turn = if back { TAU } else { -TAU };
    let mut size = 2;
    while size <= n {
        let half = size / 2;
        let turns: Vec<Complex> = (0..half)
            .map(|k| (turn * k as f64 / size as f64).sin_cos())
            .map(|(sin, cos)| (cos, sin))
            .collect();
        for block in data.chunks_mut(size) {
            let (low, high) = block.split_at_mut(half);
            for ((a, b), w) in low.iter_mut().zip(high).zip(&turns) {
                let b2 = times(*b, *w);
                (*a, *b) = ((a.0 + b2.0, a.1 + b2.1), (a.0 - b2.0, a.1 - b2.1));
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_answers_every_sample_on_both_sides() {
        let wet = through(&[1.0, 2.0, 0.0], &[1.0, 0.5], &[0.0, 1.0]);
        let expected = [(1.0, 0.0), (2.5, 1.0), (1.0, 2.0), (0.0, 0.0)];
        for ((l, r), (left, right)) in wet.into_iter().zip(expected) {
            assert!((l - left).abs() < 1e-9 && (r - right).abs() < 1e-9);
        }
    }

    #[test]
    fn a_voice_swells_for_half_a_second_and_is_gone_by_three() {
        assert!((envelope(0.0) - 0.0001).abs() < 1e-9);
        assert!((envelope(0.5) - 0.05).abs() < 1e-9);
        assert!((envelope(3.0) - 0.0001).abs() < 1e-9);
    }

    /// Loudest around the moment it lands on, and quiet enough to sit under a page.
    #[test]
    fn it_swells_and_dies_away() {
        let heard = shimmer();
        let loud = |from: f64, to: f64| {
            let at = |t: f64| (t * RATE as f64) as usize * 2;
            let part = &heard[at(from)..at(to)];
            (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt()
        };
        assert!(loud(0.0, 0.2) < loud(0.6, 1.2));
        assert!(loud(6.0, 7.0) < loud(0.6, 1.2) / 20.0);
        let peak = heard.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!((0.001..0.5).contains(&peak), "{peak}");
    }
}
