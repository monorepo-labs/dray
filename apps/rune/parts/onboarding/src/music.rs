//! Onboarding's song, "Welcome to Dray", from the logo on (`welcomeSounds.ts`,
//! #1567): silent at first, rising to its level. Played once, to its own ending,
//! and never stopped: it outlives onboarding, so a reader quick through setup
//! and sign-in still hears it out.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use rune::{AudioClip, AudioClipPlayer, AudioOutputState};
use ui_base::App;

/// How long the song takes to rise from silent to its level, in seconds.
const RISE: f32 = 1.0;
/// Half the recording's own level: at full, it startled a reader not expecting music.
const LEVEL: f32 = 0.5;
/// A short glide, since a jump to silence clicks.
const GLIDE: Duration = Duration::from_millis(30);

/// `played` holds once the song has started in this run, so its control outlives
/// the song and offers it again.
#[derive(Default)]
pub struct Music {
    pub played: bool,
    pub playing: bool,
    pub muted: bool,
    /// Tells the song playing now whether it is muted.
    mute: Option<Sender<bool>>,
}

/// Starts the song, up at its level `full_at` seconds from now. Does nothing
/// while it plays.
pub fn start(app: &mut App, full_at: f32) {
    let handle = app.handle();
    let music = app.part_mut::<Music>();
    if music.playing {
        return;
    }
    music.played = true;
    music.playing = true;
    // A snapshot is silent.
    let Some(handle) = handle else { return };
    let (mute, asked) = channel();
    music.mute = Some(mute);
    let muted = music.muted;
    std::thread::spawn(move || {
        if let Err(e) = play(full_at, muted, &asked) {
            log::warn!("no onboarding music: {e}");
        }
        handle.update(|app, _| {
            let music = app.part_mut::<Music>();
            music.playing = false;
            music.mute = None;
        });
    });
}

/// The button's one press: mute or unmute while it plays, else play it again
/// from its first note, unmuted.
pub fn pressed(app: &mut App) {
    let music = app.part_mut::<Music>();
    if music.playing {
        music.muted = !music.muted;
        if let Some(mute) = &music.mute {
            // Gone only where the song has just ended.
            mute.send(music.muted).ok();
        }
    } else {
        music.muted = false;
        start(app, 0.0);
    }
}

/// Plays it to its end.
fn play(full_at: f32, muted: bool, asked: &Receiver<bool>) -> Result<(), String> {
    let began = Instant::now();
    let song = decode()?;
    // Decoding took a while, and the rise still lands on time.
    let song = risen(&song, full_at - began.elapsed().as_secs_f32())?;
    let player = AudioClipPlayer::open(song).map_err(|e| e.to_string())?;
    player.set_volume(if muted { 0.0 } else { 1.0 });
    player.play();
    loop {
        match asked.recv_timeout(Duration::from_millis(100)) {
            Ok(muted) => player.set_volume_target(if muted { 0.0 } else { 1.0 }, GLIDE),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        match player.state() {
            AudioOutputState::Ended => return Ok(()),
            AudioOutputState::DeviceLost(why) => return Err(why),
            _ => {}
        }
    }
}

fn decode() -> Result<AudioClip, String> {
    let song = include_bytes!("../../../../desktop/src/assets/onboarding-music.mp3");
    AudioClip::decode(song.to_vec()).map_err(|e| e.to_string())
}

/// `song` with its own rise in it, so muting leaves the rise running on schedule.
fn risen(song: &AudioClip, full_at: f32) -> Result<AudioClip, String> {
    let (rate, channels) = (song.sample_rate(), song.channels());
    let mut samples = song.samples().to_vec();
    for (i, frame) in samples.chunks_mut(channels.into()).enumerate() {
        let level = level(i as f32 / rate as f32, full_at);
        frame.iter_mut().for_each(|s| *s *= level);
    }
    AudioClip::from_pcm_f32(rate, channels, samples).map_err(|e| e.to_string())
}

/// How loud the song is at `t`, up at its level at `full_at`.
fn level(t: f32, full_at: f32) -> f32 {
    if full_at <= 0.0 {
        return LEVEL;
    }
    // A rise with less than its second left starts at once, and is steeper.
    let from = (full_at - RISE).max(0.0);
    LEVEL * ((t - from) / (full_at - from)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_silent_until_its_last_second_then_rises_to_half() {
        assert_eq!(level(0.0, 4.9), 0.0);
        assert_eq!(level(3.9, 4.9), 0.0);
        assert!((level(4.4, 4.9) - 0.25).abs() < 1e-3);
        assert_eq!((level(4.9, 4.9), level(60.0, 4.9)), (0.5, 0.5));
        assert_eq!(level(0.0, 0.0), 0.5);
    }

    #[test]
    fn the_recording_is_one_rune_can_read() {
        let song = decode().unwrap();
        assert_eq!((song.sample_rate(), song.channels()), (48_000, 2));
        assert!((song.duration().as_secs_f32() - 95.66).abs() < 0.1);
        let risen = risen(&song, 4.9).unwrap();
        assert!(risen.samples()[..48_000 * 7].iter().all(|s| *s == 0.0));
        let at = 48_000 * 2 * 30;
        assert_eq!(risen.samples()[at], song.samples()[at] * LEVEL);
    }

    #[test]
    fn a_second_start_does_nothing_and_playing_again_unmutes() {
        let mut app = App::bare();
        assert!(app.part::<Music>().is_none());
        start(&mut app, 4.9);
        pressed(&mut app);
        start(&mut app, 4.9);
        let music = app.part_mut::<Music>();
        assert!(music.played && music.playing && music.muted);
        music.playing = false;
        pressed(&mut app);
        let music = app.part_mut::<Music>();
        assert!(music.playing && !music.muted);
    }
}
