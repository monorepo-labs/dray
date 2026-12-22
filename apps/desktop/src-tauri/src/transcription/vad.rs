//! Cutting the pauses out before the model reads the audio.
//!
//! Apart from [`super::audio`] because a server with no microphone trims too:
//! a phone's upload goes through the same [`trim_silence`] as a stop here.

/// What the models take. Not negotiable — a model fed 48kHz transcribes it as
/// speech at three times the speed and answers with nonsense rather than an
/// error.
pub const TARGET_RATE: u32 = 16_000;

/// Samples per VAD frame: earshot scores 16ms at a time.
const VAD_FRAME: usize = 256;
/// Voiced frames in a row before a run counts as speech (64ms), so a click or
/// a cough on its own keeps nothing.
const VAD_ONSET: usize = 4;
/// Frames kept either side of speech (~460ms), so a soft onset or a trailing
/// consonant the detector scored low still reaches the model. Onset and pad
/// follow Handy's timings.
const VAD_PAD: usize = 29;
const VAD_THRESHOLD: f32 = 0.5;

/// Drops the stretches where nobody is talking, so the model reads less audio.
///
/// Answers the input untouched where no speech is found: the detector missing
/// quiet speech must cost the old speed, never the reader's words.
pub(super) fn trim_silence(audio: Vec<f32>) -> Vec<f32> {
    let mut gate = Gate::default();
    let mut kept = gate.push(&audio);
    kept.extend(gate.finish());

    if kept.is_empty() {
        return audio;
    }
    kept
}

/// Longest stretch a model with no long-form support is handed in one run.
/// Measured on Canary over a TTS clip: 60s of numbered sentences came back
/// with 7 of 12, and 2 to 13 minutes with 1 to 4, the rest lost or repeated.
pub(super) const WINDOW: usize = TARGET_RATE as usize * 30;
/// How far back from a window's end the cut may land, at the quietest spot.
const CUT_SEARCH: usize = TARGET_RATE as usize * 10;
/// The span the quietest spot is judged over (100ms).
const CUT_FRAME: usize = TARGET_RATE as usize / 10;

/// Splits audio into runs of at most [`WINDOW`] samples, each cut at the
/// quietest 100ms in the last [`CUT_SEARCH`] before its limit, so a word is
/// seldom cut in two. Every sample lands in exactly one run, in order.
pub(super) fn windows(audio: &[f32]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    while audio.len() - start > WINDOW {
        let from = start + WINDOW - CUT_SEARCH;
        let energy = |at: usize| audio[at..at + CUT_FRAME].iter().map(|s| s * s).sum::<f32>();
        let quietest = (from..=start + WINDOW - CUT_FRAME)
            .step_by(CUT_FRAME / 2)
            .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
            .unwrap_or(from);
        let cut = quietest + CUT_FRAME / 2;
        out.push(start..cut);
        start = cut;
    }
    out.push(start..audio.len());
    out
}

/// The silence trim, fed a piece at a time, so the live decoder and the batch
/// run cut the same audio: speech opens after [`VAD_ONSET`] voiced frames,
/// [`VAD_PAD`] frames before it come along, and [`VAD_PAD`] after it close it.
pub(super) struct Gate {
    detector: Box<earshot::Detector>,
    /// Samples short of a whole frame, carried to the next push.
    partial: Vec<f32>,
    /// Frames not let through yet, kept as lead-in for speech that may start.
    lead: std::collections::VecDeque<Vec<f32>>,
    /// Voiced frames in a row.
    run: usize,
    /// Frames still let through after the last speech.
    tail: usize,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            detector: earshot::Detector::default_boxed(),
            partial: Vec::new(),
            lead: Default::default(),
            run: 0,
            tail: 0,
        }
    }
}

impl Gate {
    /// The speech in `audio`, in order. Up to [`VAD_PAD`] frames lag behind,
    /// since a frame is only dropped once no speech follows it closely enough.
    pub(super) fn push(&mut self, audio: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.partial.extend_from_slice(audio);
        let whole = self.partial.len() / VAD_FRAME * VAD_FRAME;
        let frames: Vec<f32> = self.partial.drain(..whole).collect();
        for frame in frames.chunks(VAD_FRAME) {
            self.frame(frame.to_vec(), &mut out);
        }
        out
    }

