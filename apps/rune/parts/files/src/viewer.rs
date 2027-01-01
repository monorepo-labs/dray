//! The file in front: its text highlighted, a picture, a video, a folder's
//! entries or a rendered document (`FileViewer.tsx`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use base64::Engine;
use rune::{Cursor, El, ImageCache, Pixels, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, row, text};
use ui_base::icons::file_icon;
use ui_base::store::files::{DirEntry, FileBody, FileState, OpenFile};
use ui_base::{Action, App, Place, fade, shell, type_};
use ui_markdown::{Paths, Whose, markdown_doc};
use ui_text::file_path::normalize_path;

use crate::{State, state, view, view_mut};

mod code;
mod video;

use code::Code;
use video::Video;

/// The most the docs commands take. Past it markdown draws as source, since
/// rendering a few MiB in one pass freezes the window.
const MAX_DOC: usize = 1 << 20;
/// `text-code` in the page's own face, which a picture's alternative text is in.
const ALT: TextStyle = TextStyle {
    family: type_::UI.family,
    ..type_::CODE
};
/// What a picture keeps round it.
const INSET: f32 = 24.0;

/// What was made of each open file as it was read, by files key and path.
#[derive(Default)]
pub struct Shown {
    bodies: HashMap<(String, String), Body>,
    images: Option<ImageCache>,
    /// The pane's own width, which a picture and the code's rows are sized by.
    pane: HashMap<String, f32>,
}

enum Body {
    Code(Code),
    Image(rune::Image),
    Video(Video),
}

fn body<'a>(app: &'a App, key: &str, path: &str) -> Option<&'a Body> {
    state(app).shown.bodies.get(&(key.into(), path.into()))
}

fn body_mut<'a>(app: &'a mut App, key: &str, path: &str) -> Option<&'a mut Body> {
    app.part_mut::<State>().shown.bodies.get_mut(&(key.into(), path.into()))
}

#[cfg(test)]
pub fn holds(app: &App, key: &str, path: &str) -> bool {
    body(app, key, path).is_some()
}

#[cfg(test)]
pub use video::{ask_why as fail_video, heard};

#[cfg(test)]
pub fn video_failure(app: &App, key: &str, path: &str) -> Option<String> {
    match body(app, key, path) {
        Some(Body::Video(video)) => video.failed().map(String::from),
        _ => None,
    }
}

fn put(app: &mut App, key: &str, path: &str, body: Body) {
    app.part_mut::<State>()
        .shown
        .bodies
        .insert((key.into(), path.into()), body);
}

fn is_markdown(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.ends_with(".md") || name.ends_with(".markdown")
}

/// Whether `file` draws rendered rather than as source.
fn renders(file: &OpenFile) -> bool {
    is_markdown(&file.path) && file.text().is_some_and(|t| t.len() <= MAX_DOC)
}

/// Makes what drawing a file needs, as its read lands.
pub fn prepare(app: &mut App, key: &str, path: &str) {
    let Some(file) = app.store.files.of(key).get(path) else {
        return;
    };
    let rendered = renders(file);
    let FileState::Ready(read) = file.state.clone() else {
        return forget(app, key, path);
    };
    match read {
        FileBody::Text { text } if !rendered => {
            if !matches!(body(app, key, path), Some(Body::Code(code)) if Arc::ptr_eq(code.text(), &text)) {
                code::make(app, key, path, text);
            }
        }
        FileBody::Image { data_url } => {
            if let Some(image) = image(app, &data_url) {
                put(app, key, path, Body::Image(image));
            }
        }
        // A new read is a new try for one that would not play.
        FileBody::Video { path: at } => {
            if !matches!(body(app, key, path), Some(Body::Video(video)) if video.plays(&at)) {
                video::make(app, key, path, &at);
            }
        }
        _ => forget(app, key, path),
    }
}

fn forget(app: &mut App, key: &str, path: &str) {
    app.part_mut::<State>().shown.bodies.remove(&(key.into(), path.into()));
}

