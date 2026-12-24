use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use dray_core::attachments::Attachment;
use rune::{ClipboardContent, Image, ImageCache, ImageLimits, Tx, probe_raster};
use ui_base::store::place::LOCAL;
use ui_base::{App, error_text, json};

use crate::{Pick, call_on, pick_paths, uploads};

/// One file in a tray. `picture` is there for an image sent as pixels.
#[derive(Clone)]
pub struct Pinned {
    pub file: Attachment,
    pub picture: Option<Image>,
}

/// What is pinned to each composer and not yet sent, keyed by its session. `None`
/// is the new task's own, and an open draft has a key of its own.
///
/// Not kept over a restart: an attachment is part of a sentence the reader was
/// in the middle of, and its file may not outlive one either.
#[derive(Default)]
pub(crate) struct Trays {
    held: HashMap<Option<String>, Vec<Pinned>>,
    images: Option<ImageCache>,
}

/// What a tray holds.
pub fn pinned<'a>(app: &'a App, key: Option<&str>) -> &'a [Pinned] {
    let trays = app.part::<Trays>();
    trays
        .and_then(|t| t.held.get(&key.map(str::to_string)))
        .map_or(&[], Vec::as_slice)
}

/// What a tray holds, for the send that takes it.
pub fn files(app: &App, key: Option<&str>) -> Vec<Attachment> {
    pinned(app, key).iter().map(|p| p.file.clone()).collect()
}

fn write(app: &mut App, key: Option<&str>, next: Vec<Pinned>, tx: &mut Tx) {
    let held = &mut app.part_mut::<Trays>().held;
    let key = key.map(str::to_string);
    if next.is_empty() {
        held.remove(&key);
    } else {
        held.insert(key, next);
    }
    uploads::start_kept(app, tx);
}

/// Has the server describe each path and pins the ones that can be attached,
/// once each. One already pinned is described again in place, since it may have
/// been edited since.
///
/// Every upload of these files is forgotten, whatever tray, draft or deleted
/// session left it, so another machine is always sent the file as it is now.
/// Not judged by size or date, which an edit can leave as they were.
///
/// `done` hears whether any of `paths` is pinned after, counting one that was
/// already: a folder alone pins nothing, and a paste must then fall back to its
/// text rather than vanish.
pub fn add(
    app: &mut App,
    key: Option<&str>,
    paths: Vec<String>,
    tx: &mut Tx,
    done: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static,
) {
    if paths.is_empty() {
        return done(app, false, tx);
    }
    let key = key.map(str::to_string);
    let args = json!({ "paths": paths });
    call_on(app, LOCAL, "read_attachments", args, tx, move |app, reply, tx| {
        let found = reply.and_then(|r| serde_json::from_value::<Vec<Attachment>>(r).map_err(|e| e.to_string().into()));
        let found = match found {
            Ok(found) => found,
            Err(e) => {
                log::warn!("could not read what was attached: {}", error_text(&e));
                return done(app, false, tx);
            }
        };
        let key = key.as_deref();
        // Read now rather than before the call, or a drop landing during it would be lost.
        let mut next = pinned(app, key).to_vec();
        if !found.is_empty() {
            let read: Vec<String> = found.iter().map(|f| f.path.clone()).collect();
            for file in found {
                let fresh = Pinned {
                    picture: picture(app, &file),
                    file,
                };
                match next.iter_mut().find(|p| p.file.path == fresh.file.path) {
                    Some(held) => *held = fresh,
                    None => next.push(fresh),
                }
            }
            write(app, key, next.clone(), tx);
            // After the write, so the upload that restarts carries the size just read.
            uploads::forget(app, &read, tx);
        }
        let any = next.iter().any(|p| paths.contains(&p.file.path));
        done(app, any, tx);
    });
}

/// Pins what the system's file dialog comes back with.
pub fn pick(key: Option<&str>, tx: &mut Tx) {
    let key = key.map(str::to_string);
    let files = Pick {
        multiple: true,
        title: Some("Attach files"),
        ..Pick::default()
    };
    pick_paths(tx, files, move |app, paths, tx| {
        add(app, key.as_deref(), paths, tx, |_, _, _| {})
    });
}

/// Takes one file off its tray, and its upload with it.
pub fn take_off(app: &mut App, key: Option<&str>, path: &str, tx: &mut Tx) {
    let mut next = pinned(app, key).to_vec();
    next.retain(|p| p.file.path != path);
    write(app, key, next, tx);
    uploads::forget(app, &[path.to_string()], tx);
}

/// Empties a tray, as a send does. Its uploads stay for the send to use.
pub fn clear(app: &mut App, key: Option<&str>, tx: &mut Tx) {
    write(app, key, Vec::new(), tx);
}

