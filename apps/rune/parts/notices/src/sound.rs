//! The app's clips (`lib/sound.ts`), read from the React app's own files.

use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, Mutex};

use rune::{AudioClip, AudioClipPlayer};
use ui_base::{App, Sound};

const fn bytes(sound: Sound) -> &'static [u8] {
    match sound {
        Sound::Notification => include_bytes!("../../../../desktop/public/notification.wav"),
        Sound::Celebration => include_bytes!("../../../../desktop/public/celebration.wav"),
        Sound::DictationStart => include_bytes!("../../../../desktop/src/assets/dictate-start.wav"),
        Sound::DictationStop => include_bytes!("../../../../desktop/src/assets/dictate-stop.wav"),
    }
}

/// Feedback for a press sits under the room, not over it.
const fn volume(sound: Sound) -> f32 {
    match sound {
        Sound::Notification | Sound::Celebration => 1.0,
        Sound::DictationStart | Sound::DictationStop => 0.35,
    }
}

/// Clips are opened and started on a thread of their own, so a slow audio
/// server never holds the window, and kept so the next play starts at once.
static PLAYER: LazyLock<Mutex<Sender<Sound>>> = LazyLock::new(|| {
    let (send, asked) = channel::<Sound>();
    std::thread::spawn(move || {
        let mut clips = HashMap::new();
        while let Ok(sound) = asked.recv() {
            // One that would not open is tried again the next time.
            if !clips.contains_key(&sound)
                && let Some(clip) = open(sound)
            {
                clips.insert(sound, clip);
            }
            if let Some(clip) = clips.get(&sound) {
                clip.stop();
                clip.play();
            }
        }
    });
    Mutex::new(send)
});

fn open(sound: Sound) -> Option<AudioClipPlayer> {
    let clip = AudioClip::from_wav_bytes(bytes(sound)).map_err(|e| e.to_string());
    let player = clip.and_then(|clip| AudioClipPlayer::open(clip).map_err(|e| e.to_string()));
    player
        .inspect(|p| p.set_volume(volume(sound)))
        .inspect_err(|e| log::warn!("no sound: {e}"))
        .ok()
}

/// Plays a clip from the top, a playing one too. A failure is only logged:
/// nothing here is a reason to stop what the sound announces.
pub fn play(app: &mut App, sound: Sound) {
    #[cfg(test)]
    app.part_mut::<crate::Said>().0.push(format!("{sound:?}"));
    if app.handle().is_some()
        && let Ok(player) = PLAYER.lock()
    {
        let _ = player.send(sound);
    }
}

/// [`play`], unless the reader has this chat open somewhere else, a phone say.
pub fn unless_viewed(app: &mut App, session: &str, sound: Sound) {
    app.viewed_elsewhere(session, move |app, held, _| {
        if !held {
            play(app, sound);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_clip_decodes() {
        use Sound::*;
        for sound in [Notification, Celebration, DictationStart, DictationStop] {
            let clip = AudioClip::from_wav_bytes(bytes(sound)).unwrap();
            assert!(clip.total_frames() > 0, "{sound:?}");
        }
    }
}
