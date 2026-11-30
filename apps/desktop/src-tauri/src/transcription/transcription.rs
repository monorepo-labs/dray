//! Speech to text, on this machine and nowhere else.
//!
//! The reader presses the mic in the composer, talks, presses it again, and the
//! words land in the draft. No audio leaves the machine and no request is made
//! while transcribing — the only network call in this module is downloading a
//! model, which is an explicit press in settings.
//!
//! Split six ways: [`catalog`] is what is on offer, [`download`] gets it onto
//! disk, [`audio`] captures and resamples, [`engine`] runs it, [`live`] runs it
//! while the reader is still talking, and [`recordings`] holds the audio until
//! words come back. The whole of what the frontend can do is the commands at
//! the bottom.
//!
//! **No model ships with the app.** A recording pressed with nothing installed
//! answers [`StartRefusal::NeedsModel`], which is what opens settings on
//! the transcription tab. Downloading hundreds of megabytes on a first press is
//! not a thing to do to somebody who has not asked for it.

#[path = "audio.rs"]
pub mod audio;
#[path = "catalog.rs"]
pub mod catalog;
#[path = "download.rs"]
pub mod download;
#[path = "engine.rs"]
pub mod engine;
#[path = "live.rs"]
pub mod live;
#[path = "recordings.rs"]
pub mod recordings;

use std::path::PathBuf;

use anyhow::Result;
use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::settings;
use audio::{InputDevice, Recording};
use catalog::TranscriptionModel;
use engine::Engine;
use live::{Heard, Live};

/// Everything the transcription tab draws in one read.
///
/// One command rather than three, for the reason `work_status` gives: the tab
/// must not be able to show a model as installed beside a selection that
/// disagrees with it, which is what separate reads landing out of order allow.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionStatus {
    pub models: Vec<TranscriptionModel>,
    /// Catalog ids present on disk at the right size.
    pub installed: Vec<String>,
    /// What the reader picked, which may name a model since deleted.
    pub selected_model: Option<String>,
    /// Suggested for this machine, and only a suggestion.
    pub recommended: String,
    pub devices: Vec<InputDevice>,
    /// Stored device name, or `None` for the system default.
    pub selected_device: Option<String>,
    /// Whether the speakers are silenced while the microphone is open.
    pub mute_while_recording: bool,
    /// False where no model is installed, or the picked one has been deleted.
    pub ready: bool,
}

/// What a stop answers with.
///
/// Every one of these is an outcome rather than an error, because the frontend
/// *acts* on each — opens settings, points at System Settings, offers a retry,
/// says nothing — where an error string could only be shown. `Failed` escaped
/// that rule for a while, and it took the recording down with it.
///
/// `NoAudio` earns its place the hard way: macOS answers a process without
/// microphone permission with a stream of **silence** rather than a refusal, so
/// the first build of this transcribed zeros to an empty string and did nothing
/// at all, which reads exactly like a broken model.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum TranscribeOutcome {
    Text(String),
    /// Nothing is downloaded, or the selection names a deleted model.
    ///
    /// Carries the recording, since this is the one failure the reader can go
    /// and fix: download a model, come back, retry, and the words already spoken
    /// are still there rather than owed a second recital.
    //
    // On the variant, not the container: the container's `rename_all` names
    // *variants*, and a struct variant's fields keep their snake case without
    // this — which crosses the bridge as `audio_path` and reads as undefined.
    #[serde(rename_all = "camelCase")]
    NeedsModel { audio_path: Option<String> },
    /// The device fed nothing but zeros — permission, or a muted input.
    NoAudio,
    /// Audio arrived and the model found no words in it. Ordinary.
    Empty,
    /// The model ran and could not answer. `audio_path` is `None` only where
    /// parking the file failed too, which is the one case with nothing to retry.
    #[serde(rename_all = "camelCase")]
    Failed {
        message: String,
        audio_path: Option<String>,
    },
}

/// Recorder and loaded model, held for the process.
#[derive(Default)]
pub struct TranscriptionState {
    recording: Mutex<Option<Recording>>,
    /// The recording's live decode, beside it for its whole life.
    live: Mutex<Option<Live>>,
    engine: Engine,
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

/// The local recorder calls Tauri directly; the other paths accept server requests.
#[derive(Clone, Copy)]
enum DictationSource {
    Desktop,
    Server,
    Island,
    Phone,
}

impl DictationSource {
    fn check(self, model: &TranscriptionModel) -> Result<(), String> {
        if !matches!(self, Self::Desktop) && model.desktop_only_license.is_some() {
            return Err(format!("{} is for local desktop dictation only. Choose another model for server dictation.", model.name));
        }
        Ok(())
    }

    fn analytics_label(self) -> &'static str {
        match self {
            Self::Desktop | Self::Server => "app",
            Self::Island => "island",
            Self::Phone => "phone",
        }
    }
}

