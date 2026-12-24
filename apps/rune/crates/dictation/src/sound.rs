//! `playDictationSound`: Handy's marimba pair (MIT, THIRD-PARTY-LICENSES.md),
//! the second tone answering the first.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

const START: &[u8] = include_bytes!("../../../../desktop/src/assets/dictate-start.wav");
const STOP: &[u8] = include_bytes!("../../../../desktop/src/assets/dictate-stop.wav");

/// Feedback for a press sits under the room, not over it.
const VOLUME: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Start,
    Stop,
}

/// Plays it from the top. A machine that cannot make a sound says so in the log alone.
pub fn play(sound: Sound) {
    /// How often each was asked for: again rewinds it, and leaves the other alone.
    static PLAYING: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
    let (clip, playing) = match sound {
        Sound::Start => (START, &PLAYING[0]),
        Sound::Stop => (STOP, &PLAYING[1]),
    };
    // A stream lives on the thread that made it, and dropping it cuts the sound.
    std::thread::spawn(move || {
        if let Err(e) = play_wav(clip, playing, VOLUME) {
            log::debug!("no sound: {e:#}");
        }
    });
}

fn play_wav(wav: &[u8], playing: &AtomicU64, volume: f32) -> Result<()> {
    let clip = decode(wav).context("not 16-bit PCM")?;
    let device = cpal::default_host()
        .default_output_device()
        .context("no output device")?;
    let config = device.default_output_config()?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let out = clip.at(rate, channels, volume);
    let took = Duration::from_secs_f32(out.len() as f32 / channels.max(1) as f32 / rate as f32);

    let mine = playing.fetch_add(1, Ordering::Relaxed) + 1;
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, config, out),
        SampleFormat::F64 => stream::<f64>(&device, config, out),
        SampleFormat::I16 => stream::<i16>(&device, config, out),
        SampleFormat::I24 => stream::<cpal::I24>(&device, config, out),
        SampleFormat::I32 => stream::<i32>(&device, config, out),
        SampleFormat::U8 => stream::<u8>(&device, config, out),
        other => anyhow::bail!("unsupported sample format {other:?}"),
    }?;
    stream.play()?;
    // A little over its length, for what the device still holds.
    let until = Instant::now() + took + Duration::from_millis(150);
    while Instant::now() < until && playing.load(Ordering::Relaxed) == mine {
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
    samples: Vec<f32>,
) -> Result<cpal::Stream> {
    let mut samples = samples.into_iter();
    let fill = move |data: &mut [T], _: &_| data.fill_with(|| T::from_sample(samples.next().unwrap_or(0.0)));
    let failed = |e| log::debug!("sound: {e}");
    Ok(device.build_output_stream(config.into(), fill, failed, None)?)
}

struct Clip {
    channels: usize,
    rate: u32,
    samples: Vec<f32>,
}

impl Clip {
    /// The clip as a device of `rate` and `channels` takes it. Read between
    /// samples in a straight line, which a tone this short does not show.
    fn at(&self, rate: u32, channels: usize, volume: f32) -> Vec<f32> {
        let frames = self.samples.len() / self.channels;
        let read = |frame: usize, channel: usize| {
            self.samples[frame.min(frames - 1) * self.channels + channel.min(self.channels - 1)]
        };
        let step = self.rate as f64 / rate as f64;
        let count = (frames as f64 / step) as usize;
        let mut out = Vec::with_capacity(count * channels);
        for i in 0..count {
            let at = i as f64 * step;
            let (frame, part) = (at as usize, at.fract() as f32);
            for channel in 0..channels {
                let (a, b) = (read(frame, channel), read(frame + 1, channel));
                out.push((a + (b - a) * part) * volume);
            }
        }
        out
    }
}

fn decode(wav: &[u8]) -> Option<Clip> {
    let u32_at = |at: usize| Some(u32::from_le_bytes(wav.get(at..at + 4)?.try_into().ok()?));
    let u16_at = |at: usize| Some(u16::from_le_bytes(wav.get(at..at + 2)?.try_into().ok()?));
    let (mut at, mut format) = (12, None);
    loop {
        let (id, len) = (wav.get(at..at + 4)?, u32_at(at + 4)? as usize);
        let body = at + 8;
        match id {
            b"fmt " => format = Some((u16_at(body + 2)? as usize, u32_at(body + 4)?, u16_at(body + 14)?)),
            b"data" => {
                let (channels, rate, 16) = format? else { return None };
                let data = &wav[body..(body + len).min(wav.len())];
                let samples: Vec<f32> = data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i16::from_le_bytes(*s) as f32 / 32768.0)
                    .collect();
                return (channels > 0 && samples.len() >= channels).then_some(Clip {
                    channels,
                    rate,
                    samples,
                });
            }
            _ => {}
        }
        at = body + len + len % 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_tones_decode_and_keep_their_length() {
        for wav in [START, STOP] {
            let clip = decode(wav).expect("a WAV this can read");
            assert_eq!((clip.channels, clip.rate), (2, 44_100));
            let secs = clip.samples.len() as f32 / 2.0 / 44_100.0;
            let out = clip.at(48_000, 2, VOLUME);
            assert!((out.len() as f32 / 2.0 / 48_000.0 - secs).abs() < 0.001);
            let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.0 && peak <= VOLUME, "{peak}");
        }
    }
}
