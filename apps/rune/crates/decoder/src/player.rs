//! A player, and the two threads behind it: one hears what the program says, the
//! other sends it on its way, feeds the sound and shows frames nobody draws.

use std::any::Any;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use rune::live::Wake;
use rune::native_surface::{Clock, Kind, NativeSurface, Pulled, Snapshot, SurfaceVideoSource, fold};
use rune::{AudioOutput, AudioOutputSpec, AudioOutputState, El, MediaSource, PlayerState, SurfaceFit, Waker};

use crate::program;
use crate::tape::Tape;
use crate::wire::{self, Frame, RATE, What};

/// How long the program may say nothing while it is owed work, and is not itself waiting for some.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
/// How often the sound is fed.
const TICK: Duration = Duration::from_millis(20);
/// Rune makes what draws a video as it meets the first, and draws nothing till then.
/// No word comes of it being there, so one at rest is drawn again meanwhile.
const WARMS: Duration = Duration::from_secs(5);
/// A window that draws it asks this often at least.
const DRAWN: Duration = Duration::from_millis(100);

static FIRST_DRAWN: OnceLock<Instant> = OnceLock::new();

/// A video, or a sound alone, decoded by the program. Its clones are one player,
/// which ends with the last of them.
#[derive(Clone)]
pub struct Player(Arc<Handle>);

struct Handle {
    film: Arc<Film>,
    surface: NativeSurface,
    source: MediaSource,
}

struct Film {
    inner: Mutex<Inner>,
    /// Rung for the working thread, and for one that waits for the player to open.
    bell: Condvar,
    /// The windows that draw it.
    wakes: Mutex<Vec<Weak<Wake>>>,
    waker: Mutex<Option<Waker>>,
    /// The generation last told of.
    told: AtomicU64,
}

struct Inner {
    tape: Tape,
    out: Option<AudioOutput>,
    muted: bool,
    gone: bool,
    /// When a window last asked for a frame.
    drawn: Option<Instant>,
    /// When the program was last heard, or `None` while it waits for a piece of the file.
    heard: Option<Instant>,
    frame: u64,
}

/// Opens `source` with its frame at `at` seconds up, or says why it can't. With
/// `plain` its frames have 8 bits a colour. It waits for the file as long as it is
/// `wanted`, so never on the UI's thread. A player starts muted.
pub fn open(source: MediaSource, at: f64, plain: bool, wanted: impl Fn() -> bool) -> Result<Player, String> {
    let (len, far) = match &source {
        MediaSource::File(path) => (path.metadata().map_err(|e| e.to_string())?.len(), false),
        MediaSource::Stream(stream) => (stream.len(), true),
        MediaSource::Url(_) => return Err("it is on the web".into()),
    };
    let mut child = program::start(len, far, plain).map_err(|e| format!("the decoder would not start: {e}"))?;
    let (Some(from), Some(to)) = (child.stdout.take(), child.stdin.take()) else {
        return Err("the decoder has no pipes".into());
    };
    let player = Player::over(source, at, from, to, Some(child));
    player.wait(wanted)?;
    Ok(player)
}