pub fn drop_bodies(app: &mut App, keep: impl Fn(&str, &str) -> bool) {
    app.part_mut::<State>()
        .shown
        .bodies
        .retain(|(key, path), _| keep(key, path));
}

/// A file's card has gone: its video stops, and is there afresh for a view that
/// still holds the file.
pub fn let_go(app: &mut App, key: &str, path: &str) {
    if view(app, key).is_none() {
        return forget(app, key, path);
    }
    let playing = match body(app, key, path) {
        Some(Body::Video(v)) if v.started() => v.path().to_string(),
        _ => return,
    };
    video::make(app, key, path, &playing);
}

/// Lets go of what closed files held, and stops a video that is not in front
/// nor in a card of its own.
pub fn prune(app: &mut App, key: &str) {
    let held = app.store.files.of(key);
    let open: Vec<String> = held.open.iter().map(|f| f.path.clone()).collect();
    let front = held.active.clone();
    let cards = crate::state(app).cards.clone();
    let shown = |path: &String| Some(path) == front.as_ref() || cards.iter().any(|(k, p)| k == key && p == path);
    let bodies = &mut app.part_mut::<State>().shown.bodies;
    bodies.retain(|(files, path), _| files != key || open.contains(path));
    let restart: Vec<(String, String)> = bodies
        .iter()
        .filter(|((files, path), body)| files == key && !shown(path) && matches!(body, Body::Video(v) if v.started()))
        .filter_map(|((_, path), body)| match body {
            Body::Video(v) => Some((path.clone(), v.path().to_string())),
            _ => None,
        })
        .collect();
    for (path, at) in restart {
        video::make(app, key, &path, &at);
    }
}

fn image(app: &mut App, data_url: &str) -> Option<rune::Image> {
    let (head, data) = data_url.strip_prefix("data:")?.split_once(',')?;
    let bytes = match head.strip_suffix(";base64") {
        Some(_) => base64::engine::general_purpose::STANDARD.decode(data).ok()?,
        None => data.as_bytes().to_vec(),
    };
    let handle = app.handle();
    let live = handle.is_some();
    let images = app.part_mut::<State>().shown.images.get_or_insert_with(|| {
        ImageCache::new(Arc::new(move || {
            if let Some(handle) = &handle {
                handle.update(|_, _| {});
            }
        }))
    });
    let image = images.load(bytes);
    if !live {
        let _ = image.wait();
    }
    Some(image)
}

/// Brings the line a link named to the middle, once for each opening. Quiet
/// until the file is read, and where it has no such line.
pub fn centre(app: &mut App, key: &str, tx: &mut Tx) {
    if !view(app, key).is_some_and(|v| v.on_screen) {
        return;
    }
    let Some(file) = app.store.files.of(key).current() else {
        return;
    };
    let Some(line) = file.line else { return };
    let asked = Some((file.path.clone(), file.reveal));
    let Some(Body::Code(code)) = body(app, key, &file.path) else {
        return;
    };
    if line == 0 || line as usize > code.len() {
        return;
    }
    let Some(view) = view_mut(app, key) else { return };
    if view.centred != asked {
        view.centred = asked;
        tx.scroll_center_in_instant(pane_key(key), code::row_key(line as usize - 1));
    }
}

fn pane_key(key: &str) -> String {
    format!("pane:{key}")
}

/// Keyed on the path, so the next document starts at its own top.
fn page_key(path: &str) -> String {
    format!("page:{path}")
}

/// Scrolls the file in front to where the reader left it.
pub fn restore(app: &App, key: &str, tx: &mut Tx) {
    let front = app.store.files.of(key).current();
    if let (Some(view), Some(file)) = (view(app, key), front) {
        let pane = if renders(file) {
            page_key(&file.path)
        } else {
            pane_key(key)
        };
        view.pane_at.restore(pane, tx);
    }
}

