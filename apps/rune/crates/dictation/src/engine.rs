//! The microphone and the model, in the app's own process.
//!
//! The capture, the live decode, the model and the parked recordings are the
//! desktop's own files, compiled here by path: `dray_core` leaves the first two
//! out of a build with no Tauri, and the last two keep to themselves what the
//! first two call. What follows them is `transcription/recorder.rs` and
//! `transcribe_audio` again with no Tauri, for the window and, through
//! [`answer_host`], for Dray Island.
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
#[allow(clippy::all)]
#[rustfmt::skip]
#[path = "../../../../desktop/src-tauri/src/transcription/session.rs"]
mod session;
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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use dray_core::sink::Sink;
use dray_core::transcription as core;
// `audio.rs` re-exports it from here.
use dray_core::transcription::catalog::Choice;
pub use dray_core::transcription::InputDevice;
/// What a server asks its app of dictation, for [`answer_host`].
pub use dray_core::transcription::HOSTED;
use dray_core::transcription::{catalog, download, Heard, TranscribeOutcome};
use dray_core::{analytics, settings};
use serde::Serialize;
use tokio::runtime::Runtime;
use tokio::sync::{watch, Mutex, MutexGuard};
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
    /// What [`close_for_sleep`] made of a recording it closed, waiting for that
    /// client's stop. One each, so a later sleep under the other cannot overwrite it.
    interrupted: [Mutex<Option<JoinHandle<TranscribeOutcome>>>; 2],
    /// Held by a start from its ownership check to its open.
    starting: Mutex<()>,
}

/// Who a recording is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Client {
    Window,
    Island,
}

impl Client {
    /// As analytics names it.
    fn via(self) -> &'static str {
        match self {
            Client::Window => "app",
            Client::Island => "island",
        }
    }
}

/// Whether the recorder holds the Island's recording rather than the window's.
/// There is one recorder and two clients, so neither may stop or read the other's.
static HOST_OWNS: AtomicBool = AtomicBool::new(false);

static RECORDER: LazyLock<Recorder> = LazyLock::new(Recorder::default);

/// Bumped by each sleep, so a start that was opening the microphone as the
/// machine went down drops it rather than holding it through the sleep.
static SLEEPS: AtomicU64 = AtomicU64::new(0);

/// Told of each cancel for the Island, so a start of its still waiting on
/// another machine stops there and opens no microphone.
static GIVEN_UP: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::channel(()).0);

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
const COMMANDS: [&str; 14] = [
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
    "select_transcription_language",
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
        "start_transcription" => {
            let _starting = RECORDER.starting.lock().await;
            // The Island would go on drawing a recording moved out from under it.
            if HOST_OWNS.load(SeqCst) && RECORDER.recording.lock().await.is_some() {
                return Err(json!("The Island is dictating. Stop it there first."));
            }
            reply(open(Client::Window, None).await)
        }
        "stop_transcription" => reply(finish(Client::Window).await),
        "cancel_transcription" => {
            cancel(RECORDER.recording.lock().await).await;
            reply(Ok(()))
        }
        "retry_transcription" => match named("path") {
            Ok(path) => reply(retry(path, Client::Window).await),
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
        "select_transcription_language" => match named("language") {
            Ok(language) => {
                model().unload().await;
                reply(core::select_transcription_language(language).await)
            }
            Err(e) => Err(Value::String(e)),
        },
        "select_transcription_device" => reply(set(|t| t.device = text("device")).await),
        "set_transcription_mute" => reply(set(|t| t.mute_while_recording = args["mute"] == true).await),
        "set_transcribe_on" => reply(set(|t| t.server = text("server").filter(|s| s != LOCAL)).await),
        _ => Err(json!(format!("unknown command `{cmd}`"))),
    }
}

