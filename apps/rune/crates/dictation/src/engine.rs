//! The microphone and the model, in the app's own process.
//!
//! The capture, the live decode, the model and the parked recordings are the
//! desktop's own files, compiled here by path: `dray_core` leaves the first two
//! out of a build with no Tauri, and the last two keep to themselves what the
//! first two call. What follows them is `transcription/recorder.rs` and
//! `transcribe_audio` again, for the window alone and with no Tauri: the Island
//! is not served from here.
//!
//! The skips keep `cargo fmt` here from rewriting the desktop's files.

#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/audio.rs"]
pub mod audio;
#[allow(clippy::all, clippy::module_inception)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/engine.rs"]
mod engine;
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/live.rs"]
mod live;
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/recordings.rs"]
pub(crate) mod recordings;
#[allow(dead_code, clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/vad.rs"]
mod vad;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use dray_core::sink::Sink;
use dray_core::transcription as core;
// `audio.rs` re-exports it from here.
pub use dray_core::transcription::InputDevice;
use dray_core::transcription::{catalog, download, Heard, TranscribeOutcome};
use dray_core::{analytics, settings};
use serde::Serialize;
use tokio::runtime::Runtime;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use ui_base::cloud::LOCAL;
use ui_base::{json, Reply, Value, Work};

use crate::away::{self, Core};
use audio::Recording;
use live::Live;

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("dictation")
        .enable_all()
        .build()
        .expect("could not start dictation's runtime")
});

/// Runs `task` beside the window. The desktop's files call it as Tauri's.
pub fn spawn<F>(task: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    RUNTIME.spawn(task)
}

type Listener = Box<dyn Fn(String, Value) + Send + Sync>;
static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Who hears this process's own `transcription_download_progress`.
pub(crate) fn listen(heard: impl Fn(String, Value) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(heard));
}

fn sink() -> Sink {
    Sink::new(|name, payload| {
        if let Some(heard) = LISTENER.get() {
            heard(name.to_string(), payload);
        }
    })
}

/// The one model in memory.
fn model() -> &'static engine::Engine {
    static ENGINE: LazyLock<engine::Engine> = LazyLock::new(engine::Engine::default);
    &ENGINE
}

#[derive(Default)]
struct Recorder {
    recording: Mutex<Option<Recording>>,
    /// The recording's live decode, beside it for its whole life.
    live: Mutex<Option<Live>>,
    /// The server the open recording goes to, pinned at its start: a pick
    /// changed mid-sentence must not send the words somewhere else.
    remote: Mutex<Option<String>>,
    /// What [`close_for_sleep`] made of a recording it closed, waiting for the stop.
    interrupted: Mutex<Option<JoinHandle<TranscribeOutcome>>>,
}

static RECORDER: LazyLock<Recorder> = LazyLock::new(Recorder::default);

/// Bumped by each sleep, so a start that was opening the microphone as the
/// machine went down drops it rather than holding it through the sleep.
static SLEEPS: AtomicU64 = AtomicU64::new(0);

/// What went to sleep, in the sentences that say so.
const MACHINE: &str = if cfg!(target_os = "macos") {
    "the Mac"
} else {
    "the computer"
};

/// How long the mute waits after the microphone opens, so the start tone is heard.
const START_TONE: Duration = Duration::from_millis(700);

/// Why a press could not start recording.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum StartRefusal {
    NeedsModel,
    NeedsPermission,
}

/// The commands [`answer`] knows, which no server is ever asked.
const COMMANDS: [&str; 13] = [
    "start_transcription",
    "stop_transcription",
    "cancel_transcription",
    "retry_transcription",
    "discard_recording",
    "transcription_status",
    "download_transcription_model",
    "cancel_transcription_download",
    "delete_transcription_model",
    "select_transcription_model",
    "select_transcription_device",
    "set_transcription_mute",
    "set_transcribe_on",
];

