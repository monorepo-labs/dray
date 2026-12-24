//! The click a sidebar swipe makes as it steps past each project (`tick.ts`):
//! an iPod's scroll wheel, a few milliseconds of shaped noise with its first
//! one faded in. Made here rather than shipped as a file.
//!
//! This is the sound alone. Playing it is the `notices` job's, with the others.

use std::f64::consts::TAU;
use std::sync::OnceLock;

const RATE: u32 = 44_100;
const LENGTH: f64 = 0.06;
const CUTOFF: f64 = 5000.0;
const Q: f64 = 0.8;
const GAIN: f64 = 0.8;
const DECAY: f64 = 0.005;
const ONSET: f64 = 0.001;

/// How loud a swipe plays it.
pub const VOLUME: f32 = 0.2;

/// The click as a 16-bit mono WAV, the same one every time.
pub fn wav() -> &'static [u8] {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    WAV.get_or_init(|| {
        let samples = samples();
        let bytes = samples.len() as u32 * 2;
        let mut out = Vec::with_capacity(44 + bytes as usize);
        out.extend(b"RIFF");
        out.extend((36 + bytes).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        // PCM, one channel.
        out.extend([1u16, 1].map(u16::to_le_bytes).as_flattened());
        out.extend([RATE, RATE * 2].map(u32::to_le_bytes).as_flattened());
        out.extend([2u16, 16].map(u16::to_le_bytes).as_flattened());
        out.extend(b"data");
        out.extend(bytes.to_le_bytes());
        for s in samples {
            out.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        out
    })
}

/// Noise through Web Audio's highpass, dying away over [`DECAY`].
fn samples() -> Vec<f64> {
    // `BiquadFilterNode` reads a highpass's Q in decibels.
    let alpha = {
        let w = TAU * CUTOFF / f64::from(RATE);
        w.sin() / (2.0 * 10f64.powf(Q / 20.0))
    };
    let cos = (TAU * CUTOFF / f64::from(RATE)).cos();
    let a0 = 1.0 + alpha;
    let (b0, b1) = ((1.0 + cos) / 2.0 / a0, -(1.0 + cos) / a0);
    let (a1, a2) = (-2.0 * cos / a0, (1.0 - alpha) / a0);

    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let mut noise = 0x9e37_79b9_7f4a_7c15_u64;
    let count = (f64::from(RATE) * LENGTH).ceil() as usize;
    (0..count)
        .map(|n| {
            let t = n as f64 / f64::from(RATE);
            if t > DECAY + 0.01 {
                return 0.0;
            }
            // xorshift, so the click needs no random crate and never varies.
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let x = noise as f64 / u64::MAX as f64 * 2.0 - 1.0;
            let y = b0 * x + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            let fade = GAIN * (0.0001 / GAIN).powf((t / DECAY).min(1.0));
            y * fade * (t / ONSET).min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_click_is_a_whole_wav_that_eases_in_and_is_over_in_five_milliseconds() {
        let wav = wav();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(wav.len(), 44 + 2646 * 2);
        let samples = samples();
        let peak = |from: f64, to: f64| {
            let at = |t: f64| (t * f64::from(RATE)) as usize;
            samples[at(from)..at(to)].iter().fold(0f64, |m, s| m.max(s.abs()))
        };
        assert_eq!(samples[0], 0.0);
        assert!(peak(0.0, 0.002) > 0.05, "loud enough to hear");
        assert!(peak(0.0, 0.002) <= 1.0);
        assert!(peak(0.005, 0.06) < 0.001, "gone after its decay");
    }
}
