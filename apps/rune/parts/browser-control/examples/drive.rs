//! The verbs on a real page: OpenCode's engine lent to a server that hosts.
//!
//! The stand-in for `ui-pages`, and what its [`Pages`] has to do. It draws no
//! page and keeps no strip, profile or history.
//!
//! ```sh
//! export OPENCODE_BROWSER_ENGINE_BIN=…/opencode-browser-engine
//! d=$(mktemp -d); export OPENCODE_BROWSER_SOCKET=$d/s OPENCODE_BROWSER_PROFILE=$d/profile
//! DRAY_HOME=~/.dray-rune cargo run -p part-browser-control --features engine --example drive
//! ```
//!
//! The server is `dray --serve`: a `dray-serve` never asks its app.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use browser_pane::{BrowserHost, ContextKind};
use part_browser_control::BrowserControl;
use ui_base::pages::{Done, Pages, Said, Size, Tab};
use ui_base::rune::{El, Tx, col, text};
use ui_base::{App, Part, Place, Value, json, type_};

/// The pane's own size, had it one.
const PANE: (f32, f32, f32) = (900.0, 640.0, 1.0);

#[derive(Default)]
struct Engine {
    host: Option<BrowserHost>,
    /// Whose each tab is, and which tab opened it.
    owners: BTreeMap<u64, (String, Option<i32>)>,
    active: HashMap<String, u64>,
    armed: HashSet<u64>,
    waking: HashSet<u64>,
    /// Asked to load, and not seen loading yet.
    asked: HashMap<u64, String>,
    waiting: Vec<(u64, Done)>,
}

/// One engine, lent to the verbs and polled by [`Stand`].
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Engine>>);

impl Engine {
    fn host(&mut self) -> &mut BrowserHost {
        self.host.as_mut().expect("made at launch")
    }

    fn adopt(&mut self, id: u64, session: &str, opener: Option<i32>) {
        self.owners.insert(id, (session.into(), opener));
        self.active.insert(session.into(), id);
        let (w, h, scale) = PANE;
        self.host().embed_resize(id, w, h, scale);
    }

    /// Reads what the engine said, and answers what the verbs should hear.
    fn poll(&mut self) -> Vec<Said> {
        let mut said = Vec::new();
        while self.host().poll() {}
        while let Some(event) = self.host().pop_cdp_event() {
            let (tab, p) = (event.tab_id as i32, &event.params);
            match event.method.as_str() {
                "Page.frameNavigated" if p["frame"]["parentId"].is_null() => said.push(Said::Navigated(tab)),
                "Runtime.consoleAPICalled" => {
                    let words = p["args"].as_array().into_iter().flatten().map(|a| match &a["value"] {
                        Value::String(s) => s.clone(),
                        Value::Null => a["description"].as_str().unwrap_or("undefined").into(),
                        v => v.to_string(),
                    });
                    let error = matches!(p["type"].as_str(), Some("error" | "assert"));
                    let text = words.collect::<Vec<_>>().join(" ");
                    said.push(Said::Logged { tab, error, text });
                }
                "Runtime.exceptionThrown" => {
                    let thrown = &p["exceptionDetails"]["exception"]["description"];
                    let text = thrown.as_str().unwrap_or("uncaught exception").into();
                    said.push(Said::Logged { tab, error: true, text });
                }
                _ => {}
            }
        }
        for (request, done) in std::mem::take(&mut self.waiting) {
            match self.host().take_cdp_response(request) {
                Some(reply) => {
                    done(reply.map_err(|e| e["message"].as_str().map_or_else(|| e.to_string(), str::to_string)))
                }
                None => self.waiting.push((request, done)),
            }
        }
        let popups: Vec<_> = self.host().drain_popup_opens().collect();
        for popup in popups {
            let Some((session, _)) = self.owners.get(&popup.opener_tab_id).cloned() else {
                continue;
            };
            let id = self
                .host()
                .open_tab_with_context(&popup.url, Vec::new(), ContextKind::Default, false, false);
            self.adopt(id, &session, Some(popup.opener_tab_id as i32));
        }
        let host = self.host.as_mut().expect("made at launch");
        self.owners.retain(|id, _| host.tab(*id).is_some());
        for id in self.owners.keys() {
            let Some(tab) = host.tab(*id) else { continue };
            if tab.loading || tab.load_error.is_some() || self.asked.get(id).is_some_and(|url| *url == tab.url) {
                self.asked.remove(id);
            }
            if !tab.loading && tab.engine_confirmed() {
                self.waking.remove(id);
            }
            // The console and navigations come only once asked for.
            if tab.engine_confirmed() && !self.armed.contains(id) {
                for method in ["Page.enable", "Runtime.enable"] {
                    let _ = host.send_typed_cdp(*id, method, json!({}), None);
                }
                self.armed.insert(*id);
            }
        }
        said.push(Said::Changed);
        said
    }
}

impl Pages for Shared {
    fn tabs(&self) -> Vec<Tab> {
        let engine = self.0.borrow();
        let Some(host) = &engine.host else { return Vec::new() };
        let tab = |(id, (session, opener)): (&u64, &(String, Option<i32>))| {
            let tab = host.tab(*id)?;
            Some(Tab {
                id: *id as i32,
                session: session.clone(),
                url: tab.url.clone(),
                title: tab.title.clone(),
                loading: tab.loading || engine.asked.contains_key(id),
                active: engine.active.get(session) == Some(id),
                shown: false,
                discarded: tab.residency().is_hibernated(),
                waking: engine.waking.contains(id),
                failed: tab.load_error.is_some(),
                opener: *opener,
            })
        };
        engine.owners.iter().filter_map(tab).collect()
    }

