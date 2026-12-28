//! `useRecorder`: one press of the microphone, from the first word to the draft.
//!
//! There is one recording at a time, app-wide. Every way it can fail to give
//! words is a sentence in the composer, never a silent nothing.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dray_core::transcription::TranscribeOutcome;
use ui_base::kit::{PageVoice, Voice};
use ui_base::landing::{give_up, land, rise};
use ui_base::rune::{AppHandle, Tx};
use ui_base::{error_text, json, Action, App, Page, Reply, Sound, Start};

use crate::level::{voice_level, Crest, Ear, Glow, Swell, OUT};
use crate::{ask, engine, pretend, tell};

/// Which composer the words are for: a session's id or a draft's key, `None`
/// for the new task's.
pub type Target = Option<String>;

/// How long a first Esc keeps the discard armed before it settles back.
const DISARM: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Recording,
    Transcribing,
}

/// A recording that gave words, kept until their draft is sent or emptied.
struct Kept {
    path: String,
    words: String,
}

#[derive(Default)]
pub struct Recorder {
    pub phase: Phase,
    /// Whole seconds since the microphone opened.
    pub secs: u64,
    /// A first Esc landed: the next one, or a click on the pill, discards.
    pub discard_armed: bool,
    /// What a run that could not answer left on disk, and all Retry needs.
    pub saved_audio: Option<String>,
    kept: HashMap<Target, Kept>,
    /// Where the words land, taken as recording starts: a recording outlives
    /// the screen it began on.
    target: Target,
    /// Claimed as a call goes out. `phase` moves only once it lands, so two
    /// presses in between would both start.
    in_flight: bool,
    /// Counts the armings, so an old timer cannot settle a newer one.
    armings: u64,
    beam: Beam,
}

impl Recorder {
    /// The beam's light while there is any: it fades on after a stop.
    pub fn beam(&self) -> Option<&Voice> {
        self.beam.lit.then_some(&self.beam.now.light)
    }

    /// The same light as the new task page wears it, where it is `target` that is dictated in.
    pub fn page_beam(&self, target: &Target) -> Option<&PageVoice> {
        (self.beam.lit && self.target == *target).then_some(&self.beam.now.page)
    }

    /// Holds the beam where a voice this loud would, for a picture of it.
    pub fn hold_beam(&mut self, peak: f32) {
        self.beam.lit = true;
        let level = voice_level(peak);
        self.beam.now.light.set(Swell::held(level).beam());
        Crest::held(Ear::settled().hear(peak)).show(&self.beam.now.page);
    }

    /// Puts the light out at once, as it is once a stop has faded it.
    pub fn beam_out(&mut self) {
        self.beam.lit = false;
    }

    /// `target`'s last recording that gave words can be read again.
    pub fn can_again(&self, target: &Target) -> bool {
        self.kept.contains_key(target)
    }
}

/// A recording or a transcription is under way, which hides Send.
pub fn dictating(app: &App) -> bool {
    app.part::<Recorder>().is_some_and(|r| r.phase != Phase::Idle)
}

/// The composer a shortcut speaks into: the one behind whatever covers it.
pub fn composer(app: &App) -> Target {
    let draft = || app.part::<Start>().and_then(Start::composer_key);
    app.on_screen().map(str::to_string).or_else(draft)
}

/// Whether the new task page is up on `target`, wearing the light as its own. One
/// that is a bot's first message has the composer's.
pub fn on_page(app: &App, target: &Target) -> bool {
    app.nav.page == Page::NewTask && app.welcome_bot().is_none() && composer(app) == *target
}

fn state(app: &mut App) -> &mut Recorder {
    app.part_mut::<Recorder>()
}

fn say(app: &mut App, message: Option<&str>, tx: &mut Tx) {
    app.act(Action::ComposerError(message.map(str::to_string)), tx);
}

/// Claims the recorder for a call, or answers false where one is out.
fn claim(app: &mut App) -> bool {
    !std::mem::replace(&mut state(app).in_flight, true)
}

/// What the shortcut does: start, or finish.
pub fn toggle(app: &mut App, tx: &mut Tx) {
    match state(app).phase {
        Phase::Idle => start(app, composer(app), tx),
        Phase::Recording => stop(app),
        Phase::Transcribing => {}
    }
}

