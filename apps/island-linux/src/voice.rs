//! A bot's reply read aloud when its turn ends, a Labs switch, by Phonon 31m
//! (huggingface.co/gradium/phonon-31m-en). The Mac island runs it in Python;
//! here it is Phonon's own Rust engine, `ptts`, linked in: the same q8
//! weights and voices, on the CPU, with no interpreter to install. A worker
//! thread holds the model, warm between replies and dropped after ten quiet
//! minutes, and `cpal` plays what it makes.
//!
//! Replies queue: each is spoken whole, in the order its turn ended, and the
//! worker makes the next while the one before plays. A hold pauses the voice
//! and the queue behind it; letting go carries on where it stopped.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where Dray's Settings downloads the model; `voice_dir` in the app's
/// `apps.rs` names the same folder.
pub fn dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|h| h.join(".cache")));
    Some(base?.join("dray-island").join("phonon"))
}

/// The download is whole: `.done` is written last, so one cut off partway never reads as ready.
pub fn installed() -> bool {
    dir().is_some_and(|d| ["model/model.q8.gguf", "model/tokenizer.json", "model/config.json", ".done"].iter().all(|f| d.join(f).exists()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Loading,
    Speaking,
}

/// What the worker reports, by reply id.
#[derive(Debug)]
pub enum Event {
    /// Its first sound reached the output: its bubble shows now.
    Heard(u64),
    /// Played to its end.
    Done(u64),
    /// It will never sound: no model, no output, or the model failed.
    Failed(u64),
}

enum Cmd {
    Say { id: u64, text: String, voice: String },
    Cancel(u64),
    Stop,
    Pause(bool),
    Unload,
}

/// One reply on its way, as the island sees it.
#[derive(Clone, Debug)]
pub struct Reply {
    pub id: u64,
    pub key: String,
    pub bot: String,
    pub text: String,
    /// The answer to a held send, spoken even over Dray.
    pub from_hold: bool,
    /// Its bubble has been put up, or never will be.
    pub shown: bool,
    heard: bool,
}

/// The island's side of the voice: the queue it shows faces and bubbles
/// for, and the sends a hold is waiting on.
pub struct Voice {
    tx: Sender<Cmd>,
    level: Arc<AtomicU32>,
    queue: Vec<Reply>,
    next: u64,
    pub paused: bool,
    /// Holds waiting on their reply, oldest first; `landed` once its prompt
    /// reached the chat, so a turn already running when it was sent never
    /// speaks for it.
    armed: Vec<(String, bool)>,
}

impl Voice {
    /// Starts the worker, which reports through `on_event` from its own threads.
    pub fn new(on_event: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let level = Arc::new(AtomicU32::new(0));
        let shared = level.clone();
        let on_event: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(on_event);
        std::thread::Builder::new()
            .name("island-voice".into())
            .spawn(move || Worker::new(rx, shared, on_event).run())
            .expect("voice thread");
        Self { tx, level, queue: Vec::new(), next: 0, paused: false, armed: Vec::new() }
    }

    pub fn state(&self) -> State {
        match self.queue.first() {
            None => State::Idle,
            Some(r) if r.heard => State::Speaking,
            Some(_) => State::Loading,
        }
    }

    /// The reply speaking now, or about to.
    pub fn front(&self) -> Option<&Reply> {
        self.queue.first()
    }

    /// The output's peak now, as the microphone's level reads, so the face hears it the same way.
    pub fn level(&self) -> f32 {
        if self.paused { 0. } else { f32::from_bits(self.level.load(Ordering::Relaxed)) }
    }

    /// The chat whose turn a held send is waiting on, for the face held small meanwhile.
    pub fn waiting_key(&self) -> Option<&str> {
        self.armed.last().map(|(k, _)| k.as_str())
    }

    /// A held send to `key` is leaving; its turn's last words get spoken.
    pub fn arm(&mut self, key: &str) {
        self.armed.push((key.to_string(), false));
    }

    /// The newest send's, which failed.
    pub fn disarm(&mut self) {
        self.armed.pop();
    }

    /// The prompt of a held send landed in `key`'s chat.
    pub fn landed(&mut self, key: &str) {
        if let Some(a) = self.armed.iter_mut().find(|(k, landed)| k == key && !landed) {
            a.1 = true;
        }
    }

    /// True where a turn ending in `key` answers a held send, which it retires.
    pub fn answered(&mut self, key: &str) -> bool {
        // Two sends to one chat are two turns, answered in the order they were sent.
        match self.armed.iter().position(|(k, landed)| k == key && *landed) {
            Some(i) => {
                self.armed.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn is_armed(&self, key: &str) -> bool {
        self.armed.iter().any(|(k, _)| k == key)
    }

    /// Queued behind whatever is speaking; the worker starts on it at once, after those before it.
    pub fn say(&mut self, text: &str, bot: &str, key: &str, from_hold: bool, voice: &str) {
        self.next += 1;
        let id = self.next;
        self.queue.push(Reply { id, key: key.into(), bot: bot.into(), text: text.into(), from_hold, shown: false, heard: false });
        let _ = self.tx.send(Cmd::Say { id, text: text.into(), voice: voice.into() });
    }

    /// The worker says a reply sounded, ended or never will. Answers a reply
    /// whose bubble shows now.
    pub fn event(&mut self, event: Event) -> Option<Reply> {
        match event {
            Event::Heard(id) => {
                let r = self.queue.iter_mut().find(|r| r.id == id)?;
                r.heard = true;
                Self::show(r)
            }
            Event::Done(id) | Event::Failed(id) => {
                let i = self.queue.iter().position(|r| r.id == id)?;
                let mut r = self.queue.remove(i);
                Self::show(&mut r)
            }
        }
    }

    fn show(r: &mut Reply) -> Option<Reply> {
        (!std::mem::replace(&mut r.shown, true)).then(|| r.clone())
    }

    /// A hold: the voice stops mid-word, and the queue waits behind it.
    pub fn pause(&mut self) {
        if !self.paused {
            self.paused = true;
            let _ = self.tx.send(Cmd::Pause(true));
        }
    }

    /// Where it stopped, then on through the queue.
    pub fn resume(&mut self) {
        if self.paused {
            self.paused = false;
            let _ = self.tx.send(Cmd::Pause(false));
        }
    }

    /// Quiet at once, the queue with it. Answers the replies whose bubbles were still to come.
    pub fn stop(&mut self) -> Vec<Reply> {
        let _ = self.tx.send(Cmd::Stop);
        std::mem::take(&mut self.queue).into_iter().filter_map(|mut r| Self::show(&mut r)).collect()
    }

    /// A bubble swiped away or opened takes its reply's voice with it, and the next one starts.
    pub fn skip(&mut self, key: &str, text: &str) {
        if let Some(i) = self.queue.iter().position(|r| r.key == key && r.text == text && r.shown) {
            let r = self.queue.remove(i);
            let _ = self.tx.send(Cmd::Cancel(r.id));
        }
    }

    /// Dray came to the front: the reader is there to read, so what was queued
    /// or speaking goes quiet, bubbles and all, bar the answer to a held send.
    pub fn dray_seen(&mut self) {
        let tx = &self.tx;
        self.queue.retain(|r| {
            if r.from_hold {
                return true;
            }
            let _ = tx.send(Cmd::Cancel(r.id));
            false
        });
    }

    /// Off, or its model deleted: quiet, and the model's memory given back now
    /// rather than after its idle wait.
    pub fn unload(&mut self) -> Vec<Reply> {
        let shown = self.stop();
        let _ = self.tx.send(Cmd::Unload);
        shown
    }

    /// The reply speaking now belongs to `bot`: its face moves with the voice.
    pub fn speaking_bot(&self) -> Option<&str> {
        self.queue.first().filter(|r| r.heard && !self.paused).map(|r| r.bot.as_str())
    }
}

/// Phonon makes 24 kHz mono.
const MODEL_RATE: u32 = 24_000;
/// The model holds ~230 MB, so it goes after ten quiet minutes and loads again (~0.2s) on the next reply.
const UNLOAD_AFTER: Duration = Duration::from_secs(600);
/// The output device is let go this long after the last sound, so another app can have it.
const RELEASE_AFTER: Duration = Duration::from_secs(3);
/// Held before a reply starts: the model runs several times faster than speech, so this is plenty.
const PRIME: f32 = 0.15;
/// Held again where the voice ran dry mid-reply, rather than stutter word by word.
const REPRIME: f32 = 0.4;

/// One reply's sound on its way to the output, at the device's rate.
struct Piece {
    id: u64,
    samples: Vec<f32>,
    at: usize,
    /// The reply's last piece: played out, it is done.
    end: bool,
}

/// What the output callback reads, shared with the worker.
#[derive(Default)]
struct Playback {
    pieces: VecDeque<Piece>,
    paused: bool,
    /// The reply the output is in, and whether it is waiting to be primed.
    playing: Option<u64>,
    priming: f32,
    rate: u32,
}

impl Playback {
    /// Seconds of `id` held and not yet played, and whether its end is in.
    fn held(&self, id: u64) -> (f32, bool) {
        let mut n = 0;
        let mut end = false;
        for p in self.pieces.iter().filter(|p| p.id == id) {
            n += p.samples.len() - p.at;
            end |= p.end;
        }
        (n as f32 / self.rate.max(1) as f32, end)
    }

    /// The next sample, or `None` for silence; reports a reply starting and ending.
    fn next(&mut self, events: &mut Vec<Event>) -> Option<f32> {
        if self.paused {
            return None;
        }
        loop {
            let front = self.pieces.front()?.id;
            if self.playing != Some(front) {
                self.playing = Some(front);
                self.priming = PRIME;
            }
            if self.priming > 0. {
                let (held, end) = self.held(front);
                if held < self.priming && !end {
                    return None;
                }
                if self.priming == PRIME {
                    events.push(Event::Heard(front));
                }
                self.priming = 0.;
            }
            let piece = self.pieces.front_mut()?;
            if piece.at < piece.samples.len() {
                piece.at += 1;
                return Some(piece.samples[piece.at - 1]);
            }
            let piece = self.pieces.pop_front()?;
            if piece.end {
                events.push(Event::Done(piece.id));
                self.playing = None;
            } else if !self.pieces.iter().any(|p| p.id == piece.id) {
                // Ran dry mid-reply: wait for more.
                self.priming = REPRIME;
                return None;
            }
        }
    }
}

/// 24 kHz to the device's rate, one reply at a time, carried across pieces so
/// the joins never click.
struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self { step: MODEL_RATE as f64 / rate as f64, pos: 0., last: 0. }
    }

    fn run(&mut self, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 2);
        // `pos` counts from the sample before `input`, which is `last`.
        while self.pos < input.len() as f64 {
            let i = self.pos.floor() as usize;
            let t = (self.pos - i as f64) as f32;
            let a = if i == 0 { self.last } else { input[i - 1] };
            let b = input[i];
            out.push(a + (b - a) * t);
            self.pos += self.step;
        }
        self.pos -= input.len() as f64;
        if let Some(&l) = input.last() {
            self.last = l;
        }
        out
    }
}

/// Hands freed memory back to Linux, which glibc otherwise keeps. Only once
/// quiet: doing it as blocks are freed cost a fifth more CPU for every reply.
fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: safe from any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

struct Job {
    id: u64,
    voice: String,
    chunks: VecDeque<String>,
}

struct Worker {
    rx: Receiver<Cmd>,
    level: Arc<AtomicU32>,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
    synth: Option<ptts::synth::Synth>,
    jobs: VecDeque<Job>,
    /// The job being made now: its stream and its resampler.
    making: Option<(u64, ptts::synth::SpeechStream, Resampler)>,
    resampler: Option<(u64, Resampler)>,
    playback: Arc<Mutex<Playback>>,
    output: Option<cpal::Stream>,
    /// Set from the output's own thread when the device or sound server goes:
    /// a dead stream stops taking pieces, so nothing else would ever let it go.
    lost: Arc<AtomicBool>,
    last_sound: Instant,
    last_used: Instant,
}

impl Worker {
    fn new(rx: Receiver<Cmd>, level: Arc<AtomicU32>, on_event: Arc<dyn Fn(Event) + Send + Sync>) -> Self {
        Self {
            rx,
            level,
            on_event,
            synth: None,
            jobs: VecDeque::new(),
            making: None,
            resampler: None,
            playback: Arc::new(Mutex::new(Playback::default())),
            output: None,
            lost: Arc::new(AtomicBool::new(false)),
            last_sound: Instant::now(),
            last_used: Instant::now(),
        }
    }

    fn playback(&self) -> std::sync::MutexGuard<'_, Playback> {
        self.playback.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(mut self) {
        loop {
            if self.lost.swap(false, Ordering::Relaxed) {
                self.lose_output();
            }
            let busy = !self.jobs.is_empty() || self.making.is_some();
            let cmd = if busy {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(_) => return,
                }
            } else {
                match self.rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = cmd {
                self.command(cmd);
                continue;
            }
            if busy {
                self.make();
            } else {
                self.idle();
            }
        }
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Say { id, text, voice } => {
                let chunks = crate::speech::chunks(&crate::speech::speakable(&text), 220).into();
                self.jobs.push_back(Job { id, voice, chunks });
            }
            Cmd::Cancel(id) => self.drop_reply(id),
            Cmd::Stop => {
                self.jobs.clear();
                self.making = None;
                self.resampler = None;
                let mut p = self.playback();
                p.pieces.clear();
                p.playing = None;
            }
            Cmd::Pause(paused) => self.playback().paused = paused,
            Cmd::Unload => {
                self.synth = None;
                self.output = None;
                give_back();
            }
        }
    }

    fn drop_reply(&mut self, id: u64) {
        self.jobs.retain(|j| j.id != id);
        if self.making.as_ref().is_some_and(|m| m.0 == id) {
            self.making = None;
        }
        let mut p = self.playback();
        p.pieces.retain(|piece| piece.id != id);
        if p.playing == Some(id) {
            p.playing = None;
        }
    }

    /// Nothing to make: the output goes once quiet, the model once long quiet.
    fn idle(&mut self) {
        let empty = self.playback().pieces.is_empty();
        if !empty {
            self.last_sound = Instant::now();
        }
        if self.output.is_some() && empty && self.last_sound.elapsed() > RELEASE_AFTER {
            self.output = None;
            self.level.store(0, Ordering::Relaxed);
            give_back();
        }
        if self.synth.is_some() && empty && self.last_used.elapsed() > UNLOAD_AFTER {
            self.synth = None;
            give_back();
        }
    }

    /// The output died under a reply: every reply queued fails, so the island
    /// moves on, and the next one opens whatever output is there by then.
    fn lose_output(&mut self) {
        self.output = None;
        self.level.store(0, Ordering::Relaxed);
        self.resampler = None;
        let mut gone: Vec<u64> = {
            let mut p = self.playback();
            let ids = p.pieces.iter().map(|piece| piece.id).chain(p.playing).collect();
            p.pieces.clear();
            p.playing = None;
            ids
        };
        gone.extend(self.jobs.iter().map(|j| j.id));
        gone.extend(self.making.take().map(|m| m.0));
        self.jobs.clear();
        gone.sort_unstable();
        gone.dedup();
        for id in gone {
            (self.on_event)(Event::Failed(id));
        }
    }

    fn fail(&mut self, why: &str) {
        eprintln!("island: voice: {why}");
        for job in std::mem::take(&mut self.jobs) {
            (self.on_event)(Event::Failed(job.id));
        }
        if let Some((id, ..)) = self.making.take() {
            (self.on_event)(Event::Failed(id));
        }
    }

    /// One step of the front reply: the next piece of sound made and handed to the output.
    fn make(&mut self) {
        self.last_used = Instant::now();
        self.last_sound = Instant::now();
        if self.synth.is_none()
            && let Err(why) = self.load()
        {
            return self.fail(&why);
        }
        if self.output.is_none()
            && let Err(why) = self.open_output()
        {
            return self.fail(&why);
        }
        // Far enough ahead: wait for the output, rather than make the whole queue now.
        let ahead = {
            let p = self.playback();
            p.pieces.iter().map(|p| p.samples.len() - p.at).sum::<usize>() > 30 * p.rate as usize
        };
        if ahead {
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        if self.making.is_none() {
            let Some(job) = self.jobs.front_mut() else { return };
            let id = job.id;
            let Some(text) = job.chunks.pop_front() else {
                self.jobs.pop_front();
                self.push(id, Vec::new(), true);
                return;
            };
            let voice = job.voice.clone();
            let Some(synth) = self.synth.as_mut() else { return };
            let voice = if synth.voices().contains(&voice) { voice } else { "default".to_string() };
            let opts = ptts::synth::SpeechOptions::default().voice(voice);
            match synth.stream_with(&text, &opts) {
                Ok(stream) => {
                    let resampler = match self.resampler.take() {
                        Some((rid, r)) if rid == id => r,
                        _ => Resampler::new(self.playback().rate),
                    };
                    self.making = Some((id, stream, resampler));
                }
                Err(err) => {
                    eprintln!("island: voice: {err}");
                    self.jobs.pop_front();
                    (self.on_event)(Event::Failed(id));
                    return;
                }
            }
        }
        let Some((id, stream, resampler)) = self.making.as_mut() else { return };
        let id = *id;
        match stream.next() {
            Some(Ok(pcm)) => {
                let samples = resampler.run(&pcm);
                self.push(id, samples, false);
            }
            Some(Err(err)) => {
                eprintln!("island: voice: {err}");
                self.making = None;
                self.jobs.retain(|j| j.id != id);
                self.drop_reply(id);
                (self.on_event)(Event::Failed(id));
            }
            // This chunk is made; the resampler carries on into the reply's next.
            None => {
                if let Some((id, _, r)) = self.making.take() {
                    self.resampler = Some((id, r));
                }
            }
        }
    }

    fn push(&mut self, id: u64, samples: Vec<f32>, end: bool) {
        self.playback().pieces.push_back(Piece { id, samples, at: 0, end });
    }

    fn load(&mut self) -> Result<(), String> {
        let dir = dir().ok_or("no home folder")?;
        if !installed() {
            return Err("the voice model isn't downloaded".into());
        }
        // Its default of a thread per core is slower for one stream.
        xn::utils::set_num_threads(4);
        let synth = load(&dir.join("model")).map_err(|e| format!("could not load the voice: {e}"))?;
        self.synth = Some(synth);
        Ok(())
    }

    fn open_output(&mut self) -> Result<(), String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let device = cpal::default_host().default_output_device().ok_or("no sound output")?;
        let supported = device.default_output_config().map_err(|e| format!("no sound output: {e}"))?;
        let config = supported.config();
        let channels = config.channels as usize;
        {
            let mut p = self.playback();
            p.rate = config.sample_rate;
        }
        let playback = self.playback.clone();
        let level = self.level.clone();
        let on_event = self.on_event.clone();
        // One block's worth: the samples to play, read under the lock, then written out in the device's format.
        let fill = move |frames: usize| -> Vec<f32> {
            let mut events = Vec::new();
            let mut out = Vec::with_capacity(frames);
            let mut peak = 0f32;
            {
                let mut p = playback.lock().unwrap_or_else(|e| e.into_inner());
                for _ in 0..frames {
                    let s = p.next(&mut events).unwrap_or(0.);
                    peak = peak.max(s.abs());
                    out.push(s);
                }
            }
            level.store(peak.to_bits(), Ordering::Relaxed);
            for e in events {
                on_event(e);
            }
            out
        };
        self.lost.store(false, Ordering::Relaxed);
        let lost = self.lost.clone();
        let err = move |e: cpal::Error| {
            eprintln!("island: voice output: {e}");
            // A glitch or a reroute leaves the stream playing; anything else leaves it dead.
            if !matches!(e.kind(), cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::RealtimeDenied) {
                lost.store(true, Ordering::Relaxed);
            }
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    let samples = fill(data.len() / channels);
                    for (frame, s) in data.chunks_mut(channels).zip(samples) {
                        frame.fill(s);
                    }
                },
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                config,
                move |data: &mut [i16], _| {
                    let samples = fill(data.len() / channels);
                    for (frame, s) in data.chunks_mut(channels).zip(samples) {
                        frame.fill((s.clamp(-1., 1.) * i16::MAX as f32) as i16);
                    }
                },
                err,
                None,
            ),
            other => return Err(format!("no sound output for {other:?} samples")),
        }
        .map_err(|e| format!("no sound output: {e}"))?;
        stream.play().map_err(|e| format!("no sound output: {e}"))?;
        self.output = Some(stream);
        Ok(())
    }
}

