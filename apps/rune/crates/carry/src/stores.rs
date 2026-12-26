//! The web view's `localStorage`, which each system's engine files its own way.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::APP_ID;

/// Where WebKit keeps a page's store: named after its address, up to macOS 13
/// and on Linux.
pub const NAMED: &str = "tauri_localhost_0.localstorage";
/// And from macOS 14, inside folders named by a hash, with the address in a file
/// called `origin` two folders up.
const HASHED: &str = "localstorage.sqlite3";
/// The page's address to WebView2.
pub const WINDOWS_ORIGIN: &str = "http://tauri.localhost";

pub type Error = Box<dyn std::error::Error>;
type Kept = BTreeMap<String, String>;

/// The other app's own folders.
pub struct Places {
    /// Where its web view files what a page keeps.
    pub data: PathBuf,
    /// Where Tauri's plugins keep theirs.
    pub config: PathBuf,
}

impl Places {
    /// On this machine, for the reader whose home is `home`.
    pub fn of(home: &Path) -> Places {
        Places::named(home, |name| {
            let folder = std::env::var_os(name).map(PathBuf::from);
            folder.filter(|f| f.is_absolute())
        })
    }

    /// As they lie in `home`, wherever this machine keeps them.
    pub fn under(home: &Path) -> Places {
        Places::named(home, |_| None)
    }

    fn named(home: &Path, var: impl Fn(&str) -> Option<PathBuf>) -> Places {
        let or = |name, usual| var(name).unwrap_or_else(|| home.join(usual));
        let (data, config) = if cfg!(windows) {
            (or("LOCALAPPDATA", "AppData/Local"), or("APPDATA", "AppData/Roaming"))
        } else if cfg!(target_os = "macos") {
            (home.join("Library/WebKit"), home.join("Library/Application Support"))
        } else {
            (or("XDG_DATA_HOME", ".local/share"), or("XDG_CONFIG_HOME", ".config"))
        };
        Places {
            data: data.join(APP_ID),
            config: config.join(APP_ID),
        }
    }
}

/// Everything the other app's page kept, or `None` where it never ran.
pub fn read(places: &Places) -> Result<Option<Kept>, Error> {
    let store = place(places);
    let reads = |store: &Path| {
        if cfg!(windows) {
            chromium(store, WINDOWS_ORIGIN)
        } else {
            webkit(store)
        }
    };
    store.map_or(Ok(None), |store| again(&store, reads))
}

/// The store that app's page is kept in, where it has one.
pub fn place(places: &Places) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(places.data.join("EBWebView/Default/Local Storage/leveldb"));
    }
    let folder = if cfg!(target_os = "macos") {
        "WebsiteData"
    } else {
        "localstorage"
    };
    // An upgraded Mac may hold both, and the newer one is the one still written.
    let stores = webkit_stores(&places.data.join(folder), 5);
    stores.into_iter().max_by_key(|store| touched(store))
}

/// Reads `store`, where there is one. That app may be running, and rewrite it as
/// it is copied: then it is copied again.
pub fn again(store: &Path, read: impl Fn(&Path) -> Result<Kept, Error>) -> Result<Option<Kept>, Error> {
    if !store.exists() {
        return Ok(None);
    }
    let mut tried = read(store);
    for _ in 0..2 {
        if tried.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        tried = read(store);
    }
    tried.map(Some).map_err(|e| format!("{}: {e}", store.display()).into())
}

/// A copy of a store, read in its place: SQLite leaves files beside one it opens,
/// and Chromium drops files from its own while it runs.
struct Copy(PathBuf);

