//! The click a swipe makes as it steps (`lib/tick.ts`), worked out here rather
//! than shipped as a file.

use std::f32::consts::TAU;
use std::sync::LazyLock;
use std::sync::mpsc::{Sender, channel};

use rune::{AudioClip, AudioClipPlayer};

const RATE: f32 = 44_100.0;
/// Players taken in turn: a fast drag ticks faster than one clip ends.
const POOL: usize = 4;
const VOLUME: f32 = 0.2;

/// `easedWheel`: noise through a high-pass, gone in five milliseconds, its first
/// one faded in.
fn wheel() -> Vec<f32> {
    let (freq, q_db, gain, decay, onset) = (5000.0, 0.8f32, 0.8f32, 0.005, 0.001);
    let w = TAU * freq / RATE;
    // Web Audio reads a high-pass filter's Q in decibels.
    let alpha = w.sin() / (2.0 * 10f32.powf(q_db / 20.0));
    let (a0, cos) = (1.0 + alpha, w.cos());
    let [b0, b1, b2] = [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0].map(|b| b / a0);
    let [a1, a2] = [-2.0 * cos, 1.0 - alpha].map(|a| a / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let mut seed = 0x9e37_79b9u32;
    (0..(RATE * 0.06) as usize)
        .map(|i| {
            let at = i as f32 / RATE;
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let x = if at < decay + 0.01 {
                seed as f32 / u32::MAX as f32 * 2.0 - 1.0
            } else {
                0.0
            };
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            let fall = gain * (0.0001 / gain).powf((at / decay).min(1.0));
            (y * fall * (at / onset).min(1.0)).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Plays one. On a thread of its own, since opening the sound card can wait, and
/// silent where there is none: that is no reason to stop a swipe.
pub fn swipe_tick() {
    static TICKS: LazyLock<Sender<()>> = LazyLock::new(|| {
        let (send, ticks) = channel();
        std::thread::spawn(move || {
            let Ok(clip) = AudioClip::from_pcm_f32(RATE as u32, 1, wheel()) else {
                return;
            };
            let mut pool: Vec<AudioClipPlayer> = Vec::new();
            for (turn, ()) in ticks.iter().enumerate() {
                if pool.len() < POOL {
                    match AudioClipPlayer::open(clip.clone()) {
                        Ok(player) => pool.push(player),
                        Err(e) => {
                            log::debug!("no sound: {e}");
                            continue;
                        }
                    }
                }
                let player = &pool[turn % pool.len()];
                player.set_volume(VOLUME);
                player.seek_frame(0);
                player.play();
            }
        });
        send
    });
    let _ = TICKS.send(());
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tick_starts_soft_and_is_over_in_a_few_milliseconds() {
        let wave = super::wheel();
        let peak = |from: f32, to: f32| {
            let at = |ms: f32| (ms / 1000.0 * super::RATE) as usize;
            wave[at(from)..at(to)].iter().fold(0f32, |m, s| m.max(s.abs()))
        };
        assert_eq!(wave[0], 0.0);
        assert!(peak(0.3, 3.0) > 0.1, "it can be heard");
        assert!(peak(6.0, 60.0) < 0.001, "and it ends");
    }
}
