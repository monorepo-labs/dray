use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dray_core::attachments::{Attachment, MAX_UPLOAD_BYTES};
use rune::Tx;
use ui_base::store::place::{LOCAL, split};
use ui_base::{App, Reply, Value, error_text, json};

use crate::tray::pinned;

/// How long a new task stays on another machine before its files go over, so
/// switching past several projects sends them to none of the ones passed.
pub const DWELL: Duration = Duration::from_millis(1000);

const TOO_BIG: &str = "Over 100MB, the most a remote server takes.";

/// One file on its way to another machine. A session there cannot read a path
/// on this one, so what is pinned goes over at once and the send names the
/// server's copy, `path`, instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Upload {
    pub sent: u64,
    pub total: u64,
    pub path: Option<String>,
    pub error: Option<String>,
}

type Landed = Result<String, String>;
type Done = Box<dyn FnOnce(&mut App, Landed, &mut Tx)>;
/// The server and the path there or here.
type Key = (String, String);

struct Entry {
    /// Which transfer this is, so one still running after its tile went can't
    /// report for the one that took its place.
    transfer: u64,
    state: Upload,
}

/// The composer on screen, whose tray is kept uploading.
#[derive(Clone)]
struct Kept {
    key: Option<String>,
    server: String,
    holding: bool,
    turn: u64,
}

#[derive(Default)]
struct Uploads {
    /// By server and the path here, so a tile and the send that carries it find one upload.
    held: HashMap<Key, Entry>,
    /// By server and the path a copy landed at, the file here it was made from.
    /// Paths alone, so kept for good.
    originals: HashMap<Key, String>,
    /// By an unsent prompt's id, the uploads its send waits on.
    waiting: HashMap<String, Vec<Key>>,
    /// By transfer, who to tell. Apart from the entry, since forgetting that
    /// must not leave a send unanswered.
    running: HashMap<u64, Vec<Done>>,
    transfers: u64,
    kept: Option<Kept>,
    /// The server the composer on screen is on, whether it is a new task's, and since when.
    arrived: Option<(String, bool, Instant)>,
    turns: u64,
}

impl Uploads {
    fn entry(&mut self, transfer: u64) -> Option<&mut Upload> {
        let mut held = self.held.values_mut();
        held.find(|e| e.transfer == transfer).map(|e| &mut e.state)
    }
}

/// Sends `path` to `server`, unless it is on its way or there, and tells `done`
/// where it landed. A failed one starts over, so a send retries what a dropped
/// connection lost.
pub fn upload(
    app: &mut App,
    server: &str,
    path: &str,
    size: u64,
    tx: &mut Tx,
    done: impl FnOnce(&mut App, Landed, &mut Tx) + 'static,
) {
    // Already a server's own copy: a prompt queued there by another client and
    // cancelled here. Nothing on this machine to send.
    let (own, there) = split(path);
    if own != LOCAL {
        let landed = if own == server {
            Ok(there.to_string())
        } else {
            Err("This file is on another server.".into())
        };
        return done(app, landed, tx);
    }
    let up = app.part_mut::<Uploads>();
    match up.held.get(&(server.into(), path.into())) {
        Some(Entry { state, transfer }) if state.error.is_none() => {
            if let Some(landed) = state.path.clone() {
                return done(app, Ok(landed), tx);
            }
            return up.running.entry(*transfer).or_default().push(Box::new(done));
        }
        _ => {}
    }
    let transfer = begin(up, server, path, size, Box::new(done));
    if size > MAX_UPLOAD_BYTES {
        return settle(app, transfer, server, path, size, Err(TOO_BIG.into()), tx);
    }
    let args = json!({ "server": server, "path": path, "id": wire_id(server, path, transfer) });
    let (server, path) = (server.to_string(), path.to_string());
    app.call("upload_attachment", args, move |app, reply: Reply, tx| {
        let landed = match reply {
            Ok(Value::String(landed)) => Ok(landed),
            Ok(other) => Err(format!("unexpected answer: {other}")),
            Err(e) => Err(error_text(&e)),
        };
        settle(app, transfer, &server, &path, size, landed, tx);
    });
}

fn wire_id(server: &str, path: &str, transfer: u64) -> String {
    format!("{server}\n{path}\n{transfer}")
}

