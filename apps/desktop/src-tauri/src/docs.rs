//! The disk half of the docs panel: read one markdown file, write it back.
//!
//! Both commands answer about a path the reader arrived at by clicking a link
//! in a transcript, so every refusal here reaches them as a sentence in the
//! panel rather than as a log line.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use crate::sink::Sink;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ts_rs::TS;

/// Past this a doc is refused rather than read. It happens to match `git.rs`'s
/// own `MAX_BLOB`, and is kept separate because that one means "a blob whose
/// diff we will render" — this one means a document small enough to read and
/// edit in a third of a window.
const MAX_DOC: u64 = 1 << 20;

/// What a save did. `Stale` is not an error: the file moved under the reader,
/// so their text is still in the editor and theirs to force through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "events.ts")]
#[serde(rename_all = "snake_case")]
pub enum SaveOutcome {
    Saved,
    Stale,
}

/// Reads one doc for the panel, or names why it can't.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn read_doc(path: String) -> Result<String, String> {
    let bytes = read_file_capped(&path, MAX_DOC).await?;
    // Withheld rather than mangled: `from_utf8_lossy` would swap every invalid
    // byte for U+FFFD and draw a confident view of a file that never existed —
    // which the reader could then save back over the real one.
    String::from_utf8(bytes).map_err(|_| "Not UTF-8 text — nothing to show.".to_string())
}

/// Writes a doc back, refusing to clobber a file that changed underneath.
///
/// `expect` is the text the editor was opened on: it is re-read here and
/// compared, and a difference answers `Stale` with nothing written. `None` is
/// the reader's own force — they were shown the clash and chose to overwrite —
/// so it writes without comparing.
///
/// **The comparison is a check, not a lock, and cannot be made into one.** A
/// writer that lands between the read and the write is overwritten and this
/// still answers `Saved`. Nothing here closes that: POSIX has no conditional
/// write, and an advisory lock only binds writers who take it — the writer this
/// guards against is an agent's own CLI, which takes none. What the check does
/// buy is the case it was built for, where the file was rewritten at some point
/// while the editor sat open, which is a window of minutes rather than of the
/// microseconds between these two calls.
#[cfg_attr(feature = "desktop", tauri::command)]
pub async fn save_doc(
    path: String,
    text: String,
    expect: Option<String>,
) -> Result<SaveOutcome, String> {
    // Checked on the way in as well as on the way out, or a reader could paste
    // their way past the cap and save a file the panel then refuses to reopen.
    if text.len() as u64 > MAX_DOC {
        return Err(TOO_LARGE.to_string());
    }

    // The save creates what it can't find, so this check is the whole of
    // what keeps a mistyped path from quietly becoming a new file.
    let meta = fs::metadata(&path)
        .await
        .map_err(|_| "No file at this path.".to_string())?;
    if !meta.is_file() {
        return Err("Not a file — nothing to save over.".to_string());
    }

    if let Some(base) = expect {
        let current = read_capped(&path, MAX_DOC).await?;
        if current != base.as_bytes() {
            return Ok(SaveOutcome::Stale);
        }
    }

    replace_doc(&path, &text).await.map_err(|e| e.to_string())?;
    crate::bots::learn::reader_saved(std::path::Path::new(&path), &text).await;
    Ok(SaveOutcome::Saved)
}

/// Lands `text` whole or not at all: written straight over the file, a full
/// disk or a stopped server left it empty or cut short. In place still where a
/// new file would not be the same one — another user's, a hard link, a folder
/// that takes no new files.
async fn replace_doc(path: &str, text: &str) -> std::io::Result<()> {
    // Through a symlink, or the link becomes a plain file.
    let real = dunce::canonicalize(path)?;
    let meta = fs::metadata(&real).await?;
    #[cfg(unix)]
    let ours = {
        use std::os::unix::fs::MetadataExt;
        meta.nlink() == 1 && meta.uid() == unsafe { libc::geteuid() }
    };
    #[cfg(not(unix))]
    let ours = true;
    // A read-only file is refused by the write in place, as it always was.
    if !ours || meta.permissions().readonly() {
        return fs::write(&real, text).await;
    }
    let tmp = real.with_file_name(format!(".dray-save-{}", uuid::Uuid::now_v7()));
    let written = async {
        let mut open = fs::OpenOptions::new();
        open.write(true).create_new(true);
        // Never wider than the file it replaces, even for a moment.
        #[cfg(unix)]
        open.mode(0o600);
        let mut file = open.open(&tmp).await?;
        file.write_all(text.as_bytes()).await?;
        file.sync_all().await?;
        fs::set_permissions(&tmp, meta.permissions()).await?;
        fs::rename(&tmp, &real).await
    }
    .await;
    match written {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && !tmp.exists() => fs::write(&real, text).await,
        Err(e) => {
            fs::remove_file(&tmp).await.ok();
            Err(e)
        }
        Ok(()) => Ok(()),
    }
}

