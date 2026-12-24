//! What is attached to a prompt before it is sent: the tray of each composer,
//! its files' way to another machine, and which runs of a sent message are files.
//!
//! The composer, the transcript and the send all ask here; the tray and the
//! drop target are drawn by `part-attachments`.

mod paste;
mod picker;
mod sent;
mod tray;
mod uploads;

pub use dray_core::attachments::{Attachment, MAX_UPLOAD_BYTES};
pub use paste::paste;
pub use picker::{Pick, pick_paths};
pub use sent::{Claim, ClaimKind, Guess, Reading, ask_sent_files, mention_guesses, sent_file_claims, sent_files};
pub use tray::{Pinned, add, clear, files, pick, pinned, restore, take_off};
pub use uploads::{
    DWELL, Upload, forget, halfway, keep_uploading, original_of, progress_event, send_progress, stop_uploading,
    stop_waiting, upload, upload_all, upload_of, wait_for,
};

use rune::Tx;
use ui_base::{App, Reply, Value, store::place::LOCAL};

/// `App::call` to one machine. The app reaches This Mac's server alone today,
/// and asking it about another machine's file would answer for the wrong disk.
fn call_on(
    app: &mut App,
    server: &str,
    cmd: &str,
    args: Value,
    tx: &mut Tx,
    land: impl FnOnce(&mut App, Reply, &mut Tx) + Send + 'static,
) {
    if server == LOCAL {
        app.call(cmd, args, land);
    } else {
        land(app, Err("the server is not connected".into()), tx);
    }
}
