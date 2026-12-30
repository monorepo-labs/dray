//! Speech to text, on the machine that holds the model.
//!
//! The reader presses the mic in the composer, talks, presses it again, and the
//! words land in the draft. The model runs on this machine, or on a server the
//! reader picked under "Transcribe on" — never on a service. The only network
//! calls are downloading a model, an explicit press, and handing a recording to
//! that picked server.
//!
//! Split nine ways: [`catalog`] is what is on offer and [`packs`] the languages
//! of the one model that has files for each, [`download`] gets it onto disk,
//! [`engine`] runs it through the library [`session`] picks, [`vad`] cuts the pauses, and [`recordings`] holds
//! the audio until words come back — all of which a server with no screen runs
//! too, for a phone's upload or a desktop's. On the desktop alone, [`audio`]
//! captures, [`live`] decodes while the reader is still talking, and
//! [`recorder`] is the microphone's commands.
//!
//! **No model ships with the app.** A recording pressed with nothing installed
//! answers `StartRefusal::NeedsModel`, which is what opens settings on the
//! transcription tab. Downloading hundreds of megabytes on a first press is not
//! a thing to do to somebody who has not asked for it.

#[cfg(feature = "desktop")]
#[path = "audio.rs"]
pub mod audio;
#[path = "catalog.rs"]
pub mod catalog;
#[path = "download.rs"]
pub mod download;
#[path = "engine.rs"]
pub mod engine;
#[cfg(feature = "desktop")]
#[path = "live.rs"]
pub mod live;
#[cfg(feature = "desktop")]
#[path = "recorder.rs"]
pub mod recorder;
#[path = "packs.rs"]
pub mod packs;
#[path = "recordings.rs"]
pub mod recordings;
#[path = "session.rs"]
pub mod session;
#[path = "vad.rs"]
pub mod vad;

#[cfg(feature = "desktop")]
pub use recorder::{answer_host, app, serve_host, stop_on_sleep};

use std::path::PathBuf;
use std::sync::LazyLock;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings;
use crate::sink::Sink;
use catalog::{Choice, TranscriptionModel};
use download::DownloadProgress;
use engine::Engine;

/// The dictation commands an app's server hands to the app, which holds the
/// microphone.
pub const HOSTED: [&str; 6] = [
    "start_transcription",
    "stop_transcription",
    "cut_transcription",
    "transcription_level",
    "cancel_transcription",
    "retry_transcription",
];

/// An input the reader can pick in settings.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct InputDevice {
    /// Also the identity: devices are stored and matched by name.
    ///
    /// cpal offers an enumeration index too, and Handy persists that. It is the
    /// wrong key — the order changes when a USB mic is unplugged, so a stored
    /// index silently starts naming a different device.
    pub name: String,
    pub is_default: bool,
}

/// Everything the transcription tab draws in one read, for one machine.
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
    /// The language a model with `picks` is told to expect, by its code.
    pub language: String,
    /// Suggested for this machine, and only a suggestion.
    pub recommended: String,
    /// Empty on a server, which has no microphone of its own to offer.
    pub devices: Vec<InputDevice>,
    /// Stored device name, or `None` for the system default.
    pub selected_device: Option<String>,
    /// Whether the speakers are silenced while the microphone is open.
    pub mute_while_recording: bool,
    /// False where no model is installed, or the picked one has been deleted.
    pub ready: bool,
    /// Downloads running now, however they were started: one begun with
    /// `dray transcription download` over SSH still draws its bar here.
    pub downloads: Vec<DownloadProgress>,
    /// Why this machine cannot run a model at all, where it cannot.
    pub unsupported: Option<String>,
    /// The server the desktop's dictation runs on, `None` for this machine.
    /// Only the desktop reads it.
    pub transcribe_on: Option<String>,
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
///
/// `Deserialize` too: a desktop dictating on a server reads the server's answer
/// back into one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum TranscribeOutcome {
    Text(String),
    /// Words, with the recording kept until the draft they landed in is sent
    /// or emptied, so a bad transcript can be read again
    /// (`discard_recording`). Only the app's own window is answered this: the
    /// Island and phones read `Text`, and an older reader takes an unknown
    /// kind as a failure.
    #[serde(rename_all = "camelCase")]
    TextKept { text: String, audio_path: String },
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

/// What the live decode made of a recording, and with which model.
pub struct Heard {
    pub choice: Choice,
    pub text: Result<String>,
}

