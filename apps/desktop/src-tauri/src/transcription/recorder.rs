//! The desktop's microphone: start, stop, cut, retry and cancel, for the window
//! and the Island. The words come from this machine's model, or from the server
//! "Transcribe on" names, which is handed the parked recording the way a phone
//! hands over its own.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::{watch, Mutex, MutexGuard};
use ts_rs::TS;

use super::audio::{self, Recording};
use super::live::Live;
use super::{engine, ready_model, recordings, transcribe_audio, unsupported, TranscribeOutcome, TranscriptionModel};
use crate::settings;

/// The recorder, held for the process. The model lives in [`engine`].
#[derive(Default)]
pub struct TranscriptionState {
    recording: Mutex<Option<Recording>>,
    /// The recording's live decode, beside it for its whole life.
    live: Mutex<Option<Live>>,
    /// The server the open recording goes to, pinned at its start: a pick
    /// changed mid-sentence must not send the words somewhere else.
    remote: Mutex<Option<String>>,
    /// What [`stop_on_sleep`] made of a recording it closed, waiting for that
    /// client's stop: the window's first, the Island's second. One each, so a
    /// later sleep under the other client cannot overwrite it.
    interrupted: [Mutex<Option<Interruption>>; 2],
    /// Held by a start from its ownership check to its open.
    starting: Mutex<()>,
}

/// Resolves once the audio is parked; a stop arriving sooner waits for it.
type Interruption = tauri::async_runtime::JoinHandle<TranscribeOutcome>;

/// Bumped by each sleep, so a start that was opening the microphone as the
/// Mac went down drops it rather than holding it through the sleep.
static SLEEPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Told of each cancel for the Island, so a start of its still waiting on
/// another machine stops there and opens no microphone.
static GIVEN_UP: std::sync::LazyLock<watch::Sender<()>> = std::sync::LazyLock::new(|| watch::channel(()).0);

/// What went to sleep, in the sentences that say so.
const MACHINE: &str = if cfg!(target_os = "macos") { "the Mac" } else { "the computer" };

/// The interrupted recording, where it is this client's.
async fn take_interrupted(state: &TranscriptionState, host: bool) -> Option<TranscribeOutcome> {
    let interruption = state.interrupted[host as usize].lock().await.take()?;
    Some(interruption.await.unwrap_or_else(|e| TranscribeOutcome::Failed {
        message: format!("{MACHINE} went to sleep, and the recording was lost: {e}"),
        audio_path: None,
    }))
}

