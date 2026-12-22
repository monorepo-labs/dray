//! Loading a model and running audio through it.
//!
//! The engine is [`transcribe-cpp`](https://github.com/handy-computer/transcribe.cpp)
//! — MIT, `Copyright (c) 2026 The transcribe.cpp authors`. Its own repository
//! and its own notice, published separately from the
//! [Handy](https://github.com/cjpais/Handy) app that made it; crediting it to
//! Handy names the wrong holder. It covers the whole GGUF family behind one
//! type, so Whisper,
//! Parakeet and Canary all load through the same call and this module needs no
//! per-architecture branch.
//!
//! **The backend is a build-time choice, not a runtime one.** `Cargo.toml`
//! turns the `metal` feature on for macOS and off elsewhere, so `Backend::Auto`
//! resolves to the GPU on Apple Silicon and to CPU on every other target.
//! Nothing here can change that, which is why there is no accelerator setting.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::sync::{Mutex, Notify};
use transcribe_cpp::{Feature, Model, ModelOptions, RunOptions, Session};

/// How long a loaded model outlives its last use.
///
/// Weights are hundreds of megabytes, and a reader who dictated once should
/// not carry them all day — but one dictating a sentence at a time must not
/// pay a load per press. Ten minutes is the gap between "still talking" and
/// "moved on".
pub const IDLE_UNLOAD: Duration = Duration::from_secs(10 * 60);

/// A loaded model, kept between dictations and dropped after [`IDLE_UNLOAD`].
///
/// Loading is seconds and hundreds of megabytes, so a session dropped after
/// every recording would put that cost on every press. The id rides along
/// because the reader can switch models in settings while one is loaded, and
/// the *only* way to notice is to compare against what was asked for.
///
/// Cloneable, so a press can spawn its load off a command that only borrows
/// the managed state.
#[derive(Clone)]
pub struct Engine {
    loaded: Arc<Mutex<Option<Loaded>>>,
    /// Bumped by every [`Engine::unload`], so a warm that started before one
    /// can tell its answer is stale. Without it a load begun at a press lands
    /// after a switch or a delete and installs a model the reader is done
    /// with — for a delete, one whose weights are no longer on disk.
    generation: Arc<AtomicU64>,
    /// Held for the length of a load, so concurrent callers queue behind one
    /// rather than each pulling several hundred megabytes off disk. Its own
    /// mutex and not `loaded`, because `unload` must stay instant while a load
    /// is running — a switch or delete cannot be made to wait for weights it
    /// is about to throw away.
    loading: Arc<Mutex<()>>,
    /// Bumped by every use. An idle sleeper captures it and unloads only if
    /// it is unchanged when it wakes, so a use inside the window defers the
    /// unload with nothing to cancel.
    uses: Arc<AtomicU64>,
    /// Times the idle clock ran out. What the test reads, since no weights
    /// load in CI and the slot is empty either way.
    idle_unloads: Arc<AtomicU64>,
    idle_after: Duration,
    /// Set while [`Engine::lend`] has the model out for a live stream. A load
    /// finding the slot empty then waits for [`Loan`] to end rather than
    /// reading the slot as unloaded and pulling a second copy off disk.
    lent: Arc<AtomicBool>,
    returned: Arc<Notify>,
}

/// The live stream's hold on the model. Dropping it, on any path, lets waiting
/// loads look again — so a worker that panics cannot strand them.
pub struct Loan {
    lent: Arc<AtomicBool>,
    returned: Arc<Notify>,
}

impl Drop for Loan {
    fn drop(&mut self) {
        self.lent.store(false, Ordering::SeqCst);
        self.returned.notify_waiters();
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::with_idle(IDLE_UNLOAD)
    }
}

struct Loaded {
    model_id: String,
    session: Session,
}

impl Engine {
    /// An engine that drops its model `idle_after` its last use. Tests shorten it.
    pub fn with_idle(idle_after: Duration) -> Self {
        Self {
            loaded: Default::default(),
            generation: Default::default(),
            loading: Default::default(),
            uses: Default::default(),
            idle_unloads: Default::default(),
            idle_after,
            lent: Default::default(),
            returned: Default::default(),
        }
    }

