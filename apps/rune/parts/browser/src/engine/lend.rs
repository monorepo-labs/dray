//! What `browser-control` drives the pages through for agents.
//!
//! An extension's own page is not theirs: no list here names its tab, and nothing here reaches one.
//! The engine holds to the same (`agent_may` in `crates/pages/engine/src/engine/dray.rs`), for a
//! page that has only just become one.

use serde_json::Value;
use ui_base::pages::{Done, FILLED, Gauge, Pages, Size, Tab, asking};
use url::Url;

use super::{Engine, Focus};

const NOT_LENT: &str = "that tab is gone";

/// An address without what comes after its site.
fn site(url: &str) -> String {
    Url::parse(url).map_or_else(|_| String::new(), |u| u.origin().ascii_serialization())
}

impl Engine {
    fn lends(&self, tab: i32) -> bool {
        self.tabs.get(tab).is_some_and(|t| !t.of_extension())
    }

    fn lent_page(&self, tab: i32) -> Result<u64, String> {
        let page = self.page_of(tab).filter(|_| self.lends(tab)).ok_or(NOT_LENT)?;
        if self.pages.filled(page) {
            return Err(FILLED.into());
        }
        Ok(page)
    }

    /// Whether an agent may close the tab or send it elsewhere.
    fn moves(&self, tab: i32) -> bool {
        self.lends(tab) && !self.page_of(tab).is_some_and(|page| self.pages.filled(page))
    }

    fn ask_page(&mut self, tab: i32, done: Done, ask: impl FnOnce(&mut Self, u64) -> Result<u64, String>) {
        // A page answers nothing under its question.
        if self.asks(tab) {
            return done(Err(asking(tab)));
        }
        match self.lent_page(tab).and_then(|page| ask(self, page)) {
            Ok(call) => drop(self.waiting.insert(call, done)),
            Err(e) => done(Err(e)),
        }
        self.soon();
    }
}

impl Pages for Engine {
    fn tabs(&self) -> Vec<Tab> {
        let filled = |t: &super::Tab| t.page.is_some_and(|page| self.pages.filled(page));
        let read = |t: &super::Tab| Tab {
            id: t.id,
            session: t.session.clone(),
            // A form can put what was filled into either.
            url: if filled(t) { site(&t.url) } else { t.url.clone() },
            title: if filled(t) { String::new() } else { t.title.clone() },
            filled: filled(t),
            loading: t.loading,
            active: self.tabs.is_active(t),
            shown: self.shown.contains_key(&t.id),
            readers: t.readers,
            discarded: t.page.is_none(),
            waking: t.waking,
            failed: t.error.is_some(),
            crashed: t.crashed,
            opener: t.opener,
            closing: self.closing.contains_key(&t.id),
            asks: self.asks(t.id),
            dialog: self.dialog_up(t.id),
        };
        self.tabs.all.iter().filter(|t| !t.of_extension()).map(read).collect()
    }

    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String> {
        if let Some(tab) = tab.filter(|tab| !self.moves(*tab)) {
            return Err(if self.lends(tab) { FILLED } else { NOT_LENT }.into());
        }
        self.load(session, url, tab).map(drop)
    }

    fn close(&mut self, tab: i32) {
        if self.moves(tab) && !self.dialog_up(tab) {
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
        if self.moves(tab) {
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
        self.ask_page(tab, done, |e, page| e.pages.cdp(page, method, params));
    }

    fn script(&mut self, tab: i32, params: Value, done: Done) {
        self.ask_page(tab, done, |e, page| e.pages.run_script(page, params));
    }

    fn lay_out(&mut self, tab: i32, size: Option<Size>) {
        if self.lends(tab) {
            self.size(tab, size);
        }
    }

    fn keep_live(&mut self, tab: i32, on: bool) {
        if let Some(page) = self.page_of(tab).filter(|_| self.lends(tab)) {
            self.pages.host_mut().set_tab_unthrottled(page, on);
        }
    }

    fn hold_frame(&mut self, tab: i32, on: bool) {
        self.hold(tab, on);
        self.soon();
    }

    fn gauge(&self) -> Gauge {
        ui_pages::memory
    }

    fn close_session(&mut self, session: &str) {
        self.end(session);
    }
}
