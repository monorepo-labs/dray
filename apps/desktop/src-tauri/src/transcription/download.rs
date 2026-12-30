//! Getting a model onto disk, and knowing when one already is.
//!
//! Downloads are hundreds of megabytes over a link that may not survive them,
//! so nothing here trusts a file's existence: a model counts as installed only
//! at the catalog's exact size, and is verified against the catalog's hash
//! before it is moved into place. The failure this prevents is the quiet one —
//! a truncated GGUF loads far enough to produce garbage rather than an error.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use anyhow::{Context, Result};
use serde::Serialize;
use crate::sink::Sink;
use tokio::fs;
use ts_rs::TS;

use super::packs;
use super::catalog::{self, Choice, File, TranscriptionModel};
use crate::download::{download_verified, Cancelled};

/// Progress for the settings tab's bar.
///
/// Emitted rather than returned because a download outlives the dialog that
/// started it — closing settings mid-download must not cancel it, and reopening
/// must find it still running.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub model_id: String,
    pub received: u64,
    pub total: u64,
    /// Set once, on the last event, when the model failed to land.
    pub error: Option<String>,
    /// The reader called it off. Terminal, like `error`, and **not** derivable
    /// from the counts: a cancel is over without being complete, so the closing
    /// event carried `received: 0` against a non-zero total and the listener —
    /// which ends an entry on `error` or `received >= total` — read it as
    /// ordinary progress and put the row back at 0%, stuck offering Cancel for a
    /// task that was already gone.
    pub cancelled: bool,
}

/// `~/.dray/models/`, created on demand.
///
/// Beside the sessions and attachments rather than in the OS cache directory:
/// these are hundreds of megabytes the reader chose to download, and a cache is
/// a place the system is entitled to empty without asking.
pub async fn models_dir() -> Result<PathBuf> {
    crate::store::app_subdir("models").await
}

/// Where each of a choice's files is kept, in [`Choice::files`]' order.
pub async fn paths(choice: &Choice) -> Result<Vec<PathBuf>> {
    let dir = models_dir().await?;
    Ok(choice.files().iter().map(|f| dir.join(&f.path)).collect())
}

/// `model` with the language the reader has picked for it.
pub async fn chosen(model: &'static TranscriptionModel) -> Choice {
    Choice::of(model, &crate::settings::read().await.transcription)
}

/// Whether a model is on disk and the right size.
///
/// Size alone, not the hash: hashing 700MB takes long enough to be felt every
/// time the settings tab opens, and the hash is already checked at the one
/// moment it can catch anything — before a fresh download is moved into place.
pub async fn is_installed(choice: &Choice) -> bool {
    let Ok(dir) = models_dir().await else {
        return false;
    };
    for file in choice.files() {
        if !is_whole(&dir, &file).await {
            return false;
        }
    }
    true
}

async fn is_whole(dir: &Path, file: &File) -> bool {
    matches!(fs::metadata(dir.join(&file.path)).await, Ok(m) if m.len() == file.size_bytes)
}

/// Which catalog ids are currently installed, one with languages in the picked one.
pub async fn installed_ids() -> Vec<String> {
    let mut ids = Vec::new();

    for model in catalog::MODELS {
        if is_installed(&chosen(model).await).await {
            ids.push(model.id.to_string());
        }
    }

    ids
}

pub async fn delete(model: &'static TranscriptionModel) -> Result<()> {
    let removed = if model.picks.is_empty() {
        fs::remove_file(models_dir().await?.join(model.file_name())).await
    } else {
        // Every language's pack, whichever is picked. One on its way is called
        // off and waited for, or it would land in the folder just deleted.
        cancel_flag(model.id, true);
        let slot = in_flight_slot(model.id);
        let _running = slot.lock().await;
        cancel_flag(model.id, false);
        fs::remove_dir_all(models_dir().await?.join(packs::DIR)).await
    };

    match removed {
        Ok(()) => Ok(()),
        // Already gone is the outcome asked for.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).context("could not delete the model"),
    }
}

/// Downloads currently running, so one can be called off.
///
/// A cancelled entry is *removed* rather than set false, so "is this cancelled"
/// and "is this running" are one question. Keyed by model id, since that is
/// what the button in settings has to hand.
static CANCELLED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// Setting it asks a running download to stop, harmless where none is.
/// Cooperative rather than aborting the task: the stream loop owns a
/// half-written file and a hasher, and the one safe place to give up is between
/// chunks, where it can delete the `.part` on its way out.
pub fn cancel_flag(model_id: &str, set: bool) {
    let mut ids = CANCELLED.lock().expect("cancel set poisoned");

    if set {
        ids.insert(model_id.to_string());
    } else {
        ids.remove(model_id);
    }
}