/// [`answer`], for a part that asks through `App::call`. `None` for any other command.
pub fn work(cmd: &str, args: &Value) -> Option<Work> {
    let (cmd, args) = (*COMMANDS.iter().find(|c| **c == cmd)?, args.clone());
    Some(Box::new(move || RUNTIME.block_on(answer(cmd, args))))
}

/// Answers one of the app's own dictation commands, with the names, arguments
/// and replies the React app's `invoke` gives them.
pub async fn answer(cmd: &str, args: Value) -> Reply {
    fn reply(done: Result<impl Serialize, String>) -> Reply {
        done.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
            .map_err(Value::String)
    }
    let text = |key: &str| args[key].as_str().map(str::to_string);
    let named = |key: &str| text(key).ok_or_else(|| format!("{cmd} wants `{key}`"));
    match cmd {
        "start_transcription" => reply(open().await),
        "stop_transcription" => reply(finish().await),
        "cancel_transcription" => {
            cancel().await;
            reply(Ok(()))
        }
        "retry_transcription" => match named("path") {
            Ok(path) => reply(retry(path).await),
            Err(e) => Err(Value::String(e)),
        },
        "discard_recording" => match named("path") {
            Ok(path) => reply(
                recordings::discard_named(Path::new(&path))
                    .await
                    .map_err(|e| format!("{e:#}")),
            ),
            Err(e) => Err(Value::String(e)),
        },
        "transcription_status" => reply(status().await),
        "download_transcription_model" => match named("modelId") {
            Ok(id) => reply(core::download_transcription_model(sink(), id).await),
            Err(e) => Err(Value::String(e)),
        },
        "cancel_transcription_download" => match named("modelId") {
            Ok(id) => reply(core::cancel_transcription_download(id).await),
            Err(e) => Err(Value::String(e)),
        },
        "delete_transcription_model" => match named("modelId") {
            Ok(id) => {
                // Before the file goes, or the copy in memory keeps on transcribing.
                model().unload().await;
                reply(core::delete_transcription_model(id).await)
            }
            Err(e) => Err(Value::String(e)),
        },
        "select_transcription_model" => {
            model().unload().await;
            reply(core::select_transcription_model(text("modelId")).await)
        }
        "select_transcription_device" => reply(set(|t| t.device = text("device")).await),
        "set_transcription_mute" => reply(set(|t| t.mute_while_recording = args["mute"] == true).await),
        "set_transcribe_on" => reply(set(|t| t.server = text("server").filter(|s| s != LOCAL)).await),
        _ => Err(json!(format!("unknown command `{cmd}`"))),
    }
}

async fn set(edit: impl FnOnce(&mut settings::TranscriptionSettings)) -> Result<(), String> {
    settings::update(|next| edit(&mut next.transcription))
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

/// The core's own answer, with the microphones a build with no Tauri leaves out.
async fn status() -> Result<core::TranscriptionStatus, String> {
    let mut status = core::transcription_status().await?;
    status.devices = tokio::task::spawn_blocking(|| audio::list_input_devices().unwrap_or_default())
        .await
        .unwrap_or_default();
    Ok(status)
}

/// The loudest sample since this was last asked, 0–1. `0` while nothing records.
pub fn peak() -> f32 {
    let Ok(recording) = RECORDER.recording.try_lock() else {
        return 0.0;
    };
    recording.as_ref().map_or(0.0, |r| r.level())
}

/// Deletes recordings nobody came back for.
pub(crate) async fn prune() {
    recordings::prune().await;
}

/// The picked model, where it is also on disk.
async fn ready_model() -> Option<&'static catalog::TranscriptionModel> {
    let model = catalog::find(&settings::read().await.transcription.model?)?;
    download::is_installed(model).await.then_some(model)
}

/// The server "Transcribe on" names, or `None` for this machine.
async fn picked_server() -> Option<String> {
    away::reachable(&Core, settings::read().await.transcription.server)
}

