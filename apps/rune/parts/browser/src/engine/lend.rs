//! What `browser-control` drives the pages through for agents.

use serde_json::Value;
use ui_base::pages::{Done, Pages, Size, Tab, asking};

use super::{Engine, Focus};

impl Pages for Engine {
    fn tabs(&self) -> Vec<Tab> {
        let read = |t: &super::Tab| Tab {
            id: t.id,
            session: t.session.clone(),
            url: t.url.clone(),
            title: t.title.clone(),
            loading: t.loading,
            active: self.tabs.is_active(t),
            shown: self.shown.contains_key(&t.id),
            readers: t.readers,
            discarded: t.page.is_none(),
            waking: t.waking,
            failed: t.error.is_some(),
            opener: t.opener,
            closing: self.closing.contains_key(&t.id),
            asks: self.asks(t.id),
            dialog: self.dialog_up(t.id),
        };
        self.tabs.all.iter().map(read).collect()
    }

    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String> {
        self.load(session, url, tab).map(drop)
    }

    fn close(&mut self, tab: i32) {
        if !self.dialog_up(tab) {
            self.ask_to_close(tab);
        }
    }

    fn activate(&mut self, tab: i32) {
        let Some(session) = self.tabs.get(tab).map(|t| t.session.clone()) else {
            return;
        };
        let from = self.tabs.active(&session).and_then(|id| self.page_of(id));
        self.focus = from.map(|from| Focus::From(from, tab)).or(self.focus);
        self.tabs.activate(tab);
        self.soon();
    }

    fn nav(&mut self, tab: i32, verb: &str) {
        self.go(tab, verb);
    }

    fn discard(&mut self, tab: i32) {
        self.sleep(tab);
    }

    fn wake(&mut self, tab: i32) {
        if let Err(e) = Engine::wake(self, tab) {
            log::warn!("browser tab {tab}: {e}");
        }
    }

    fn zoom(&mut self, tab: i32, percent: u32) -> Result<(), String> {
        let page = self.page_of(tab).ok_or("that tab is gone")?;
        self.pages.set_zoom(page, f64::from(percent) / 100.0);
        self.soon();
        Ok(())
    }

    fn cdp(&mut self, tab: i32, method: &str, params: Value, done: Done) {
        // A page answers nothing under its question.
        if self.asks(tab) {
            return done(Err(asking(tab)));
        }
        let page = self.page_of(tab).ok_or_else(|| "that tab is gone".to_string());
        match page.and_then(|page| self.pages.cdp(page, method, params)) {
            Ok(call) => drop(self.waiting.insert(call, done)),
            Err(e) => done(Err(e)),
        }
        self.soon();
    }

    fn lay_out(&mut self, tab: i32, size: Option<Size>) {
        self.size(tab, size);
    }

    fn keep_live(&mut self, tab: i32, on: bool) {
        if let Some(page) = self.page_of(tab) {
            self.pages.host_mut().set_tab_unthrottled(page, on);
        }
    }

    fn hold_frame(&mut self, tab: i32, on: bool) {
        self.hold(tab, on);
        self.soon();
    }

    fn close_session(&mut self, session: &str) {
        self.end(session);
    }
}
