//! The panel's Docs tab: markdown files the reader opened from the chat, read
//! and edited beside it (`DocsPanel.tsx`).
//!
//! Editing in the Files view is here too, at [`Place::FileDoc`]. What is open and
//! what is unsaved is `ui-docs`'s, for both.

mod file;
mod panel;

use rune::{El, KeyEvent, Tx, el, row};
use serde_json::Value;
use ui_base::store::place::qualify;
use ui_base::{Action, App, FileAsk, Page, PanelTab, Part, Place, Shortcut, TabFacts, View, pressed};
use ui_docs::{Body, Mode, files_key};
use ui_text::markdown::is_markdown_path;

pub struct Docs;

impl Part for Docs {
    fn id(&self) -> &'static str {
        "docs"
    }

    fn init(&self, app: &mut App) {
        file::init(app);
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        match place {
            Place::Panel(PanelTab::Docs, session) => Some(panel::draw(app, session)),
            Place::FileDoc(files, path) => file::draw(app, files, path),
            Place::Overlay => {
                panel::confirm(app);
                file::confirm(app);
                Some(effects(app))
            }
            _ => None,
        }
    }

    fn panel_tab(&self, tab: PanelTab, session: &str, app: &App) -> Option<TabFacts> {
        let doc = (tab == PanelTab::Docs).then(|| ui_docs::active(app, session))??;
        Some(TabFacts {
            refreshing: Some(matches!(doc.body, Body::Loading)),
            ..TabFacts::default()
        })
    }

    fn connected(&self, app: &mut App) {
        ui_docs::rewatch(app);
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        match name {
            "doc_changed" => {
                let session = ui_docs::session(app).map(str::to_string);
                if let (Some(session), Some(path)) = (session, payload.as_str()) {
                    ui_docs::refresh_doc(app, &session, path);
                }
            }
            "session_deleted" => {
                if let Some(id) = payload["sessionId"].as_str() {
                    ui_docs::forget(app, id);
                    panel::forget(app, id);
                }
            }
            _ => {}
        }
    }

    /// Save writes the file the caret is in, whatever else holds the chord.
    fn key_first(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let Some((store, path)) = ui_docs::typed_in(app, tx).filter(|_| pressed(app, Shortcut::DocSave, key, tx))
        else {
            return false;
        };
        ui_docs::save_if_dirty(app, &store, &path);
        true
    }

    fn key(&self, key: &KeyEvent, app: &mut App, tx: &mut Tx) -> bool {
        let is = |s| pressed(app, s, key, tx);
        let Some(session) = shown(app).map(str::to_string) else {
            let file = file::shown(app).filter(|_| is(Shortcut::DocSave));
            if let Some((files, path)) = &file {
                ui_docs::save_if_dirty(app, &files_key(files), path);
            }
            return file.is_some();
        };
        if is(Shortcut::DocSave) {
            if let Some(path) = ui_docs::active(app, &session).map(|d| d.path.clone()) {
                ui_docs::save_if_dirty(app, &session, &path);
            }
        // The full Browser view reloads its page instead.
        } else if app.nav.view != View::Browser && is(Shortcut::PanelRefresh) {
            ui_docs::refresh_active(app, &session);
        // In a text field these select to the line's ends.
        } else if steps(app, &session) && !tx.text_focused() && is(Shortcut::SubtabPrev) {
            step(app, &session, -1);
        } else if steps(app, &session) && !tx.text_focused() && is(Shortcut::SubtabNext) {
            step(app, &session, 1);
        } else {
            return false;
        }
        true
    }

    fn act(&self, action: &Action, app: &mut App, tx: &mut Tx) -> bool {
        match action {
            // A link ending in a slash names a folder, which `files` opens.
            Action::OpenFile { session, path, .. } if is_markdown_path(path) && !file::in_files(app, session) => {
                // An agent names its own machine's paths.
                let path = qualify(path, app.store.server_of(session));
                ui_docs::open_doc(app, session, &path, tx);
                true
            }
            Action::RefreshPanel(PanelTab::Docs) => {
                let session = ui_docs::session(app).map(str::to_string);
                if let Some(session) = &session {
                    ui_docs::refresh_active(app, session);
                }
                session.is_some()
            }
            // `files` and the title bar hear it as well.
            Action::FileRead { files, path } => {
                file::read(app, files, path);
                false
            }
            Action::File { files, path, ask } if *ask == FileAsk::Close => ui_docs::hold_file_close(app, files, path),
            _ => false,
        }
    }
}

/// The session whose Docs tab is on screen. The tab picked outlives its last doc,
/// and the panel falls back to another then.
fn shown(app: &App) -> Option<&str> {
    let on = app.nav.page == Page::Task && app.nav.panel == Some(PanelTab::Docs);
    ui_docs::session(app).filter(|id| on && !ui_docs::docs(app, id).is_empty())
}

/// Whether the step chords are this row's. Not over a doc being edited, nor
/// off the chat, whose other views have rows of their own.
fn steps(app: &App, session: &str) -> bool {
    app.nav.view == View::Chat
        && shown(app) == Some(session)
        && ui_docs::active(app, session).is_some_and(|d| d.mode == Mode::View)
}

/// Stops at either end: wrapping would make ← on the first chip the long way round.
fn step(app: &mut App, session: &str, by: isize) {
    let docs = ui_docs::docs(app, session);
    let at = docs
        .iter()
        .position(|d| Some(&d.path) == ui_docs::active(app, session).map(|a| &a.path));
    let next = at.and_then(|at| docs.get(at.checked_add_signed(by)?));
    if let Some(path) = next.map(|d| d.path.clone()) {
        ui_docs::select_doc(app, session, &path);
    }
}

/// Two boxes that draw nothing and are here for being mounted, as React's
/// effects are: one a set of docs to watch, one a doc come on screen. Any change
/// of session, tab or doc is a new key, whoever made it.
fn effects(app: &App) -> El {
    let session = ui_docs::session(app).unwrap_or_default();
    let paths: Vec<&str> = ui_docs::docs(app, session).iter().map(|d| &*d.path).collect();
    let watched = el()
        .key(format!("docs/watch/{session}\n{}", paths.join("\n")))
        .on_mount(|app: &mut App, _: &mut Tx| ui_docs::watch(app));
    // The watcher holds one session's files, so this one may have moved unseen.
    let seen = shown(app).and_then(|id| Some((id, ui_docs::active(app, id)?)));
    let seen = seen.map(|(id, doc)| {
        let id = id.to_string();
        el().key(format!("docs/shown/{id}\n{}", doc.path))
            .on_mount(move |app: &mut App, _: &mut Tx| ui_docs::refresh_active(app, &id))
    });
    row()
        .key("docs/effects")
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .child(watched)
        .children(seen)
}

#[cfg(test)]
mod tests;