async fn open() -> Result<Option<StartRefusal>, String> {
    let sleeps = SLEEPS.load(SeqCst);
    *RECORDER.interrupted.lock().await = None;
    let remote = picked_server().await;
    // Before the microphone opens, so a missing model sends the reader to
    // Settings rather than after a sentence spoken for nothing.
    let picked = match &remote {
        Some(server) => {
            if away::ready(&Core, server).await? == Some(false) {
                return Ok(Some(StartRefusal::NeedsModel));
            }
            None
        }
        None => {
            if let Some(message) = core::unsupported() {
                return Err(message);
            }
            let Some(picked) = ready_model().await else {
                return Ok(Some(StartRefusal::NeedsModel));
            };
            Some(picked)
        }
    };
    if !crate::sleep::microphone_permitted().await {
        return Ok(Some(StartRefusal::NeedsPermission));
    }
    let stored = settings::read().await.transcription;
    let recording = Recording::start(stored.device.as_deref()).map_err(|e| format!("{e:#}"))?;
    // The load starts here and runs under the reader's own talking. A recording
    // for a server loads nothing: its model is there.
    let live = picked.map(|picked| Live::start(model().clone(), picked, recording.tap()));

    let mut slot = RECORDER.recording.lock().await;
    // Under the lock [`close_for_sleep`] takes after counting the sleep, so one
    // landing during the open is either seen here or finds this recording there.
    if SLEEPS.load(SeqCst) != sleeps {
        let machine = if cfg!(target_os = "macos") {
            "The Mac"
        } else {
            "The computer"
        };
        return Err(format!("{machine} went to sleep."));
    }
    *slot = Some(recording);
    *RECORDER.live.lock().await = live;
    *RECORDER.remote.lock().await = remote;
    // Armed before the slot opens: a stop taking the recording then voids this
    // ticket, where armed later it would mute a machine already done recording.
    let ticket = stored.mute_while_recording.then(audio::arm_mute);
    drop(slot);

    if let Some(ticket) = ticket {
        spawn(async move {
            tokio::time::sleep(START_TONE).await;
            let _ = tokio::task::spawn_blocking(move || audio::mute_other_audio(ticket)).await;
        });
    }
    Ok(None)
}

async fn finish() -> Result<TranscribeOutcome, String> {
    let interrupted = RECORDER.interrupted.lock().await.take();
    if let Some(interrupted) = interrupted {
        return Ok(interrupted.await.unwrap_or_else(|e| TranscribeOutcome::Failed {
            message: format!("{MACHINE} went to sleep, and the recording was lost: {e}"),
            audio_path: None,
        }));
    }
    let recording = RECORDER.recording.lock().await.take();
    let live = RECORDER.live.lock().await.take();
    let remote = RECORDER.remote.lock().await.take();
    let Some(recording) = recording else {
        // A stop arriving twice must not leave the speakers off.
        restore().await;
        return Ok(TranscribeOutcome::Empty);
    };

    let captured = recording.finish().map_err(|e| e.to_string());
    // As the microphone closes, not once the model has finished.
    restore().await;
    let (audio, unpulled) = captured?;
    let Some(audio) = audio else {
        return Ok(TranscribeOutcome::NoAudio);
    };

    // Sent before the save, so the worker finalizes while the file is written.
    let heard = live.map(|live| live.finish(unpulled));
    // Parked before the model runs, so a failed run never costs the words.
    let saved = match recordings::save(&audio).await {
        Ok(path) => Some(path),
        Err(e) => {
            log::warn!("could not park a recording: {e:#}");
            None
        }
    };
    let heard = match heard {
        Some(pending) => pending.heard().await,
        None => None,
    };
    Ok(words_of(remote, audio, saved, heard).await)
}

async fn retry(path: String) -> Result<TranscribeOutcome, String> {
    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;
    Ok(words_of(picked_server().await, audio, Some(path), None).await)
}