/// Picks an input by name, or `None` for the system default.
///
/// Not validated against the live device list: the reader may be selecting a
/// mic that is currently unplugged, and [`Recording::start`] already falls back
/// to the default for one it cannot find.
#[tauri::command]
pub async fn select_transcription_device(device: Option<String>) -> Result<(), String> {
    settings::update(|next| next.transcription.device = device)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Turns muting-while-recording on or off.
#[tauri::command]
pub async fn set_transcription_mute(mute: bool) -> Result<(), String> {
    settings::update(|next| next.transcription.mute_while_recording = mute)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Picks where dictation runs: a connected server's id, or `None` for this
/// machine. The microphone is this machine's either way.
#[tauri::command]
pub async fn set_transcribe_on(server: Option<String>) -> Result<(), String> {
    settings::update(|next| next.transcription.server = server.filter(|s| s != crate::servers::LOCAL))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The server "Transcribe on" names, or `None` for this machine — which is
/// also the answer for one that is gone, offline, unable to transcribe or a
/// Cloud machine, so the mic never points somewhere Settings does not list.
/// The same rule as `transcriptionServers` in useTranscription.ts.
async fn picked_server() -> Option<String> {
    let id = settings::read().await.transcription.server?;
    crate::servers::list_servers()
        .into_iter()
        .any(|s| s.id == id && s.status == crate::servers::ServerStatus::Connected && s.transcription && !s.cloud)
        .then_some(id)
}

/// Whether `server` has a model ready, asked as a press starts so a missing one
/// opens settings before the reader talks. `Ok(None)` is a server too old to
/// say, which is left to answer the upload itself.
async fn server_ready(server: &str) -> Result<Option<bool>, String> {
    match crate::servers::server_invoke(server.to_string(), "transcription_status".into(), serde_json::Value::Null, None).await {
        Ok(status) => Ok(Some(status["ready"] == true && status["unsupported"].is_null())),
        Err(e) if e.as_str().is_some_and(|e| e.starts_with("unknown command")) => Ok(None),
        Err(e) => Err(format!("Transcription runs on {}: {}", server_name(server).await, e.as_str().unwrap_or("it did not answer"))),
    }
}

async fn server_name(server: &str) -> String {
    crate::servers::list_servers().into_iter().find(|s| s.id == server).map(|s| s.name).unwrap_or_else(|| server.to_string())
}

/// Hands a parked recording to `server` and reads its answer back.
///
/// The local file stays the copy that matters: it goes once words come back,
/// unless `keep` holds it for its draft, and a failure names it rather than
/// the server's, so Retry reads it here and sends it again — to whichever
/// machine is picked by then.
async fn transcribe_on_server(server: &str, saved: Option<PathBuf>, keep: bool) -> TranscribeOutcome {
    let Some(saved) = saved else {
        return TranscribeOutcome::Failed {
            message: "the recording could not be saved to send it".into(),
            audio_path: None,
        };
    };
    let kept = || Some(saved.to_string_lossy().into_owned());
    let failed = |message: String| TranscribeOutcome::Failed { message, audio_path: kept() };
    let name = server_name(server).await;
    let uploaded = match crate::servers::upload_attachment(server.to_string(), saved.to_string_lossy().into_owned(), "dictation".into()).await {
        Ok(path) => path,
        Err(e) => return failed(e),
    };
    let args = serde_json::json!({ "path": uploaded, "via": "app" });
    let outcome = match crate::servers::server_invoke(server.to_string(), "transcribe_upload".into(), args, None).await {
        Ok(answer) => match serde_json::from_value::<TranscribeOutcome>(answer) {
            Ok(outcome) => outcome,
            Err(e) => return failed(format!("{name} answered in a shape this app cannot read: {e}")),
        },
        Err(e) => return failed(format!("{name}: {}", e.as_str().map(str::to_string).unwrap_or_else(|| e.to_string()))),
    };
    let (outcome, answered) = localize(outcome, &name, kept());
    match outcome {
        TranscribeOutcome::Text(text) if keep => {
            TranscribeOutcome::TextKept { text, audio_path: saved.to_string_lossy().into_owned() }
        }
        outcome => {
            if answered {
                recordings::discard(&saved).await;
            }
            outcome
        }
    }
}

/// A server's answer as this machine reports it: a failure names this
/// machine's copy of the recording, never the server's, and says which server
/// failed. `true` where the model answered, so the local copy can go.
fn localize(outcome: TranscribeOutcome, server: &str, kept: Option<String>) -> (TranscribeOutcome, bool) {
    match outcome {
        TranscribeOutcome::Text(_) | TranscribeOutcome::Empty | TranscribeOutcome::NoAudio => (outcome, true),
        // A server answers `Text`; this is only here to be exhaustive.
        TranscribeOutcome::TextKept { text, .. } => (TranscribeOutcome::Text(text), true),
        TranscribeOutcome::NeedsModel { .. } => (TranscribeOutcome::NeedsModel { audio_path: kept }, false),
        TranscribeOutcome::Failed { message, .. } => {
            (TranscribeOutcome::Failed { message: format!("{server}: {message}"), audio_path: kept }, false)
        }
    }
}

/// Where a parked recording's words come from: the server the recording was
/// pinned to, else this machine's model. `keep` is Dray's own window, whose
/// words keep their file until the draft holding them is sent or emptied.
async fn transcribe_parked(
    remote: Option<String>,
    audio: Vec<f32>,
    saved: Option<PathBuf>,
    heard: Option<super::Heard>,
    via: &'static str,
    keep: bool,
) -> TranscribeOutcome {
    match remote {
        Some(server) => transcribe_on_server(&server, saved, keep).await,
        None => transcribe_audio(audio, saved, heard, via, keep).await,
    }
}

/// Whether macOS will actually feed this process audio.
///
/// Asked *before* opening the stream, because a denied microphone yields
/// silence rather than an error and there is no later moment where the
/// difference is visible. Requesting is what raises the system prompt; the
/// answer is only used to report, since a granted-but-muted device still
/// records zeros and [`Recording::finish`] catches that case anyway.
///
/// Every non-macOS target answers `true` — there is no equivalent gate.
#[cfg(target_os = "macos")]
async fn microphone_permitted() -> bool {
    use tauri_plugin_macos_permissions::{
        check_microphone_permission, request_microphone_permission,
    };

    if check_microphone_permission().await {
        return true;
    }

    let _ = request_microphone_permission().await;

    check_microphone_permission().await
}

#[cfg(not(target_os = "macos"))]
async fn microphone_permitted() -> bool {
    true
}

/// Why a press could not start recording, or `None` where it did.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum StartRefusal {
    NeedsModel,
    NeedsPermission,
}

/// Opens the microphone.
///
/// Refuses with a reason rather than a bare `false`, since the two reasons send
/// the reader to different places — settings for a model, System Settings for
/// permission.
#[tauri::command]
pub async fn start_transcription(
    state: State<'_, TranscriptionState>,
) -> Result<Option<StartRefusal>, String> {
    // Held across the check and the open, so an Island start landing at the same
    // moment waits rather than both passing an empty recorder and one replacing
    // the other.
    let _starting = state.starting.lock().await;
    // Refused rather than taken over, as the Island refuses the window's: the
    // Island would go on drawing a recording that had been moved out from under it.
    if HOST_OWNS.load(std::sync::atomic::Ordering::SeqCst) && state.recording.lock().await.is_some() {
        return Err("The Island is dictating. Stop it there first.".into());
    }
    open_recorder(&state, None).await
}

/// Where a recording about to open goes: another machine, or this one's model.
type Picked = (Option<String>, Option<&'static TranscriptionModel>);

/// All a start waits on before the microphone opens, which leaves nothing
/// behind if it is dropped halfway.
async fn ready_to_open() -> Result<Result<Picked, StartRefusal>, String> {
    let remote = picked_server().await;
    // Asked before the microphone opens, so a missing model sends the reader to
    // settings rather than after a sentence spoken for nothing.
    let model = match &remote {
        Some(server) => {
            if server_ready(server).await? == Some(false) {
                return Ok(Err(StartRefusal::NeedsModel));
            }
            None
        }
        None => {
            if let Some(message) = unsupported() {
                return Err(message);
            }
            let Some(model) = ready_model().await else {
                return Ok(Err(StartRefusal::NeedsModel));
            };
            Some(model)
        }
    };

    if !microphone_permitted().await {
        return Ok(Err(StartRefusal::NeedsPermission));
    }
    Ok(Ok((remote, model)))
}

/// Opens the microphone for the window, or for the Island where `given_up` is
/// there to hear that it wants this start no more. The start then ends as one
/// that opened nothing, at once, so the window's own is not kept waiting behind it.
async fn open_recorder(
    state: &TranscriptionState,
    mut given_up: Option<watch::Receiver<()>>,
) -> Result<Option<StartRefusal>, String> {
    use std::sync::atomic::Ordering::SeqCst;
    let host = given_up.is_some();
    let sleeps = SLEEPS.load(SeqCst);
    // A sleep this client never stopped for is not its answer to a new recording.
    *state.interrupted[host as usize].lock().await = None;
    let gone = async {
        match &mut given_up {
            Some(told) => drop(told.changed().await),
            None => std::future::pending().await,
        }
    };
    let ready = tokio::select! {
        biased;
        () = gone => return Ok(None),
        ready = ready_to_open() => ready?,
    };
    let (remote, model) = match ready {
        Ok(picked) => picked,
        Err(refusal) => return Ok(Some(refusal)),
    };

    let stored = settings::read().await.transcription;
    // `{:#}`, or the reader sees "could not open the microphone" with the
    // CoreAudio reason that would say why cut off behind it.
    let recording = Recording::start(stored.device.as_deref()).map_err(|e| format!("{e:#}"))?;

    // The load starts here and runs under the reader's own talking; a model
    // that streams then decodes while they talk. It used to start at launch
    // and on every model change too, which kept several hundred megabytes
    // resident for a reader who might never dictate — [`engine::IDLE_UNLOAD`]
    // drops it after a quiet spell instead. A recording for a server loads
    // nothing here: its model is there.
    let live = model.map(|model| Live::start(engine().clone(), model, recording.tap()));

    // Replaces whatever was there, which stops it: two live streams would both
    // be filling buffers and only one could ever be read.
    let mut slot = state.recording.lock().await;
    // Under the lock [`stop_on_sleep`] takes after counting the sleep, so a sleep
    // landing during the open is either seen here or finds this recording there.
    if SLEEPS.load(SeqCst) != sleeps {
        return Err(if cfg!(target_os = "macos") { "The Mac went to sleep." } else { "The computer went to sleep." }.into());
    }
    // Under the lock the Island's cancel takes after saying so, for the same reason.
    if given_up.is_some_and(|told| told.has_changed().unwrap_or(false)) {
        return Ok(None);
    }
    *slot = Some(recording);
    HOST_OWNS.store(host, SeqCst);
    *state.live.lock().await = live;
    *state.remote.lock().await = remote;
    // Armed before the slot opens: a stop or sleep taking the recording then
    // restores after this ticket and voids it, where armed later it would mute
    // a machine whose microphone had already closed.
    let ticket = stored.mute_while_recording.then(audio::arm_mute);
    drop(slot);

    // After the microphone is open, never before: a refusal must leave the
    // machine's sound exactly as it found it. And after the start tone the
    // client plays next, or the mute swallows it; the tone is 0.58s, and the
    // mic hearing it costs nothing, since it is no speech.
    if let Some(ticket) = ticket {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(START_TONE).await;
            let _ = tokio::task::spawn_blocking(move || audio::mute_other_audio(ticket)).await;
        });
    }

    Ok(None)
}

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// The dictation commands the server hands to the app, for [`answer_host`].
pub const HOSTED: [&str; 6] = [
    "start_transcription",
    "stop_transcription",
    "cut_transcription",
    "transcription_level",
    "cancel_transcription",
    "retry_transcription",
];

/// Lets [`answer_host`] reach the recorder, which lives in the app's managed state.
pub fn serve_host(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

/// The app, for a host call that needs its window rather than the recorder.
pub fn app() -> Option<&'static AppHandle> {
    APP.get()
}

/// Whether the recorder holds the Island's recording rather than the app's own.
/// There is one recorder and two clients, so neither may stop or read the
/// other's. Set as a recording opens, under its lock.
static HOST_OWNS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Dictation asked for through the server rather than the webview — the
/// Island's route, since it holds no microphone or model of its own.
/// `None` where `cmd` is not dictation.
pub async fn answer_host(cmd: &str, args: &serde_json::Value) -> Option<Result<serde_json::Value, String>> {
    use std::sync::atomic::Ordering::SeqCst;
    use tauri::Manager;
    fn json(v: impl Serialize) -> Result<serde_json::Value, String> {
        serde_json::to_value(v).map_err(|e| e.to_string())
    }
    if !HOSTED.contains(&cmd) {
        return None;
    }
    let Some(app) = APP.get() else { return Some(Err("Dictation is not ready yet.".into())) };
    let state = app.state::<TranscriptionState>();
    if cmd == "start_transcription" {
        // Before the wait, so a cancel landing during it counts too.
        let given_up = GIVEN_UP.subscribe();
        // Held across the check and the open; see `start_transcription`.
        let _starting = state.starting.lock().await;
        // An Island recording found here is one the Island lost — it starts only
        // when idle, so a restarted Island would otherwise be locked out for good.
        if state.recording.lock().await.is_some() && !HOST_OWNS.load(SeqCst) {
            return Some(Err("Dray is already dictating.".into()));
        }
        return Some(open_recorder(&state, Some(given_up)).await.and_then(json));
    }
    let owns = HOST_OWNS.load(SeqCst);
    // Set by the server off the connection that asked, never by the caller.
    let via = if args["via"] == "island" { "island" } else { "app" };
    Some(match cmd {
        // Ahead of the ownership check: the window may have started since the
        // sleep, and the Island's interrupted words are still the Island's.
        "stop_transcription" => match take_interrupted(&state, true).await {
            Some(outcome) => json(outcome),
            None if !owns => Err("Dictation moved to Dray's window.".into()),
            None => {
                HOST_OWNS.store(false, SeqCst);
                finish_recording(&state, true, via).await.and_then(json)
            }
        },
        "cut_transcription" if !owns => Err("Dictation moved to Dray's window.".into()),
        "cut_transcription" => cut_transcription(&state, via).await.and_then(json),
        "transcription_level" if !owns => json(0.0),
        "transcription_level" => transcription_level(state).await.and_then(json),
        "cancel_transcription" => {
            // Told before the lock: a start past its last look holds the lock
            // until its recording is there to be taken.
            GIVEN_UP.send_replace(());
            let slot = state.recording.lock().await;
            if HOST_OWNS.swap(false, SeqCst) {
                drop_recording(&state, slot).await;
            }
            json(())
        }
        _ => match args["path"].as_str() {
            Some(path) => retry(path.to_string(), via, false).await.and_then(json),
            None => Err("retry_transcription wants a path".into()),
        },
    })
}

/// Stops the microphone and transcribes what was captured.
#[tauri::command]
pub async fn stop_transcription(
    state: State<'_, TranscriptionState>,
) -> Result<TranscribeOutcome, String> {
    finish_recording(&state, false, "app").await
}

/// The stop, for the window or for the Island where `host`. A recording the
/// Mac's sleep closed answers first: the client is stopping what it started.
async fn finish_recording(
    state: &TranscriptionState,
    host: bool,
    via: &'static str,
) -> Result<TranscribeOutcome, String> {
    if let Some(outcome) = take_interrupted(state, host).await {
        return Ok(outcome);
    }
    let recording = state.recording.lock().await.take();
    let live = state.live.lock().await.take();
    let remote = state.remote.lock().await.take();

    // Not `Text("")`, which the frontend takes as success: it plays the closing
    // tone and appends nothing, which is the one shape every other outcome here
    // exists to prevent. Unreachable through the UI, since stop is only drawn
    // while recording — but the command is public and this is the honest answer.
    let Some(recording) = recording else {
        // Nothing was recording, but something may still be muted — a stop
        // arriving twice must not leave the speakers off.
        restore_other_audio().await;
        return Ok(TranscribeOutcome::Empty);
    };

    let captured = recording.finish().map_err(|e| e.to_string());

    // The moment the microphone closes, not once the model has finished:
    // transcribing takes seconds and there is nothing left to keep out of.
    restore_other_audio().await;

    let (audio, unpulled) = captured?;
    let Some(audio) = audio else {
        return Ok(TranscribeOutcome::NoAudio);
    };

    // Sent before the save, so the worker finalizes while the file is written.
    let heard = live.map(|live| live.finish(unpulled));

    // Parked before the model is even resolved, at any length. The samples used
    // to travel into the engine by value, so a failed run took them with it and
    // the only cure left was saying the whole thing again.
    //
    // Best effort: a recording that cannot be written is worth a line in the log
    // and carrying on, since the alternative is a full disk taking down a
    // dictation that would otherwise have worked perfectly.
    let saved = match recordings::save(&audio).await {
        Ok(path) => Some(path),
        Err(e) => {
            eprintln!("[recording save err] {e:#}");
            None
        }
    };

    let heard = match heard {
        Some(pending) => pending.heard().await,
        None => None,
    };

    Ok(transcribe_parked(remote, audio, saved, heard, via, !host).await)
}

/// Transcribes what has been said so far and leaves the microphone open: the
/// Island's screenshot, taken mid-sentence, lands between the words before it
/// and the words after. A stop and a start would lose what was said between
/// the two. Nothing recording, or only silence, answers `Empty` — a cut with no
/// words before it is ordinary, not a microphone fault.
async fn cut_transcription(state: &TranscriptionState, via: &'static str) -> Result<TranscribeOutcome, String> {
    let (captured, pending, remote) = {
        let recording = state.recording.lock().await;
        let Some(recording) = recording.as_ref() else {
            return Ok(TranscribeOutcome::Empty);
        };
        let (captured, unpulled) = recording.cut().map_err(|e| e.to_string())?;
        // Sent under the recording's lock, so a stop's take — and its message
        // to the worker — lands after this cut's, never between the two.
        // Told even about a silent stretch, so the next starts a fresh stream.
        let pending = state.live.lock().await.as_ref().map(|live| live.cut(unpulled, captured.is_some()));
        // Here, since a stop right after this takes it.
        let remote = state.remote.lock().await.clone();
        (captured, pending, remote)
    };
    let Some(audio) = captured else {
        return Ok(TranscribeOutcome::Empty);
    };
    // Parked before the worker is waited on, as the stop does.
    let saved = match recordings::save(&audio).await {
        Ok(path) => Some(path),
        Err(e) => {
            eprintln!("[recording save err] {e:#}");
            None
        }
    };
    let heard = match pending {
        Some(pending) => pending.heard().await,
        None => None,
    };

    Ok(transcribe_parked(remote, audio, saved, heard, via, false).await)
}

/// Runs a kept recording through the model again.
///
/// The path is the one a failing outcome handed out, and [`recordings::read`]
/// is what refuses anything outside the recordings directory — this opens a file
/// named by the frontend, so the directory is the only thing that says which
/// files it may.
#[tauri::command]
pub async fn retry_transcription(path: String) -> Result<TranscribeOutcome, String> {
    retry(path, "app", true).await
}

/// Deletes a recording `TextKept` handed out, once its draft is sent or emptied.
#[tauri::command]
pub async fn discard_recording(path: String) -> Result<(), String> {
    recordings::discard_named(Path::new(&path)).await.map_err(|e| format!("{e:#}"))
}

/// [`retry_transcription`] for the window or, through the server, the island.
async fn retry(path: String, via: &'static str, keep: bool) -> Result<TranscribeOutcome, String> {
    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;

    Ok(transcribe_parked(picked_server().await, audio, Some(path), None, via, keep).await)
}

/// The loudest sample since this was last asked, 0.0–1.0.
///
/// Polled by the visualizer rather than pushed as an event: the bars redraw at
/// animation rate and a level is only interesting *now*, so a missed reading is
/// a dropped frame rather than lost data. `0.0` when nothing is recording.
#[tauri::command]
pub async fn transcription_level(state: State<'_, TranscriptionState>) -> Result<f32, String> {
    Ok(state
        .recording
        .lock()
        .await
        .as_ref()
        .map_or(0.0, |r| r.level()))
}

/// Drops a recording without transcribing it.
#[tauri::command]
pub async fn cancel_transcription(state: State<'_, TranscriptionState>) -> Result<(), String> {
    drop_recording(&state, state.recording.lock().await).await;

    Ok(())
}

/// Drops the recording in `slot`, held until all of it is gone so no start
/// opens another in between.
async fn drop_recording(state: &TranscriptionState, mut slot: MutexGuard<'_, Option<Recording>>) {
    slot.take();
    state.live.lock().await.take();
    state.remote.lock().await.take();
    drop(slot);
    restore_other_audio().await;
}

/// Closes the recording as the machine goes to sleep, and parks what was said.
///
/// A recording left open across sleeps once held the built-in mic for thirteen
/// hours, and closing it then crashed coreaudiod's mic: no app could record until
/// coreaudiod was restarted (#582). Nobody dictates through a sleep, so the
/// stream closes before the machine goes down. The resample and the save follow
/// on a task, held for the owning client's stop, which answers with a Retry;
/// `transcription_interrupted` tells the window to ask, and the Island asks when
/// the reader presses stop.
fn close_for_sleep(app: &AppHandle) {
    use std::sync::atomic::Ordering::SeqCst;

    use tauri::{Emitter, Manager};

    // Every sleep hook lands here, and the phone should hear from now on.
    crate::presence::going_to_sleep();
    // Counted before the lock, so a start between its open and its store
    // either sees the count or leaves its recording here to be taken.
    SLEEPS.fetch_add(1, SeqCst);
    // `main` is `#[tokio::main]`, so the event loop runs inside `block_on` and a
    // bare `blocking_lock` here panics, quitting the app on every sleep (#624).
    tokio::task::block_in_place(|| {
        let state = app.state::<TranscriptionState>();
        let Some(recording) = state.recording.blocking_lock().take() else { return };
        let tap = recording.close();
        let live = state.live.blocking_lock().take();
        let host = HOST_OWNS.load(SeqCst);
        // Held while the task is spawned, so a stop the event prompts cannot
        // look before the outcome is in the slot.
        let mut slot = state.interrupted[host as usize].blocking_lock();
        let app = app.clone();
        let outcome = tauri::async_runtime::spawn(async move {
            drop(live);
            restore_other_audio().await;
            let outcome = match tauri::async_runtime::spawn_blocking(move || tap.take()).await {
                Ok(Ok((Some(audio), _))) => TranscribeOutcome::Failed {
                    message: format!("{MACHINE} went to sleep"),
                    audio_path: recordings::save(&audio)
                        .await
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned()),
                },
                Ok(Ok((None, _))) => TranscribeOutcome::NoAudio,
                _ => TranscribeOutcome::Failed {
                    message: format!("{MACHINE} went to sleep, and the recording was lost"),
                    audio_path: None,
                },
            };
            let _ = app.emit("transcription_interrupted", ());
            outcome
        });
        *slot = Some(outcome);
    });
}