impl Copy {
    fn of(files: impl IntoIterator<Item = PathBuf>) -> io::Result<Copy> {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let name = format!(
            "dray-carry-{}-{}",
            std::process::id(),
            now.unwrap_or_default().as_nanos()
        );
        let copy = Copy(std::env::temp_dir().join(name));
        let mut folder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&copy.0)?;
        for file in files {
            std::fs::copy(&file, copy.0.join(file.file_name().unwrap_or_default()))?;
        }
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// When a store was last written, by the later of its table and the log beside it.
fn touched(store: &Path) -> Option<SystemTime> {
    let when = |file: &Path| file.metadata().and_then(|m| m.modified()).ok();
    when(store).max(when(&beside(store, "-wal")))
}

fn beside(store: &Path, ending: &str) -> PathBuf {
    let mut name = store.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    store.with_file_name(name)
}

/// The app page's stores under `folder`.
pub fn webkit_stores(folder: &Path, deep: usize) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut stores = Vec::new();
    for entry in entries {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && deep > 0 => stores.extend(webkit_stores(&path, deep - 1)),
            Ok(kind) if kind.is_file() => {
                let name = entry.file_name();
                if name == NAMED || (name == HASHED && is_the_apps(folder)) {
                    stores.push(path);
                }
            }
            _ => {}
        }
    }
    stores
}

/// Whether the store in `folder` is the packaged app's, by the `origin` beside
/// it: a scheme and a host, each a run of bytes. A dev build's page is at
/// `http://localhost`.
fn is_the_apps(folder: &Path) -> bool {
    let has = |bytes: &[u8], word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
    let origin = folder.parent().and_then(|f| std::fs::read(f.join("origin")).ok());
    origin.is_some_and(|bytes| has(&bytes, b"tauri") && has(&bytes, b"localhost"))
}

/// WebKit's is a SQLite table of UTF-16 values, the newest of them in the log
/// beside it.
pub fn webkit(store: &Path) -> Result<Kept, Error> {
    use rusqlite::types::ValueRef;
    use rusqlite::{Connection, OpenFlags};
    let files: Vec<_> = [store.to_path_buf(), beside(store, "-wal"), beside(store, "-journal")]
        .into_iter()
        .filter(|file| file.exists())
        .collect();
    // The two are only right together: the log is folded into the table as it fills.
    let as_they_are = || -> Vec<_> {
        let facts = files.iter().map(|file| file.metadata().ok());
        facts.map(|m| m.map(|m| (m.len(), m.modified().ok()))).collect()
    };
    let before = as_they_are();
    let copy = Copy::of(files.iter().cloned())?;
    if as_they_are() != before {
        return Err("it was being written to".into());
    }
    let name = store.file_name().unwrap_or_default();
    let store = Connection::open_with_flags(copy.0.join(name), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut read = store.prepare("SELECT key, value FROM ItemTable")?;
    let mut rows = read.query([])?;
    let mut kept = Kept::new();
    while let Some(row) = rows.next()? {
        if let (ValueRef::Text(key), ValueRef::Blob(value)) = (row.get_ref(0)?, row.get_ref(1)?) {
            kept.insert(String::from_utf8_lossy(key).into_owned(), utf16(value));
        }
    }
    Ok(kept)
}

/// Chromium's is a LevelDB of every origin's pairs, each key and value led by a
/// byte that says how it is written: 1 for Latin-1, 0 for UTF-16.
pub fn chromium(store: &Path, origin: &str) -> Result<Kept, Error> {
    // Its lock is held for as long as that app runs, and its journal says nothing.
    let aside = |p: &PathBuf| p.is_file() && !["LOCK", "LOG", "LOG.old"].iter().any(|n| p.ends_with(n));
    let files: Vec<_> = std::fs::read_dir(store)?
        .flatten()
        .map(|f| f.path())
        .filter(aside)
        .collect();
    let copy = Copy::of(files)?;
    let pairs = leveldb_ro::open(&copy.0)?;
    let page = [b"_", origin.as_bytes(), b"\0"].concat();
    let own = pairs.prefix(&page);
    Ok(own
        .filter_map(|(key, value)| Some((written(&key[page.len()..])?, written(value)?)))
        .collect())
}

fn written(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (1, latin) => Some(latin.iter().map(|b| *b as char).collect()),
        (_, wide) => Some(utf16(wide)),
    }
}

fn utf16(bytes: &[u8]) -> String {
    let units = bytes.as_chunks().0.iter().map(|two| u16::from_le_bytes(*two));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
