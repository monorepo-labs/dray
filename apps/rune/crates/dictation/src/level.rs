use ui_base::kit::PageVoice;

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

/// What the page's beam hears. It covers half a page, so a room's own noise must
/// not hold it up: only what stands clear of that noise counts as a voice.
#[derive(Clone, Copy, Debug)]
pub struct Ear {
    /// How loud the room is on its own, in dB: down at once with a quiet moment,
    /// up slowly, so speech never passes for it.
    room: f32,
    /// The voice last heard, how many readings ago, and for how many it holds.
    last: f32,
    ago: u32,
    holds: u32,
}

/// PulseAudio gives cpal its sound in blocks of 2s, with nothing to read in between
/// (`docs/transcription.md`). Elsewhere no sound is silence at once.
const HOLDS: u32 = if cfg!(target_os = "linux") { 45 } else { 0 };

/// The quietest and loudest a room is taken for. Quieter, and a rustle would be
/// a voice; louder, and a voice would be the room.
const ROOM_DB: [f32; 2] = [-54.0, -34.0];
/// How far over the room a voice starts.
const CLEAR_DB: f32 = 12.0;
/// As loud as anyone talks to a laptop, where the beam is at its highest.
const SHOUT_DB: f32 = -12.0;

impl Default for Ear {
    /// A room not heard yet is taken for a middling one.
    fn default() -> Ear {
        Ear {
            room: -45.0,
            last: 0.0,
            ago: 0,
            holds: HOLDS,
        }
    }
}

impl Ear {
    /// One that has been in a quiet room for a while.
    pub fn settled() -> Ear {
        Ear {
            room: ROOM_DB[0],
            ..Ear::default()
        }
    }

    /// The voice in the last 50ms' `peak`, 0 to 1.
    pub fn hear(&mut self, peak: f32) -> f32 {
        // No sound at all is a microphone not giving any yet, not a quiet room.
        if peak.is_nan() || peak <= 0.0 {
            self.ago += 1;
            return if self.ago <= self.holds { self.last } else { 0.0 };
        }
        let db = 20.0 * peak.log10();
        let off = db - self.room;
        self.room += if off < 0.0 { off * 0.35 } else { off.min(0.05) };
        self.room = self.room.clamp(ROOM_DB[0], ROOM_DB[1]);
        let from = self.room + CLEAR_DB;
        (self.last, self.ago) = (((db - from) / (SHOUT_DB - from)).clamp(0.0, 1.0), 0);
        self.last
    }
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

/// The page beam's top edge: how high it stands at the far left, at its tallest,
/// in the dip and at the right edge, as shares of its band.
const QUIET: [f32; 4] = [0.09, 0.155, 0.11, 0.135];
const LOUD: [f32; 4] = [0.34, 0.96, 0.50, 0.74];

/// How high a voice stands for how loud it is. Nobody shouts at a laptop, so an
/// ordinary voice already comes near the top. The light keeps to the voice itself.
fn lift(v: f32) -> f32 {
    1.0 - (1.0 - v).powi(3)
}

/// How far a full voice has each wander, as a share of its height.
const WANDER: [f32; 4] = [0.11, 0.06, 0.11, 0.09];

/// How fast each of the four follows the voice, so they never rise as one.
const FOLLOWS: [f32; 4] = [0.07, 0.15, 0.08, 0.11];

/// What the page's light is for: a voice, the words being written, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glow {
    On,
    /// Sinks over a second and a half to a dim rest, and stays.
    Waiting,
    Off,
}

/// The page beam's frame loop. It moves slower than [`Swell`]: a whole page
/// jumping with each syllable would flicker.
#[derive(Clone, Copy, Debug, Default)]
pub struct Crest {
    /// The voice as each of the four has it so far.
    heard: [f32; 4],
    /// 0 to 1 over about half a second, and back a little slower.
    up: f32,
    rise: f32,
    /// How far the wander has got. A voice hurries it.
    sway: f32,
}

impl Crest {
    /// Moves one 60th of a second towards `target`.
    pub fn step(&mut self, light: Glow, target: f32) {
        for (heard, rate) in self.heard.iter_mut().zip(FOLLOWS) {
            let rate = if target > *heard { rate } else { rate * 0.3 };
            *heard += (target - *heard) * rate;
        }
        // Two in a row, so it gathers speed rather than jumping off.
        let (to, rate) = match light {
            Glow::On => (1.0, 0.16),
            Glow::Waiting => (0.5, 0.055),
            Glow::Off => (0.0, 0.1),
        };
        self.rise += (to - self.rise) * rate;
        self.up += (self.rise - self.up) * rate;
        self.sway += (0.5 + 2.2 * self.heard[1]) / 60.0;
    }

    /// Where a voice held at `level` settles.
    pub fn held(level: f32) -> Crest {
        Crest {
            heard: [level; 4],
            up: 1.0,
            rise: 1.0,
            sway: 0.0,
        }
    }

    pub fn is_out(&self) -> bool {
        self.up < OUT
    }