/// The live watchers, held so they are not dropped — dropping one stops it.
///
/// One per client and **scope**. Per client because two apps on one server
/// each hold a Docs panel of their own, and keyed on the scope alone the one
/// that opened last took the other's watch away. `client` is the connection,
/// whose watches go with it ([`unwatch_client`]).
///
/// Never one for the app: the Docs panel and the Files view
/// each hold their own open set, and a single watcher replaced outright by
/// whichever opened last would silently take the other's watch away. The
/// `doc_changed` event stays shared, since each listener already filters on the
/// paths it holds.
///
/// Within a scope the watcher is still replaced outright whenever that set
/// changes. Re-arming is cheaper to get right than adding and removing paths
/// one at a time, and the set is a handful of files.
static WATCH: LazyLock<Mutex<HashMap<(u64, String), RecommendedWatcher>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Watches one scope's open docs, emitting `doc_changed` with the path of any
/// that moves. An empty list stops watching that scope alone.
///
/// **The watch is on each file's parent directory, not on the file.** A save is
/// usually a write to a temp file and a rename over the target — what every
/// editor does, and what the agent's own `Write` does — so the target's inode is
/// replaced rather than written to, and a watch on the file follows the old one
/// into the void. Watching the directory sees the rename land.
///
/// Best effort throughout: a path whose directory cannot be watched is skipped,
/// and the panel is left with the Refresh button it already had.
///
/// **Blocking, so off the runtime's workers.** It both builds an FSEvents
/// watcher and *drops* the scope's previous one — a drop that stops that stream
/// and joins its thread — and re-arming happens on every session switch.
pub fn watch_docs(app: Sink, client: u64, scope: String, paths: Vec<String>) -> Result<(), String> {
    let scope = (client, scope);
    let mut held = WATCH.lock().map_err(|e| e.to_string())?;
    if paths.is_empty() {
        held.remove(&scope);
        return Ok(());
    }

    let (watched, folders, dirs) = watch_targets(paths);

    let handle = app.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        // Everything but a read. A rename lands as one kind on the way out and
        // another on the way in, and the frontend re-reads either way — the
        // answer to "what does the file say now" is the same question.
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for touched in event.paths {
            let folder = touched.parent().and_then(|parent| folders.get(parent));
            if let Some(path) = watched.get(&touched).or(folder) {
                let _ = handle.emit("doc_changed", path);
            }
        }
    })
    .map_err(|e| e.to_string())?;

    for dir in dirs {
        // Non-recursive: a doc's own directory can be a source tree, and a
        // recursive watch there would report every file the agent touches.
        //
        // Skipped where it cannot be watched, as promised above: failing the
        // call here dropped the new watcher whole, so one unreadable directory
        // left every other newly opened doc unwatched too.
        if let Err(e) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            eprintln!("[watch_docs] {}: {e}", dir.display());
        }
    }

    held.insert(scope, watcher);
    Ok(())
}

/// Drops every watch a client held, for its connection closing. Blocking, as
/// [`watch_docs`] is.
pub fn unwatch_client(client: u64) {
    WATCH.lock().unwrap_or_else(|e| e.into_inner()).retain(|(owner, _), _| *owner != client);
}

/// The files to recognise in an event, and the directories to watch to see one.
///
/// Keyed by the **real** path, since that is what the OS reports back — on macOS
/// a doc under `/var` arrives as `/private/var`, so matching what the frontend
/// sent would match nothing at all. The value is the path as the frontend spells
/// it, which is the key its own store is under and the only spelling it can act
/// on. A path that cannot be resolved is dropped rather than watched blind.
///
/// **Two spellings per doc, and both are needed where a symlink is involved.**
/// Canonicalizing follows the link, so a doc reached through one resolves to its
/// target and only the target's directory would be watched — while an atomic
/// save renaming over the *lexical* path emits in the link's own directory,
/// which nothing would then be listening to. So the link's parent is watched
/// beside the target's, and both spellings map back to the one path the panel
/// holds. Ordinarily the two are the same and this collapses to one of each.
///
/// **A folder is watched itself as well**, since the Files view draws an open
/// folder's listing and an entry landing in it moves no event on the folder's
/// own path. The second map is keyed by the folder, matched on an event's parent.
fn watch_targets(
    paths: Vec<String>,
) -> (HashMap<PathBuf, String>, HashMap<PathBuf, String>, Vec<PathBuf>) {
    let mut watched = HashMap::new();
    let mut folders = HashMap::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut watch_dir = |dir: PathBuf| {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };

    for path in paths {
        let Ok(real) = dunce::canonicalize(&path) else { continue };
        let Some(dir) = real.parent().map(|p| p.to_path_buf()) else { continue };
        watch_dir(dir);

        // The lexical path with only its *directory* resolved, so a doc under a
        // symlinked directory still gets a canonical spelling — the parent is
        // what the OS reports events in, and the file name is unresolved on
        // purpose.
        let lexical = std::path::Path::new(&path);
        if let Some(parent) = lexical.parent() {
            if let (Ok(dir), Some(name)) = (dunce::canonicalize(parent), lexical.file_name()) {
                watch_dir(dir.clone());
                watched.insert(dir.join(name), path.clone());
            }
        }

        if real.is_dir() {
            watch_dir(real.clone());
            folders.insert(real.clone(), path.clone());
        }
        watched.insert(real, path);
    }
    (watched, folders, dirs)
}