fn is_cancelled(model_id: &str) -> bool {
    CANCELLED
        .lock()
        .expect("cancel set poisoned")
        .contains(model_id)
}

/// One running download per model, so a restart cannot race the task it is
/// restarting.
///
/// The window is real and small: cancelling drops the settings row's progress
/// entry **on the click**, before the backend has stopped, so Download is
/// offered again while the old task still sits awaiting its next chunk. Pressing
/// it cleared the shared cancel flag before the old task ever read it, leaving
/// two writers on one `.part` — and since each hasher is fed from its *own*
/// network stream rather than from the file, the interleaved result can pass
/// verification at exactly the right size and be renamed into place as a model
/// that loads far enough to produce garbage.
///
/// A per-model lock rather than a refusal: the second press is a reasonable
/// thing to do, and it only has to *wait*. The old task observes the flag at its
/// next chunk and releases, which is why the flag is cleared after the lock is
/// taken and not before.
static IN_FLIGHT: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn in_flight_slot(model_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    IN_FLIGHT
        .lock()
        .expect("in-flight set poisoned")
        .entry(model_id.to_string())
        .or_default()
        .clone()
}

/// Whether the bytes actually landed on disk.
///
/// A cancel is what the reader asked for, so [`download`] answers `Ok` — which
/// left the caller unable to tell it from a finished download, and it went on
/// to select a model that was never written. Selection then named a file
/// `is_installed` does not believe in, so the tab drew a tick beside a model
/// the composer kept refusing to dictate with. The distinction has to ride the
/// success path, since that is the path both take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Downloaded {
    Installed,
    Cancelled,
}

/// Streams the model to a temp file, verifies it, then renames it into place.
///
/// The rename is what makes the whole thing safe to interrupt: the real path
/// only ever holds a file that already passed verification, so a process killed
/// mid-download leaves a `.part` to be overwritten and nothing that
/// [`is_installed`] would believe.
pub async fn download(app: &Sink, model: &'static TranscriptionModel) -> Result<Downloaded> {
    // Held for the whole download. A restart blocks here until the task it is
    // restarting has seen its cancel flag and gone, which is what keeps the
    // `.part` to one writer.
    let slot = in_flight_slot(model.id);
    let _running = slot.lock().await;

    // Read once the last download is out of the way, so of two languages picked
    // in a row the later one is what both starts find to do.
    let choice = &chosen(model).await;
    let total = choice.size_bytes();

    // A second start — the CLI run again, or Settings and the CLI at once —
    // waits on the lock above and finds the first one's file in place.
    if is_installed(choice).await {
        emit(app, model, total, total, None, false);
        return Ok(Downloaded::Installed);
    }

    // After the lock, never before: clearing it while the previous task is still
    // reading it is exactly the race the lock exists to close.
    cancel_flag(model.id, false);
    // So the download is running from the first moment for anyone who asks,
    // before a slow link has sent its first 4MB.
    emit(app, model, 0, total, None, false);

    let result = fetch(app, choice).await;

    if let Err(e) = result {
        cancel_flag(model.id, false);

        // A cancel is what the reader asked for, so it ends the progress entry
        // without an error message the settings tab would have to draw.
        if e.downcast_ref::<Cancelled>().is_some() {
            emit(app, model, 0, total, None, true);
            return Ok(Downloaded::Cancelled);
        }

        emit(app, model, 0, total, Some(e.to_string()), false);

        return Err(e);
    }

    emit(app, model, total, total, None, false);

    Ok(Downloaded::Installed)
}

/// Fetches what `choice` has not got yet, one file after another under one bar.
async fn fetch(app: &Sink, choice: &Choice) -> Result<()> {
    let dir = models_dir().await?;
    let mut before = 0;
    for file in choice.files() {
        if !is_whole(&dir, &file).await {
            let path = dir.join(&file.path);
            let part = path.with_extension("part");
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder).await.context("could not create the model's folder")?;
            }
            if let Err(e) = stream_to(app, choice, &file, before, &part).await {
                let _ = fs::remove_file(&part).await;
                return Err(e);
            }
            fs::rename(&part, &path).await.context("could not move the downloaded model into place")?;
        }
        before += file.size_bytes;
    }
    Ok(())
}

async fn stream_to(app: &Sink, choice: &Choice, file: &File, before: u64, part: &Path) -> Result<()> {
    let model = choice.model;
    // The catalog's size is the one used for progress, not `content_length`:
    // the header can be absent or wrong, and it is also what the finished file
    // is checked against, so the bar and the check agree by construction.
    let total = choice.size_bytes();

    download_verified(
        &file.url,
        part,
        file.size_bytes,
        file.sha256,
        || is_cancelled(model.id),
        |received| emit(app, model, before + received, total, None, false),
    )
    .await
}