fn begin(up: &mut Uploads, server: &str, path: &str, size: u64, done: Done) -> u64 {
    up.transfers += 1;
    let state = Upload {
        total: size,
        ..Upload::default()
    };
    let transfer = up.transfers;
    up.held.insert((server.into(), path.into()), Entry { transfer, state });
    up.running.insert(transfer, vec![done]);
    transfer
}

fn settle(app: &mut App, transfer: u64, server: &str, path: &str, size: u64, landed: Landed, tx: &mut Tx) {
    let up = app.part_mut::<Uploads>();
    if let Ok(landed) = &landed {
        up.originals.insert((server.into(), landed.clone()), path.into());
    }
    if let Some(state) = up.entry(transfer) {
        match &landed {
            Ok(landed) => (state.sent, state.path) = (size, Some(landed.clone())),
            Err(e) => state.error = Some(e.clone()),
        }
    }
    for done in up.running.remove(&transfer).unwrap_or_default() {
        done(app, landed.clone(), tx);
    }
}

/// Sends every file and tells `done` where they landed, in order, or the first
/// thing that went wrong.
pub fn upload_all(
    app: &mut App,
    server: &str,
    files: &[Attachment],
    tx: &mut Tx,
    done: impl FnOnce(&mut App, Result<Vec<String>, String>, &mut Tx) + 'static,
) {
    if files.is_empty() {
        return done(app, Ok(Vec::new()), tx);
    }
    let wait = Rc::new(RefCell::new((vec![None; files.len()], Some(done))));
    for (at, file) in files.iter().enumerate() {
        let wait = wait.clone();
        upload(app, server, &file.path, file.size, tx, move |app, landed, tx| {
            let mut held = wait.borrow_mut();
            let answer = match landed {
                Ok(path) => {
                    held.0[at] = Some(path);
                    held.0.iter().cloned().collect::<Option<Vec<_>>>().map(Ok)
                }
                Err(e) => Some(Err(e)),
            };
            let told = answer.and_then(|a| held.1.take().map(|done| (a, done)));
            drop(held);
            if let Some((answer, done)) = told {
                done(app, answer, tx);
            }
        });
    }
}

/// Folds in an `upload_progress` event.
pub fn progress_event(app: &mut App, payload: &Value) {
    let id = payload["id"].as_str().unwrap_or_default();
    let transfer = id.rsplit_once('\n').and_then(|(_, n)| n.parse().ok());
    let Some(state) = transfer.and_then(|t| app.part_mut::<Uploads>().entry(t)) else {
        return;
    };
    if let (Some(sent), Some(total)) = (payload["sent"].as_u64(), payload["total"].as_u64()) {
        (state.sent, state.total) = (sent, total);
    }
}

/// Keeps the tray of the composer on screen uploading: starts each file with no
/// upload, now and whenever one is forgotten, since a send elsewhere may forget
/// a file this tray still holds. A failed one is left for the send to retry, or
/// a file that can't go over would be retried for ever.
///
/// A new task's files follow the reader from project to project, so they wait
/// out [`DWELL`] on a machine, bar one over the cap: that moves no bytes, and
/// its tile must say why Send does nothing.
pub fn keep_uploading(app: &mut App, key: Option<&str>, server: &str, new_task: bool, tx: &mut Tx) {
    let up = app.part_mut::<Uploads>();
    let since = match &up.arrived {
        Some((at, new, since)) if at == server && *new == new_task => *since,
        _ => Instant::now(),
    };
    up.arrived = Some((server.into(), new_task, since));
    up.turns += 1;
    let turn = up.turns;
    if server == LOCAL {
        up.kept = None;
        return;
    }
    let left = DWELL.saturating_sub(since.elapsed());
    let holding = (new_task || key.is_none()) && !left.is_zero();
    up.kept = Some(Kept {
        key: key.map(str::to_string),
        server: server.into(),
        holding,
        turn,
    });
    start_kept(app, tx);
    if let Some(handle) = app.handle().filter(|_| holding) {
        std::thread::spawn(move || {
            std::thread::sleep(left);
            handle.update(move |app, tx| dwelt(app, turn, tx));
        });
    }
}