/// Dictation asked for through the server rather than by the window: the
/// Island's way, which holds no microphone or model of its own. `None` where
/// `cmd` is not one of [`HOSTED`].
pub async fn answer_host(cmd: &str, args: &Value) -> Option<Reply> {
    fn reply(done: Result<impl Serialize, String>) -> Reply {
        done.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
            .map_err(Value::String)
    }
    const MOVED: &str = "Dictation moved to Dray's window.";
    if !HOSTED.contains(&cmd) {
        return None;
    }
    // Set by the server off the connection that asked, never by the caller. The
    // server may be another build's, so it is asked for here too.
    if args["via"] != "island" {
        return Some(Err(Value::String(format!("unknown command {cmd}"))));
    }
    if cmd == "start_transcription" {
        // Before the wait, so a cancel landing during it counts too.
        let given_up = GIVEN_UP.subscribe();
        let _starting = RECORDER.starting.lock().await;
        // An Island recording found here is one the Island lost: it starts only
        // when idle, so one started over would otherwise be locked out for good.
        if RECORDER.recording.lock().await.is_some() && !HOST_OWNS.load(SeqCst) {
            return Some(Err("Dray is already dictating.".into()));
        }
        return Some(reply(open(Client::Island, Some(given_up)).await));
    }
    let owns = HOST_OWNS.load(SeqCst);
    Some(match cmd {
        // Ahead of who owns it: the window may have started since the sleep, and
        // the Island's interrupted words are still the Island's.
        "stop_transcription" => match interrupted(Client::Island).await {
            Some(outcome) => reply(Ok(outcome)),
            None if !owns => Err(MOVED.into()),
            None => {
                HOST_OWNS.store(false, SeqCst);
                reply(finish(Client::Island).await)
            }
        },
        "cut_transcription" if !owns => Err(MOVED.into()),
        "cut_transcription" => reply(cut().await),
        "transcription_level" if !owns => Ok(json!(0.0)),
        "transcription_level" => {
            let recording = RECORDER.recording.lock().await;
            Ok(json!(recording.as_ref().map_or(0.0, |r| r.level())))
        }
        "cancel_transcription" => {
            // Told before the lock: a start past its last look holds the lock
            // until its recording is there to be taken.
            GIVEN_UP.send_replace(());
            let slot = RECORDER.recording.lock().await;
            if HOST_OWNS.swap(false, SeqCst) {
                cancel(slot).await;
            }
            Ok(Value::Null)
        }
        _ => match args["path"].as_str() {
            Some(path) => reply(retry(path.into(), Client::Island).await),
            None => Err("retry_transcription wants a path".into()),
        },
    })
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
async fn ready_model() -> Option<Choice> {
    let picks = settings::read().await.transcription;
    let choice = Choice::of(catalog::find(picks.model.as_deref()?)?, &picks);
    download::is_installed(&choice).await.then_some(choice)
}

/// The server "Transcribe on" names, or `None` for this machine.
async fn picked_server() -> Option<String> {
    away::reachable(&Core, settings::read().await.transcription.server)
}

/// Where a recording about to open goes: another machine, or this one's model.
type Picked = (Option<String>, Option<Choice>);

/// All a start waits on before the microphone opens, which leaves nothing
/// behind if it is dropped halfway.
async fn ready() -> Result<Result<Picked, StartRefusal>, String> {
    let remote = picked_server().await;
    // Before the microphone opens, so a missing model sends the reader to
    // Settings rather than after a sentence spoken for nothing.
    let picked = match &remote {
        Some(server) => {
            if away::ready(&Core, server).await? == Some(false) {
                return Ok(Err(StartRefusal::NeedsModel));
            }
            None
        }
        None => {
            if let Some(message) = core::unsupported() {
                return Err(message);
            }
            let Some(picked) = ready_model().await else {
                return Ok(Err(StartRefusal::NeedsModel));
            };
            Some(picked)
        }
    };
    if !crate::sleep::microphone_permitted().await {
        return Ok(Err(StartRefusal::NeedsPermission));
    }
    Ok(Ok((remote, picked)))
}

/// Opens the microphone for `client`. `given_up` hears that the Island wants its
/// start no more: it then ends as a start that opened nothing, at once, so the
/// window's own is not kept waiting behind it.
async fn open(client: Client, mut given_up: Option<watch::Receiver<()>>) -> Result<Option<StartRefusal>, String> {
    let sleeps = SLEEPS.load(SeqCst);
    *RECORDER.interrupted[client as usize].lock().await = None;
    let gone = async {
        match &mut given_up {
            Some(told) => drop(told.changed().await),
            None => std::future::pending().await,
        }
    };
    let ready = tokio::select! {
        biased;
        () = gone => return Ok(None),
        ready = ready() => ready?,
    };
    let (remote, picked) = match ready {
        Ok(picked) => picked,
        Err(refusal) => return Ok(Some(refusal)),
    };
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
    // Under the lock the Island's cancel takes after saying so, for the same reason.
    if given_up.is_some_and(|told| told.has_changed().unwrap_or(false)) {
        return Ok(None);
    }
    *slot = Some(recording);
    HOST_OWNS.store(client == Client::Island, SeqCst);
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

/// What a sleep left for `client`'s stop, if one closed its recording.
async fn interrupted(client: Client) -> Option<TranscribeOutcome> {
    let parked = RECORDER.interrupted[client as usize].lock().await.take()?;
    Some(parked.await.unwrap_or_else(|e| TranscribeOutcome::Failed {
        message: format!("{MACHINE} went to sleep, and the recording was lost: {e}"),
        audio_path: None,
    }))
}

async fn finish(client: Client) -> Result<TranscribeOutcome, String> {
    if let Some(outcome) = interrupted(client).await {
        return Ok(outcome);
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
    // As the microphone closes, not once the model has finished, nor before it starts: a
    // Mac takes a quarter of a second to put the sound back.
    let sound = spawn(restore());
    let (audio, unpulled) = match captured {
        Ok((Some(audio), unpulled)) => (audio, unpulled),
        none => {
            let _ = sound.await;
            return none.map(|_| TranscribeOutcome::NoAudio);
        }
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
    let _ = sound.await;
    Ok(words_of(remote, audio, saved, heard, client).await)
}

/// Transcribes what has been said so far and leaves the microphone open: the
/// Island's screenshot, taken mid-sentence, lands between the words before it
/// and the words after. Nothing recording, or only silence, is `Empty`.
async fn cut() -> Result<TranscribeOutcome, String> {
    let (captured, pending, remote) = {
        let recording = RECORDER.recording.lock().await;
        let Some(recording) = recording.as_ref() else {
            return Ok(TranscribeOutcome::Empty);
        };
        let (captured, unpulled) = recording.cut().map_err(|e| e.to_string())?;
        // Sent under the recording's lock, so a stop's own message to the worker
        // lands after this one. Told even of a silent stretch, so the next
        // starts a fresh stream.
        let live = RECORDER.live.lock().await;
        let pending = live.as_ref().map(|live| live.cut(unpulled, captured.is_some()));
        // Here, since a stop right after this takes it.
        let remote = RECORDER.remote.lock().await.clone();
        (captured, pending, remote)
    };
    let Some(audio) = captured else {
        return Ok(TranscribeOutcome::Empty);
    };
    let saved = match recordings::save(&audio).await {
        Ok(path) => Some(path),
        Err(e) => {
            log::warn!("could not park a recording: {e:#}");
            None
        }
    };
    let heard = match pending {
        Some(pending) => pending.heard().await,
        None => None,
    };
    Ok(words_of(remote, audio, saved, heard, Client::Island).await)
}

async fn retry(path: String, client: Client) -> Result<TranscribeOutcome, String> {
    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;
    Ok(words_of(picked_server().await, audio, Some(path), None, client).await)
}

/// Where a parked recording's words come from: the server it was pinned to, else
/// this machine's model.
async fn words_of(
    remote: Option<String>,
    audio: Vec<f32>,
    saved: Option<PathBuf>,
    heard: Option<Heard>,
    client: Client,
) -> TranscribeOutcome {
    let outcome = match remote {
        Some(server) => away::transcribe(&Core, &server, saved.as_deref()).await,
        None => transcribe(audio, saved, heard, client.via()).await,
    };
    match client {
        Client::Window => outcome,
        Client::Island => handed_over(outcome).await,
    }
}

/// The window's drafts read a kept recording again and say when it can go. The
/// Island has no such thing, so its words let the file go at once.
pub(crate) async fn handed_over(outcome: TranscribeOutcome) -> TranscribeOutcome {
    match outcome {
        TranscribeOutcome::TextKept { text, audio_path } => {
            recordings::discard(Path::new(&audio_path)).await;
            TranscribeOutcome::Text(text)
        }
        outcome => outcome,
    }
}

/// Drops the recording in `slot`, held until all of it is gone so no start
/// opens another in between.
async fn cancel(mut slot: MutexGuard<'_, Option<Recording>>) {
    slot.take();
    RECORDER.live.lock().await.take();
    RECORDER.remote.lock().await.take();
    drop(slot);
    restore().await;
}

/// Runs the model over parked audio. Words keep their file until the draft they
/// landed in is sent or emptied; an empty answer is a verdict, so its file goes.
async fn transcribe(
    audio: Vec<f32>,
    saved: Option<PathBuf>,
    heard: Option<Heard>,
    via: &'static str,
) -> TranscribeOutcome {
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
        if let Some(heard) = heard.filter(|h| h.choice == picked) {
            return heard.text;
        }
        let files = download::paths(&picked).await?;
        model().transcribe(picked, &files, audio).await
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
                json!({ "feature": "dictation", "model": picked.model.id, "via": via }),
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
    let client = match HOST_OWNS.load(SeqCst) {
        true => Client::Island,
        false => Client::Window,
    };
    // Held while the task is spawned, so the stop it prompts cannot look first.
    let mut slot = RECORDER.interrupted[client as usize].blocking_lock();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An Island that quits as its start waits must find no microphone opened
    /// for it later, and end the start with nothing the Island would report.
    #[tokio::test]
    async fn a_start_given_up_opens_nothing() {
        let island = json!({ "via": "island" });
        let held = RECORDER.starting.lock().await;
        let start = tokio::spawn({
            let island = island.clone();
            async move { answer_host("start_transcription", &island).await }
        });
        while GIVEN_UP.receiver_count() == 0 {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            answer_host("cancel_transcription", &island).await,
            Some(Ok(Value::Null))
        );
        drop(held);
        assert_eq!(start.await.unwrap(), Some(Ok(Value::Null)));
        assert!(RECORDER.recording.lock().await.is_none());
    }
}
