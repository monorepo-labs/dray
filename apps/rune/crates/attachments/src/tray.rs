use std::collections::HashMap;
use std::sync::Arc;

use base64::{Engine, engine::general_purpose::STANDARD};
use dray_core::attachments::Attachment;
use rune::{Image, ImageCache, ImageLimits, Tx, probe_raster};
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

/// Changes a tray where it lies, since a picture's preview can be megabytes.
/// Starts no upload: a caller that forgets some next would have each sent twice.
fn edit<T>(app: &mut App, key: Option<&str>, change: impl FnOnce(&mut Vec<Pinned>) -> T) -> T {
    let held = &mut app.part_mut::<Trays>().held;
    let key = key.map(str::to_string);
    let tray = held.entry(key.clone()).or_default();
    let changed = change(tray);
    if tray.is_empty() {
        held.remove(&key);
    }
    changed
}

fn described(app: &mut App, files: Vec<Attachment>) -> Vec<Pinned> {
    let mut pin = |file| Pinned {
        picture: picture(app, &file),
        file,
    };
    files.into_iter().map(&mut pin).collect()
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
        if !found.is_empty() {
            let read: Vec<String> = found.iter().map(|f| f.path.clone()).collect();
            let fresh = described(app, found);
            edit(app, key, |tray| {
                for file in fresh {
                    match tray.iter_mut().find(|p| p.file.path == file.file.path) {
                        Some(held) => *held = file,
                        None => tray.push(file),
                    }
                }
            });
            // After the edit, so the upload that restarts carries the size just read.
            uploads::forget(app, &read, tx);
        }
        let any = pinned(app, key).iter().any(|p| paths.contains(&p.file.path));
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
    edit(app, key, |tray| tray.retain(|p| p.file.path != path));
    uploads::forget(app, &[path.to_string()], tx);
}

/// Empties a tray, as a send does. Its uploads stay for the send to use.
pub fn clear(app: &mut App, key: Option<&str>, tx: &mut Tx) {
    edit(app, key, Vec::clear);
    uploads::start_kept(app, tx);
}

/// Pins files already described, which a cancelled or failed prompt hands back.
/// Added after what is there now, since that is the reader's too.
pub fn restore(app: &mut App, key: Option<&str>, files: Vec<Attachment>, tx: &mut Tx) {
    let held = |app: &App, path: &str| pinned(app, key).iter().any(|p| p.file.path == path);
    let new = files.into_iter().filter(|f| !held(app, &f.path)).collect();
    let new = described(app, new);
    edit(app, key, |tray| {
        for file in new {
            if !tray.iter().any(|p| p.file.path == file.file.path) {
                tray.push(file);
            }
        }
    });
    uploads::start_kept(app, tx);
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
