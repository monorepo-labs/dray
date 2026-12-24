//! A markdown file open in the Files view, drawn from its draft: rendered or in
//! the editor (`MarkdownFile` in `FileViewer.tsx`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{El, ScrollPos, ScrollSpec, Tx, col, text};
use ui_base::store::files::{FileState, OpenFile};
use ui_base::store::place::{qualify, server_of};
use ui_base::{Action, App, Page, View, shell, type_};
use ui_docs::{Doc, Mode, files_key};
use ui_markdown::{Paths, Whose, markdown_doc};
use ui_text::file_path::normalize_path;
use ui_text::markdown::is_markdown_path;

/// The most `read_doc` and `save_doc` take. Past it a file draws as source.
const MAX_DOC: usize = 1 << 20;

/// Where the file in front is scrolled to, by files key, with the file and mode
/// that was. Rune forgets it with the box, and React only hides the view.
#[derive(Clone, Default)]
struct Kept(Rc<RefCell<Spots>>);

type Spots = HashMap<String, (String, [f32; 2])>;

pub fn init(app: &mut App) {
    app.part_mut::<Kept>();
}

/// Whether the text read for `file` is one the docs commands take.
fn renders(file: &OpenFile) -> bool {
    file.text().is_some_and(|t| t.len() <= MAX_DOC)
}

