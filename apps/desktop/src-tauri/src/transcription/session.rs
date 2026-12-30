//! A loaded model, whichever library reads it: transcribe.cpp for every GGUF
//! file, and [TinyASR](https://github.com/dkaraush/tinyasr)'s own for its
//! packs (`crates/tinyasr`). [`super::engine`] and [`super::live`] know one
//! [`Session`] and one [`Stream`], and never which.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use transcribe_cpp::{Feature, Model, ModelOptions, RunOptions, StreamOptions};

use super::catalog::Choice;

pub enum Session {
    Gguf(transcribe_cpp::Session),
    Tiny(Tiny),
}

/// A TinyASR pack, and the one of its languages to expect.
pub struct Tiny {
    models: tinyasr::Models,
    language: &'static str,
}

/// Past two threads its small steps cost more to share than they save.
const TINY_THREADS: usize = 2;

impl Session {
    /// Loads `choice` from `files`, in [`Choice::files`]' order. Blocking.
    pub fn load(choice: Choice, files: &[PathBuf]) -> Result<Self> {
        if let (Some(language), [vad, pack]) = (choice.language, files) {
            return Tiny::load(language.code, vad, pack)
                .with_context(|| format!("could not load {} for {}", choice.model.name, language.name))
                .map(Session::Tiny);
        }
        let [path] = files else { bail!("{} is one file", choice.model.name) };
        #[cfg(all(target_os = "linux", feature = "desktop"))]
        super::engine::init_backends()?;
        let model =
            Model::load_with(path, &ModelOptions::default()).context("could not load the transcription model")?;
        model.session().context("could not start a model session").map(Session::Gguf)
    }

    /// Whether it can decode while the reader is still talking.
    pub fn streams(&self) -> bool {
        match self {
            Session::Gguf(session) => session.model().capabilities().is_ok_and(|c| c.supports_streaming),
            Session::Tiny(_) => true,
        }
    }

    /// Whether it splits long audio itself.
    pub fn takes_long_audio(&self) -> bool {
        match self {
            Session::Gguf(session) => session.model().supports(Feature::LongForm),
            Session::Tiny(_) => true,
        }
    }

    /// Whether it wants the pauses left in. TinyASR skips silence itself, and
    /// ends a sentence on it: trimmed, a long pause never reads as one, and the
    /// first word after it could go missing.
    pub fn hears_pauses(&self) -> bool {
        matches!(self, Session::Tiny(_))
    }

    /// One run over 16kHz mono audio. Blocking.
    pub fn run(&mut self, audio: &[f32]) -> Result<String> {
        match self {
            Session::Gguf(session) => Ok(session.run(audio, &RunOptions::default())?.text),
            Session::Tiny(tiny) => {
                let mut run = tinyasr::Transcription::new(&tiny.models, tiny.language, tinyasr::DEFAULT_BEAM)
                    .map_err(|e| anyhow!(e))?;
                run.push(audio);
                run.finish();
                Ok(written(&run.flatten().collect::<Vec<_>>()))
            }
        }
    }

    /// A live decode, or `None` where the model cannot start one.
    pub fn stream(&mut self) -> Option<Stream<'_>> {
        match self {
            Session::Gguf(session) => {
                session.stream(&RunOptions::default(), &StreamOptions::default()).ok().map(Stream::Gguf)
            }
            Session::Tiny(tiny) => {
                // Dray shows no words before the stop, so the ones TinyASR would
                // redraw several times a second are not worth a slow machine's CPU.
                let options = tinyasr::Options { low_cpu: true, ..Default::default() };
                let session = tinyasr::Session::new(&tiny.models, tiny.language, options).ok()?;
                Some(Stream::Tiny(Box::new(session), Vec::new()))
            }
        }
    }
}

/// A live decode of one stretch of a recording.
pub enum Stream<'a> {
    Gguf(transcribe_cpp::Stream<'a>),
    /// With the words it will not change its mind about.
    Tiny(Box<tinyasr::Session<'a>>, Vec<tinyasr::Word>),
}

impl Stream<'_> {
    /// Decodes more 16kHz mono speech. Blocking.
    pub fn feed(&mut self, speech: &[f32]) -> Result<()> {
        match self {
            Stream::Gguf(stream) => drop(stream.feed(speech)?),
            Stream::Tiny(session, words) => keep(words, session.push(speech)),
        }
        Ok(())
    }

    /// Ends the stream and answers all it heard.
    pub fn finish(&mut self) -> Result<String> {
        match self {
            Stream::Gguf(stream) => {
                stream.finalize()?;
                Ok(stream.text().full.to_string())
            }
            Stream::Tiny(session, words) => {
                keep(words, session.finish());
                Ok(written(words))
            }
        }
    }
}

impl Tiny {
    fn load(language: &'static str, vad: &Path, pack: &Path) -> Result<Self> {
        let (vad, asr) = (gunzip(vad)?, gunzip(pack)?);
        let mut models = tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad }).map_err(|e| anyhow!(e))?;
        models.set_threads(TINY_THREADS);
        Ok(Self { models, language })
    }
}

/// Unpacks a published file. Its own checksum is what tells a damaged one from
/// a model that merely writes nonsense.
fn gunzip(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
    let mut bytes = Vec::with_capacity(file.len() * 3 / 2);
    flate2::read::GzDecoder::new(&file[..])
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow!("its file is damaged. Delete the model in Settings and download it again"))?;
    Ok(bytes)
}

fn keep(words: &mut Vec<tinyasr::Word>, events: Vec<tinyasr::Event>) {
    for event in events {
        if let tinyasr::Event::Commit(more) = event {
            words.extend(more);
        }
    }
}

/// The words as text. A sentence it thinks was cut off ends in "...", which is
/// its guess about the speaker and nothing they said.
fn written(words: &[tinyasr::Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !word.join && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    let said = text.trim_end_matches("...").len();
    text.truncate(said);
    text
}

#[cfg(test)]
mod tests {
    use super::super::catalog;
    use super::*;

    fn word(text: &str, join: bool) -> tinyasr::Word {
        tinyasr::Word { text: text.into(), start: 0.0, end: 0.0, join }
    }

    #[test]
    fn words_are_spaced_as_their_language_writes_them() {
        assert_eq!(written(&[word("Hello,", false), word("there.", false)]), "Hello, there.");
        assert_eq!(written(&[word("你", false), word("好", true), word("。", true)]), "你好。");
        assert_eq!(written(&[word("And", false), word("then...", false)]), "And then");
        assert_eq!(written(&[]), "");
    }

    /// The reader is told what to do, rather than handed the model's nonsense.
    #[test]
    fn a_damaged_pack_says_so() {
        let dir = std::env::temp_dir().join(format!("dray-tiny-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["vad.gz", "pack.gz"].map(|name| dir.join(name));
        for file in &files {
            std::fs::write(file, b"not a model").unwrap();
        }
        let choice = Choice::of(catalog::find("tinyasr").unwrap(), &Default::default());
        let said = Session::load(choice, &files).err().map(|e| format!("{e:#}"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            said.as_deref(),
            Some("could not load TinyASR for English: its file is damaged. Delete the model in Settings and download it again")
        );
    }
}