    /// Restarts the idle clock and schedules the unload it ends in.
    ///
    /// One sleeper per use rather than one re-armed timer: a stale sleeper
    /// wakes, sees the count moved on and exits, which is cheaper than any
    /// handle worth cancelling.
    fn touch(&self) {
        let epoch = self.uses.fetch_add(1, Ordering::SeqCst) + 1;
        let engine = self.clone();

        tokio::spawn(async move {
            tokio::time::sleep(engine.idle_after).await;
            engine.idle_unload(epoch).await;
        });
    }

    /// Drops the model if nothing has used the engine since `epoch`.
    ///
    /// The check and the clear happen under `loaded`, the lock every use takes
    /// after its `touch` — so a press landing at the ten-minute mark either
    /// moves the count before this reads it, or finds the slot already empty
    /// and loads. Checked first then cleared, the press could slip between.
    ///
    /// Not [`Engine::unload`]: that bumps `generation`, which is right for a
    /// reader switching models and wrong here. A transcribe that took its
    /// token a moment before the bump would refuse to load and bail with "the
    /// model changed", where an empty slot under a live token just reloads.
    async fn idle_unload(&self, epoch: u64) {
        // `loading` first, in `ensure_loaded`'s order. A load outrunning the
        // clock would otherwise see this clear an empty slot and exit, then
        // install with no sleeper left to drop it.
        let _loading = self.loading.lock().await;
        let mut guard = self.loaded.lock().await;

        if self.uses.load(Ordering::SeqCst) != epoch {
            return;
        }

        self.idle_unloads.fetch_add(1, Ordering::SeqCst);
        *guard = None;
    }

    /// Transcribes 16kHz mono audio, loading the model first if it is not
    /// already the one in hand.
    ///
    /// Everything native runs under one `Mutex` and on a blocking thread:
    /// `Session::run` is a synchronous C++ call that occupies a core for the
    /// length of the audio, and two of them at once on one model is what the
    /// crate's own per-model run lock exists to prevent.
    pub async fn transcribe(&self, model_id: &str, path: &Path, audio: Vec<f32>) -> Result<String> {
        // Silence still costs a full model load and run, and answers with
        // nothing or a hallucinated word — worth refusing before either.
        if audio.len() < super::vad::TARGET_RATE as usize / 4 {
            return Ok(String::new());
        }

        self.touch();
        self.ensure_loaded(self.token(), model_id, path).await?;

        let mut guard = self.loaded.lock().await;

        // Moved onto the blocking thread and handed back, rather than borrowed:
        // `Session::run` needs `&mut`, and the guard cannot cross into
        // `spawn_blocking` with it.
        //
        // Absent where an `unload` landed between the load and here, which is
        // the reader deleting or switching the model in that gap. Reported
        // rather than loaded again: they have said they are done with it.
        //
        // Read before it is taken, never `take().filter(..)` — that empties the
        // slot on the way past, so a stale call bailing here would evict the
        // model a live one just put in.
        if !Self::holds(&guard, model_id) {
            bail!("the transcription model changed while transcribing");
        }

        let mut loaded = guard.take().expect("checked above");

        let (loaded, result) = tokio::task::spawn_blocking(move || {
            let result = run_whole(&mut loaded.session, audio);
            (loaded, result)
        })
        .await
        .context("the transcription thread panicked")?;

        // Put the model back whatever the run did: a failed run leaves it
        // perfectly usable, and dropping it here would reload hundreds of
        // megabytes on the next press for nothing. A *panic* is the exception —
        // `?` above leaves the slot empty, which reloads.
        *guard = Some(loaded);

        result
    }