/// The draft of `path`, or `None` where Files has a better picture: a file with
/// no draft, or with a clean one and nothing read to render.
pub fn draw(app: &App, files: &str, path: &str) -> Option<El> {
    let store = files_key(files);
    let doc = ui_docs::find(app, &store, path)?;
    let file = app.store.files.of(files).get(path)?;
    if !doc.dirty() && !renders(file) {
        return None;
    }
    let shown = match doc.mode {
        Mode::Edit => ui_docs::editor(app, &store, doc, (32.0, 24.0))?,
        Mode::View => page(app, files, doc)?,
    };
    let at = format!("{:?}\n{path}", doc.mode);
    Some(
        // Keyed on the path, so the next file starts at its own top.
        col()
            .key(format!("doc/file/{path}"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .children(failure(app, file))
            .children(ui_docs::stale_strip(app, &store, doc))
            .child(
                col()
                    .key("doc/body")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(keep_place(app, files, at, shown)),
            ),
    )
}

/// The file can no longer be read, over the edits that outlived it. Nothing is
/// offered to write them back with: `save_doc` creates no file.
fn failure(app: &App, file: &OpenFile) -> Option<El> {
    let FileState::Error(why) = &file.state else {
        return None;
    };
    let c = &app.look().c;
    let line = text(format!("{why} Your unsaved edits are kept below."))
        .font(type_::UI)
        .color(c.destructive)
        .wrap();
    Some(
        col()
            .key("doc/unread")
            .w_full()
            .px(12.0)
            .pt(8.0)
            // The border's own pixel counts in CSS and not here.
            .pb(9.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
            .child(line),
    )
}

/// Whose the document at `path` is: its links are read against its own folder.
pub fn whose(files: &str, path: &str) -> Whose {
    let folder = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let (of, at) = (files.to_string(), path.to_string());
    Whose {
        session: Some(files.into()),
        cwd: Some(if folder.is_empty() { "/" } else { folder }.into()),
        local: true,
        open: Some(Rc::new(move |app: &mut App, to: &str, line, tx: &mut Tx| {
            app.act(opened(&of, &at, to, line), tx);
        })),
    }
}

/// The draft rendered, its links read against the folder the file is in.
fn page(app: &App, files: &str, doc: &Doc) -> Option<El> {
    let ready = doc.ready()?;
    let key = format!("doc/page/{files}/{}", doc.path);
    let page = markdown_doc(app, &key, &ready.draft(), Paths::Written, &whose(files, &doc.path));
    let sheet = col()
        .key(format!("doc/read/{}", doc.path))
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .items_center()
        // On the document's own 12 by 8.
        .child(
            col()
                .key("sheet")
                .w_full()
                .max_w(shell::COLUMN)
                .px(20.0)
                .py(16.0)
                .child(page),
        );
    Some(sheet)
}

/// A file named in the document at `path`, opened on that document's machine.
pub fn opened(files: &str, path: &str, to: &str, line: Option<u32>) -> Action {
    Action::OpenFile {
        session: files.into(),
        path: qualify(&normalize_path(to), server_of(path)),
        line,
    }
}

/// Has a scroller come back where the reader left it, and start at its top as
/// another file or another mode.
fn keep_place(app: &App, files: &str, at: String, scroller: El) -> El {
    let look = app.look();
    let key = format!("doc/scroll/{files}/{at}");
    let Some(kept) = app.part::<Kept>().cloned() else {
        return look.scroll_box(key, scroller);
    };
    let (files, back, onto) = (files.to_string(), kept.clone(), key.clone());
    let (of, was) = (files.clone(), at.clone());
    let scroller = scroller
        .on_scroll_offset(move |pos: ScrollPos| {
            kept.0.borrow_mut().insert(of.clone(), (was.clone(), pos.offset));
        })
        .on_mount(move |_: &mut App, tx: &mut Tx| {
            let held = back.0.borrow().get(&files).cloned();
            match held {
                Some((was, [x, y])) if was == at => tx.scroll_to_instant(onto.clone(), x, y),
                // Read and Edit are two boxes, and the other one's place is gone.
                _ => {
                    back.0.borrow_mut().remove(&files);
                }
            }
        });
    look.scroll_box(key, scroller)
}

/// A read landed. The draft takes it by its own rules, and a clean draft of a
/// file that no longer renders goes.
pub fn read(app: &mut App, files: &str, path: &str) {
    let Some(file) = app.store.files.of(files).get(path) else {
        return;
    };
    let Some(text) = file.text().filter(|_| is_markdown_path(path)).cloned() else {
        return;
    };
    let small = renders(file);
    let store = files_key(files);
    if small || ui_docs::find(app, &store, path).is_some_and(Doc::dirty) {
        ui_docs::sync_doc(app, &store, path, &text);
    } else {
        ui_docs::close_doc(app, &store, path);
    }
}

/// The markdown file in front on the main sheet, by its files key.
pub fn shown(app: &App) -> Option<(String, String)> {
    let (files, _) = app.files_shown()?;
    let path = app.store.files.of(&files).current()?.path.clone();
    is_markdown_path(&path).then_some((files, path))
}

/// Forgets where `files` was scrolled to in a document that is no longer in
/// front: React's goes with it, and coming back to one starts at its top.
fn moved_on(app: &App, files: &str, path: Option<&str>) {
    let Some(Kept(kept)) = app.part::<Kept>() else { return };
    let end = path.map(|path| format!("\n{path}"));
    let same = |at: &str| end.as_ref().is_some_and(|end| at.ends_with(end));
    if kept.borrow().get(files).is_some_and(|(at, _)| !same(at)) {
        kept.borrow_mut().remove(files);
    }
}

/// A box that draws nothing, mounted as another file comes to the front.
pub fn front(app: &App) -> Option<El> {
    let (files, _) = app.files_shown()?;
    let path = app.store.files.of(&files).current().map(|f| f.path.clone());
    let key = format!("docs/front/{files}\n{}", path.as_deref().unwrap_or_default());
    Some(
        rune::el()
            .key(key)
            .on_mount(move |app: &mut App, _: &mut Tx| moved_on(app, &files, path.as_deref())),
    )
}

/// Whether a file asked for by `key` belongs to the Files view, whatever it is:
/// its tree and its documents' links open there, where a chat's open in the Docs
/// tab, and one [`Action::OpenFile`] says both.
pub fn in_files(app: &App, key: &str) -> bool {
    let on = app.nav.page == Page::Task && app.nav.view == View::Files;
    key.starts_with("pick:") || (on && app.nav.session.as_deref() == Some(key))
}

/// "Close without saving?" for a Files tab, while its session is the one open.
pub fn confirm(app: &App) {
    let Some((files, path)) = ui_docs::file_close_question(app) else {
        return;
    };
    if !files.starts_with("pick:") && ui_docs::session(app) != Some(files) {
        return;
    }
    ui_docs::discard_confirm(
        app,
        path,
        |app, tx| {
            if let Some((files, path)) = ui_docs::answer_file_close(app, true) {
                let ask = ui_base::FileAsk::Close;
                app.act(Action::File { files, path, ask }, tx);
            }
        },
        |app, _| {
            ui_docs::answer_file_close(app, false);
        },
    );
}