/// Opens the microphone for `target`'s draft.
pub fn start(app: &mut App, target: Target, tx: &mut Tx) {
    if !claim(app) {
        return;
    }
    say(app, None, tx);
    ask(app, "start_transcription", json!({}), move |app, reply, tx| {
        state(app).in_flight = false;
        match reply {
            Err(e) => say(app, Some(&error_text(&e)), tx),
            Ok(refusal) if refusal["kind"] == "needsModel" => needs_model(app, tx),
            Ok(refusal) if refusal["kind"] == "needsPermission" => say(
                app,
                Some("Dray needs microphone access. Turn it on in System Settings › Privacy & Security › Microphone."),
                tx,
            ),
            Ok(_) => {
                let handle = app.handle();
                let r = state(app);
                r.target = target;
                // Only now: a press that never opened the microphone is not
                // talking again, and leaves the last recording on offer.
                r.saved_audio = None;
                r.secs = 0;
                r.discard_armed = false;
                r.phase = Phase::Recording;
                r.beam.light(handle);
                // After the refusals: the tone says the microphone is open.
                app.act(Action::Play(Sound::DictationStart), tx);
            }
        }
    });
}

/// Closes the microphone and puts the words in the draft.
pub fn stop(app: &mut App) {
    if !claim(app) {
        return;
    }
    enter(app, Phase::Transcribing);
    let target = state(app).target.clone();
    let waits = on_page(app, &target);
    let now = &state(app).beam.now;
    now.waits.store(waits, SeqCst);
    // On the press, not on the words. In silence there may be none, so it waits for them.
    if waits && now.heard.load(SeqCst) {
        rise(app, target);
    }

    ask(app, "stop_transcription", json!({}), |app, reply, tx| {
        match outcome(reply) {
            Ok(outcome) => apply(app, outcome, tx),
            Err(e) => say(app, Some(&e), tx),
        }
        enter(app, Phase::Idle);
        state(app).in_flight = false;
    });
}

/// Throws the recording away.
pub fn cancel(app: &mut App, tx: &mut Tx) {
    if !claim(app) {
        return;
    }
    enter(app, Phase::Idle);
    say(app, None, tx);
    ask(app, "cancel_transcription", json!({}), |app, _, _| {
        state(app).in_flight = false;
    });
}

/// Goes on in an app that started over: the engine never stopped listening, and
/// what it was asked still answers here.
pub fn carry(before: &mut App, app: &mut App) {
    *state(app) = Recorder {
        // Its timer went with the app that set it.
        discard_armed: false,
        // The drafts are gone, and an empty one reads as done with its recording.
        kept: HashMap::new(),
        ..std::mem::take(state(before))
    };
}

/// Esc, answering whether it was the recorder's. The first press arms the
/// discard, since one stray press would throw away everything said.
pub fn escape(app: &mut App, tx: &mut Tx) -> bool {
    let r = state(app);
    if r.phase != Phase::Recording {
        return false;
    }
    if r.discard_armed {
        cancel(app, tx);
        return true;
    }
    r.discard_armed = true;
    r.armings += 1;
    let arming = r.armings;
    app.after(DISARM, move |app, _| settle(app, arming));
    true
}

/// Three seconds untouched: the pill goes back to the X.
pub(crate) fn settle(app: &mut App, arming: u64) {
    let r = state(app);
    if r.armings == arming {
        r.discard_armed = false;
    }
}

/// Runs the recording a failure left behind through the model again.
pub fn retry(app: &mut App, tx: &mut Tx) {
    let Some(path) = state(app).saved_audio.clone() else {
        return;
    };
    if !claim(app) {
        return;
    }
    enter(app, Phase::Transcribing);
    say(app, None, tx);
    ask(app, "retry_transcription", json!({ "path": path }), |app, reply, tx| {
        match outcome(reply) {
            Ok(outcome) => apply(app, outcome, tx),
            Err(e) => {
                // The file is gone or unreadable, so there is nothing to offer.
                state(app).saved_audio = None;
                say(app, Some(&e), tx);
            }
        }
        enter(app, Phase::Idle);
        state(app).in_flight = false;
    });
}

