//! A reader who finished onboarding in the app before this one is not a new one.
//!
//! That app kept its marks in its web view's `localStorage`, which each system's
//! engine files its own way, and this app keeps its own settings. So on a launch
//! that knows nothing of its reader, the marks are looked for there.

use std::io;
use std::path::{Path, PathBuf};

use ui_base::App;
use ui_base::onboarding::BOT_STEPS;
use ui_base::sign_in::{ONBOARDED, SIGNED_IN};

/// Tauri's name for the app, which every engine files its page under.
const APP_ID: &str = "com.yogesh.dray";
/// Where WebKit keeps a page's store: named after its address, up to macOS 13
/// and on Linux.
const NAMED: &str = "tauri_localhost_0.localstorage";
/// And from macOS 14, inside folders named by a hash, with the address in a file
/// called `origin` two folders up.
const HASHED: &str = "localstorage.sqlite3";
/// The page's address to WebView2.
const WINDOWS_ORIGIN: &str = "http://tauri.localhost";

/// What that app remembered of its reader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Marks {
    onboarded: bool,
    signed_in: bool,
    /// Setup was done and the bot's pages were not.
    bot_steps: bool,
}

impl Marks {
    fn read(get: impl Fn(&str) -> Option<String>) -> Marks {
        let is_set = |key| get(key).as_deref() == Some("1");
        Marks {
            onboarded: is_set(ONBOARDED),
            signed_in: is_set(SIGNED_IN),
            bot_steps: is_set(BOT_STEPS),
        }
    }
}

/// Brings the marks over, once. Before `onboarding` works out what this launch
/// owes. A debug build is no reader's own, and shares the id with the release
/// app on the same machine; neither is one on a home picked for it.
pub fn over(app: &mut App) {
    if cfg!(debug_assertions) || app.handle().is_none() || picked_home() || knows(app) {
        return;
    }
    if let Some(home) = std::env::home_dir() {
        take(app, found(&home));
    }
}

fn picked_home() -> bool {
    ui_base::dray_core::store::home_override().is_some()
}

fn knows(app: &App) -> bool {
    [ONBOARDED, SIGNED_IN].iter().any(|key| app.prefs.str(key) == Some("1"))
}

fn take(app: &mut App, marks: Marks) {
    if !marks.onboarded && !marks.signed_in {
        return;
    }
    app.prefs.set(ONBOARDED, "1");
    if marks.bot_steps {
        app.prefs.set(BOT_STEPS, "1");
    }
}