    fn open(&mut self, session: &str, url: &str, tab: Option<i32>) -> Result<(), String> {
        let mut engine = self.0.borrow_mut();
        let id = match tab.map(|t| t as u64) {
            Some(id) => {
                if !engine.host().wake_tab_to_url(id, url, ContextKind::Default, false) {
                    engine.host().navigate_with_policy(id, url, false);
                }
                id
            }
            None => {
                let id = engine
                    .host()
                    .open_tab_with_context(url, Vec::new(), ContextKind::Default, false, false);
                engine.adopt(id, session, None);
                id
            }
        };
        engine.asked.insert(id, url.into());
        Ok(())
    }

    fn close(&mut self, tab: i32) {
        let mut engine = self.0.borrow_mut();
        let id = tab as u64;
        engine.host().close_tab(id);
        let Some((session, _)) = engine.owners.remove(&id) else {
            return;
        };
        if engine.active.get(&session) == Some(&id) {
            let left = engine.owners.iter().rev().find(|(_, o)| o.0 == session);
            match left.map(|(id, _)| *id) {
                Some(left) => drop(engine.active.insert(session, left)),
                None => drop(engine.active.remove(&session)),
            }
        }
    }

    fn activate(&mut self, tab: i32) {
        let mut engine = self.0.borrow_mut();
        if let Some((session, _)) = engine.owners.get(&(tab as u64)).cloned() {
            engine.active.insert(session, tab as u64);
        }
    }

    fn nav(&mut self, tab: i32, verb: &str) {
        let (mut engine, id) = (self.0.borrow_mut(), tab as u64);
        let host = engine.host();
        match verb {
            "back" => host.back(id),
            "forward" => host.forward(id),
            "stop" => host.stop(id),
            _ => host.reload(id),
        }
    }

    fn discard(&mut self, tab: i32) {
        self.0.borrow_mut().host().hibernate_tab(tab as u64);
        self.0.borrow_mut().armed.remove(&(tab as u64));
    }

    fn wake(&mut self, tab: i32) {
        let mut engine = self.0.borrow_mut();
        if engine.host().wake_tab(tab as u64, false) {
            engine.waking.insert(tab as u64);
        }
    }

    /// The nearest of the engine's own steps: it has no message for any other.
    fn zoom(&mut self, tab: i32, percent: u32) -> Result<(), String> {
        let (mut engine, id) = (self.0.borrow_mut(), tab as u64);
        let host = engine.host();
        let want = f64::from(percent) / 100.0;
        for _ in 0..17 {
            let now = host.tab(id).ok_or("that tab is gone")?.zoom;
            if (now - want).abs() < 0.001 {
                break;
            }
            host.step_zoom(id, if want > now { 1 } else { -1 });
        }
        Ok(())
    }

    fn cdp(&mut self, tab: i32, method: &str, params: Value, done: Done) {
        let mut engine = self.0.borrow_mut();
        // Not the typed call `poll` arms the tab with: that one runs no script
        // without the id of a context it has checked.
        match engine.host().send_cdp(tab as u64, method, params, None) {
            Ok(request) => engine.waiting.push((request, done)),
            Err(e) => done(Err(e)),
        }
    }

    fn lay_out(&mut self, tab: i32, size: Option<Size>) {
        let (w, h, scale) = size.map_or(PANE, |s| (s.width as f32, s.height as f32, s.scale as f32));
        self.0.borrow_mut().host().embed_resize(tab as u64, w, h, scale);
    }

    fn keep_live(&mut self, tab: i32, on: bool) {
        self.0.borrow_mut().host().set_tab_unthrottled(tab as u64, on);
    }

    fn hold_frame(&mut self, _: i32, _: bool) {}

    fn close_session(&mut self, session: &str) {
        let tabs = self.tabs().into_iter().filter(|t| t.session == session);
        tabs.for_each(|t| self.close(t.id));
    }
}

/// Owns the engine, and draws what the verbs told the pane.
struct Stand;

#[derive(Default)]
struct Told(Vec<String>);

impl Part for Stand {
    fn id(&self) -> &'static str {
        "stand"
    }

    fn init(&self, app: &mut App) {
        let shared = app.part_mut::<Shared>().clone();
        let mut host = BrowserHost::new();
        host.set_keep_engine(true);
        if let Some(handle) = app.handle() {
            host.set_waker(Arc::new(move || {
                handle.update(|app, tx| {
                    let shared = app.part_mut::<Shared>().clone();
                    let said = shared.0.borrow_mut().poll();
                    said.into_iter().for_each(|said| app.browser_said(said, tx));
                });
            }));
        }
        shared.0.borrow_mut().host = Some(host);
        app.lend_browser(Box::new(shared), &mut Tx::default());
    }

    fn event(&self, name: &str, payload: &Value, app: &mut App, _: &mut Tx) {
        if matches!(name, "browser_driven" | "browser_shooting" | "browser_recording") {
            println!("{name} {payload}");
            app.part_mut::<Told>().0.push(format!("{name} {payload}"));
        }
    }

    fn draw(&self, place: Place, app: &App) -> Option<El> {
        let told = app
            .part::<Told>()
            .map(|t| t.0.iter().rev().take(20).cloned().collect())
            .unwrap_or_default();
        let line = |words: String| text(words).font(type_::UI).color(app.look().c.foreground);
        let lines: Vec<String> = told;
        matches!(place, Place::Frame).then(|| col().key("told").children(lines.into_iter().map(line)))
    }
}

fn main() {
    env_logger::init();
    ui_base::run(&[&BrowserControl, &Stand]);
}