    /// The last partial frame, scored zero-padded and let through as captured.
    pub(super) fn finish(&mut self) -> Vec<f32> {
        let mut out = Vec::new();
        if !self.partial.is_empty() {
            let last = std::mem::take(&mut self.partial);
            self.frame(last, &mut out);
        }
        out
    }

    fn frame(&mut self, samples: Vec<f32>, out: &mut Vec<f32>) {
        // Clamped because a resampled full-scale signal rings past ±1, which
        // earshot forbids.
        let mut scored = [0.0f32; VAD_FRAME];
        for (f, s) in scored.iter_mut().zip(&samples) {
            *f = s.clamp(-1.0, 1.0);
        }
        let voiced = self.detector.predict_f32(&scored) >= VAD_THRESHOLD;
        self.run = if voiced { self.run + 1 } else { 0 };

        if self.run >= VAD_ONSET {
            out.extend(self.lead.drain(..).flatten());
            out.extend(samples);
            self.tail = VAD_PAD;
        } else if self.tail > 0 {
            out.extend(samples);
            self.tail -= 1;
        } else {
            // Lead-in reaches back VAD_PAD frames from the run's first frame,
            // and the run is ONSET - 1 frames old when it opens.
            self.lead.push_back(samples);
            if self.lead.len() > VAD_PAD + VAD_ONSET - 1 {
                self.lead.pop_front();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Hello there", 2.5s of nothing, "Goodbye". The pause goes, minus the
    /// pad either side, and both words stay.
    #[test]
    fn trim_cuts_the_pause_and_keeps_the_words() {
        let wav = include_bytes!("fixtures/pause.wav");
        let audio = super::super::recordings::decode(wav).unwrap();
        let secs = |n: usize| n as f32 / TARGET_RATE as f32;

        let energy = |a: &[f32]| a.iter().map(|s| s * s).sum::<f32>();
        let trimmed = trim_silence(audio.clone());
        let kept = secs(trimmed.len());

        assert!(kept < secs(audio.len()) - 1.0, "kept {kept}s of {}s", secs(audio.len()));
        // The pause is digital silence, so every bit of energy is speech:
        // dropping any word drops some of it.
        assert!(energy(&trimmed) > energy(&audio) * 0.999, "speech was cut");
    }

    /// The live decoder gates a piece at a time; it must keep exactly what the
    /// batch trim keeps, or the stream hears different audio than a retry.
    #[test]
    fn the_gate_in_pieces_keeps_what_the_trim_keeps() {
        let audio = super::super::recordings::decode(include_bytes!("fixtures/pause.wav")).unwrap();
        let mut gate = Gate::default();
        let mut pieced: Vec<f32> = audio.chunks(1000).flat_map(|c| gate.push(c)).collect();
        pieced.extend(gate.finish());

        assert_eq!(pieced, trim_silence(audio));
    }

    /// Eleven minutes of tone with a gap every 7s: every sample lands in one
    /// window, in order, none past the limit, and each cut falls in a gap.
    #[test]
    fn windows_cover_everything_and_cut_in_the_quiet() {
        let rate = TARGET_RATE as usize;
        let audio: Vec<f32> = (0..rate * 660)
            .map(|i| if i % (rate * 7) < rate * 6 { (i as f32 * 0.05).sin() * 0.5 } else { 0.0 })
            .collect();

        let runs = windows(&audio);

        assert!(runs.len() >= 22, "{} windows", runs.len());
        assert_eq!(runs.first().unwrap().start, 0);
        assert_eq!(runs.last().unwrap().end, audio.len());
        for pair in runs.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
            assert_eq!(audio[pair[0].end], 0.0, "cut at {} is not in a gap", pair[0].end);
        }
        assert!(runs.iter().all(|r| r.len() <= WINDOW));
    }

    #[test]
    fn audio_inside_one_window_stays_whole() {
        assert_eq!(windows(&vec![0.1; WINDOW]), vec![0..WINDOW]);
    }

    /// Nothing the detector calls speech is no reason to send nothing.
    #[test]
    fn trim_keeps_everything_when_it_hears_no_speech() {
        let quiet = vec![0.0f32; TARGET_RATE as usize * 2];

        assert_eq!(trim_silence(quiet.clone()), quiet);
    }
}