fn found(home: &Path) -> Marks {
    if cfg!(windows) {
        let local = std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData/Local"), PathBuf::from);
        let store = local.join(APP_ID).join("EBWebView/Default/Local Storage/leveldb");
        return again(&store, |store| chromium(store, WINDOWS_ORIGIN));
    }
    let folder = if cfg!(target_os = "macos") {
        home.join("Library/WebKit").join(APP_ID).join("WebsiteData")
    } else {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let data = data
            .filter(|d| d.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        data.join(APP_ID).join("localstorage")
    };
    // An upgraded Mac may hold both, and the newer one is the one still written.
    let stores = webkit_stores(&folder, 5);
    let newest = stores
        .into_iter()
        .max_by_key(|s| s.metadata().and_then(|m| m.modified()).ok());
    newest.map_or_else(Marks::default, |store| again(&store, webkit))
}

/// Reads `store`, where there is one. That app may be running, and rewrite it as
/// it is copied: then it is copied again.
fn again(store: &Path, read: impl Fn(&Path) -> Read) -> Marks {
    if !store.exists() {
        return Marks::default();
    }
    let mut tried = read(store);
    for _ in 0..2 {
        if tried.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        tried = read(store);
    }
    tried.unwrap_or_else(|e| {
        log::warn!("no settings carried over from {}: {e}", store.display());
        Marks::default()
    })
}

type Read = Result<Marks, Box<dyn std::error::Error>>;

/// A copy of a store, read in its place: SQLite leaves files beside one it opens,
/// and Chromium drops files from its own while it runs.
struct Copy(PathBuf);

impl Copy {
    fn of(files: impl IntoIterator<Item = PathBuf>) -> io::Result<Copy> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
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

/// The app page's stores under `folder`.
fn webkit_stores(folder: &Path, deep: usize) -> Vec<PathBuf> {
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
fn webkit(store: &Path) -> Read {
    use rusqlite::{Connection, OpenFlags};
    let name = store.file_name().unwrap_or_default();
    let mut log = name.to_os_string();
    log.push("-wal");
    let log = store.with_file_name(log);
    let copy = Copy::of([store.to_path_buf()].into_iter().chain(log.exists().then_some(log)))?;
    let store = Connection::open_with_flags(copy.0.join(name), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let mut read = store.prepare("SELECT value FROM ItemTable WHERE key = ?1")?;
    let mut marks = Vec::new();
    for key in [ONBOARDED, SIGNED_IN, BOT_STEPS] {
        let value: Option<Vec<u8>> = read.query_map([key], |row| row.get(0))?.next().transpose()?;
        marks.extend(value.map(|value| (key, utf16(&value))));
    }
    Ok(Marks::read(|key| {
        marks.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
    }))
}

/// Chromium's is a LevelDB of every origin's pairs, each key and value led by a
/// byte that says how it is written: 1 for Latin-1, 0 for UTF-16.
fn chromium(store: &Path, origin: &str) -> Read {
    // Its lock is held for as long as that app runs, and its journal says nothing.
    let aside = |p: &PathBuf| p.is_file() && !["LOCK", "LOG", "LOG.old"].iter().any(|n| p.ends_with(n));
    let files: Vec<_> = std::fs::read_dir(store)?
        .flatten()
        .map(|f| f.path())
        .filter(aside)
        .collect();
    let copy = Copy::of(files)?;
    let pairs = leveldb_ro::open(&copy.0)?;
    Ok(Marks::read(|key| {
        let key = [b"_", origin.as_bytes(), b"\0\x01", key.as_bytes()].concat();
        match pairs.get(&key)?.split_first()? {
            (1, latin) => Some(latin.iter().map(|b| *b as char).collect()),
            (_, wide) => Some(utf16(wide)),
        }
    }))
}

fn utf16(bytes: &[u8]) -> String {
    let units = bytes.as_chunks().0.iter().map(|two| u16::from_le_bytes(*two));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

#[cfg(test)]
mod tests {
    use ui_base::onboarding::{bot_due, launch, setup_due};

    use super::*;

    const ONLY_ONBOARDED: Marks = Marks {
        onboarded: true,
        signed_in: false,
        bot_steps: false,
    };

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)
    }

    /// A folder of the test's own.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("first-run-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        fn store(&self, at: &str) -> PathBuf {
            let path = self.0.join(at);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::copy(fixture("webkit.localstorage"), &path).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn webkits_own_store_is_read() {
        let folder = Folder::new("named");
        let store = folder.store(NAMED);
        assert_eq!(webkit_stores(&folder.0, 5), std::slice::from_ref(&store));
        assert_eq!(again(&store, webkit), ONLY_ONBOARDED);
        let left = std::fs::read_dir(&folder.0).unwrap().count();
        assert_eq!(left, 1, "nothing is written beside that app's own");
        std::fs::write(&store, b"not a store").unwrap();
        assert_eq!(again(&store, webkit), Marks::default());
    }

    #[test]
    fn a_newer_macs_store_is_told_from_a_dev_builds_by_its_origin() {
        let folder = Folder::new("hashed");
        let ours = folder.store("Default/a1/a1/LocalStorage/localstorage.sqlite3");
        folder.store("Default/b2/b2/LocalStorage/localstorage.sqlite3");
        std::fs::write(
            folder.0.join("Default/a1/a1/origin"),
            b"\x05\0\0\0\x01tauri\x09\0\0\0\x01localhost\0",
        )
        .unwrap();
        std::fs::write(
            folder.0.join("Default/b2/b2/origin"),
            b"\x04\0\0\0\x01http\x09\0\0\0\x01localhost\x01",
        )
        .unwrap();
        assert_eq!(webkit_stores(&folder.0, 5), [ours]);
    }

    #[test]
    fn chromiums_own_store_is_read_for_its_page_alone() {
        let store = fixture("chromium-leveldb");
        // The port is the capture's: the packaged page has none.
        assert_eq!(chromium(&store, "http://tauri.localhost:8123").unwrap(), ONLY_ONBOARDED);
        assert_eq!(chromium(&store, WINDOWS_ORIGIN).unwrap(), Marks::default());
        assert!(chromium(&fixture("nothing-here"), WINDOWS_ORIGIN).is_err());
        assert_eq!(
            again(&fixture("nothing-here"), |s| chromium(s, WINDOWS_ORIGIN)),
            Marks::default()
        );
    }

    fn launched(marks: Marks) -> App {
        let mut app = App::bare();
        take(&mut app, marks);
        launch(&mut app, true);
        app
    }

    #[test]
    fn only_a_reader_that_app_knew_is_spared_the_welcome() {
        assert!(setup_due(&launched(Marks::default())));
        assert!(!setup_due(&launched(ONLY_ONBOARDED)));
        let signed_in = Marks {
            signed_in: true,
            ..Marks::default()
        };
        assert!(!setup_due(&launched(signed_in)));
    }

    #[test]
    fn one_who_stopped_at_the_bots_pages_takes_them_up_here() {
        let app = launched(Marks {
            bot_steps: true,
            ..ONLY_ONBOARDED
        });
        assert!(!setup_due(&app) && bot_due(&app));
    }
}