#[cfg(test)]
mod model_use_tests {
    use super::*;

    #[test]
    fn restricts_fourier_to_the_desktop_without_changing_existing_routes() {
        let fourier = catalog::find("oruk-fourier-2b").unwrap();
        let other = catalog::find("whisper-small").unwrap();
        assert!(DictationSource::Desktop.check(fourier).is_ok());
        for source in [DictationSource::Server, DictationSource::Island, DictationSource::Phone] {
            assert!(source.check(fourier).is_err());
            assert!(source.check(other).is_ok());
        }
    }
}

/// The selected model, if one is picked *and* still on disk.
///
/// Both halves matter: a model deleted after being selected leaves the
/// selection naming nothing, and treating that as ready is what would send a
/// recording into a load that fails.
async fn ready_model() -> Option<&'static TranscriptionModel> {
    let selected = settings::read().await.transcription.model?;
    let model = catalog::find(&selected)?;

    download::is_installed(model).await.then_some(model)
}

#[tauri::command]
pub async fn transcription_status() -> Result<TranscriptionStatus, String> {
    let stored = settings::read().await.transcription;

    // A failure here is a machine with no microphone, not a broken app: the
    // tab still has models to manage, so it draws with an empty device list.
    let devices = audio::list_input_devices().unwrap_or_default();

    Ok(TranscriptionStatus {
        models: catalog::MODELS.to_vec(),
        installed: download::installed_ids().await,
        ready: ready_model().await.is_some(),
        selected_model: stored.model,
        recommended: catalog::recommended().id.to_string(),
        devices,
        selected_device: stored.device,
        mute_while_recording: stored.mute_while_recording,
    })
}