    /// Takes the model out of the slot for a live stream, loading it first.
    ///
    /// `None` for a model that cannot stream, which stays in the slot for the
    /// batch run at the stop — so this is also the warm every press starts.
    /// The slot is empty while lent, and any other load waits for the
    /// [`Loan`] to end — a retry mid-recording runs after the stop rather than
    /// beside a second copy. [`Engine::give_back`] puts it back.
    pub async fn lend(&self, token: u64, model_id: &str, path: &Path) -> Option<(Session, Loan)> {
        self.warm(token, model_id.to_string(), path.to_path_buf()).await;

        let mut guard = self.loaded.lock().await;
        let streams = guard
            .as_ref()
            .is_some_and(|l| l.model_id == model_id && l.session.model().capabilities().is_ok_and(|c| c.supports_streaming));
        if self.token() != token || !streams {
            return None;
        }
        // Under the slot's lock, which a load checks the flag under too.
        self.lent.store(true, Ordering::SeqCst);
        let loan = Loan { lent: Arc::clone(&self.lent), returned: Arc::clone(&self.returned) };
        guard.take().map(|l| (l.session, loan))
    }

    /// Returns a lent model, unless an `unload` since `token` said the reader
    /// is done with it.
    pub async fn give_back(&self, token: u64, model_id: &str, session: Session, loan: Loan) {
        let mut guard = self.loaded.lock().await;
        if self.token() == token && guard.is_none() {
            *guard = Some(Loaded { model_id: model_id.to_string(), session });
        }
        drop(guard);
        drop(loan);
        // A recording outlasting the idle window let its sleeper find an empty
        // slot and leave; this one drops the model it just put back.
        self.touch();
    }

