/// Room noise on a laptop mic peaks around here; at or below it reads as silence.
const FLOOR_DB: f32 = -50.0;

/// Ordinary speech into a Mac's built-in mic peaks around here; at or above it reads full.
const FULL_DB: f32 = -15.0;

/// The microphone's peak, 0–1 linear, as 0–1 on a decibel scale (`lib/voiceLevel.ts`).
/// Loudness is heard in decibels, so a quiet voice and a loud one both swing the beam.
pub fn voice_level(peak: f32) -> f32 {
    // NaN too, which every comparison answers false.
    if peak.is_nan() || peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() - FLOOR_DB) / (FULL_DB - FLOOR_DB)).clamp(0.0, 1.0)
}

/// The beam's frame loop, one step of it: fast to rise, slow to fall, and
/// faded in and out here because the preset's own fade would stop the rest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Swell {
    v: f32,
    shown: f32,
}

impl Swell {
    /// Moves one 60th of a second towards `target`, and answers the beam's
    /// opacity, width, height and second spike.
    pub fn step(&mut self, on: bool, target: f32) -> [f32; 4] {
        let rate = if target > self.v { 0.5 } else { 0.12 };
        self.v += (target - self.v) * rate;
        self.shown += (on as u32 as f32 - self.shown) * if on { 0.15 } else { 0.08 };
        self.beam()
    }

    /// Where a voice held at `target` settles.
    pub fn held(target: f32) -> Swell {
        Swell { v: target, shown: 1.0 }
    }

    pub fn beam(&self) -> [f32; 4] {
        let v = self.v;
        [
            self.shown * (0.08 + v * 0.92),
            0.6 + v * 1.8,
            0.6 + v * 1.1,
            0.8 + v * 0.8,
        ]
    }
}

/// Fainter than this the beam is out, and its loop ends.
pub const OUT: f32 = 0.0005;

#[cfg(test)]
mod tests {
    use super::*;

    // `lib/voiceLevel.test.ts`, case for case.

    #[test]
    fn reads_silence_and_room_noise_as_nothing() {
        assert_eq!(voice_level(0.0), 0.0);
        assert_eq!(voice_level(f32::NAN), 0.0);
        assert_eq!(voice_level(0.003), 0.0);
    }

    #[test]
    fn lifts_a_quiet_mics_speech_well_off_the_floor() {
        // -26 dBFS, a soft voice into a laptop mic: linear ×1.6 drew it at 0.08.
        assert!(voice_level(0.05) > 0.6);
        // -40 dBFS, a mumble, still reads as something.
        assert!(voice_level(0.01) > 0.25);
    }

    #[test]
    fn pins_loud_speech_and_clips_nothing_past_full() {
        assert_eq!(voice_level(0.2), 1.0);
        assert_eq!(voice_level(1.0), 1.0);
        assert_eq!(voice_level(4.0), 1.0);
    }

    #[test]
    fn rises_with_the_peak() {
        let xs = [0.004, 0.008, 0.02, 0.05, 0.1].map(voice_level);
        assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
    }

    #[test]
    fn the_beam_lights_at_once_sinks_slowly_and_goes_out() {
        let mut swell = Swell::default();
        for _ in 0..12 {
            swell.step(true, 1.0);
        }
        let loud = swell.beam()[0];
        assert!(loud > 0.8, "{loud}");
        // Half a second of quiet, still recording: a faint line, not nothing.
        for _ in 0..30 {
            swell.step(true, 0.0);
        }
        let quiet = swell.beam()[0];
        assert!(quiet > 0.05 && quiet < 0.2, "{quiet}");
        let frames = (0..200).find(|_| swell.step(false, 0.0)[0] < OUT);
        assert!(frames.is_some_and(|n| n > 20), "{frames:?}");
    }
}