impl Player {
    /// A player of what is said on `from`, in answer to `to`.
    pub(crate) fn over(
        source: MediaSource,
        at: f64,
        from: impl Read + Send + 'static,
        to: impl Write + Send + 'static,
        child: Option<Child>,
    ) -> Player {
        let film = Arc::new(Film {
            inner: Mutex::new(Inner {
                tape: Tape::new(at),
                out: None,
                muted: true,
                gone: false,
                drawn: None,
                heard: Some(Instant::now()),
                frame: 0,
            }),
            bell: Condvar::new(),
            wakes: Mutex::default(),
            waker: Mutex::default(),
            told: AtomicU64::new(0),
        });
        let surface = NativeSurface::with_video_source(film.clone());
        let to = Arc::new(Mutex::new(to));
        let (heard, file, answer) = (film.clone(), source.clone(), to.clone());
        thread::spawn(move || {
            if let Err(e) = heard.listen(&mut BufReader::new(from), &answer, file) {
                heard.fail(e.to_string());
            }
        });
        let (works, shows) = (film.clone(), surface.clone());
        thread::spawn(move || {
            if let Err(e) = works.work(&shows, &to) {
                // One that gave up says why before its pipe breaks.
                if e.kind() == io::ErrorKind::BrokenPipe {
                    works.hears_out();
                }
                works.fail(e.to_string());
            }
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
        Player(Arc::new(Handle { film, surface, source }))
    }

    /// Waits until it has opened, and its first frame is up.
    pub(crate) fn wait(&self, wanted: impl Fn() -> bool) -> Result<(), String> {
        let film = &self.0.film;
        let mut inner = film.lock();
        while !inner.tape.is_settled() {
            if !wanted() {
                return Err("it is not wanted any more".into());
            }
            let woken = film.bell.wait_timeout(inner, DRAWN);
            inner = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        match inner.tape.state() {
            PlayerState::Failed(why) => Err(why),
            _ => {
                let frame = inner.tape.due(Instant::now(), 0);
                inner.show(&self.0.surface, frame);
                Ok(())
            }
        }
    }

    /// Whether both are handles on one player.
    pub fn is(&self, other: &Player) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The file it was opened on.
    pub fn source(&self) -> &MediaSource {
        &self.0.source
    }

    /// What its picture is drawn on.
    pub fn surface(&self) -> &NativeSurface {
        &self.0.surface
    }

    /// `e` with its picture in it.
    pub fn show(&self, e: El, fit: SurfaceFit) -> El {
        e.native_surface(&self.0.surface, fit)
    }

    /// Plays on, or from the beginning once it has ended.
    pub fn play(&self) {
        self.edit(|inner| inner.tape.play());
    }

    /// Stops where it is, its sound at once.
    pub fn pause(&self) {
        self.edit(|inner| {
            if let Some(out) = &inner.out {
                out.pause();
            }
            let heard = inner.samples();
            inner.tape.pause(Instant::now(), heard);
        });
    }

    /// To the frame at `to` seconds. One that plays plays on.
    pub fn seek(&self, to: f64) {
        self.edit(|inner| inner.tape.seek(to, true));
    }

    /// To the key frame before `to`, which is there sooner, as a bar is dragged.
    pub fn seek_fast(&self, to: f64) {
        self.edit(|inner| inner.tape.seek(to, false));
    }

    /// Where it is in its life. A failed one says why.
    pub fn state(&self) -> PlayerState {
        self.0.film.lock().tape.state()
    }

    /// Whether it was told to play and has not ended.
    pub fn is_playing(&self) -> bool {
        self.0.film.lock().tape.is_playing()
    }

    /// Whether it is on its way to where it was last sent.
    pub fn is_seeking(&self) -> bool {
        self.0.film.lock().tape.is_seeking()
    }

    /// Seconds in.
    pub fn time(&self) -> f64 {
        let inner = self.0.film.lock();
        inner.tape.time(Instant::now(), inner.samples())
    }

    /// Its length in seconds, or none where its file says none.
    pub fn duration(&self) -> Option<f64> {
        self.0.film.lock().tape.length()
    }

    /// Its size upright, or none for a sound.
    pub fn natural_size(&self) -> Option<(u32, u32)> {
        self.0.film.lock().tape.size()
    }

    /// Whether it has a sound this can play, or none before it is open.
    pub fn has_sound(&self) -> Option<bool> {
        self.0.film.lock().tape.has_sound()
    }

    /// Whether it opened and is a sound alone.
    pub fn is_audio(&self) -> bool {
        let inner = self.0.film.lock();
        inner.tape.has_sound() == Some(true) && inner.tape.size().is_none()
    }

    /// Whether its sound is off.
    pub fn muted(&self) -> bool {
        self.0.film.lock().muted
    }

    /// Turns its sound off, or on again. Its time goes on either way.
    pub fn set_muted(&self, muted: bool) {
        let mut inner = self.0.film.lock();
        inner.muted = muted;
        if let Some(out) = &inner.out {
            out.set_muted(muted);
        }
    }

    /// Called, from any thread, as its state changes, and once now.
    pub fn set_waker(&self, waker: Waker) {
        *lock(&self.0.film.waker) = Some(waker.clone());
        waker();
    }

    fn edit(&self, change: impl FnOnce(&mut Inner)) {
        change(&mut self.0.film.lock());
        self.0.film.settle();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.film.lock().gone = true;
        self.film.bell.notify_all();
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Inner {
    /// Samples heard since the last seek.
    fn samples(&self) -> u64 {
        self.out.as_ref().map_or(0, AudioOutput::heard_frames)
    }

    fn show(&mut self, surface: &NativeSurface, frame: Option<Frame>) -> bool {
        let Some(frame) = frame else { return false };
        self.frame += 1;
        if let Err(e) = surface.push_bytes_oriented(frame.bytes, self.frame, frame.orient) {
            log::warn!("a frame can't be shown: {e}");
        }
        true
    }

    /// Plays the sound that is here, and hears where that is.
    fn keep(&mut self, now: Instant) {
        if let Some(out) = &self.out {
            if let AudioOutputState::DeviceLost(why) = out.state() {
                log::warn!("the sound has nowhere to go: {why}");
                let heard = out.heard_frames();
                self.out = None;
                self.tape.deafen(now, heard);
            } else {
                self.tape.feed(|samples| out.push_f32(samples).unwrap_or(0) * 2);
                match self.tape.sounds() {
                    true if !out.is_playing() => out.play(),
                    false if out.is_playing() => out.pause(),
                    _ => {}
                }
            }
        }
        let heard = self.samples();
        self.tape.keep(now, heard);
    }
}

impl Film {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    fn fail(&self, why: String) {
        let mut inner = self.lock();
        if !inner.gone {
            inner.tape.fail(why);
        }
        drop(inner);
        self.settle();
    }

    /// Gives the program's last words a moment to be heard.
    fn hears_out(&self) {
        let until = Instant::now() + Duration::from_secs(1);
        let mut inner = self.lock();
        while !inner.tape.has_failed() && Instant::now() < until {
            inner = self
                .bell
                .wait_timeout(inner, DRAWN)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Tells whoever waits that something changed, and the app where a view may show it.
    fn settle(&self) {
        self.bell.notify_all();
        let generation = self.lock().tape.generation;
        if self.told.swap(generation, Ordering::AcqRel) == generation {
            return;
        }
        let waker = lock(&self.waker).clone();
        if let Some(waker) = waker {
            waker();
        }
        self.redraw();
    }

    fn redraw(&self) {
        let wakes: Vec<_> = lock(&self.wakes).iter().filter_map(Weak::upgrade).collect();
        wakes.iter().for_each(|wake| wake.notify());
    }

    /// Hears the program until it ends, and hands it what it asks for of the file.
    fn listen(&self, from: &mut impl Read, to: &Mutex<impl Write>, source: MediaSource) -> io::Result<()> {
        let mut file = match &source {
            MediaSource::File(path) => Some(File::open(path)?),
            _ => None,
        };
        loop {
            let said = wire::hear(from)?;
            let mut inner = self.lock();
            if inner.gone {
                return Ok(());
            }
            match said.what {
                What::Read { at, len } => {
                    inner.heard = None;
                    drop(inner);
                    let mut piece = vec![0; len];
                    let read = match (&mut file, &source) {
                        (Some(file), _) => file.seek(SeekFrom::Start(at)).and_then(|_| file.read(&mut piece)),
                        (None, MediaSource::Stream(stream)) => stream.read_at(at, &mut piece),
                        (None, _) => Err(io::ErrorKind::Unsupported.into()),
                    };
                    if let Err(e) = &read {
                        log::warn!("a piece of a video can't be read: {e}");
                    }
                    let broken = read.is_err();
                    let got = read.unwrap_or(0).min(len);
                    self.lock().heard = Some(Instant::now());
                    wire::give(&mut *lock(to), &piece[..got], broken)?;
                }
                What::Word(word) => {
                    inner.heard = Some(Instant::now());
                    log::info!("decoder: {word}");
                }
                what => {
                    inner.heard = Some(Instant::now());
                    if inner.tape.take_in(said.serial, what)
                        && let Some(out) = &inner.out
                    {
                        out.flush();
                    }
                    drop(inner);
                    self.settle();
                }
            }
        }
    }

    /// Keeps the player going until it is let go of or fails.
    fn work(&self, surface: &NativeSurface, to: &Mutex<impl Write>) -> io::Result<()> {
        let mut inner = self.lock();
        loop {
            let now = Instant::now();
            if inner.gone || inner.tape.has_failed() {
                return Ok(());
            }
            if inner.tape.is_owed() && inner.heard.is_some_and(|at| now.duration_since(at) > PATIENCE) {
                return Err(io::Error::other("the decoder stopped answering"));
            }
            if let Some(seek) = inner.tape.next_seek() {
                if let Some(out) = &inner.out {
                    out.pause();
                    out.flush();
                }
                inner.heard = Some(now);
                drop(inner);
                wire::ask(&mut *lock(to), &seek)?;
                inner = self.lock();
                continue;
            }
            if inner.tape.sounds() && inner.out.is_none() {
                let spec = AudioOutputSpec::new(rune::SampleFormat::F32, RATE, 2)
                    .buffer_duration(Duration::from_millis(500))
                    .app_name("Dray")
                    .stream_name("Video");
                drop(inner);
                // A device takes a while to open.
                let out = AudioOutput::open(spec);
                inner = self.lock();
                match out {
                    Ok(out) => {
                        out.set_muted(inner.muted);
                        inner.out = Some(out);
                    }
                    Err(e) => {
                        log::warn!("the sound has nowhere to go: {e}");
                        inner.tape.deafen(now, 0);
                    }
                }
                continue;
            }
            inner.keep(now);
            let drawn = inner.drawn.is_some_and(|at| now.duration_since(at) < DRAWN);
            let heard = inner.samples();
            // Its window shows it in step with the screen, as long as it asks.
            if !(drawn && inner.tape.is_playing()) {
                let frame = inner.tape.due(now, heard);
                if inner.show(surface, frame) {
                    self.redraw();
                }
            }
            // Read before it asks for more: what was owed nothing starts its wait here.
            let owed = inner.tape.is_owed();
            if let Some(want) = inner.tape.next_want() {
                if !owed {
                    inner.heard = Some(now);
                }
                drop(inner);
                wire::ask(&mut *lock(to), &want)?;
                inner = self.lock();
                continue;
            }
            let generation = inner.tape.generation;
            if self.told.load(Ordering::Acquire) != generation {
                drop(inner);
                self.settle();
                inner = self.lock();
                continue;
            }
            let next = inner.tape.next_due(now, heard).filter(|_| !drawn);
            let wait = if inner.tape.is_playing() {
                next.unwrap_or(TICK).clamp(Duration::from_millis(1), TICK)
            } else if inner.tape.is_owed() {
                PATIENCE / 4
            } else {
                Duration::from_secs(3600)
            };
            let woken = self.bell.wait_timeout(inner, wait);
            inner = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl SurfaceVideoSource for Film {
    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn pull(self: Arc<Self>, surface: &NativeSurface, clock: Clock, wake: &Arc<Wake>, _: Option<(u32, u32)>) -> Pulled {
        let mut wakes = lock(&self.wakes);
        wakes.retain(|w| w.strong_count() > 0);
        if !wakes.iter().any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(wake))) {
            wakes.push(Arc::downgrade(wake));
        }
        drop(wakes);
        let now = Instant::now();
        let at = match clock {
            Clock::Display(at) => at,
            Clock::Virtual(_) => now,
        };
        let mut inner = self.lock();
        inner.drawn = Some(now);
        let heard = inner.samples();
        // The frame that will be due once this one is on the screen.
        let frame = inner.tape.due(at, heard);
        if inner.show(surface, frame) {
            self.bell.notify_all();
        }
        let (tape, next) = (&inner.tape, inner.tape.next_due(now, heard));
        let warms = FIRST_DRAWN.get_or_init(|| now).elapsed() < WARMS;
        let next = next.or(warms.then_some(DRAWN));
        Pulled {
            active: tape.size().is_some() && (tape.is_playing() || tape.is_seeking() || warms),
            generation: tape.generation,
            due: Some(now + next.unwrap_or(TICK)),
            decode: Duration::ZERO,
        }
    }

    fn fold_unpulled(&self, signature: u64, surface_key: usize) -> u64 {
        fold(signature, self.lock().tape.generation, surface_key)
    }

    fn snapshot(&self) -> Snapshot {
        let inner = self.lock();
        let size = inner.tape.size();
        Snapshot {
            kind: if size.is_some() { Kind::Video } else { Kind::Audio },
            state: inner.tape.state(),
            time: inner.tape.time(Instant::now(), inner.samples()),
            duration: inner.tape.length(),
            size,
            rate: 1.0,
            looping: false,
            muted: inner.muted,
        }
    }

    #[cfg(target_os = "linux")]
    fn note_surface_submitted(&self, _: u64) {}
}

#[cfg(test)]
#[path = "tests/player.rs"]
mod tests;