    /// The four heights.
    pub fn heights(&self) -> [f32; 4] {
        std::array::from_fn(|i| {
            let v = lift(self.heard[i]);
            let wander = (self.sway * [0.9, 1.3, 1.1, 1.7][i] + [0.0, 1.0, 4.0, 2.5][i]).sin();
            let height = QUIET[i] + (LOUD[i] - QUIET[i]) * v;
            // Sinks as it fades, and never quite flat, or its edge would be a line.
            height * (1.0 + wander * (0.05 + WANDER[i] * v)) * (0.15 + 0.85 * self.up)
        })
    }

    /// Hands the shader what it draws from.
    pub fn show(&self, page: &PageVoice) {
        let v = self.heard[1];
        page.light
            .set([self.up * (0.35 + 0.65 * v), 1.7 + v * 0.7, 1.7, 0.8 + v * 0.8]);
        page.crest.set(self.heights());
        let s = self.sway;
        page.sway.set([
            0.35 + 0.065 * (s * 0.8).sin(),
            0.76 + 0.035 * (s * 1.1 + 2.0).sin(),
            s,
            0.02 + 0.05 * v,
        ]);
    }
}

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

    /// Where the ear has the room after ten seconds of `peaks`, and the most it heard in the last.
    fn after(peaks: impl Fn(usize) -> f32) -> (Ear, f32) {
        let mut ear = Ear::default();
        let heard: Vec<f32> = (0..200).map(|i| ear.hear(peaks(i))).collect();
        (ear, heard[180..].iter().copied().fold(0.0, f32::max))
    }

    fn db(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }

    #[test]
    fn a_room_is_silence_however_loud_it_hums() {
        for hum in [-70.0, -50.0, -42.0, -36.0] {
            let (_, heard) = after(|i| db(hum + [0.0, 4.0, -3.0, 2.0][i % 4]));
            assert_eq!(heard, 0.0, "{hum}");
        }
        assert_eq!(after(|_| 0.0).1, 0.0);
        assert_eq!(after(|_| f32::NAN).1, 0.0);
    }

    #[test]
    fn a_voice_given_in_blocks_holds_from_one_to_the_next() {
        let mut ear = Ear {
            holds: 45,
            ..Ear::settled()
        };
        for _ in 0..3 {
            let voice = ear.hear(db(-22.0));
            assert!(voice > 0.3);
            assert!((0..39).all(|_| ear.hear(0.0) == voice));
        }
        assert_eq!((0..10).map(|_| ear.hear(0.0)).last(), Some(0.0));
    }

    #[test]
    fn a_voice_stays_a_voice_however_long_it_talks() {
        // Two syllables and a gap, over a room at -50.
        let talk = |loud: f32| move |i: usize| db([loud, loud - 4.0, -50.0][i % 3]);
        let (_, soft) = after(talk(-32.0));
        let (_, plain) = after(talk(-22.0));
        let (_, loud) = after(talk(-10.0));
        assert!(soft > 0.1 && plain > soft + 0.2 && loud == 1.0, "{soft} {plain} {loud}");
    }

    #[test]
    fn an_ordinary_voice_stands_near_a_loud_one() {
        let tallest = |loud: f32| {
            let (mut ear, mut crest) = (Ear::settled(), Crest::default());
            let (mut sum, mut voice) = (0.0, 0.0);
            // Ten seconds of syllables, with a breath in every third second.
            for frame in 0..600 {
                let quiet = frame % 180 > 150;
                let peak = if quiet {
                    -52.0
                } else {
                    loud - [0.0, 3.0, 9.0, 5.0][frame / 9 % 4]
                };
                if frame % 3 == 0 {
                    voice = ear.hear(db(peak));
                }
                crest.step(Glow::On, voice);
                sum += crest.heights()[1];
            }
            sum / 600.0
        };
        let (plain, loud, silent) = (tallest(-22.0), tallest(-8.0), tallest(-60.0));
        assert!(plain > loud * 0.8, "{plain} of {loud}");
        assert!(silent < 0.17, "{silent}");
    }

    #[test]
    fn the_page_beam_is_up_in_half_a_second_and_then_goes_out() {
        let mut crest = Crest::default();
        for _ in 0..30 {
            crest.step(Glow::On, 0.6);
        }
        assert!(crest.up > 0.9, "{crest:?}");
        // The words are being written: down to its rest over a second and a half.
        for frame in 1..=600 {
            crest.step(Glow::Waiting, 0.0);
            assert!(crest.up > 0.49 && (frame < 90 || crest.up < 0.55), "{frame} {crest:?}");
        }
        let frames = (0..300).find(|_| {
            crest.step(Glow::Off, 0.0);
            crest.is_out()
        });
        assert!(frames.is_some_and(|n| n > 40), "{frames:?}");
    }

    #[test]
    fn its_top_is_never_level_nor_out_of_its_band() {
        for level in [0.0, 0.5, 1.0] {
            let mut crest = Crest::held(level);
            for _ in 0..3600 {
                crest.step(Glow::On, level);
                let [left, tall, dip, right] = crest.heights();
                assert!(left < dip && dip < right && right < tall, "{crest:?}");
                assert!(tall < 1.1, "{tall}");
            }
        }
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