    /// What [`Engine::warm`] must be handed to be allowed to install.
    ///
    /// Read *before* the caller does any awaiting, since anything it awaits
    /// first is a gap an `unload` can land in — after which this reads as the
    /// new generation and the stale warm is indistinguishable from a fresh one.
    pub fn token(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Loads the model now, so a dictation started this second doesn't pay for
    /// it when it ends.
    ///
    /// Called when recording starts: the reader is talking for that whole
    /// window, so the load usually lands before they press stop. The first
    /// dictation after [`IDLE_UNLOAD`] of quiet is the one that may wait.
    /// Failures are silent — the real transcribe loads again and reports for
    /// itself.
    pub async fn warm(&self, token: u64, model_id: String, path: PathBuf) {
        self.touch();
        if let Err(e) = self.ensure_loaded(token, &model_id, &path).await {
            eprintln!("could not warm the transcription model: {e:#}");
        }
    }

    /// Puts `model_id` in the slot unless it is already there, or an `unload`
    /// has made it unwanted since `token` was taken.
    ///
    /// One loader for both entry points, since the expensive part must happen
    /// once however many callers ask for it at the same moment — a press's
    /// warm still loading when a quick stop asks to transcribe is the ordinary
    /// case.
    async fn ensure_loaded(&self, token: u64, model_id: &str, path: &Path) -> Result<()> {
        loop {
            // Created before the check, so a return landing between the two
            // still wakes it.
            let returned = self.returned.notified();
            if Self::holds(&*self.loaded.lock().await, model_id) {
                return Ok(());
            }
            if !self.lent.load(Ordering::SeqCst) {
                break;
            }
            returned.await;
        }

        let _loading = self.loading.lock().await;

        // Re-checked: the load this queued behind is usually the very one it
        // was about to start.
        if Self::holds(&*self.loaded.lock().await, model_id) {
            return Ok(());
        }

        // Queuing on `loading` can take as long as a whole load, so the token
        // is judged here as well as at the install — a warm that went stale
        // while waiting must not pull several hundred megabytes off disk it
        // will then throw away.
        if self.token() != token {
            return Ok(());
        }

        // Run with `loaded` released, so `unload` stays instant. `loading` is
        // still held, which is what keeps this the only load in flight.
        let session = load(path).await?;

        let mut guard = self.loaded.lock().await;

        if self.token() == token {
            *guard = Some(Loaded {
                model_id: model_id.to_string(),
                session,
            });
        }

        Ok(())
    }

    /// Whether the slot holds this model. Takes the guard rather than the lock
    /// so a caller already holding it can ask without deadlocking itself.
    fn holds(slot: &Option<Loaded>, model_id: &str) -> bool {
        slot.as_ref().is_some_and(|l| l.model_id == model_id)
    }

    /// Drops the loaded model.
    ///
    /// Called when the reader deletes or switches models, so the weights on
    /// disk and the ones in memory cannot disagree — and so a delete actually
    /// frees the memory rather than only the file. The idle clock does not
    /// come through here — see [`Engine::idle_unload`] for why.
    pub async fn unload(&self) {
        // Before the lock, not after: a warm already waiting on it must see
        // the new generation and drop what it loaded rather than installing
        // it over the clear this is about to make.
        self.generation.fetch_add(1, Ordering::SeqCst);

        *self.loaded.lock().await = None;
    }
}

/// One run over a whole recording, pauses trimmed. Blocking.
///
/// Shared by [`Engine::transcribe`] and the live decoder's fallback, so a
/// stream that could not answer reads the audio exactly as the batch run does.
/// The trim happens here rather than at the stop, so the parked WAV stays the
/// whole recording and a retry trims it afresh.
///
/// A model that does not split long audio itself (Canary) is handed it in
/// [`super::vad::windows`]: given minutes at once it answers with a few
/// sentences and nothing to say the rest went.
pub(super) fn run_whole(session: &mut Session, audio: Vec<f32>) -> Result<String> {
    if audio.len() < super::vad::TARGET_RATE as usize / 4 {
        return Ok(String::new());
    }
    let audio = super::vad::trim_silence(audio);
    let runs = if session.model().supports(Feature::LongForm) {
        vec![0..audio.len()]
    } else {
        super::vad::windows(&audio)
    };
    let mut text = Vec::new();
    for run in runs {
        let words = session
            .run(&audio[run], &RunOptions::default())
            .context("transcription failed")?
            .text;
        let words = words.trim();
        if !words.is_empty() {
            text.push(words.to_string());
        }
    }
    Ok(text.join(" "))
}

async fn load(path: &Path) -> Result<Session> {
    let path = path.to_path_buf();

    tokio::task::spawn_blocking(move || {
        #[cfg(all(target_os = "linux", feature = "desktop"))]
        init_backends()?;
        let model = Model::load_with(&path, &ModelOptions::default())
            .context("could not load the transcription model")?;

        model.session().context("could not start a model session")
    })
    .await
    .context("the model loader panicked")?
}

/// Registers Linux's backend modules, from the bundle's directory where there
/// is one and from beside libtranscribe otherwise (build.rs puts them in both).
/// Once per process, since the native call cannot be retried, and before any
/// load, which is why it rides the load itself.
///
/// A missing Vulkan loader or driver is not an error here: that module fails to
/// register and the CPU module answers. Only a directory holding no usable
/// module at all is, and every dictation then says so.
#[cfg(all(target_os = "linux", feature = "desktop"))]
fn init_backends() -> Result<()> {
    static INIT: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    INIT.get_or_init(|| {
        match bundled_modules() {
            Some(dir) => transcribe_cpp::init_backends(dir),
            None => transcribe_cpp::init_backends_default(),
        }
        .map_err(|e| e.to_string())?;
        let devices: Vec<String> = transcribe_cpp::devices()
            .iter()
            .map(|d| format!("{} ({})", d.name, d.description))
            .collect();
        let devices = devices.join(", ");
        eprintln!("[transcription] compute devices: {devices}");
        Ok(())
    })
    .clone()
    .map_err(|e| anyhow::anyhow!("could not load the transcription backends: {e}"))
}

/// The bundle's module directory, build.rs's `BUNDLED_RPATH` from the binary.
/// Named outright because the default looks beside whichever libtranscribe
/// loaded, and in the AppImage that is linuxdeploy's own copy in `usr/lib`,
/// with no module beside it — measured: every dictation failed.
#[cfg(all(target_os = "linux", feature = "desktop"))]
fn bundled_modules() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("../lib/Dray/transcribe");
    dir.is_dir().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No model is downloaded in CI, so the reachable assertion is the guard
    /// ahead of the load: a tap on the mic button must cost nothing.
    #[tokio::test]
    async fn audio_shorter_than_a_quarter_second_is_not_transcribed() {
        let engine = Engine::default();
        let audio = vec![0.0; 1000];

        let text = engine
            .transcribe("whisper-small", Path::new("/nonexistent"), audio)
            .await
            .unwrap();

        assert!(text.is_empty());
    }