/// One line standing where a file would be.
fn note(app: &App, note: &str, error: bool) -> El {
    let look = app.look();
    let ink = if error {
        look.c.destructive
    } else {
        look.c.muted_foreground
    };
    text(note)
        .font(type_::UI)
        .color(ink)
        .wrap()
        .selectable(true)
        .px(12.0)
        .py(8.0)
}

fn followed(app: &App, key: &str, pane: El) -> El {
    match view(app, key) {
        Some(view) => view.pane_at.follow(pane),
        None => pane,
    }
}

/// Whatever file is in front, or that none is.
pub fn viewer(app: &App, key: &str) -> El {
    let Some(file) = app.store.files.of(key).current() else {
        return row().w_full().grow(1.0).center().px(24.0).child(
            text("Pick a file to read it.")
                .font(type_::UI)
                .color(app.look().c.muted_foreground)
                .selectable(true),
        );
    };
    shown(app, key, file, pane_key(key), true)
}

/// One open file in a split card of its own, whichever is in front.
pub fn split(app: &App, key: &str, path: &str) -> Option<El> {
    let file = app.store.files.of(key).get(path)?;
    let card = col().key(format!("filepane:{path}")).w_full().grow(1.0).min_h(0.0);
    Some(card.child(shown(app, key, file, format!("filepane:{key}/{path}"), false)))
}

fn shown(app: &App, key: &str, file: &OpenFile, pane_id: String, front: bool) -> El {
    if is_markdown(&file.path) {
        // Its draft first: edits outlive a file that has gone or grown.
        if let Some(doc) = app.draw(Place::FileDoc(key, &file.path)) {
            return doc;
        }
        if let Some(text) = file.text().filter(|_| renders(file)) {
            return document(app, key, &file.path, text);
        }
    }
    let pane = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_xy()
        .on_layout({
            let id = pane_id.clone();
            move |app: &mut App, [_, _, w, _]: [f32; 4]| {
                app.part_mut::<State>().shown.pane.insert(id.clone(), w);
            }
        });
    let pane = if front { followed(app, key, pane) } else { pane };
    let width = state(app).shown.pane.get(&pane_id).copied().unwrap_or(0.0);
    let body = body(app, key, &file.path);
    let pane = pane.child(match &file.state {
        FileState::Loading => note(app, "Loading…", false),
        FileState::Error(e) => note(app, e, true),
        FileState::Ready(FileBody::Dir { entries }) => listing(app, key, &file.path, entries),
        FileState::Ready(_) => match body {
            Some(Body::Code(code)) => code::rows(app, key, file, code, width),
            Some(Body::Image(image)) => picture(app, &file.path, image, width),
            Some(Body::Video(video)) => match video.failed() {
                Some(why) => note(app, why, true),
                None => video::player(key, &file.path, video, width),
            },
            None => el(),
        },
    });
    app.look().scroll_box(pane_id, pane)
}

/// A picture at its own size, or the pane's width where that is less, on a
/// checkerboard: a transparent one on a dark page is a picture of nothing.
fn picture(app: &App, path: &str, image: &rune::Image, pane: f32) -> El {
    let board = row()
        .w_full()
        .padding(INSET)
        .center()
        .pixels_tile(&checkers(app.look().c.muted), [16.0, 16.0]);
    if image.error().is_some() {
        // What the browser writes in place of one it cannot draw.
        return board.child(text(path).font(ALT).selectable(true).wrap());
    }
    let Some([w, h]) = image.intrinsic_size().filter(|[w, _]| *w > 0.0) else {
        return board;
    };
    let shown = w.min((pane - 2.0 * INSET).max(1.0));
    board.child(
        el().role("img")
            .label(path)
            .size(shown, h * shown / w)
            .pixels_fit(image.pixels(), SurfaceFit::Fit),
    )
}