/// The process's one engine: the desktop's microphone and a server's uploads
/// both run through it, so a delete or a switch unloads the copy either uses.
pub fn engine() -> &'static Engine {
    static ENGINE: LazyLock<Engine> = LazyLock::new(Engine::default);
    &ENGINE
}

/// The selected model, if one is picked *and* still on disk.
///
/// Both halves matter: a model deleted after being selected leaves the
/// selection naming nothing, and treating that as ready is what would send a
/// recording into a load that fails.
async fn ready_model() -> Option<Choice> {
    let picks = settings::read().await.transcription;
    let choice = Choice::of(catalog::find(picks.model.as_deref()?)?, &picks);

    download::is_installed(&choice).await.then_some(choice)
}

/// Whether a phone may send this server its dictation: the CPU can run the
/// engine and a model is ready. Read into the welcome, so a server whose
/// model is still downloading draws no mic until the next connect.
pub async fn dictation_ready() -> bool {
    unsupported().is_none() && ready_model().await.is_some()
}

/// Why this CPU cannot run the engine `dray-serve` ships, or `None`.
///
/// The server's engine is compiled for a floor — AVX2 on x86, dotprod on Arm
/// Linux (release-cli.yml) — and below it ggml dies on an illegal instruction,
/// taking every session with it. Asked before any load, so such a machine says
/// so instead. The desktop picks its CPU code at runtime and needs no check.
pub fn unsupported() -> Option<String> {
    #[cfg(all(not(feature = "desktop"), target_arch = "x86_64"))]
    if !(std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma") && std::is_x86_feature_detected!("f16c")) {
        return Some("This server's CPU has no AVX2, which transcription needs.".into());
    }
    #[cfg(all(not(feature = "desktop"), target_arch = "aarch64", target_os = "linux"))]
    if !(std::arch::is_aarch64_feature_detected!("dotprod") && std::arch::is_aarch64_feature_detected!("fp16")) {
        return Some("This server's CPU is older than Armv8.2, which transcription needs.".into());
    }
    None
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn transcription_status() -> Result<TranscriptionStatus, String> {
    let stored = settings::read().await.transcription;

    // A failure here is a machine with no microphone, not a broken app: the
    // tab still has models to manage, so it draws with an empty device list.
    #[cfg(feature = "desktop")]
    let devices = audio::list_input_devices().unwrap_or_default();
    #[cfg(not(feature = "desktop"))]
    let devices = Vec::new();

    Ok(TranscriptionStatus {
        // Sized as set: a language is its own download.
        models: catalog::MODELS
            .iter()
            .map(|m| TranscriptionModel { size_bytes: Choice::of(m, &stored).size_bytes(), ..m.clone() })
            .collect(),
        language: stored.language.as_deref().and_then(packs::find).map_or(packs::DEFAULT, |l| l.code).to_string(),
        installed: download::installed_ids().await,
        ready: ready_model().await.is_some(),
        selected_model: stored.model,
        recommended: catalog::recommended().id.to_string(),
        devices,
        selected_device: stored.device,
        mute_while_recording: stored.mute_while_recording,
        downloads: download::running(),
        unsupported: unsupported(),
        transcribe_on: stored.server,
    })
}

/// Downloads a model, and selects it if nothing is selected yet.
///
/// Selecting is what makes one download enough to start dictating. Two things
/// it never does: replace a working choice — a reader adding a second model to
/// compare has not asked to switch to it — or select a download that was
/// called off.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn download_transcription_model(sink: Sink, model_id: String) -> Result<(), String> {
    let model = catalog::require(&model_id)?;

    let outcome = download::download(&sink, model)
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
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn cancel_transcription_download(model_id: String) -> Result<(), String> {
    download::cancel_flag(&model_id, true);

    Ok(())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn delete_transcription_model(model_id: String) -> Result<(), String> {
    let model = catalog::require(&model_id)?;

    // Before the file goes, or the copy in memory outlives the weights it was
    // read from and a deleted model keeps on transcribing.
    engine().unload().await;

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

/// Picks the language TinyASR is told to expect. Fetching its pack is a
/// `download_transcription_model` of its own, so it draws and fails as one.
pub async fn select_transcription_language(language: String) -> Result<(), String> {
    let picked = packs::find(&language).ok_or_else(|| format!("unknown language \"{language}\""))?;

    settings::update(|next| next.transcription.language = Some(picked.code.to_string()))
        .await
        .map_err(|e| e.to_string())?;

    // A pack still on its way is of a language no longer wanted.
    for model in catalog::MODELS.iter().filter(|m| !m.picks.is_empty()) {
        if download::running().iter().any(|d| d.model_id == model.id) {
            download::cancel_flag(model.id, true);
        }
    }
    engine().unload().await;

    Ok(())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn select_transcription_model(model_id: Option<String>) -> Result<(), String> {
    if let Some(id) = &model_id {
        catalog::require(id)?;
    }

    // The next transcription loads the newly picked weights rather than running
    // the previous model's.
    engine().unload().await;

    settings::update(|next| next.transcription.model = model_id)
        .await
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Runs the model over audio already parked on disk.
///
/// Shared by every stop, retry and upload, so a retry cannot drift from a first
/// attempt — the deletion rule above all, which is the one thing standing
/// between a failed run and a lost recording.
///
/// `heard` is what the live decode made of the same audio, used where the
/// model that heard it is still the one selected. `via` is who dictated —
/// `app`, `island` or `phone` — for the report alone. `keep` is the app's own
/// window, which keeps the file behind its words (`TextKept`).
async fn transcribe_audio(audio: Vec<f32>, saved: Option<PathBuf>, heard: Option<Heard>, via: &'static str, keep: bool) -> TranscribeOutcome {
    let kept = || saved.as_ref().map(|p| p.to_string_lossy().into_owned());

    if let Some(message) = unsupported() {
        return TranscribeOutcome::Failed { message, audio_path: kept() };
    }

    // Read after recording, not before: settings can change while the mic is
    // open, and the model that runs should be the one selected now.
    let Some(choice) = ready_model().await else {
        return TranscribeOutcome::NeedsModel { audio_path: kept() };
    };

    let run = async {
        if let Some(heard) = heard.filter(|h| h.choice == choice) {
            return heard.text;
        }
        let files = download::paths(&choice).await?;

        engine().transcribe(choice, &files, audio).await
    };

    match run.await {
        Ok(text) => {
            // The file was insurance against this run, and the run answered. An
            // empty answer counts: the model read the audio and found no words
            // in it, which is a verdict rather than a failure. Words for the
            // app's window keep it, until their draft is sent or emptied.
            if let Some(path) = &saved {
                if text.is_empty() || !keep {
                    recordings::discard(path).await;
                }
            }

            if text.is_empty() {
                TranscribeOutcome::Empty
            } else {
                // Here rather than at the commands, so a retry that finally
                // produced words counts like a stop that did. The words
                // themselves are never reported — only that dictation worked,
                // and with which model: nothing else says whether `recommended`
                // is a pick people keep, or which catalog entries are worth
                // carrying.
                crate::analytics::track(
                    "feature_used",
                    serde_json::json!({ "feature": "dictation", "model": choice.model.id, "via": via }),
                );
                match kept().filter(|_| keep) {
                    Some(audio_path) => TranscribeOutcome::TextKept { text, audio_path },
                    None => TranscribeOutcome::Text(text),
                }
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

/// `dray transcription`'s requests, answered with the list as it stands after.
/// A download is started and left running; the CLI polls this for progress.
pub async fn answer_cli(request: dray_proto::Request, sink: &Sink) -> Result<dray_proto::Response> {
    use dray_proto::Request;

    let changed = matches!(request, Request::DeleteTranscription(_) | Request::SelectTranscription(_));
    match request {
        Request::DownloadTranscription(r) => {
            let model = catalog::require(&r.model).map_err(anyhow::Error::msg)?;
            let choice = download::chosen(model).await;
            if unsupported().is_none() && !download::is_installed(&choice).await {
                download::mark_started(&choice);
                let sink = sink.clone();
                tokio::spawn(async move {
                    if let Err(e) = download_transcription_model(sink, model.id.to_string()).await {
                        download::mark_failed(&choice, e);
                    }
                });
            }
        }
        Request::CancelTranscriptionDownload(r) => cancel_transcription_download(r.model).await.map_err(anyhow::Error::msg)?,
        Request::DeleteTranscription(r) => delete_transcription_model(r.model).await.map_err(anyhow::Error::msg)?,
        Request::SelectTranscription(r) => {
            let model = catalog::require(&r.model).map_err(anyhow::Error::msg)?;
            // A pick naming nothing on disk is the state delete exists to clear.
            if !download::is_installed(&download::chosen(model).await).await {
                anyhow::bail!("{} is not downloaded here. Run `dray transcription download {}` first.", model.name, model.id);
            }
            select_transcription_model(Some(r.model)).await.map_err(anyhow::Error::msg)?;
        }
        _ => {}
    }
    // An open Settings page reads a server's models when it opens and after
    // its own clicks; this is how it hears of a change made over SSH.
    // Downloads need none, their progress events already reach it.
    if changed {
        let _ = sink.emit("transcription_changed", ());
    }
    let status = transcription_status().await.map_err(anyhow::Error::msg)?;
    let models = status
        .models
        .iter()
        .map(|m| dray_proto::TranscriptionModelSummary {
            id: m.id.to_string(),
            name: m.name.to_string(),
            size_bytes: m.size_bytes,
            languages: m.languages.to_string(),
            installed: status.installed.iter().any(|id| id == m.id),
            selected: status.selected_model.as_deref() == Some(m.id),
            recommended: status.recommended == m.id,
            downloading: status.downloads.iter().find(|d| d.model_id == m.id).map(|d| d.received),
            failed: download::failure(m.id),
        })
        .collect();
    Ok(dray_proto::Response::Transcription { models, unsupported: status.unsupported })
}

/// Transcribes a WAV another machine uploaded through `/upload` — a phone's
/// dictation, or a desktop's whose "Transcribe on" names this server.
///
/// The server holds its own engine: on a Mac the app's lives in the app's
/// process, which may not even be running. The upload and its folder are
/// deleted after the run, failed or not, and [`recordings::read`] refuses
/// any path outside `attachments/uploads`. `via` is `app` from a desktop;
/// phones send none.
pub async fn transcribe_upload(path: String, via: Option<String>) -> Result<TranscribeOutcome, String> {
    let path = PathBuf::from(path);
    let audio = recordings::read(&path).await.map_err(|e| format!("{e:#}"))?;
    let via = if via.as_deref() == Some("app") { "remote_app" } else { "phone" };

    // Gone whatever the answer: every sender keeps its own copy and a retry
    // uploads that again, so one left here after a failure is never read.
    let outcome = transcribe_audio(audio, None, None, via, false).await;
    recordings::discard(&path).await;
    if let Some(dir) = path.parent() {
        // `remove_dir` takes only an empty folder, so a path `read` accepted
        // can never cost anything beside the upload itself.
        let _ = tokio::fs::remove_dir(dir).await;
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop reads a server's answer back with the same type it sent, so
    /// every variant has to survive the wire in the shape the frontend reads.
    #[test]
    fn an_outcome_reads_back_from_the_wire() {
        let outcomes = [
            TranscribeOutcome::Text("hello".into()),
            TranscribeOutcome::TextKept { text: "hello".into(), audio_path: "/x.wav".into() },
            TranscribeOutcome::NeedsModel { audio_path: Some("/x.wav".into()) },
            TranscribeOutcome::NoAudio,
            TranscribeOutcome::Empty,
            TranscribeOutcome::Failed { message: "no".into(), audio_path: None },
        ];
        for outcome in outcomes {
            let wire = serde_json::to_value(&outcome).unwrap();
            assert_eq!(serde_json::from_value::<TranscribeOutcome>(wire).unwrap(), outcome);
        }
        let needs = serde_json::json!({ "kind": "needsModel", "value": { "audioPath": "/x.wav" } });
        assert_eq!(
            serde_json::from_value::<TranscribeOutcome>(needs).unwrap(),
            TranscribeOutcome::NeedsModel { audio_path: Some("/x.wav".into()) },
        );
    }

    /// The desktop build picks its CPU code at runtime, so nothing there may
    /// ever refuse a machine for its CPU.
    #[cfg(feature = "desktop")]
    #[test]
    fn the_desktop_never_refuses_a_cpu() {
        assert_eq!(unsupported(), None);
    }

    /// A model id the catalog does not hold is refused before anything runs.
    #[tokio::test]
    async fn the_cli_cannot_download_a_model_nobody_offers() {
        let sink = Sink::new(|_, _| {});
        let request = dray_proto::Request::DownloadTranscription(dray_proto::TranscriptionModelRef { model: "nope".into() });
        assert!(answer_cli(request, &sink).await.is_err());
    }
}
