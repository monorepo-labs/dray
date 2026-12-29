//! What a paste puts in a tray: files, then text, then an image
//! (`src-tauri/src/attachments.rs`, `RichInput.tsx`).

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use percent_encoding::percent_decode_str;
use rune::{ClipboardContent, Tx};
use ui_base::App;

use crate::add;

/// Off a Mac, how a file manager offers what it copied: most the first, Nautilus
/// and its forks the second, which opens with a `copy` or `cut` line.
const FILE_LISTS: [&str; 2] = ["text/uri-list", "x-special/gnome-copied-files"];

/// Images to ask for by name, best first, ahead of any other the app offers. A
/// PNG is here for one too big for Rune to hand over with the rest.
const IMAGES: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/bmp",
    "image/tiff",
    "image/gif",
    "image/webp",
];

type Job = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;
type AsText = Box<dyn FnOnce(&mut App, String, &mut Tx) + Send>;

/// Pastes land in the order they were made, each behind the one before it: a
/// folder's falls back to text a server call later, and the text pasted after it
/// must not overtake.
#[derive(Default)]
struct Pastes {
    landing: bool,
    waiting: VecDeque<Job>,
}

/// What is still to be read or saved for a paste. `None` is text.
#[derive(Debug, PartialEq)]
enum Want {
    Files(Vec<String>),
    /// A file list Rune read no path from, by its type.
    List(&'static str),
    Png(Vec<u8>),
    /// An image to convert, by its type.
    Image(String),
}

/// A spreadsheet puts both text and a picture on the clipboard, and pasting
/// cells as a picture of them is not what anybody meant.
fn want(content: &ClipboardContent) -> Option<Want> {
    // The React app reads files and images on a Mac and on Linux alone.
    if cfg!(windows) {
        return None;
    }
    let named = |p: &PathBuf| p.to_str().map(str::to_string);
    let files: Vec<String> = content.files().iter().filter_map(named).collect();
    if !files.is_empty() {
        return Some(Want::Files(files));
    }
    let offered = |kind: &str| content.offered_types().iter().any(|t| t == kind);
    if let Some(list) = FILE_LISTS.into_iter().find(|t| offered(t)) {
        return Some(Want::List(list));
    }
    // Text offered is text, even none of it.
    if !content.text().is_empty() || content.offered_types().iter().any(|t| is_text(t)) {
        return None;
    }
    if let Some(image) = content.image() {
        return Some(Want::Png(image.png().to_vec()));
    }
    let known = IMAGES.into_iter().find(|t| offered(t)).map(str::to_string);
    let other = || {
        content
            .offered_types()
            .iter()
            .find(|t| t.starts_with("image/"))
            .cloned()
    };
    known.or_else(other).map(Want::Image)
}

fn is_text(kind: &str) -> bool {
    matches!(kind, "UTF8_STRING" | "STRING" | "TEXT" | "COMPOUND_TEXT") || kind.starts_with("text/plain")
}

/// Offers a paste to the tray, ahead of the editor: `false` where it is text
/// the editor can take as it is. `as_text` pastes the words after all, where
/// nothing could be pinned or an earlier paste is still landing.
pub fn paste(
    app: &mut App,
    key: Option<&str>,
    content: &ClipboardContent,
    tx: &mut Tx,
    as_text: impl FnOnce(&mut App, String, &mut Tx) + Send + 'static,
) -> bool {
    let want = want(content);
    let words = content.text().to_string();
    let pastes = app.part_mut::<Pastes>();
    if want.is_none() && (!pastes.landing || words.is_empty()) {
        return false;
    }
    let key = key.map(str::to_string);
    let as_text: AsText = Box::new(as_text);
    pastes
        .waiting
        .push_back(Box::new(move |app, tx| land(app, key, want, words, as_text, tx)));
    if !std::mem::replace(&mut pastes.landing, true) {
        next(app, tx);
    }
    true
}

fn next(app: &mut App, tx: &mut Tx) {
    let pastes = app.part_mut::<Pastes>();
    match pastes.waiting.pop_front() {
        Some(job) => job(app, tx),
        None => pastes.landing = false,
    }
}

fn land(app: &mut App, key: Option<String>, want: Option<Want>, words: String, as_text: AsText, tx: &mut Tx) {
    let pin = move |app: &mut App, paths: Vec<String>, tx: &mut Tx| {
        add(app, key.as_deref(), paths, tx, move |app, pinned, tx| {
            if !pinned && !words.is_empty() {
                as_text(app, words, tx);
            }
            next(app, tx);
        })
    };
    match want {
        None => pin(app, Vec::new(), tx),
        Some(Want::Files(paths)) => pin(app, paths, tx),
        Some(Want::List(list)) => tx.read_clipboard_format(list, move |app: &mut App, bytes, tx| {
            let list = String::from_utf8_lossy(bytes.as_deref().unwrap_or_default()).into_owned();
            pin(app, paths(&list, &this_host()), tx);
        }),
        Some(Want::Png(png)) => off_thread(app, tx, move || saved(&png), pin),
        Some(Want::Image(kind)) => tx.read_clipboard_format(kind, move |app: &mut App, bytes, tx| {
            let convert = move || bytes.and_then(|b| to_png(&b)).map_or_else(Vec::new, |png| saved(&png));
            off_thread(app, tx, convert, pin);
        }),
    }
}

/// Runs `work` where the window doesn't wait on it. A snapshot has no window to hold up.
///
/// A `work` that panics, as a decoder may on a bad image, lands nothing: unheard
/// of, it would hold up every paste after it.
fn off_thread<T: Default + Send + 'static>(
    app: &mut App,
    tx: &mut Tx,
    work: impl FnOnce() -> T + Send + 'static,
    land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
) {
    let work = move || catch_unwind(AssertUnwindSafe(work)).unwrap_or_default();
    match app.handle() {
        Some(handle) => drop(std::thread::spawn(move || {
            let done = work();
            handle.update(move |app, tx| land(app, done, tx));
        })),
        None => land(app, work(), tx),
    }
}