/// Reads `target`'s kept recording again, its new words in place of the ones it
/// gave. A run that cannot answer says so and leaves those words.
pub fn again(app: &mut App, target: Target, tx: &mut Tx) {
    let Some(last) = state(app).kept.get(&target) else {
        return;
    };
    let (path, old) = (last.path.clone(), last.words.clone());
    if !claim(app) {
        return;
    }
    enter(app, Phase::Transcribing);
    say(app, None, tx);
    ask(
        app,
        "retry_transcription",
        json!({ "path": path }),
        move |app, reply, tx| {
            let replace = |app: &mut App, new: String, tx: &mut Tx| {
                app.act(Action::Play(Sound::DictationStop), tx);
                let composer = target.clone();
                app.act(Action::ReplaceInDraft { composer, old, new }, tx);
            };
            match outcome(reply) {
                Ok(TranscribeOutcome::TextKept { text, audio_path }) => {
                    let words = text.trim().to_string();
                    replace(app, words.clone(), tx);
                    keep(app, target, audio_path, words);
                }
                Ok(TranscribeOutcome::Text(text)) => {
                    replace(app, text.trim().to_string(), tx);
                    state(app).kept.remove(&target);
                }
                Ok(TranscribeOutcome::Empty) => {
                    // An empty answer deletes the file, so there is nothing left to read.
                    state(app).kept.remove(&target);
                    say(app, Some("No words heard this time. The words from before stay."), tx);
                }
                Ok(TranscribeOutcome::NeedsModel { .. }) => needs_model(app, tx),
                Ok(TranscribeOutcome::NoAudio) => {}
                Ok(TranscribeOutcome::Failed { message, .. }) => {
                    say(app, Some(&format!("Transcription failed: {message}")), tx);
                }
                Err(e) => {
                    state(app).kept.remove(&target);
                    say(app, Some(&e), tx);
                }
            }
            enter(app, Phase::Idle);
            state(app).in_flight = false;
        },
    );
}

/// The composer's word that `target`'s draft now reads `text`. One sent,
/// discarded or cleared has used its words, so the recording goes.
pub fn draft_written(app: &mut App, target: &Target, text: &str) {
    if !text.trim().is_empty() {
        return;
    }
    if let Some(last) = state(app).kept.remove(target) {
        tell(app, "discard_recording", json!({ "path": last.path }));
    }
}

/// The machine's sleep closed the microphone under a recording, and the engine
/// holds what it parked for the stop that comes next.
pub fn interrupted(app: &mut App, _: &mut Tx) {
    if state(app).phase == Phase::Recording {
        stop(app);
    }
}

fn enter(app: &mut App, phase: Phase) {
    let r = state(app);
    r.phase = phase;
    r.discard_armed = false;
    r.beam.now.on.store(phase == Phase::Recording, SeqCst);
    r.beam.now.waits.store(false, SeqCst);
    if phase == Phase::Idle {
        give_up(app);
    }
}

fn outcome(reply: Reply) -> Result<TranscribeOutcome, String> {
    reply
        .map_err(|e| error_text(&e))
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
}

fn needs_model(app: &mut App, tx: &mut Tx) {
    app.act(Action::OpenSettings("transcription"), tx);
}

fn keep(app: &mut App, target: Target, path: String, words: String) {
    let before = state(app).kept.insert(
        target,
        Kept {
            path: path.clone(),
            words,
        },
    );
    if let Some(before) = before.filter(|b| b.path != path) {
        tell(app, "discard_recording", json!({ "path": before.path }));
    }
}

/// The one place a stop's or a retry's outcome is read, so the two cannot differ.
fn apply(app: &mut App, outcome: TranscribeOutcome, tx: &mut Tx) {
    let mut put = |app: &mut App, text: String| {
        app.act(Action::Play(Sound::DictationStop), tx);
        state(app).saved_audio = None;
        let target = state(app).target.clone();
        if on_page(app, &target) {
            land(app, target.clone(), &text);
        }
        app.act(
            Action::AppendDraft {
                composer: target.clone(),
                text,
            },
            tx,
        );
        // Only where the reader still looks at the draft they spoke into.
        if matches!(app.nav.page, Page::Task | Page::NewTask) && composer(app) == target {
            app.act(Action::FocusComposer, tx);
        }
        target
    };
    match outcome {
        TranscribeOutcome::Text(text) => drop(put(app, text)),
        TranscribeOutcome::TextKept { text, audio_path } => {
            let words = text.trim().to_string();
            // Written before it is kept, so the write's own check sees no entry.
            let target = put(app, text);
            keep(app, target, audio_path, words);
        }
        TranscribeOutcome::NeedsModel { audio_path } => {
            state(app).saved_audio = audio_path;
            needs_model(app, tx);
        }
        TranscribeOutcome::NoAudio => say(app, Some(NO_AUDIO), tx),
        TranscribeOutcome::Empty => {
            state(app).saved_audio = None;
            say(app, Some("Nothing was said."), tx);
        }
        TranscribeOutcome::Failed { message, audio_path } => {
            let said = match &audio_path {
                Some(_) => format!("Transcription failed: {message}"),
                None => format!("Transcription failed, and the recording could not be saved: {message}"),
            };
            state(app).saved_audio = audio_path;
            say(app, Some(&said), tx);
        }
    }
}