/// One sentence for both directions: a file too large to open is also one too
/// large to write, and the reader meets the same limit either way. Shared with
/// the Files view, which reads to a larger cap and says the same sentence.
pub(crate) const TOO_LARGE: &str = "File is too large to open here.";

/// The file at `path`, refused unless it is a file of at most `cap` bytes.
///
/// The size is read before the body, so an oversized file is refused rather
/// than pulled into memory and then rejected — the same reading `git.rs`'s two
/// `cat-file` passes exist for. The read is capped as well as the metadata
/// check, because the two are separate calls and a file being appended to
/// between them would otherwise arrive at whatever length it had reached.
pub(crate) async fn read_file_capped(path: &str, cap: u64) -> Result<Vec<u8>, String> {
    if file_len(path).await? > cap {
        return Err(TOO_LARGE.to_string());
    }
    read_capped(path, cap).await
}

/// The size of the file at `path`, or the sentence saying there is no file there.
pub(crate) async fn file_len(path: &str) -> Result<u64, String> {
    let meta = fs::metadata(path)
        .await
        .map_err(|_| "No file at this path.".to_string())?;
    if !meta.is_file() {
        return Err("Not a file — nothing to show here.".to_string());
    }
    Ok(meta.len())
}

/// Reads at most `cap`, refusing anything longer rather than truncating it.
///
/// Reading one byte past the cap is what tells the two apart: a full buffer on
/// its own only says the file is *at least* this long.
pub(crate) async fn read_capped(path: &str, cap: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).await.map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| e.to_string())?;

    if bytes.len() as u64 > cap {
        return Err(TOO_LARGE.to_string());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dray-docs-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(dir: &PathBuf, name: &str) -> String {
        dir.join(name).to_str().unwrap().to_string()
    }

    /// A handle on the old file still reads all of it, so no moment had the
    /// document cut short: one a full disk or a stop would have left it at.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_save_never_leaves_the_file_cut_short() {
        use std::io::Read;
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch();
        let (real, link) = (at(&dir, "real.md"), at(&dir, "link.md"));
        std::fs::write(&real, "old text").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut old = std::fs::File::open(&real).unwrap();

        assert_eq!(save_doc(link.clone(), "new".into(), Some("old text".into())).await, Ok(SaveOutcome::Saved));

        let mut held = String::new();
        old.read_to_string(&mut held).unwrap();
        assert_eq!(held, "old text", "written over in place");
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink(), "the link became a file");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "left its temp file behind");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Two apps on one server each hold a Docs panel: the second one's watch
    /// must not end the first's, and one leaving takes only its own.
    #[test]
    fn each_client_keeps_its_own_watch() {
        let dir = scratch();
        let (mine, theirs) = (at(&dir, "mine.md"), at(&dir, "theirs.md"));
        std::fs::write(&mine, "a").unwrap();
        std::fs::write(&theirs, "a").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let sink = Sink::new(move |_, path| tx.send(path.as_str().unwrap_or_default().to_string()).unwrap_or(()));
        let heard = |path: &str| {
            while rx.try_recv().is_ok() {}
            std::fs::write(path, "b").unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
            std::iter::from_fn(|| rx.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).ok())
                .any(|heard| heard == path)
        };

        watch_docs(sink.clone(), u64::MAX, "docs".into(), vec![mine.clone()]).unwrap();
        watch_docs(sink, u64::MAX - 1, "docs".into(), vec![theirs.clone()]).unwrap();
        assert!(heard(&mine), "the second client's watch ended the first's");
        assert!(heard(&theirs));

        unwatch_client(u64::MAX - 1);
        assert!(heard(&mine));
        assert!(!WATCH.lock().unwrap().keys().any(|(client, _)| *client == u64::MAX - 1));
        unwatch_client(u64::MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn reads_back_what_it_saved() {
        let dir = scratch();
        let path = at(&dir, "notes.md");
        std::fs::write(&path, "# one\n").unwrap();

        assert_eq!(read_doc(path.clone()).await.unwrap(), "# one\n");
        let outcome = save_doc(path.clone(), "# two\n".into(), Some("# one\n".into()))
            .await
            .unwrap();
        assert_eq!(outcome, SaveOutcome::Saved);
        assert_eq!(read_doc(path).await.unwrap(), "# two\n");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The compare-and-swap is the point of the command: an outdated `expect`
    /// has to leave the other writer's bytes exactly as they are.
    #[tokio::test]
    async fn a_stale_save_writes_nothing() {
        let dir = scratch();
        let path = at(&dir, "notes.md");
        std::fs::write(&path, "# one\n").unwrap();
        std::fs::write(&path, "# theirs\n").unwrap();

        let outcome = save_doc(path.clone(), "# mine\n".into(), Some("# one\n".into()))
            .await
            .unwrap();
        assert_eq!(outcome, SaveOutcome::Stale);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# theirs\n");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_forced_save_lands_over_a_changed_file() {
        let dir = scratch();
        let path = at(&dir, "notes.md");
        std::fs::write(&path, "# theirs\n").unwrap();

        let outcome = save_doc(path.clone(), "# mine\n".into(), None).await.unwrap();
        assert_eq!(outcome, SaveOutcome::Saved);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# mine\n");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn refuses_a_directory() {
        let dir = scratch();
        let path = dir.to_str().unwrap().to_string();

        assert!(read_doc(path).await.is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn refuses_bytes_that_are_not_text() {
        let dir = scratch();
        let path = at(&dir, "shot.md");
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();

        assert!(read_doc(path).await.is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn refuses_a_file_over_the_cap() {
        let dir = scratch();
        let path = at(&dir, "huge.md");
        std::fs::write(&path, vec![b'a'; MAX_DOC as usize + 1]).unwrap();

        assert!(read_doc(path).await.is_err());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The cap has to hold on the way in too, or a reader could paste their way
    /// past it and save a file the panel then refuses to reopen.
    #[tokio::test]
    async fn refuses_to_save_past_the_cap() {
        let dir = scratch();
        let path = at(&dir, "notes.md");
        std::fs::write(&path, "# one\n").unwrap();

        let huge = "a".repeat(MAX_DOC as usize + 1);
        assert!(save_doc(path.clone(), huge, None).await.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# one\n");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The watch is on the directory and the lookup is by real path — the two
    /// halves that make an event recognisable at all. On macOS a temp dir comes
    /// back under `/private`, so a map keyed by what the frontend sent would
    /// match nothing the OS ever reports.
    #[test]
    fn watches_directories_and_recognises_files_by_their_real_path() {
        let dir = scratch();
        let one = at(&dir, "one.md");
        let two = at(&dir, "two.md");
        std::fs::write(&one, "# one\n").unwrap();
        std::fs::write(&two, "# two\n").unwrap();

        let (watched, folders, dirs) = watch_targets(vec![one.clone(), two, at(&dir, "gone.md")]);

        // Two files in one directory is one watch, and the file that does not
        // exist is dropped rather than watched blind.
        assert_eq!(dirs, vec![dunce::canonicalize(&dir).unwrap()]);
        assert_eq!(watched.len(), 2);
        assert_eq!(watched.get(&dunce::canonicalize(&one).unwrap()), Some(&one));
        assert!(folders.is_empty());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An open folder's listing moves when an entry lands in it, which is an
    /// event in the folder rather than its parent — so the folder is watched too
    /// and recognised as the parent of what was touched.
    #[test]
    fn watches_an_open_folder_itself() {
        let dir = scratch();
        let sub = at(&dir, "sub");
        std::fs::create_dir(&sub).unwrap();

        let (_, folders, dirs) = watch_targets(vec![sub.clone()]);

        let real = dunce::canonicalize(&sub).unwrap();
        assert!(dirs.contains(&real));
        assert_eq!(folders.get(&real), Some(&sub));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn never_creates_a_missing_file() {
        let dir = scratch();
        let path = at(&dir, "typo.md");

        assert!(save_doc(path.clone(), "# new\n".into(), None).await.is_err());
        assert!(!std::path::Path::new(&path).exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