    /// A warm that cannot load must leave the engine exactly as it found it,
    /// since the transcribe behind it is the one that reports the failure.
    #[tokio::test]
    async fn a_failed_warm_loads_nothing_and_does_not_panic() {
        let engine = Engine::default();

        engine
            .warm(engine.token(), "whisper-small".into(), PathBuf::from("/nonexistent"))
            .await;

        assert!(engine.loaded.lock().await.is_none());
    }

    /// Two mutexes taken in one order by `ensure_loaded` and the other only by
    /// `unload`. A wrong order here hangs rather than failing, so the check is
    /// that concurrent callers all finish at all.
    #[tokio::test]
    async fn concurrent_warms_and_an_unload_do_not_deadlock() {
        let engine = Engine::default();

        let warms = (0..3).map(|_| {
            let engine = engine.clone();
            let token = engine.token();

            tokio::spawn(async move {
                engine
                    .warm(token, "whisper-small".into(), PathBuf::from("/nonexistent"))
                    .await;
            })
        });

        let all = futures_util::future::join_all(warms);
        engine.unload().await;

        for done in all.await {
            done.unwrap();
        }

        assert!(engine.loaded.lock().await.is_none());
    }

    /// The idle rule. A use inside the window must push the deadline out, not
    /// merely add a second one, and the idle path must leave the token alone
    /// — a bump there is what would make a fresh transcribe bail.
    #[tokio::test(start_paused = true)]
    async fn a_use_inside_the_idle_window_defers_the_unload() {
        let engine = Engine::with_idle(Duration::from_secs(100));
        let fired = || engine.idle_unloads.load(Ordering::SeqCst);
        let token = engine.token();

        engine.touch();
        // The sleeper reads the clock on its first poll, so it must run once
        // before the clock moves or its deadline lands 60s late.
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(60)).await;
        engine.touch();
        // The sleeper reads the clock on its first poll, so it must run once
        // before the clock moves or its deadline lands 60s late.
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(60)).await;
        // Auto-advance only fires once every woken task has run, which is
        // what lets the sleeper reach its unload before the assert.
        tokio::time::sleep(Duration::from_millis(1)).await;

        assert_eq!(fired(), 0, "first sleeper must see the second use");

        tokio::time::advance(Duration::from_secs(60)).await;
        // Auto-advance only fires once every woken task has run, which is
        // what lets the sleeper reach its unload before the assert.
        tokio::time::sleep(Duration::from_millis(1)).await;

        assert_eq!(fired(), 1, "idle engine must unload");
        assert_eq!(engine.token(), token, "idle unload must not move the token");
    }

    /// A lent model reads as an empty slot. A load must wait for the loan to
    /// end rather than pull a second copy off disk beside it.
    #[tokio::test]
    async fn a_load_waits_while_the_model_is_lent() {
        let engine = Engine::default();
        engine.lent.store(true, Ordering::SeqCst);
        let loan = Loan { lent: Arc::clone(&engine.lent), returned: Arc::clone(&engine.returned) };

        let waiting = engine.clone();
        let warm = tokio::spawn(async move {
            waiting.warm(waiting.token(), "whisper-small".into(), PathBuf::from("/nonexistent")).await;
        });

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!warm.is_finished(), "a load ran while the model was lent");

        drop(loan);
        tokio::time::timeout(Duration::from_secs(5), warm).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn unload_on_an_empty_engine_is_fine() {
        Engine::default().unload().await;
    }

    /// The rule a stale warm is rejected by. Only the counter is reachable
    /// with no weights on disk — a warm that cannot load never gets as far as
    /// the install this token guards.
    #[tokio::test]
    async fn unload_moves_the_token_a_warm_is_judged_against() {
        let engine = Engine::default();
        let before = engine.token();

        engine.unload().await;

        assert_ne!(engine.token(), before);
    }
}