/// The local paths in a file list, skipping the `copy`/`cut` line and any URI
/// that names no local file: one on another host included, whose path could name
/// a different file here.
fn paths(list: &str, here: &str) -> Vec<String> {
    let path = |line: &str| {
        let (host, path) = line.trim().strip_prefix("file://")?.split_once('/')?;
        let local = host.is_empty() || host == "localhost" || host == here;
        let path = percent_decode_str(path).decode_utf8().ok()?;
        local.then(|| format!("/{path}"))
    };
    list.lines().filter_map(path).collect()
}

fn this_host() -> String {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname");
    name.unwrap_or_default().trim().to_string()
}

fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b"\x89PNG") {
        return Some(bytes.to_vec());
    }
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::load_from_memory(bytes).ok()?;
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// How long a pasted image outlives its paste. The send keeps a copy of its
/// own, so this only has to cover a draft left unsent.
const PASTE_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn saved(png: &[u8]) -> Vec<String> {
    let kept = save(&std::env::temp_dir().join("dray-paste"), png);
    let kept = kept.map_err(|e| log::warn!("pasted image not saved: {e}"));
    kept.into_iter().collect()
}

/// Writes a pasted image out, in a folder of its own, so the tray can call each
/// one "Pasted image.png" and still tell two apart. Old ones are swept here,
/// since a send, a tile taken off and a deleted session all leave theirs behind.
fn save(root: &Path, png: &[u8]) -> std::io::Result<String> {
    for old in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let written = old.metadata().and_then(|m| m.modified());
        if written.is_ok_and(|t| t.elapsed().unwrap_or_default() > PASTE_KEPT) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let dir = root.join(ui_base::new_id());
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("Pasted image.png");
    std::fs::write(&path, png)?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "paste_tests.rs"]
mod tests;
