//! A made-up voice, for looking at the beam on a machine with no microphone:
//! `DRAY_VOICE=1` in a dev build.

use std::sync::{LazyLock, OnceLock};
use std::time::Instant;

use ui_base::{json, Reply, Value};

/// Whether this run dictates to nobody.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| cfg!(debug_assertions) && std::env::var("DRAY_VOICE").is_ok_and(|v| !v.is_empty()))
}

/// What the engine would have said, for the calls a recording makes.
pub(crate) fn answer(cmd: &str) -> Option<Reply> {
    match cmd {
        "start_transcription" | "cancel_transcription" => Some(Ok(Value::Null)),
        "stop_transcription" => Some(Ok(json!({ "kind": "text", "value": "Make the beam the page's own." }))),
        _ => None,
    }
}

/// Speech as a microphone peaks: syllables in phrases, with breaths between.
pub(crate) fn peak() -> f32 {
    static SINCE: LazyLock<Instant> = LazyLock::new(Instant::now);
    let t = SINCE.elapsed().as_secs_f32();
    let phrase = ((t * 1.25).sin() * 1.3 + 1.1).clamp(0.0, 1.0);
    let syllable = (t * 11.0 + (t * 2.3).sin() * 2.0).sin().abs();
    let stress = 0.8 + 0.2 * (t * 3.1).sin();
    let level = phrase * stress * (0.45 + 0.6 * syllable);
    10f32.powf((level * 35.0 - 50.0) / 20.0)
}