/// The model from Settings' download, its voices with it, warmed on a word so
/// the first reply starts fast.
fn load(model: &Path) -> Result<ptts::synth::Synth, ptts::Error> {
    use ptts::checkpoint::{Checkpoint, ResolveOptions};
    let checkpoint = Checkpoint::resolve(model, ResolveOptions { quant: ptts::synth::Quant::Q80, weights: None })?;
    let mut synth = checkpoint.builder(ptts::preprocess::Lang::En).device(ptts::synth::DeviceKind::Cpu).build()?;
    checkpoint.register_voices(&mut synth);
    let voice = crate::prefs::get::<String>("phononVoice").filter(|v| synth.voices().contains(v)).unwrap_or_else(|| "default".into());
    // The first stream sets the model up and primes the voice, which the first reply would otherwise wait on.
    for piece in synth.stream_with("Hi.", &ptts::synth::SpeechOptions::default().voice(voice))? {
        piece?;
    }
    Ok(synth)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playback(rate: u32) -> Playback {
        Playback { rate, ..Default::default() }
    }

    #[test]
    fn a_reply_waits_to_be_primed_then_plays_through() {
        let mut p = playback(100);
        let mut events = Vec::new();
        p.pieces.push_back(Piece { id: 1, samples: vec![0.5; 10], at: 0, end: false });
        // 0.1s held of the 0.15 asked for, and no end yet: silence.
        assert_eq!(p.next(&mut events), None);
        p.pieces.push_back(Piece { id: 1, samples: vec![0.25; 10], at: 0, end: false });
        assert_eq!(p.next(&mut events), Some(0.5));
        assert!(matches!(events[..], [Event::Heard(1)]));
        p.pieces.push_back(Piece { id: 1, samples: Vec::new(), at: 0, end: true });
        let played: Vec<f32> = (0..19).filter_map(|_| p.next(&mut events)).collect();
        assert_eq!(played.len(), 19);
        assert_eq!(p.next(&mut events), None);
        assert!(matches!(events[..], [Event::Heard(1), Event::Done(1)]));
    }

    #[test]
    fn a_short_reply_plays_once_its_end_is_in() {
        let mut p = playback(1000);
        let mut events = Vec::new();
        p.pieces.push_back(Piece { id: 7, samples: vec![0.1; 3], at: 0, end: false });
        p.pieces.push_back(Piece { id: 7, samples: Vec::new(), at: 0, end: true });
        assert_eq!(p.next(&mut events), Some(0.1));
    }

    #[test]
    fn a_lost_output_fails_every_reply_once() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let mut w = Worker::new(rx, Arc::new(AtomicU32::new(0)), Arc::new(move |e| log.lock().unwrap().push(e)));
        {
            let mut p = w.playback();
            p.pieces.push_back(Piece { id: 1, samples: vec![0.1; 4], at: 0, end: false });
            p.pieces.push_back(Piece { id: 1, samples: vec![0.1; 4], at: 0, end: true });
            p.playing = Some(1);
        }
        w.jobs.push_back(Job { id: 2, voice: "zoey".into(), chunks: VecDeque::from(["Hi.".to_string()]) });
        w.lose_output();
        let failed: Vec<u64> = seen.lock().unwrap().iter().map(|e| match e { Event::Failed(id) => *id, _ => 0 }).collect();
        assert_eq!(failed, [1, 2]);
        assert!(w.playback().pieces.is_empty() && w.jobs.is_empty() && w.output.is_none());
    }

    #[test]
    fn paused_plays_nothing_and_loses_nothing() {
        let mut p = playback(10);
        let mut events = Vec::new();
        p.pieces.push_back(Piece { id: 1, samples: vec![1.; 4], at: 0, end: true });
        p.paused = true;
        assert_eq!(p.next(&mut events), None);
        p.paused = false;
        assert_eq!((0..4).filter_map(|_| p.next(&mut events)).count(), 4);
    }

    #[test]
    fn resampling_doubles_24k_and_carries_across_pieces() {
        let mut r = Resampler::new(48_000);
        let a = r.run(&[1.0, 1.0]);
        let b = r.run(&[0.0, 0.0]);
        assert_eq!(a.len() + b.len(), 8);
        // The join is the midpoint between the last of one piece and the first of the next.
        assert_eq!(b[0], 1.0);
        assert_eq!(b[1], 0.5);
    }

    #[test]
    fn a_held_send_speaks_for_the_turn_after_its_prompt() {
        let mut v = Voice::new(|_| {});
        v.arm("chat");
        assert_eq!(v.waiting_key(), Some("chat"));
        // A turn already running ends before the prompt lands: not the answer.
        assert!(!v.answered("chat"));
        v.landed("chat");
        assert!(v.answered("chat"));
        assert_eq!(v.waiting_key(), None);
    }

    #[test]
    fn a_reply_shows_its_bubble_once() {
        let mut v = Voice::new(|_| {});
        v.say("Hello there.", "bot", "chat", false, "zoey");
        assert_eq!(v.state(), State::Loading);
        let id = v.front().unwrap().id;
        assert!(v.event(Event::Heard(id)).is_some());
        assert_eq!(v.state(), State::Speaking);
        assert!(v.event(Event::Done(id)).is_none());
        assert_eq!(v.state(), State::Idle);
    }
}