/// One 16px tile of the board, at twice its size so its edges stay sharp.
fn checkers(ink: rune::Color) -> Pixels {
    const SIDE: usize = 32;
    thread_local!(static LAST: std::cell::RefCell<Option<(rune::Color, Pixels)>> = const { std::cell::RefCell::new(None) });
    LAST.with_borrow_mut(|last| {
        if let Some((_, tile)) = last.as_ref().filter(|(held, _)| *held == ink) {
            return tile.clone();
        }
        let hex = ink.hex();
        let byte = |at: usize| u8::from_str_radix(hex.get(at..at + 2).unwrap_or("ff"), 16).unwrap_or(255);
        let full = [byte(1), byte(3), byte(5), if hex.len() > 7 { byte(7) } else { 255 }];
        // `repeating-conic-gradient(ink 0 25%, transparent 0 50%)`: clockwise from the top.
        let filled = |x: usize, y: usize| (x >= SIDE / 2) == (y < SIDE / 2);
        let pixels = (0..SIDE * SIDE).flat_map(|i| if filled(i % SIDE, i / SIDE) { full } else { [0; 4] });
        let tile = Pixels::from_rgba(SIDE as u32, SIDE as u32, pixels.collect());
        *last = Some((ink, tile.clone()));
        tile
    })
}

/// A folder's entries: flat, since the session's own tree is beside it.
fn listing(app: &App, key: &str, dir: &str, entries: &[DirEntry]) -> El {
    if entries.is_empty() {
        return note(app, "Empty folder.", false);
    }
    let look = app.look();
    let base = dir.trim_end_matches('/');
    col()
        .w_full()
        .py(4.0)
        .children(entries.iter().enumerate().map(|(i, entry)| {
            let ink = if entry.ignored {
                look.c.muted_foreground
            } else {
                look.c.foreground
            };
            let (session, path) = (key.to_string(), format!("{base}/{}", entry.name));
            row()
                .key(format!("entry-{i}"))
                .role("button")
                .label(entry.name.clone())
                .w_full()
                .items_center()
                .gap(6.0)
                .px(12.0)
                .py(4.0)
                .cursor(Cursor::Pointer)
                .hover_fill(fade(look.var("--sidebar-accent"), 0.5))
                .child(file_icon(&entry.name, entry.is_dir, 16.0))
                .child(
                    text(entry.name.clone())
                        .font(type_::UI)
                        .color(ink)
                        .truncate()
                        .min_w(0.0),
                )
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    let (session, path) = (session.clone(), path.clone());
                    let line = None;
                    app.act(Action::OpenFile { session, path, line }, tx);
                })
        }))
}

/// Markdown as it is drawn everywhere else, its links read against the folder
/// the file is in, which is what its author wrote them against.
fn document(app: &App, key: &str, path: &str, source: &str) -> El {
    let folder = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let whose = Whose {
        session: Some(key.to_string()),
        cwd: Some(if folder.is_empty() { "/" } else { folder }.to_string()),
        local: true,
        open: Some(Rc::new(opens_in(key))),
    };
    let page = markdown_doc(app, &format!("doc:{path}"), source, Paths::Written, &whose);
    let sheet = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .items_center()
        .child(col().w_full().max_w(shell::COLUMN).px(20.0).py(16.0).child(page));
    app.look().scroll_box(page_key(path), followed(app, key, sheet))
}

/// Opens a document's link among the files under `key`, by the path the tree
/// has for it.
fn opens_in(key: &str) -> impl Fn(&mut App, &str, Option<u32>, &mut Tx) + 'static {
    let session = key.to_string();
    move |app, path, line, tx| {
        let (session, path) = (session.clone(), normalize_path(path));
        app.act(Action::OpenFile { session, path, line }, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_over_the_docs_cap_draws_as_source() {
        let file = |path: &str, len: usize| OpenFile {
            path: path.into(),
            state: FileState::Ready(FileBody::Text {
                text: "a".repeat(len).into(),
            }),
            ..OpenFile::default()
        };
        assert!(renders(&file("/a/README.md", MAX_DOC)));
        assert!(renders(&file("/a/NOTES.Markdown", 3)));
        assert!(!renders(&file("/a/README.md", MAX_DOC + 1)));
        assert!(!renders(&file("/a/readme.txt", 3)));
    }
}
