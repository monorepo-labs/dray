//! Extensions, for the reader alone: the commands that install and run them, the tabs they ask for,
//! and the popup one puts up. No verb of `dray browser` comes here (`lend.rs`).

use std::collections::HashSet;

use rune::{AppHandle, El, Tx};
use serde_json::{Value, json};
use ui_base::{App, Work};
use ui_pages::POPUP_KEY;
use ui_pages::browser_pane::policy::extension_origin;
use ui_pages::extensions::Extensions;

use super::answer::{id, text};
use super::purge::AFTER;
use super::{Engine, Focus, Tab, engine, files, find, find_mut, profiles, refused};

/// Answers `browser_extensions` and `browser_extension_*`.
pub fn answer(cmd: &str, args: &Value, app: &mut App) -> Option<Work> {
    if ["browser_extension_click", "browser_extension_options"].contains(&cmd) {
        let reply = find_mut(app)?.open_extension(cmd, args).map_err(Value::from);
        return Some(Box::new(move || reply.map(|()| Value::Null)));
    }
    let handle = app.handle()?;
    let engine = find(app)?;
    let (shelf, mut broken) = (engine.pages.extensions().clone(), engine.pages.broken().clone());
    let chrome = match engine.pages.chromium() {
        ui_base::Chromium::Ready { version, .. } => Some(version.clone()),
        _ => None,
    };
    let (cmd, of) = (cmd.to_string(), args.clone());
    Some(Box::new(move || {
        match cmd.as_str() {
            "browser_extension_fetch" => {
                let review = shelf.fetch(&text(&of, "link"), chrome.as_deref())?;
                return Ok(json!(review));
            }
            "browser_extension_leave" => shelf.leave(),
            "browser_extension_add" => run(&handle, &shelf, shelf.add(&text(&of, "token")), &mut broken)?,
            "browser_extension_set" => {
                run(
                    &handle,
                    &shelf,
                    shelf.set(&text(&of, "id"), of["on"] == true),
                    &mut broken,
                )?;
            }
            "browser_extension_pin" => shelf.pin(&text(&of, "id"), of["on"] == true)?,
            "browser_extension_remove" => {
                run(&handle, &shelf, shelf.remove(&text(&of, "id")), &mut broken)?;
                sweep(&handle);
            }
            "browser_extensions" => {}
            _ => return Err(format!("unknown command {cmd}").into()),
        }
        Ok(json!(shelf.list(&broken)))
    }))
}

/// Has the engine run what a change left on the disk. It checks each anew, so none is `broken` until
/// it says so again.
fn run(
    handle: &AppHandle<App>,
    shelf: &Extensions,
    changed: Result<(), String>,
    broken: &mut HashSet<String>,
) -> Result<(), String> {
    changed?;
    broken.clear();
    let mut now = Some((shelf.specs(), shelf.off()));
    handle.update_if(move |app, _| {
        if let Some((engine, (on, off))) = find_mut(app).zip(now.take()) {
            engine.pages.run_extensions(on, &off);
            engine.soon();
        }
        false
    });
    Ok(())
}

/// Deletes what a removed one leaves, once the engine that ran it is gone.
fn sweep(handle: &AppHandle<App>) {
    handle.update_if(|app, _| {
        if let Some(engine) = find_mut(app) {
            engine.later(AFTER, |engine| {
                let shelf = engine.pages.extensions().clone();
                files::aside(move || shelf.sweep());
            });
        }
        false
    });
}

/// The session whose browser an extension's popup is up in.
pub fn popup(app: &App) -> Option<&str> {
    let engine = find(app)?;
    engine.pages.popup()?;
    Some(&engine.tabs.get(engine.popup?)?.session)
}

/// The popup that is up. It has the size its page asks for.
pub fn popup_view(app: &App) -> Option<El> {
    let (scale, zoom) = (app.window.get().scale, app.zoom() as f32);
    let pages = &find(app)?.pages;
    pages.popup_view(scale, zoom, |app: &mut App| engine(app).pages.host_mut())
}

/// The reader is done with the popup.
pub fn close_popup(app: &mut App) {
    if let Some(engine) = find_mut(app) {
        engine.popup = None;
        engine.pages.close_popup();
        engine.soon();
    }
}

impl Engine {
    /// The reader picked an extension in the browser bar, or its options.
    fn open_extension(&mut self, cmd: &str, args: &Value) -> Result<(), String> {
        let session = text(args, "sessionId");
        if cmd == "browser_extension_options" {
            let url = text(args, "url");
            if !extension_origin(&url) {
                return Err("That isn't an extension's page".into());
            }
            let id = self.add_extensions(&session, &profiles::dir_of(&session), &url, 0)?;
            self.focus = Some(Focus::Page(id));
            return Ok(());
        }
        let tab = self.tabs.reader(&session, id(args, "tab")).ok_or("Open a page first")?;
        let page = self.page_of(tab).ok_or("Open a page first")?;
        self.popup = Some(tab);
        self.pages.click_extension(&text(args, "id"), page);
        self.soon();
        Ok(())
    }

    fn add_extensions(&mut self, session: &str, folder: &str, url: &str, request: u64) -> Result<i32, String> {
        let page = self.pages.open_for(folder, url, request)?;
        let id = self.add(session.into(), page, "about:blank".into(), None);
        self.tabs.change(id, |t| {
            t.readers = true;
            t.opens(url);
        });
        Ok(id)
    }

    /// An extension asks for a tab. It gets one where the reader has a page of its profile in
    /// front of them, and is refused elsewhere: a task's new profile would open every welcome page
    /// again, with nobody there who asked.
    pub(super) fn wanted(&mut self, request: u64, profile: &str, url: &str, active: bool) {
        let shown = |t: &&Tab| self.shown.contains_key(&t.id) && profiles::dir_of(&t.session) == profile;
        let session = self.tabs.all.iter().find(shown).map(|t| t.session.clone());
        let opens = extension_origin(url) || refused(url).is_ok();
        let Some(session) = session.filter(|_| opens) else {
            log::info!("browser: an extension's tab was refused");
            return self.pages.refuse(request);
        };
        let before = self.tabs.active(&session).filter(|_| !active);
        match self.add_extensions(&session, profile, url, request) {
            Ok(_) => before.into_iter().for_each(|id| self.tabs.activate(id)),
            Err(e) => {
                log::warn!("browser: an extension's tab did not open: {e}");
                self.pages.refuse(request);
            }
        }
    }

    /// An extension brings one of its tabs forward, in a session on screen.
    pub(super) fn raised(&mut self, page: u64) {
        let Some(tab) = self.tabs.of_page(page).and_then(|id| self.tabs.get(id)) else {
            return;
        };
        let (id, session) = (tab.id, tab.session.clone());
        if self
            .tabs
            .active(&session)
            .is_some_and(|on| self.shown.contains_key(&on))
        {
            self.tabs.activate(id);
            self.soon();
        }
    }

    /// Takes the popup down once the page it is about has left the screen.
    pub(super) fn leave_popup(&mut self) {
        if self.popup.is_some_and(|tab| !self.shown.contains_key(&tab)) {
            self.popup = None;
            self.pages.close_popup();
            self.soon();
        }
    }

    /// Gives the popup the keyboard as it comes up, and the page as it goes.
    pub(super) fn popups_keyboard(&mut self, tx: &mut Tx) {
        let host = self.pages.host_mut();
        if host.take_popup_needs_focus() {
            tx.focus_when_shown(POPUP_KEY, false);
        }
        if host.take_popup_refocus_page() {
            self.focus = self.popup.take().map(Focus::Page).or(self.focus);
        }
    }
}
