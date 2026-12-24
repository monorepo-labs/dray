//! What this server is having a provider make, written down before it asks
//! (#2518): a crash with a create unanswered or a snapshot saving left it on
//! the reader's bill with nothing here that knew of it. The next server
//! settles what the last one left ([`super::settle_notes`]).
//!
//! A file of its own, never a field on a base or a machine: an older Dray
//! rewrites those whole without the fields it doesn't know, and deletes a
//! machine row with no sandbox. This one it never opens. In this server's home,
//! not the folder dev builds share, so a note is only ever this server's own.

use super::sandbox::{Account, Begun, Conn, Refusal, Source};
use super::{holds, Held, Hold};
use crate::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "sandbox-notes.json";

/// How long a provider answers a create's key with the sandbox it made
/// (E2B's and Agent37's docs), in seconds. Asked later, it would only make
/// another.
pub const KEY_LIFE: i64 = 24 * 60 * 60;

/// A create or a fork, whole: a key asked again with another body is refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    Create { image: bool, from: String, name: String, size: String, files: Vec<(String, String)> },
    /// `home`: of the sign-ins sandbox, which each ask holds
    /// [`super::OPENING`] for. Held by the caller, a cancel would let go of it
    /// with the fork still running.
    Fork { source: String, size: String, home: bool },
}

impl Ask {
    pub async fn make(&self, c: &Conn, once: &str) -> Result<Begun, Refusal> {
        match self {
            Ask::Create { image, from, name, size, files } => {
                let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
                let from = if *image { Source::Image(from) } else { Source::Snapshot(from) };
                c.begin(once, from, name, size, &files).await
            }
            Ask::Fork { source, size, home } => {
                let _one = match home {
                    true => Some(super::OPENING.of(c.account).lock_owned().await),
                    false => None,
                };
                c.fork(once, source, size).await.map(Begun::made)
            }
        }
    }
}

/// What a note is of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Noted {
    /// Asked for, and not answered yet. The machine's token goes with it.
    Asked(Ask),
    Sandbox(String),
    Snapshot(String),
    /// Dray's own image, kept in the reader's account once it is saved.
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// An ask's idempotency key too.
    id: String,
    account: String,
    /// Unix seconds.
    at: i64,
    pub noted: Noted,
}

impl Row {
    /// How many seconds ago it was written.
    pub fn age(&self) -> i64 {
        chrono::Utc::now().timestamp() - self.at
    }
}

/// The notes something in this process is seeing to, by id.
static HELD: Held = std::sync::Mutex::new(Vec::new());

/// One note, held. Dropped before it is [`Note::forget`]ten it stays in the
/// file, and is settled within the minute.
#[derive(Debug)]
pub struct Note(Hold);

impl Note {
    pub async fn new(p: Account, noted: Noted) -> Result<Note, String> {
        let row = Row { id: uuid::Uuid::new_v4().to_string(), account: p.id(), at: chrono::Utc::now().timestamp(), noted };
        let note = Note(Hold::on(&HELD, &row.id));
        let row = serde_json::to_value(row).map_err(|e| e.to_string())?;
        edit(|rows| rows.push(row)).await?;
        Ok(note)
    }

    pub fn id(&self) -> &str {
        &self.0 .1
    }

    /// An ask answered with sandbox `id`.
    pub async fn made(&self, id: &str) {
        let made = serde_json::to_value(Noted::Sandbox(id.into())).unwrap_or_default();
        self.edited(|rows, at| rows[at]["noted"] = made).await;
    }

    pub async fn forget(self) {
        self.edited(|rows, at| drop(rows.remove(at))).await;
    }

    async fn edited(&self, change: impl FnOnce(&mut Vec<Value>, usize)) {
        let done = edit(|rows| {
            if let Some(at) = rows.iter().position(|r| r["id"] == self.id()) {
                change(rows, at);
            }
        });
        if let Err(e) = done.await {
            eprintln!("[byo] couldn't write {FILE}: {e}");
        }
    }
}

/// `p`'s notes nothing in this process holds, held from here on. Read and held
/// under the file's lock, which a note is also taken out under before its hold
/// ends, so one just seen to is never taken for one left.
pub async fn left(p: Account) -> Vec<(Note, Row)> {
    let _one = WRITING.lock().await;
    let Ok(rows) = read().await else { return Vec::new() };
    // One a newer Dray wrote in words this one doesn't know stays for it.
    let rows = rows.into_iter().filter_map(|r| serde_json::from_value::<Row>(r).ok());
    rows.filter(|r| r.account == p.id() && !holds(&HELD, &r.id)).map(|r| (Note(Hold::on(&HELD, &r.id)), r)).collect()
}

static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn read() -> Result<Vec<Value>, String> {
    let home = store::get_home_app_dir().await.map_err(|e| format!("{e:#}"))?;
    store::read_json(&home.join(FILE)).await.map_err(|e| format!("{e:#}"))
}

async fn edit(change: impl FnOnce(&mut Vec<Value>)) -> Result<(), String> {
    let one = WRITING.lock().await;
    let mut rows = read().await?;
    change(&mut rows);
    let path = store::get_home_app_dir().await.map_err(|e| format!("{e:#}"))?.join(FILE);
    let body = serde_json::to_vec(&rows).map_err(|e| e.to_string())?;
    // On the disk before anything is asked for: a power cut is a crash too.
    // The lock goes with it, for a caller cancelled meanwhile.
    let write = move || {
        let _one = one;
        store::write_private_atomic(&path, &body).and_then(|()| store::sync_parent(&path))
    };
    tokio::task::spawn_blocking(write).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}
