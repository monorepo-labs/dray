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

    /// Nothing the detector calls speech is no reason to send nothing.
    #[test]
    fn trim_keeps_everything_when_it_hears_no_speech() {
        let quiet = vec![0.0f32; TARGET_RATE as usize * 2];

        assert_eq!(trim_silence(quiet.clone()), quiet);
    }
}