/// The composer [`keep_uploading`] was for left the screen. What is on its way
/// carries on, nothing more starts, and a new task waits out [`DWELL`] afresh.
pub fn stop_uploading(app: &mut App) {
    let up = app.part_mut::<Uploads>();
    (up.kept, up.arrived) = (None, None);
}

/// The wait [`keep_uploading`] began as `turn` is out.
fn dwelt(app: &mut App, turn: u64, tx: &mut Tx) {
    if let Some(kept) = app.part_mut::<Uploads>().kept.as_mut().filter(|k| k.turn == turn) {
        kept.holding = false;
        start_kept(app, tx);
    }
}

pub(crate) fn start_kept(app: &mut App, tx: &mut Tx) {
    let Some(kept) = app.part_mut::<Uploads>().kept.clone() else {
        return;
    };
    let tray: Vec<(String, u64)> = pinned(app, kept.key.as_deref())
        .iter()
        .map(|p| (p.file.path.clone(), p.file.size))
        .collect();
    for (path, size) in tray {
        if kept.holding && size <= MAX_UPLOAD_BYTES {
            continue;
        }
        let held = &app.part_mut::<Uploads>().held;
        if !held.contains_key(&(kept.server.clone(), path.clone())) {
            upload(app, &kept.server, &path, size, tx, |_, _, _| {});
        }
    }
}

/// Drops these files' uploads, so each is read and sent again the next time it
/// is pinned: as it is attached, after a send has used it, once its tile is
/// taken off. Kept, a file edited and attached again would go over as it was at
/// first. On every server, since a new task's files can have gone to several.
pub fn forget(app: &mut App, paths: &[String], tx: &mut Tx) {
    let gone: HashSet<&String> = paths.iter().collect();
    let up = app.part_mut::<Uploads>();
    up.held.retain(|(_, path), _| !gone.contains(path));
    start_kept(app, tx);
}

/// The file here that `path`, a copy on `server`, was uploaded from. `None` for
/// a copy this app did not make.
pub fn original_of<'a>(app: &'a App, server: &str, path: &str) -> Option<&'a str> {
    let originals = &app.part::<Uploads>()?.originals;
    originals.get(&(server.into(), path.into())).map(String::as_str)
}

/// Draws prompt `event_id` as waiting on these uploads until [`stop_waiting`].
pub fn wait_for(app: &mut App, event_id: &str, server: &str, paths: &[String]) {
    let keys = paths.iter().map(|p| (server.to_string(), p.clone())).collect();
    app.part_mut::<Uploads>().waiting.insert(event_id.into(), keys);
}

/// The send holding `event_id` went out, or failed.
pub fn stop_waiting(app: &mut App, event_id: &str) {
    app.part_mut::<Uploads>().waiting.remove(event_id);
}

/// One tile's upload, or `None` where nothing has been sent for it.
pub fn upload_of(app: &App, server: &str, path: &str) -> Option<Upload> {
    let (own, there) = split(path);
    // A server's own copy is there already, which `upload` never records.
    if own == server {
        return Some(Upload {
            path: Some(there.into()),
            ..Upload::default()
        });
    }
    let held = &app.part::<Uploads>()?.held;
    held.get(&(server.into(), path.into())).map(|e| e.state.clone())
}

/// How far a send held on its uploads has got, 0 to 1 by bytes. `None` for a
/// prompt not held.
pub fn send_progress(app: &App, event_id: &str) -> Option<f32> {
    let up = app.part::<Uploads>()?;
    let states = up.waiting.get(event_id)?.iter().filter_map(|k| up.held.get(k));
    let (sent, total) = states.fold((0, 0), |(sent, total), e| (sent + e.state.sent, total + e.state.total));
    Some(if total > 0 { sent as f32 / total as f32 } else { 0.0 })
}

/// A file part of the way over, for a snapshot: a fixture's calls answer at once.
pub fn halfway(app: &mut App, server: &str, path: &str, sent: u64, total: u64) {
    let up = app.part_mut::<Uploads>();
    let transfer = begin(up, server, path, total, Box::new(|_, _, _| {}));
    if let Some(state) = up.entry(transfer) {
        state.sent = sent;
    }
}

#[cfg(test)]
#[path = "uploads_tests.rs"]
mod tests;