/// Downloads a model, and selects it if nothing is selected yet.
///
/// Selecting is what makes one download enough to start dictating. Two things
/// it never does: replace a working choice — a reader adding a second model to
/// compare has not asked to switch to it — or select a download that was
/// called off.
#[tauri::command]
pub async fn download_transcription_model(app: AppHandle, model_id: String) -> Result<(), String> {
    let model = catalog::require(&model_id)?;

    let outcome = download::download(&app, model)
        .await
        .map_err(|e| e.to_string())?;

    // A cancel answers `Ok`, since it is what the reader asked for — but it
    // wrote no file, so selecting here would point the setting at a model that
    // is not on disk.
    if outcome == download::Downloaded::Cancelled {
        return Ok(());
    }

    // Re-read rather than checking before the download: it takes minutes, and
    // the reader may have selected something else in the meantime.
    settings::update(|next| {
        if next.transcription.model.is_none() {
            next.transcription.model = Some(model.id.to_string());
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    Ok(())
}

/// Calls off a running download. Harmless where none is running.
#[tauri::command]
pub async fn cancel_transcription_download(model_id: String) -> Result<(), String> {
    download::cancel_flag(&model_id, true);

    Ok(())
}

#[tauri::command]
pub async fn delete_transcription_model(
    state: State<'_, TranscriptionState>,
    model_id: String,
) -> Result<(), String> {
    let model = catalog::require(&model_id)?;

    // Before the file goes, or the copy in memory outlives the weights it was
    // read from and a deleted model keeps on transcribing.
    state.engine.unload().await;

    download::delete(model).await.map_err(|e| e.to_string())?;

    // Selecting a model that no longer exists is not a state worth keeping.
    settings::update(|next| {
        if next.transcription.model.as_deref() == Some(model_id.as_str()) {
            next.transcription.model = None;
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
pub async fn select_transcription_model(
    state: State<'_, TranscriptionState>,
    model_id: Option<String>,
) -> Result<(), String> {
    if let Some(id) = &model_id {
        catalog::require(id)?;
    }

    // The next transcription loads the newly picked weights rather than running
    // the previous model's.
    state.engine.unload().await;

    settings::update(|next| next.transcription.model = model_id)
        .await
        .map_err(|e| e.to_string())?;

    Ok(())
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
    open_recorder(&state, DictationSource::Desktop).await
}

/// Opens the microphone for the desktop window or a forwarded request.
async fn open_recorder(
    state: &TranscriptionState,
    source: DictationSource,
) -> Result<Option<StartRefusal>, String> {
    use std::sync::atomic::Ordering::SeqCst;
    let host = !matches!(source, DictationSource::Desktop);
    let sleeps = SLEEPS.load(SeqCst);
    let model = ready_model().await;
    if let Some(model) = model {
        source.check(model)?;
    }
    // Whoever starts last owns the recorder; `answer_host` claims it back after this.
    HOST_OWNS.store(false, SeqCst);
    // A sleep this client never stopped for is not its answer to a new recording.
    *state.interrupted[host as usize].lock().await = None;
    let Some(model) = model else {
        return Ok(Some(StartRefusal::NeedsModel));
    };

    if !microphone_permitted().await {
        return Ok(Some(StartRefusal::NeedsPermission));
    }

    let stored = settings::read().await.transcription;
    // `{:#}`, or the reader sees "could not open the microphone" with the
    // CoreAudio reason that would say why cut off behind it.
    let recording = Recording::start(stored.device.as_deref()).map_err(|e| format!("{e:#}"))?;

    // The load starts here and runs under the reader's own talking; a model
    // that streams then decodes while they talk. It used to start at launch
    // and on every model change too, which kept several hundred megabytes
    // resident for a reader who might never dictate — [`engine::IDLE_UNLOAD`]
    // drops it after a quiet spell instead.
    let live = Live::start(state.engine.clone(), model, recording.tap());

    // Replaces whatever was there, which stops it: two live streams would both
    // be filling buffers and only one could ever be read.
    let mut slot = state.recording.lock().await;
    // Under the lock [`stop_on_sleep`] takes after counting the sleep, so a sleep
    // landing during the open is either seen here or finds this recording there.
    if SLEEPS.load(SeqCst) != sleeps {
        return Err(if cfg!(target_os = "macos") { "The Mac went to sleep." } else { "The computer went to sleep." }.into());
    }
    *slot = Some(recording);
    *state.live.lock().await = Some(live);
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
/// other's: a start from the app hands it back to the app.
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
    // The server sets the Island tag from the connection; every call here is forwarded.
    let source = if args["via"] == "island" { DictationSource::Island } else { DictationSource::Server };
    if cmd == "start_transcription" {
        // Held across the check and the open; see `start_transcription`.
        let _starting = state.starting.lock().await;
        let owns = HOST_OWNS.load(SeqCst);
        // An Island recording found here is one the Island lost — it starts only
        // when idle, so a restarted Island would otherwise be locked out for good.
        if !owns && state.recording.lock().await.is_some() {
            return Some(Err("Dray is already dictating.".into()));
        }
        let started = open_recorder(&state, source).await;
        // A refused start replaced nothing, so a lost recording it found is
        // still the Island's to stop.
        HOST_OWNS.store(owns || matches!(started, Ok(None)), SeqCst);
        return Some(started.and_then(json));
    }
    let owns = HOST_OWNS.load(SeqCst);
    Some(match cmd {
        // Ahead of the ownership check: the window may have started since the
        // sleep, and the Island's interrupted words are still the Island's.
        "stop_transcription" => match take_interrupted(&state, true).await {
            Some(outcome) => json(outcome),
            None if !owns => Err("Dictation moved to Dray's window.".into()),
            None => {
                HOST_OWNS.store(false, SeqCst);
                finish_recording(&state, true, source).await.and_then(json)
            }
        },
        "cut_transcription" if !owns => Err("Dictation moved to Dray's window.".into()),
        "cut_transcription" => cut_transcription(&state, source).await.and_then(json),
        "transcription_level" if !owns => json(0.0),
        "transcription_level" => transcription_level(state).await.and_then(json),
        "cancel_transcription" if !owns => json(()),
        "cancel_transcription" => {
            HOST_OWNS.store(false, SeqCst);
            cancel_transcription(state).await.and_then(json)
        }
        _ => match args["path"].as_str() {
            Some(path) => retry(&state, path.to_string(), source).await.and_then(json),
            None => Err("retry_transcription wants a path".into()),
        },
    })
}

/// Runs the model over audio already parked on disk.
///
/// Shared by [`stop_transcription`] and [`retry_transcription`], so a retry
/// cannot drift from a first attempt — the deletion rule above all, which is the
/// one thing standing between a failed run and a lost recording.
///
/// `heard` is what the live decode made of the same audio, used where the
/// model that heard it is still the one selected. Check the source again because
/// the selected model can change between opening the microphone and retrying.
async fn transcribe_audio(
    state: &TranscriptionState,
    audio: Vec<f32>,
    saved: Option<PathBuf>,
    heard: Option<Heard>,
    source: DictationSource,
) -> TranscribeOutcome {
    let kept = || saved.as_ref().map(|p| p.to_string_lossy().into_owned());

    // Read after recording, not before: settings can change while the mic is
    // open, and the model that runs should be the one selected now.
    let Some(model) = ready_model().await else {
        return TranscribeOutcome::NeedsModel { audio_path: kept() };
    };

    let run = async {
        source.check(model).map_err(anyhow::Error::msg)?;
        if let Some(heard) = heard.filter(|h| h.model_id == model.id) {
            return heard.text;
        }
        let path = download::model_path(model).await?;

        state.engine.transcribe(model.id, &path, audio).await
    };

    match run.await {
        Ok(text) => {
            // The file was insurance against this run, and the run answered. An
            // empty answer counts: the model read the audio and found no words
            // in it, which is a verdict rather than a failure.
            if let Some(path) = &saved {
                recordings::discard(path).await;
            }

            if text.is_empty() {
                TranscribeOutcome::Empty
            } else {
                // Here rather than at the two commands, so a retry that finally
                // produced words counts like a stop that did. The words
                // themselves are never reported — only that dictation worked,
                // and with which model: nothing else says whether `recommended`
                // is a pick people keep, or which catalog entries are worth
                // carrying.
                crate::analytics::track(
                    "feature_used",
                    serde_json::json!({ "feature": "dictation", "model": model.id, "via": source.analytics_label() }),
                );
                TranscribeOutcome::Text(text)
            }
        }
        // `{:#}` rather than `to_string`, which prints the outermost context
        // alone — so every model failure read as the bare words "transcription
        // failed" with the cause it was wrapping thrown away.
        Err(e) => TranscribeOutcome::Failed {
            message: format!("{e:#}"),
            audio_path: kept(),
        },
    }
}

/// Stops the microphone and transcribes what was captured.
#[tauri::command]
pub async fn stop_transcription(
    state: State<'_, TranscriptionState>,
) -> Result<TranscribeOutcome, String> {
    finish_recording(&state, false, DictationSource::Desktop).await
}

/// The stop, for the window or for the Island where `host`. A recording the
/// Mac's sleep closed answers first: the client is stopping what it started.
async fn finish_recording(
    state: &TranscriptionState,
    host: bool,
    source: DictationSource,
) -> Result<TranscribeOutcome, String> {
    if let Some(outcome) = take_interrupted(state, host).await {
        return Ok(outcome);
    }
    let recording = state.recording.lock().await.take();
    let live = state.live.lock().await.take();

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

    Ok(transcribe_audio(&state, audio, saved, heard, source).await)
}

/// Transcribes what has been said so far and leaves the microphone open: the
/// Island's screenshot, taken mid-sentence, lands between the words before it
/// and the words after. A stop and a start would lose what was said between
/// the two. Nothing recording, or only silence, answers `Empty` — a cut with no
/// words before it is ordinary, not a microphone fault.
async fn cut_transcription(state: &TranscriptionState, source: DictationSource) -> Result<TranscribeOutcome, String> {
    let (captured, pending) = {
        let recording = state.recording.lock().await;
        let Some(recording) = recording.as_ref() else {
            return Ok(TranscribeOutcome::Empty);
        };
        let (captured, unpulled) = recording.cut().map_err(|e| e.to_string())?;
        // Sent under the recording's lock, so a stop's take — and its message
        // to the worker — lands after this cut's, never between the two.
        // Told even about a silent stretch, so the next starts a fresh stream.
        let pending = state.live.lock().await.as_ref().map(|live| live.cut(unpulled, captured.is_some()));
        (captured, pending)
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

    Ok(transcribe_audio(state, audio, saved, heard, source).await)
}

/// Runs a kept recording through the model again.
///
/// The path is the one a failing outcome handed out, and [`recordings::read`]
/// is what refuses anything outside the recordings directory — this opens a file
/// named by the frontend, so the directory is the only thing that says which
/// files it may.
#[tauri::command]
pub async fn retry_transcription(
    state: State<'_, TranscriptionState>,
    path: String,
) -> Result<TranscribeOutcome, String> {
    retry(&state, path, DictationSource::Desktop).await
}

/// [`retry_transcription`] for the window or, through the server, the island.
async fn retry(state: &TranscriptionState, path: String, source: DictationSource) -> Result<TranscribeOutcome, String> {
    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;

    Ok(transcribe_audio(state, audio, Some(path), None, source).await)
}

/// Transcribes a WAV another machine uploaded through `/upload` — a phone's
/// dictation, run on the Mac's server.
///
/// The server holds its own engine: the app's lives in the app's process,
/// which may not even be running. The upload is deleted once the model
/// answers, the recordings' own rule, and [`recordings::read`] refuses any
/// path outside `attachments/uploads`.
pub async fn transcribe_upload(path: String) -> Result<TranscribeOutcome, String> {
    static SERVER: std::sync::LazyLock<TranscriptionState> = std::sync::LazyLock::new(Default::default);

    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;

    Ok(transcribe_audio(&SERVER, audio, Some(path), None, DictationSource::Phone).await)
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
    state.recording.lock().await.take();
    state.live.lock().await.take();
    restore_other_audio().await;

    Ok(())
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
mod bench {
    use std::time::Instant;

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
        let kept = audio::trim_silence(audio.clone()).len();
        let trim = t.elapsed();

        engine.unload().await;
        let t = Instant::now();
        engine.warm(engine.token(), "bench".into(), path.clone()).await;
        let reload = t.elapsed();

        let secs = |n: usize| n as f32 / audio::TARGET_RATE as f32;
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