/// Runs [`close_for_sleep`] inside AppKit's will-sleep notification, which
/// the Mac waits on before it goes down.
#[cfg(target_os = "macos")]
pub fn stop_on_sleep(app: &AppHandle) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceWillSleepNotification};
    use objc2_foundation::NSNotification;

    let app = app.clone();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| close_for_sleep(&app));
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is AppKit's own constant, no object filter, and a nil
    // queue runs the block on the posting thread, which for workspace
    // notifications is the main thread.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceWillSleepNotification),
            None,
            None,
            &block,
        )
    };
    // Lives as long as the app; nothing ever removes it.
    std::mem::forget(observer);
}

/// Runs [`close_for_sleep`] on logind's `PrepareForSleep`, holding a delay
/// lock so the machine waits for it the way the Mac waits on its notification.
/// Without the lock logind only announces the sleep, and the suspend can land
/// before the stream is closed.
#[cfg(target_os = "linux")]
pub fn stop_on_sleep(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = watch_logind(&app).await {
            eprintln!("[sleep watch err] {e}");
        }
    });
}

/// Runs [`close_for_sleep`] on the power manager's suspend notice, which
/// Windows waits on (up to two seconds) before it goes down. The callback
/// runs on a thread of the system's, outside the runtime, where
/// `block_in_place` just runs its closure.
#[cfg(windows)]
pub fn stop_on_sleep(app: &AppHandle) {
    use std::ffi::c_void;
    use windows_sys::Win32::System::Power::{PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};

    unsafe extern "system" fn on_power(context: *const c_void, kind: u32, _setting: *const c_void) -> u32 {
        if kind == PBT_APMSUSPEND {
            close_for_sleep(unsafe { &*(context as *const AppHandle) });
        }
        0
    }

    // Both live as long as the app; nothing ever unregisters.
    let context: &'static AppHandle = Box::leak(Box::new(app.clone()));
    let params: &'static DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(on_power),
        Context: context as *const AppHandle as *mut c_void,
    }));
    let mut handle = std::ptr::null_mut();
    let err = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            params as *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS as *mut c_void,
            &mut handle,
        )
    };
    if err != 0 {
        eprintln!("[sleep watch err] {}", std::io::Error::from_raw_os_error(err as i32));
    }
}