/// One progress event. `cancelled` is the closing event for a download the
/// reader called off.
fn emit(
    app: &Sink,
    model: &TranscriptionModel,
    received: u64,
    total: u64,
    error: Option<String>,
    cancelled: bool,
) {
    let progress = DownloadProgress {
        model_id: model.id.to_string(),
        received,
        total,
        error,
        cancelled,
    };
    note(&progress);
    let _ = app.emit("transcription_download_progress", progress);
}

/// The last progress of every download still running, and why the last one
/// of each model failed. Kept for whoever was not listening when the events
/// went out: `dray transcription download` polls it, and Settings opening on a
/// download the CLI started draws its bar from it.
static RUNNING: LazyLock<Mutex<HashMap<String, DownloadProgress>>> = LazyLock::new(Default::default);
static FAILED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn note(progress: &DownloadProgress) {
    let id = &progress.model_id;
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    if progress.error.is_some() || progress.cancelled || progress.received >= progress.total {
        running.remove(id);
        match &progress.error {
            Some(error) => failed.insert(id.clone(), error.clone()),
            None => failed.remove(id),
        };
    } else {
        running.insert(id.clone(), progress.clone());
        failed.remove(id);
    }
}

/// Marks a download running before its task has started, so a caller that
/// answers at once — `dray transcription download` — never reads the model as
/// neither installed nor downloading in between.
pub fn mark_started(choice: &Choice) {
    note(&DownloadProgress {
        model_id: choice.model.id.to_string(),
        received: 0,
        total: choice.size_bytes(),
        error: None,
        cancelled: false,
    });
}

/// Ends a [`mark_started`] whose download failed before saying anything itself.
pub fn mark_failed(choice: &Choice, error: String) {
    if RUNNING.lock().unwrap_or_else(|e| e.into_inner()).contains_key(choice.model.id) {
        note(&DownloadProgress {
            model_id: choice.model.id.to_string(),
            received: 0,
            total: choice.size_bytes(),
            error: Some(error),
            cancelled: false,
        });
    }
}

/// Downloads running now, by model id.
pub fn running() -> Vec<DownloadProgress> {
    let mut list: Vec<_> = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
    list.sort_by(|a, b| a.model_id.cmp(&b.model_id));
    list
}

/// Why the last download of `model_id` failed, until another starts.
pub fn failure(model_id: &str) -> Option<String> {
    FAILED.lock().unwrap_or_else(|e| e.into_inner()).get(model_id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ids are namespaced by the catalog, so these use names no model has —
    /// the flag set is process-wide and a real id would leak between tests.
    #[test]
    fn cancelling_marks_only_the_named_download() {
        cancel_flag("test-cancel-a", true);

        assert!(is_cancelled("test-cancel-a"));
        assert!(!is_cancelled("test-cancel-b"));

        cancel_flag("test-cancel-a", false);
    }

    /// The flag is cleared at the *start* of a download, or a model cancelled
    /// once could never be downloaded again for the life of the process.
    #[test]
    fn clearing_lets_a_download_run_again() {
        cancel_flag("test-cancel-retry", true);
        assert!(is_cancelled("test-cancel-retry"));

        cancel_flag("test-cancel-retry", false);

        assert!(!is_cancelled("test-cancel-retry"));
    }

    /// `dray transcription download` reads progress off this record alone, so
    /// a finished download must leave it, and a failed one must say why until
    /// the next attempt starts.
    #[test]
    fn the_record_follows_a_download_to_its_end() {
        let progress = |received, error: Option<&str>| DownloadProgress {
            model_id: "test-record".into(),
            received,
            total: 10,
            error: error.map(str::to_string),
            cancelled: false,
        };
        let running = || running().into_iter().find(|d| d.model_id == "test-record").map(|d| d.received);

        note(&progress(4, None));
        assert_eq!(running(), Some(4));

        note(&progress(0, Some("disk full")));
        assert_eq!(running(), None);
        assert_eq!(failure("test-record").as_deref(), Some("disk full"));

        note(&progress(0, None));
        assert_eq!(failure("test-record"), None, "a new attempt clears the old failure");
        note(&progress(10, None));
        assert_eq!(running(), None);
    }

    #[test]
    fn an_untouched_model_is_not_cancelled() {
        assert!(!is_cancelled("test-cancel-never-touched"));
    }

    /// `download` distinguishes a cancel from a real failure by downcasting,
    /// so the error has to survive the trip through `anyhow`.
    #[test]
    fn cancelled_survives_being_boxed_as_anyhow() {
        let e: anyhow::Error = Cancelled.into();

        assert!(e.downcast_ref::<Cancelled>().is_some());
        assert_eq!(e.to_string(), "download cancelled");
    }
}