/// Where a parked recording's words come from: the server it was pinned to, else
/// this machine's model.
async fn words_of(
    remote: Option<String>,
    audio: Vec<f32>,
    saved: Option<PathBuf>,
    heard: Option<Heard>,
) -> TranscribeOutcome {
    match remote {
        Some(server) => away::transcribe(&Core, &server, saved.as_deref()).await,
        None => transcribe(audio, saved, heard).await,
    }
}

async fn cancel() {
    RECORDER.recording.lock().await.take();
    RECORDER.live.lock().await.take();
    RECORDER.remote.lock().await.take();
    restore().await;
}

/// Runs the model over parked audio. Words keep their file until the draft they
/// landed in is sent or emptied; an empty answer is a verdict, so its file goes.
async fn transcribe(audio: Vec<f32>, saved: Option<PathBuf>, heard: Option<Heard>) -> TranscribeOutcome {
    let kept = || saved.as_ref().map(|p| p.to_string_lossy().into_owned());
    if let Some(message) = core::unsupported() {
        return TranscribeOutcome::Failed {
            message,
            audio_path: kept(),
        };
    }
    // Read after recording: the model that runs is the one picked now.
    let Some(picked) = ready_model().await else {
        return TranscribeOutcome::NeedsModel { audio_path: kept() };
    };
    let run = async {
        if let Some(heard) = heard.filter(|h| h.model_id == picked.id) {
            return heard.text;
        }
        let path = download::model_path(picked).await?;
        model().transcribe(picked.id, &path, audio).await
    };
    match run.await {
        Ok(text) if text.is_empty() => {
            if let Some(path) = &saved {
                recordings::discard(path).await;
            }
            TranscribeOutcome::Empty
        }
        Ok(text) => {
            analytics::track(
                "feature_used",
                json!({ "feature": "dictation", "model": picked.id, "via": "app" }),
            );
            match kept() {
                Some(audio_path) => TranscribeOutcome::TextKept { text, audio_path },
                None => TranscribeOutcome::Text(text),
            }
        }
        Err(e) => TranscribeOutcome::Failed {
            message: format!("{e:#}"),
            audio_path: kept(),
        },
    }
}

/// Closes the recording as the machine goes to sleep, and parks what was said.
/// `parked` runs once the outcome is there for the stop to take.
///
/// A recording held open across sleeps once kept the built-in mic for thirteen
/// hours and took the Mac's audio daemon down with it (#582).
pub(crate) fn close_for_sleep(parked: impl FnOnce() + Send + 'static) {
    // The one word of a sleep there is, and a phone should hear from now on.
    dray_core::presence::going_to_sleep();
    // Counted before the lock, so a start between its open and its store either
    // sees the count or leaves its recording here to be taken.
    SLEEPS.fetch_add(1, SeqCst);
    let Some(recording) = RECORDER.recording.blocking_lock().take() else {
        return;
    };
    let tap = recording.close();
    let live = RECORDER.live.blocking_lock().take();
    // Held while the task is spawned, so the stop it prompts cannot look first.
    let mut slot = RECORDER.interrupted.blocking_lock();
    *slot = Some(spawn(async move {
        drop(live);
        restore().await;
        let failed = |message: String, audio_path| TranscribeOutcome::Failed { message, audio_path };
        let outcome = match tokio::task::spawn_blocking(move || tap.take()).await {
            Ok(Ok((Some(audio), _))) => {
                let saved = recordings::save(&audio).await.ok();
                failed(
                    format!("{MACHINE} went to sleep"),
                    saved.map(|p| p.to_string_lossy().into_owned()),
                )
            }
            Ok(Ok((None, _))) => TranscribeOutcome::NoAudio,
            _ => failed(format!("{MACHINE} went to sleep, and the recording was lost"), None),
        };
        parked();
        outcome
    }));
}

async fn restore() {
    let _ = tokio::task::spawn_blocking(audio::restore_other_audio).await;
}