#[cfg(target_os = "linux")]
async fn watch_logind(app: &AppHandle) -> zbus::Result<()> {
    use futures_util::StreamExt;

    let conn = zbus::Connection::system().await?;
    let logind = zbus::Proxy::new(
        &conn,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let mut signals = logind.receive_signal("PrepareForSleep").await?;
    // The lock is a file descriptor: held while open, released by dropping it.
    let inhibit = || async {
        let args = ("sleep", "Dray", "Closing the microphone before sleep", "delay");
        match logind.call::<_, _, zbus::zvariant::OwnedFd>("Inhibit", &args).await {
            Ok(fd) => Some(fd),
            Err(e) => {
                eprintln!("[sleep inhibit err] {e}");
                None
            }
        }
    };
    let mut lock = inhibit().await;
    while let Some(msg) = signals.next().await {
        // `true` going down, `false` coming back.
        if msg.body().deserialize::<bool>()? {
            close_for_sleep(app);
            lock = None;
        } else if lock.is_none() {
            lock = inhibit().await;
        }
    }
    Ok(())
}

/// How long the mute waits after the microphone opens: `dictate-start.wav`
/// plus the reply reaching the client that plays it.
const START_TONE: std::time::Duration = std::time::Duration::from_millis(700);

/// Both halves of the muting run `osascript`, which is a spawn and a wait —
/// off the async worker, or a press parks a runtime thread for ~50ms.
async fn restore_other_audio() {
    let _ = tokio::task::spawn_blocking(audio::restore_other_audio).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Island that quits as its start waits must find no microphone opened
    /// for it later, and end the start with nothing the Island would report.
    #[tokio::test]
    async fn a_start_given_up_opens_nothing() {
        let state = TranscriptionState::default();
        let given_up = GIVEN_UP.subscribe();
        GIVEN_UP.send_replace(());
        assert!(matches!(open_recorder(&state, Some(given_up)).await, Ok(None)));
        assert!(state.recording.lock().await.is_none());
    }

    /// Retry reads the path a failure hands out, here, so a server's own path
    /// must never reach the reader: it names a file on another machine.
    #[test]
    fn a_server_failure_keeps_this_machines_recording() {
        let here = Some("/home/me/.dray/recordings/a.wav".to_string());
        let theirs = Some("/srv/.dray/attachments/uploads/x/dictation.wav".to_string());

        let (needs, answered) = localize(TranscribeOutcome::NeedsModel { audio_path: theirs.clone() }, "vps", here.clone());
        assert_eq!(needs, TranscribeOutcome::NeedsModel { audio_path: here.clone() });
        assert!(!answered);

        let failed = TranscribeOutcome::Failed { message: "could not load".into(), audio_path: theirs };
        let (failed, answered) = localize(failed, "vps", here.clone());
        assert_eq!(failed, TranscribeOutcome::Failed { message: "vps: could not load".into(), audio_path: here.clone() });
        assert!(!answered);
    }

    /// Words, or a verdict that there were none, are the model answering, so
    /// the copy kept against a failure can go.
    #[test]
    fn a_server_answer_lets_the_local_copy_go() {
        let here = Some("/tmp/a.wav".to_string());
        assert_eq!(localize(TranscribeOutcome::Text("hi".into()), "vps", here.clone()), (TranscribeOutcome::Text("hi".into()), true));
        assert_eq!(localize(TranscribeOutcome::Empty, "vps", here), (TranscribeOutcome::Empty, true));
    }
}

#[cfg(test)]
mod bench {
    use std::time::Instant;

    use super::super::{catalog, engine::Engine, vad};
    use super::*;

    /// Stop-to-text by stage, on a real model and a WAV clip. Needs a model on
    /// disk, so ignored; run with
    /// `DICT_CLIP=/tmp/clip.wav cargo test --release stop_to_text -- --ignored --nocapture`.
    /// The clip is 16kHz mono 16-bit; it is upsampled to 48kHz stereo with a
    /// little noise added, so the conversion and the trim see what a mic gives.
    #[tokio::test]
    #[ignore]
    async fn stop_to_text() {
        let clip = std::env::var("DICT_CLIP").expect("DICT_CLIP names a 16kHz mono WAV");
        let model = std::env::var("DICT_MODEL").unwrap_or_else(|_| {
            format!("{}/.dray/models/parakeet-unified-en-0.6b.gguf", std::env::var("HOME").unwrap())
        });
        let clean = recordings::decode(&std::fs::read(&clip).unwrap()).unwrap();

        // A fixed LCG, so every run hears the same room.
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 0.006 - 0.003
        };
        let captured: Vec<f32> = clean.iter().flat_map(|s| [*s; 6]).map(|s| s + noise()).collect();

        let t = Instant::now();
        let audio = audio::resample(audio::to_mono(&captured, 2), 48_000);
        let convert = t.elapsed();

        let t = Instant::now();
        std::fs::write(std::env::temp_dir().join("parked.wav"), recordings::encode(&audio)).unwrap();
        let park = t.elapsed();

        let engine = Engine::default();
        let path = PathBuf::from(&model);
        let t = Instant::now();
        engine.warm(engine.token(), "bench".into(), path.clone()).await;
        let load = t.elapsed();

        for run in 1..=3 {
            let t = Instant::now();
            let text = engine.transcribe("bench", &path, audio.clone()).await.unwrap();
            eprintln!("run {run}: {:?}  {text}", t.elapsed());
        }

        let t = Instant::now();
        let kept = vad::trim_silence(audio.clone()).len();
        let trim = t.elapsed();

        engine.unload().await;
        let t = Instant::now();
        engine.warm(engine.token(), "bench".into(), path.clone()).await;
        let reload = t.elapsed();

        let secs = |n: usize| n as f32 / vad::TARGET_RATE as f32;
        eprintln!(
            "audio {:.1}s, {:.1}s after trim | convert {convert:?} | park {park:?} | trim {trim:?} | load {load:?} | reload {reload:?}",
            secs(audio.len()),
            secs(kept),
        );
    }

    /// The live decode end to end: the clip played into a capture at real-time
    /// pace, as 48kHz stereo with noise, then a stop. Prints stop-to-text.
    /// Takes the clip's length to run. Catalog model `DICT_MODEL_ID`, default
    /// Parakeet, read from `~/.dray/models`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_stop_to_text() {
        let clip = std::env::var("DICT_CLIP").expect("DICT_CLIP names a 16kHz mono WAV");
        let id = std::env::var("DICT_MODEL_ID").unwrap_or("parakeet-unified-en-0.6b".into());
        let model = catalog::find(&id).expect("a catalog id");
        let clean = recordings::decode(&std::fs::read(&clip).unwrap()).unwrap();

        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 0.006 - 0.003
        };
        let captured: Vec<f32> = clean.iter().flat_map(|s| [*s; 6]).map(|s| s + noise()).collect();

        let engine = Engine::default();
        let tap = audio::Tap::new(2, 48_000);
        let live = Live::start(engine.clone(), model, tap.clone());

        // 20ms of stereo at 48kHz per callback, as a device delivers it.
        let play = |audio: Vec<f32>, mic: audio::Tap| {
            tokio::task::spawn_blocking(move || {
                let started = Instant::now();
                for (i, block) in audio.chunks(1920).enumerate() {
                    mic.push(block);
                    let due = std::time::Duration::from_millis(20 * (i as u64 + 1));
                    std::thread::sleep(due.saturating_sub(started.elapsed()));
                }
            })
        };

        // An Island cut a third of the way in, mid-pause, then the rest.
        let third = captured.len() / 3 / 1920 * 1920;
        play(captured[..third].to_vec(), tap.clone()).await.unwrap();
        let t = Instant::now();
        let (_, unpulled) = tap.take().unwrap();
        let cut = live.cut(unpulled, true).heard().await.expect("cut decoded live");
        eprintln!("cut: {:?}\n  {}", t.elapsed(), cut.text.unwrap());
        play(captured[third..].to_vec(), tap.clone()).await.unwrap();

        let t = Instant::now();
        let (_, unpulled) = tap.take().unwrap();
        let heard = live.finish(unpulled).heard().await.expect("decoded live");
        let stop = t.elapsed();
        eprintln!("live: stop to text {stop:?}\n  {}", heard.text.unwrap());

        // A stop landing before the model has loaded: the worker gets the
        // whole stretch as backlog and must run it in one batch.
        engine.unload().await;
        let tap = audio::Tap::new(2, 48_000);
        let live = Live::start(engine.clone(), model, tap.clone());
        tap.push(&clean.iter().flat_map(|s| [*s; 6]).collect::<Vec<_>>());
        let t = Instant::now();
        let (_, unpulled) = tap.take().unwrap();
        let heard = live.finish(unpulled).heard().await.expect("decoded in the worker");
        eprintln!("late load: stop to text {:?} (load included)\n  {}", t.elapsed(), heard.text.unwrap());

        // ggml-metal aborts at exit with a model still alive, and the idle
        // clock's sleepers on Tauri's runtime would keep this one.
        engine.unload().await;
    }
}
