//! What `browser-control` drives the pages through for agents.
//!
//! An extension's own page is not theirs: no list here names its tab, and nothing here reaches one.
//! The engine holds to the same (`agent_may` in `crates/pages/engine/src/engine/dray.rs`), for a
//! page that has only just become one.

use serde_json::Value;
use ui_base::pages::{Done, Pages, Size, Tab, asking};

use super::{Engine, Focus};

const NOT_LENT: &str = "that tab is gone";

impl Engine {
    fn lends(&self, tab: i32) -> bool {
        self.tabs.get(tab).is_some_and(|t| !t.of_extension())
    }

    fn lent_page(&self, tab: i32) -> Result<u64, String> {
        let page = self.page_of(tab).filter(|_| self.lends(tab));
        page.ok_or_else(|| NOT_LENT.into())
    }
}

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
        self.tabs.all.iter().filter(|t| !t.of_extension()).map(read).collect()
    }

    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String> {
        if tab.is_some_and(|tab| !self.lends(tab)) {
            return Err(NOT_LENT.into());
        }
        self.load(session, url, tab).map(drop)
    }

    fn close(&mut self, tab: i32) {
        if self.lends(tab) && !self.dialog_up(tab) {
            self.ask_to_close(tab);
        }
    }

    fn activate(&mut self, tab: i32) {
        let Some(session) = self
            .tabs
            .get(tab)
            .filter(|_| self.lends(tab))
            .map(|t| t.session.clone())
        else {
            return;
        };
        let from = self.tabs.active(&session).and_then(|id| self.page_of(id));
        self.focus = from.map(|from| Focus::From(from, tab)).or(self.focus);
        self.tabs.activate(tab);
        self.soon();
    }

    fn nav(&mut self, tab: i32, verb: &str) {
        if self.lends(tab) {
            self.go(tab, verb);
        }
    }

    fn discard(&mut self, tab: i32) {
        if self.lends(tab) {
            self.sleep(tab);
        }
    }

    fn wake(&mut self, tab: i32) {
        if self.lends(tab)
            && let Err(e) = Engine::wake(self, tab)
        {
            log::warn!("browser tab {tab}: {e}");
        }
    }

    fn zoom(&mut self, tab: i32, percent: u32) -> Result<(), String> {
        let page = self.lent_page(tab)?;
        self.pages.set_zoom(page, f64::from(percent) / 100.0);
        self.soon();
        Ok(())
    }

    fn cdp(&mut self, tab: i32, method: &str, params: Value, done: Done) {
        // A page answers nothing under its question.
        if self.asks(tab) {
            return done(Err(asking(tab)));
        }
        match self
            .lent_page(tab)
            .and_then(|page| self.pages.cdp(page, method, params))
        {
            Ok(call) => drop(self.waiting.insert(call, done)),
            Err(e) => done(Err(e)),
        }
        self.soon();
    }

    fn lay_out(&mut self, tab: i32, size: Option<Size>) {
        if self.lends(tab) {
            self.size(tab, size);
        }
    }

    fn keep_live(&mut self, tab: i32, on: bool) {
        if let Ok(page) = self.lent_page(tab) {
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
