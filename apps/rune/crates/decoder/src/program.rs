//! Where the program that decodes is, and how it is started.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

/// A file with no length is read to its end to learn it, where it is no longer than this.
const SCAN_HERE: u64 = 64 << 20;
const SCAN_FAR: u64 = 4 << 20;

/// Whether this build has the program. Only a Mac's does: the other systems'
/// players take decoders a reader can add.
pub fn here() -> bool {
    path().is_some()
}

/// Whether it plays all there is. Off a Mac the program is there only for someone
/// who works on it, and the system's player would leave it nothing.
pub fn alone() -> bool {
    !cfg!(target_os = "macos") && here()
}

fn path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(find).as_deref()
}

fn find() -> Option<PathBuf> {
    let named = cfg!(debug_assertions)
        .then(|| std::env::var_os("DRAY_MEDIA_PROGRAM"))
        .flatten();
    if let Some(named) = named {
        return Some(named.into()).filter(|p: &PathBuf| p.is_file());
    }
    if !cfg!(target_os = "macos") {
        return None;
    }
    let app = std::env::current_exe()
        .ok()?
        .parent()?
        .parent()?
        .join("Helpers/dray-media");
    // Where `program/build.sh` is told to leave it for a build run from the source.
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("built/dray-media");
    let places = [Some(app), cfg!(debug_assertions).then_some(built)];
    places.into_iter().flatten().find(|p| p.is_file())
}

/// Starts it on a file of `len` bytes. `plain` has it give 8 bits a colour, whatever the file has.
pub(crate) fn start(len: u64, far: bool, plain: bool) -> io::Result<Child> {
    let path = path().ok_or(io::ErrorKind::NotFound)?;
    let scan = if far { SCAN_FAR } else { SCAN_HERE };
    Command::new(path)
        .args([len.to_string(), scan.to_string()])
        .arg(if plain { "plain" } else { "deep" })
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}