/// Windows hands a denied desktop app a silent stream, as a Mac does. Linux
/// gates no app's microphone, so silence there is a muted or missing input.
pub(crate) const NO_AUDIO: &str = if cfg!(target_os = "macos") {
    "No sound was recorded. Check microphone access in System Settings › Privacy & Security › Microphone."
} else if cfg!(windows) {
    "No sound was recorded. Check that desktop apps may use the microphone in Settings › Privacy & security › Microphone."
} else {
    "No sound was recorded. Check the microphone is connected and not muted in your sound settings."
};

#[derive(Default)]
struct Beam {
    lit: bool,
    now: Arc<Light>,
}

/// What the frame loop and the window share.
struct Light {
    on: AtomicBool,
    /// Stopped, and the page's light stays for the words.
    waits: AtomicBool,
    /// A voice was heard since this recording began.
    heard: AtomicBool,
    light: Voice,
    page: PageVoice,
    /// Whether a loop is running. Held across its last look at `on`, so a
    /// recording starting then either keeps it or starts another.
    looping: Mutex<bool>,
    /// Which recording the seconds are of.
    recording: AtomicU64,
}

impl Default for Light {
    fn default() -> Self {
        Light {
            on: AtomicBool::new(false),
            waits: AtomicBool::new(false),
            heard: AtomicBool::new(false),
            light: Voice::new([0.0, 0.6, 0.6, 0.8]),
            page: PageVoice::default(),
            looping: Mutex::new(false),
            recording: AtomicU64::new(0),
        }
    }
}

impl Beam {
    fn light(&mut self, handle: Option<AppHandle<App>>) {
        self.lit = true;
        // Counted before it is on, or a loop still fading the last one out
        // could show that one's seconds.
        self.now.recording.fetch_add(1, SeqCst);
        self.now.heard.store(false, SeqCst);
        self.now.on.store(true, SeqCst);
        let Some(handle) = handle else { return };
        let mut looping = self.now.looping.lock().unwrap_or_else(|e| e.into_inner());
        if !std::mem::replace(&mut *looping, true) {
            let now = self.now.clone();
            std::thread::spawn(move || glow(&now, &handle));
        }
    }
}

/// Sixty steps a second, straight onto the shader with no redraw between, from
/// the first word until the light has faded. The app itself changes only as the
/// timer's second does.
fn glow(now: &Light, handle: &AppHandle<App>) {
    const FRAME: Duration = Duration::from_micros(16_667);
    /// Every third frame: 50ms, as the React app asked.
    const LISTEN: u32 = 3;

    let mut swell = Swell::default();
    let mut crest = Crest::default();
    let mut ear = Ear::default();
    let (mut target, mut voice) = (0.0, 0.0);
    let (mut recording, mut since, mut secs) = (0, Instant::now(), 0);
    let mut due = Instant::now();
    for frame in 0u32.. {
        let on = now.on.load(SeqCst);
        let which = now.recording.load(SeqCst);
        if which != recording {
            (recording, since, secs) = (which, Instant::now(), 0);
        }
        if !on {
            (target, voice) = (0.0, 0.0);
        } else if frame % LISTEN == 0 {
            let peak = if pretend::on() { pretend::peak() } else { engine::peak() };
            target = voice_level(peak);
            voice = ear.hear(peak);
            if voice > 0.2 {
                now.heard.store(true, SeqCst);
            }
        }
        let beam = swell.step(on, target);
        now.light.set(beam);
        let waits = now.waits.load(SeqCst);
        crest.step(
            match (on, waits) {
                (true, _) => Glow::On,
                (_, true) => Glow::Waiting,
                _ => Glow::Off,
            },
            voice,
        );
        crest.show(&now.page);

        let elapsed = since.elapsed().as_secs();
        if on && elapsed != secs {
            secs = elapsed;
            handle.update(move |app, _| state(app).secs = elapsed);
        }
        if !on && beam[0] < OUT && crest.is_out() {
            let mut looping = now.looping.lock().unwrap_or_else(|e| e.into_inner());
            if !now.on.load(SeqCst) {
                *looping = false;
                break;
            }
        }
        due += FRAME;
        match due.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None => due = Instant::now(),
        }
    }
    handle.update(|app, _| {
        let beam = &mut state(app).beam;
        beam.lit = beam.now.on.load(SeqCst);
    });
}