/// Pins files already described, which a cancelled or failed prompt hands back.
/// Added after what is there now, since that is the reader's too.
pub fn restore(app: &mut App, key: Option<&str>, files: Vec<Attachment>, tx: &mut Tx) {
    let mut next = pinned(app, key).to_vec();
    let before = next.len();
    for file in files {
        if !next.iter().any(|p| p.file.path == file.path) {
            next.push(Pinned {
                picture: picture(app, &file),
                file,
            });
        }
    }
    if next.len() > before {
        write(app, key, next, tx);
    }
}

/// Offers a paste to the tray, ahead of the editor: `false` where it is text,
/// which the editor takes as it is. Files go first, then text, then an image. A
/// spreadsheet puts both of those on the clipboard, and pasting cells as a
/// picture of them is not what anybody meant.
///
/// `as_text` pastes the text after all, where nothing could be pinned.
pub fn paste(
    app: &mut App,
    key: Option<&str>,
    content: &ClipboardContent,
    tx: &mut Tx,
    as_text: impl FnOnce(&mut App, String, &mut Tx) + Send + 'static,
) -> bool {
    let words = content.text().to_string();
    let pin = |app: &mut App, key: Option<&str>, paths, tx: &mut Tx| {
        add(app, key, paths, tx, move |app, pinned, tx| {
            if !pinned && !words.is_empty() {
                as_text(app, words, tx);
            }
        })
    };
    if !content.files().is_empty() {
        let named = |p: &std::path::PathBuf| p.to_str().map(str::to_string);
        pin(app, key, content.files().iter().filter_map(named).collect(), tx);
        return true;
    }
    if !content.text().is_empty() {
        return false;
    }
    let owner = key.map(str::to_string);
    let land = move |app: &mut App, path: Option<String>, tx: &mut Tx| {
        if let Some(path) = path {
            add(app, owner.as_deref(), vec![path], tx, |_, _, _| {});
        }
    };
    if let Some(image) = content.image() {
        let png = image.png().to_vec();
        off_thread(app, tx, move || saved(&png), land);
        return true;
    }
    // Rune reads a clipboard's PNG alone, and some apps on Linux copy only another kind.
    let kinds = ["image/jpeg", "image/bmp", "image/tiff", "image/gif", "image/webp"];
    let Some(kind) = kinds.iter().find(|k| content.offered_types().iter().any(|t| t == *k)) else {
        return false;
    };
    tx.read_clipboard_format(*kind, move |app: &mut App, bytes, tx| {
        let Some(bytes) = bytes else { return };
        let image = cache(app).load(bytes);
        let convert = move || {
            image.wait().ok()?;
            saved(&image.pixels().to_png().ok()?)
        };
        off_thread(app, tx, convert, land);
    });
    true
}

/// Runs `work` where the window doesn't wait on it. A snapshot has no window to hold up.
fn off_thread<T: Send + 'static>(
    app: &mut App,
    tx: &mut Tx,
    work: impl FnOnce() -> T + Send + 'static,
    land: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static,
) {
    match app.handle() {
        Some(handle) => drop(std::thread::spawn(move || {
            let done = work();
            handle.update(move |app, tx| land(app, done, tx));
        })),
        None => land(app, work(), tx),
    }
}

/// How long a pasted image outlives its paste. The send keeps a copy of its
/// own, so this only has to cover a draft left unsent.
const PASTE_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn saved(png: &[u8]) -> Option<String> {
    let kept = save_paste(&std::env::temp_dir().join("dray-paste"), png);
    kept.map_err(|e| log::warn!("pasted image not saved: {e}")).ok()
}

/// Writes a pasted image out, in a folder of its own, so the tray can call each
/// one "Pasted image.png" and still tell two apart. Old ones are swept here,
/// since a send, a tile taken off and a deleted session all leave theirs behind.
fn save_paste(root: &Path, png: &[u8]) -> std::io::Result<String> {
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

fn cache(app: &mut App) -> &ImageCache {
    let handle = app.handle();
    let images = &mut app.part_mut::<Trays>().images;
    images.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|_, _| {});
            }
        }))
    })
}

/// How big a thumbnail is, in points.
pub const THUMB: f32 = 56.0;

/// The thumbnail behind an attachment's `data:` preview.
fn picture(app: &mut App, file: &Attachment) -> Option<Image> {
    let (_, data) = file.preview.as_deref()?.split_once(";base64,")?;
    let bytes: Arc<[u8]> = STANDARD.decode(data).ok()?.into();
    let snapshot = app.handle().is_none();
    let images = cache(app);
    let moves = matches!(file.mime_type.as_deref(), Some("image/gif" | "image/webp"));
    let image = match probe_raster(&bytes, ImageLimits::new()) {
        // A 4K screenshot whole is 33MB for a tile. The tile is cropped, so its
        // short side is the one that has to fill it.
        Ok(info) if !moves => {
            let [w, h] = info.encoded_size.map(|side| side.max(1) as f32);
            images.load_scaled(bytes, THUMB * w.max(h) / w.min(h), 2.0)
        }
        _ => images.load(bytes),
    };
    if snapshot {
        let _ = image.wait();
    }
    Some(image)
}
