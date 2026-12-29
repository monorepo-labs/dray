//! Extensions in Dray's profiles: an [`ExtensionHost`] for each one that is open, over the engine's
//! one DevTools pipe. OpenCode has a single host, for Chromium's `Default` profile alone.
//!
//! Chromium tells of every profile's targets on that pipe, and loads an extension into whichever
//! profile it calls the last used. So this hands each message to the host it is for, and lets one
//! profile at a time send its `Extensions.*` commands.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cef::{Browser, ImplBrowser, ImplBrowserHost, RequestContext};
use serde_json::{Value, json};

use super::context_menus::{ExtensionContextMenuCatalog, MenuTarget};
use super::integrity::{StartupExtensions, cleanup_staged_dir};
use super::manifest::{extension_id_from_target_url, is_extension_scheme};
use super::pipe::{CdpPipe, PipeInbound};
use super::web_nav::WebNavSignal;
use super::{ExtEffect, ExtensionActionSnapshot, ExtensionHost, ShimMetrics};
use crate::dray;

/// How long Chromium has to answer an `Extensions.*` command before another profile may go.
const COMMAND_WAIT: Duration = Duration::from_secs(15);
/// The most of the pipe's messages taken at a time, as many as it holds.
const AT_ONCE: usize = 256;
/// Targets that wait for their profile to be known.
const MAX_EARLY: usize = 256;
/// Each host counts its DevTools commands from a number of its own, so no two share one. They are
/// 32 bits wide.
const IDS: i64 = 20_000_000;
const ID_RANGES: i64 = 100;

/// What hosts ask of the engine, each with the profile it asks for.
pub type Effects = Vec<(String, ExtEffect)>;

/// The queue for `Extensions.*`. Chromium takes them for the last used profile as it runs them, so
/// that can only change once every one sent has its answer.
#[derive(Default)]
struct Gate {
    at: Option<String>,
    waiting: VecDeque<(String, Value)>,
    sent: HashMap<i64, (String, Instant)>,
    /// Those that could not go, to be told so.
    refused: Vec<(String, i64)>,
}

impl Gate {
    fn pump(&mut self, now: Instant, mut go_to: impl FnMut(&str) -> bool, mut send: impl FnMut(&Value)) {
        self.sent.retain(|_, (_, since)| now.duration_since(*since) < COMMAND_WAIT);
        while let Some((folder, _)) = self.waiting.front() {
            if self.at.as_ref() != Some(folder) {
                if !self.sent.is_empty() {
                    return;
                }
                self.at = go_to(folder).then(|| folder.clone());
            }
            let Some((folder, command)) = self.waiting.pop_front() else { return };
            let id = command["id"].as_i64().unwrap_or_default();
            if self.at.is_none() {
                self.refused.push((folder, id));
                continue;
            }
            send(&command);
            self.sent.insert(id, (folder, now));
        }
        if self.sent.is_empty() && self.at.take().is_some() {
            go_to("");
        }
    }

    fn answered(&mut self, id: i64) -> Option<String> {
        self.sent.remove(&id).map(|(folder, _)| folder)
    }

    fn forget(&mut self, folder: &str) {
        self.waiting.retain(|(f, _)| f != folder);
        self.refused.retain(|(f, _)| f != folder);
    }
}

/// A host's end of the pipe.
pub(super) struct HostPipe {
    pipe: Arc<CdpPipe>,
    gate: Arc<Mutex<Gate>>,
    folder: String,
}

impl HostPipe {
    pub(super) fn send(&self, msg: &Value) {
        if !msg["method"].as_str().is_some_and(|m| m.starts_with("Extensions.")) {
            return self.pipe.send(msg);
        }
        let mut gate = self.gate.lock().unwrap();
        gate.waiting.push_back((self.folder.clone(), msg.clone()));
        gate.pump(Instant::now(), dray::set_last_used, |m| self.pipe.send(m));
    }

    pub(super) fn send_rpc(&self, msg: &Value) {
        self.pipe.send_rpc(msg);
    }

    pub(super) fn send_batch(&self, msgs: &[Value]) {
        self.pipe.send_batch(msgs);
    }

    pub(super) fn close(&self) {
        self.pipe.close();
    }
}

struct Open {
    host: ExtensionHost,
    inbound: Sender<PipeInbound>,
    context: RequestContext,
    /// Chromium's name for the profile, asked of an empty page in it.
    id: Option<String>,
    asked: Option<Browser>,
    /// Its host was given the extensions to load.
    fed: bool,
}

/// An extension being turned on or off in each open profile. The app hears of it once.
struct Change {
    waiting: BTreeSet<String>,
    error: Option<String>,
}

enum Route {
    To(String),
    Early,
    /// Never let run: an extension that is off, which the profile still remembers.
    Hold,
    Nobody,
}

/// Every open profile's extensions.
pub struct Profiles {
    pipe: Arc<CdpPipe>,
    inbound: Receiver<PipeInbound>,
    wake: Arc<AtomicBool>,
    events: Sender<crate::Event>,
    stub_dirs: HashMap<String, PathBuf>,
    stub_root: Option<PathBuf>,
    gate: Arc<Mutex<Gate>>,
    startup: Option<StartupExtensions>,
    /// Turned off since the engine started.
    off: HashSet<String>,
    open: BTreeMap<String, Open>,
    /// The profile the reader is at, which a click on an extension is for.
    front: Option<String>,
    /// DevTools sessions, by profile.
    sessions: HashMap<String, String>,
    tabs: HashMap<u64, String>,
    early: Vec<Value>,
    changes: HashMap<(String, bool), Change>,
    late: Effects,
    next_id: i64,
    opened: i64,
}

impl Profiles {
    pub fn new(
        pipe: CdpPipe,
        inbound: Receiver<PipeInbound>,
        wake: Arc<AtomicBool>,
        stub_dirs: HashMap<String, PathBuf>,
        stub_root: Option<PathBuf>,
        events: Sender<crate::Event>,
    ) -> Self {
        Self {
            pipe: Arc::new(pipe),
            inbound,
            wake,
            events,
            stub_dirs,
            stub_root,
            gate: Arc::default(),
            startup: None,
            off: HashSet::new(),
            open: BTreeMap::new(),
            front: None,
            sessions: HashMap::new(),
            tabs: HashMap::new(),
            early: Vec::new(),
            changes: HashMap::new(),
            late: Vec::new(),
            // 1 went out as the pipe was made.
            next_id: 2,
            opened: 0,
        }
    }

    /// Whether a profile's extensions run, so its pages may load. Starts them where they don't yet.
    pub fn ready(&mut self, folder: &str, context: Option<RequestContext>) -> bool {
        if !self.open.contains_key(folder) {
            let Some(context) = context else { return true };
            self.start(folder, context);
        }
        self.open.get(folder).is_some_and(|p| p.fed && p.host.pending_startup_loads.is_empty())
    }

    fn start(&mut self, folder: &str, mut context: RequestContext) {
        let (tx, rx) = mpsc::channel();
        let pipe = HostPipe { pipe: self.pipe.clone(), gate: self.gate.clone(), folder: folder.to_owned() };
        let storage = dray::folder(folder).map(|dir| dir.join("opencode-ext-menus"));
        let mut host =
            ExtensionHost::new(pipe, rx, Arc::default(), self.stub_dirs.clone(), self.stub_root.clone(), storage);
        host.next_cdp_id = IDS * (1 + self.opened % ID_RANGES);
        self.opened += 1;
        dray::in_context(&context, || {
            crate::context::lockdown_global_native_messaging();
            crate::context::allow_reloads();
        });
        let asked = dray::ask_context_id(folder, &mut context, self.events.clone());
        self.open.insert(
            folder.to_owned(),
            Open { host, inbound: tx, context, id: None, asked, fed: false },
        );
    }

    /// The profile's last tab closed, and Chromium lets go of it.
    pub fn close(&mut self, folder: &str) {
        let Some(gone) = self.open.remove(folder) else { return };
        close(gone.asked);
        for dir in gone.host.extensions.values().filter_map(|e| e.staged_dir.as_deref()) {
            cleanup_staged_dir(dir);
        }
        self.gate.lock().unwrap().forget(folder);
        self.sessions.retain(|_, f| f != folder);
        self.tabs.retain(|_, f| f != folder);
        if self.front.as_deref() == Some(folder) {
            self.front = None;
        }
        let waiting: Vec<_> = self.changes.keys().cloned().collect();
        for key in waiting {
            let done = self.step_change(&key, folder, None);
            self.late.extend(done);
        }
    }

    /// Runs `f` on a profile's host, with Chromium's preferences read and written in that profile.
    fn with(&mut self, folder: &str, f: impl FnOnce(&mut ExtensionHost) -> Vec<ExtEffect>) -> Effects {
        let Some(open) = self.open.get_mut(folder) else { return Vec::new() };
        let context = open.context.clone();
        let effects = dray::in_context(&context, || f(&mut open.host));
        effects.into_iter().filter_map(|effect| self.pass(folder, effect)).collect()
    }

    fn with_each(&mut self, mut f: impl FnMut(&str, &mut ExtensionHost) -> Vec<ExtEffect>) -> Effects {
        let folders: Vec<String> = self.open.keys().cloned().collect();
        folders.iter().flat_map(|folder| self.with(folder, |host| f(folder, host))).collect()
    }

    /// What the engine and the app should hear of it: what a toolbar shows from the profile in
    /// front alone, and what happens in every profile once.
    fn pass(&mut self, folder: &str, effect: ExtEffect) -> Option<(String, ExtEffect)> {
        let front = self.front.as_deref() == Some(folder);
        let effect = match effect {
            ExtEffect::FiltersReady => return None,
            ExtEffect::ActionUpdated(_) | ExtEffect::ExtensionsSynced(_) if !front => return None,
            ExtEffect::IntegrityFailed { ext_id } if self.off.contains(&ext_id) => return None,
            // The files were found whole, so the next start tries again.
            ExtEffect::IntegrityFailed { ext_id } => {
                eprintln!("extension {ext_id} did not load in {folder}");
                return None;
            }
            ExtEffect::ExtensionUninstalled { ext_id, ok, error } => {
                return self.step_change(&(ext_id, false), folder, (!ok).then_some(error).flatten());
            }
            ExtEffect::ExtensionReloaded { ext_id, ok, error } => {
                return self.step_change(&(ext_id, true), folder, (!ok).then_some(error).flatten());
            }
            effect => effect,
        };
        Some((folder.to_owned(), effect))
    }

    fn step_change(&mut self, key: &(String, bool), folder: &str, error: Option<String>) -> Option<(String, ExtEffect)> {
        let change = self.changes.get_mut(key)?;
        change.waiting.remove(folder);
        change.error = change.error.take().or(error);
        if !change.waiting.is_empty() {
            return None;
        }
        let error = self.changes.remove(key)?.error;
        Some((String::new(), changed(key.clone(), error)))
    }

    /// Takes in what the check of the files on disk found.
    pub fn on_startup_verified(&mut self, startup: StartupExtensions) -> Effects {
        let failed = startup.rejected_ids.iter().map(|id| ExtEffect::IntegrityFailed { ext_id: id.clone() });
        // A tab waits here for its own profile, so the app has nothing to hold back.
        let effects = failed.chain([ExtEffect::FiltersReady]).map(|e| (String::new(), e)).collect();
        self.startup = Some(startup);
        effects
    }

    /// Whether the app may load pages: from here on each waits for its own profile.
    pub fn filters_ready(&self) -> bool {
        self.startup.is_some()
    }

    fn feed(&mut self, folder: &str) -> Effects {
        let Some(startup) = self.startup.clone() else { return Vec::new() };
        let (off, on): (Vec<_>, Vec<_>) = startup.verified.iter().cloned().partition(|e| self.off.contains(&e.id));
        let rejected_ids = startup.rejected_ids.iter().cloned().chain(off.into_iter().map(|e| e.id)).collect();
        // Every profile loads the one copy made at the start, and none may delete it from the others.
        let verified = on
            .into_iter()
            .map(|mut e| {
                e.dir.clone_from(&e.load_dir);
                e
            })
            .collect();
        let effects = self.with(folder, |host| {
            let effects = host.on_startup_verified(StartupExtensions { verified, rejected_ids });
            // Turning one on again checks the files it was installed from.
            for item in &startup.verified {
                if let Some(ext) = host.extensions.get_mut(&item.id) {
                    ext.dir.clone_from(&item.dir);
                }
                host.verified_startup.insert(item.id.clone(), item.clone());
            }
            effects
        });
        if let Some(open) = self.open.get_mut(folder) {
            open.fed = true;
        }
        effects
    }

    fn knows(&self, ext_id: &str) -> bool {
        self.startup.as_ref().is_none_or(|s| {
            s.verified.iter().any(|e| e.id == ext_id) || s.rejected_ids.iter().any(|id| id == ext_id)
        })
    }

    fn route(&self, msg: &Value) -> Route {
        let owner = |sid: &Value| sid.as_str().and_then(|sid| self.sessions.get(sid)).cloned();
        let params = &msg["params"];
        match msg["method"].as_str() {
            Some("Target.detachedFromTarget") => owner(&params["sessionId"]).map_or(Route::Nobody, Route::To),
            Some("Target.attachedToTarget") => {
                let info = &params["targetInfo"];
                let url = info["url"].as_str().unwrap_or_default();
                let id = info["browserContextId"].as_str();
                let named = || self.open.iter().find(|(_, p)| p.id.is_some() && p.id.as_deref() == id).map(|(f, _)| f.clone());
                let folder = owner(&msg["sessionId"]).or_else(named);
                let ours = extension_id_from_target_url(url).filter(|id| self.knows(id));
                match (folder, ours) {
                    (Some(folder), Some(ext_id)) => match &self.open[&folder] {
                        open if !open.fed => Route::Early,
                        open if !open.host.extensions.contains_key(ext_id) => Route::Hold,
                        _ => Route::To(folder),
                    },
                    (Some(folder), None) => Route::To(folder),
                    (None, Some(_)) if self.open.values().any(|p| p.id.is_none()) => Route::Early,
                    // In a profile that just closed, or one of OpenCode's.
                    (None, Some(_)) => Route::Hold,
                    (None, None) => Route::Nobody,
                }
            }
            _ => owner(&msg["sessionId"]).map_or(Route::Nobody, Route::To),
        }
    }

    fn take(&mut self, msg: Value) {
        if let Some(id) = msg["id"].as_i64()
            && msg["sessionId"].is_null()
        {
            let folder = self.gate.lock().unwrap().answered(id);
            if let Some(open) = folder.and_then(|f| self.open.get(&f)) {
                let _ = open.inbound.send(PipeInbound::Message(msg));
            }
            return;
        }
        let attached = msg["method"] == "Target.attachedToTarget";
        match self.route(&msg) {
            Route::To(folder) => {
                if let Some(sid) = msg["params"]["sessionId"].as_str() {
                    match msg["method"].as_str() {
                        Some("Target.attachedToTarget") => drop(self.sessions.insert(sid.to_owned(), folder.clone())),
                        Some("Target.detachedFromTarget") => drop(self.sessions.remove(sid)),
                        _ => {}
                    }
                }
                if let Some(open) = self.open.get(&folder) {
                    let _ = open.inbound.send(PipeInbound::Message(msg));
                }
            }
            Route::Early if self.early.len() < MAX_EARLY => self.early.push(msg),
            Route::Early | Route::Hold => {}
            Route::Nobody if attached => self.let_go(&msg["params"]),
            Route::Nobody => {}
        }
    }

    /// Lets a target no host is for run on its own.
    fn let_go(&mut self, params: &Value) {
        let sid = &params["sessionId"];
        let mut batch = Vec::new();
        if params["waitingForDebugger"] == true {
            batch.push(json!({ "id": self.id(), "sessionId": sid, "method": "Runtime.runIfWaitingForDebugger" }));
        }
        batch.push(json!({ "id": self.id(), "method": "Target.detachFromTarget", "params": { "sessionId": sid } }));
        self.pipe.send_batch(&batch);
    }

    fn id(&mut self) -> i64 {
        self.next_id = if self.next_id + 1 < IDS { self.next_id + 1 } else { 2 };
        self.next_id
    }

    /// Hands out what Chromium said since. The second value asks to be called again at once.
    pub fn drain_inbound(&mut self) -> (Effects, bool) {
        self.wake.store(false, Ordering::Release);
        let mut effects = std::mem::take(&mut self.late);
        for (folder, open) in &mut self.open {
            if open.id.is_none()
                && let Some(id) = dray::context_id(folder)
            {
                open.id = Some(id);
                close(open.asked.take());
            }
        }
        if self.startup.is_some() {
            let hungry: Vec<_> = self.open.iter().filter(|(_, p)| p.id.is_some() && !p.fed).map(|(f, _)| f.clone()).collect();
            for folder in hungry {
                effects.extend(self.feed(&folder));
                for msg in std::mem::take(&mut self.early) {
                    self.take(msg);
                }
            }
        }
        let mut more = true;
        for _ in 0..AT_ONCE {
            match self.inbound.try_recv() {
                Ok(PipeInbound::Message(msg)) => self.take(msg),
                Ok(PipeInbound::FrameDropped) => {
                    for open in self.open.values() {
                        let _ = open.inbound.send(PipeInbound::FrameDropped);
                    }
                }
                Ok(PipeInbound::Closed) | Err(TryRecvError::Disconnected) => {
                    for open in self.open.values() {
                        let _ = open.inbound.send(PipeInbound::Closed);
                    }
                    more = false;
                    break;
                }
                Err(TryRecvError::Empty) => {
                    more = false;
                    break;
                }
            }
        }
        let refused = {
            let mut gate = self.gate.lock().unwrap();
            gate.pump(Instant::now(), dray::set_last_used, |m| self.pipe.send(m));
            std::mem::take(&mut gate.refused)
        };
        for (folder, id) in refused {
            if let Some(open) = self.open.get(&folder) {
                let msg = json!({ "id": id, "error": { "message": "the profile could not be reached" } });
                let _ = open.inbound.send(PipeInbound::Message(msg));
            }
        }
        effects.extend(self.with_each(|_, host| {
            let (effects, hit_cap) = host.drain_inbound();
            more |= hit_cap;
            effects
        }));
        (effects, more)
    }

    pub fn has_in_flight(&self) -> bool {
        self.wake.load(Ordering::Acquire) || self.open.values().any(|p| !p.fed || p.host.has_in_flight())
    }

    pub fn close_pipe(&self) {
        self.pipe.close();
    }

    /// The reader is at this tab: a click on an extension is for its profile, and about it.
    pub fn come_to_front(&mut self, tab_id: u64) -> Effects {
        let Some(folder) = self.tabs.get(&tab_id).cloned() else { return Vec::new() };
        self.front = Some(folder.clone());
        self.with(&folder, |host| {
            host.on_tab_focused(tab_id);
            vec![ExtEffect::ExtensionsSynced(host.list_actions())]
        })
    }

    pub fn front(&self) -> Option<&str> {
        self.front.as_deref()
    }

    pub fn context(&self, folder: &str) -> Option<RequestContext> {
        self.open.get(folder).map(|p| p.context.clone())
    }

    pub fn click_extension(&mut self, ext_id: &str) -> Effects {
        let Some(folder) = self.front.clone() else { return Vec::new() };
        self.with(&folder, |host| host.click_extension(ext_id))
    }

    pub fn list_actions(&self) -> Vec<ExtensionActionSnapshot> {
        self.front.as_ref().and_then(|f| self.open.get(f)).map(|p| p.host.list_actions()).unwrap_or_default()
    }

    /// The extensions a profile has, by id.
    pub fn ids_in(&self, folder: &str) -> Vec<String> {
        self.open.get(folder).map(|p| p.host.extensions.keys().cloned().collect()).unwrap_or_default()
    }

    /// Turns an extension off in every profile, those opened later included.
    pub fn uninstall_extension(&mut self, ext_id: &str) -> Effects {
        self.off.insert(ext_id.to_owned());
        self.change(ext_id, false, |host| host.uninstall_extension(ext_id))
    }

    /// Turns one back on that was there as the engine started.
    pub fn reload_extension(&mut self, ext_id: &str) -> Effects {
        self.off.remove(ext_id);
        self.change(ext_id, true, |host| host.reload_extension(ext_id))
    }

    fn change(&mut self, ext_id: &str, on: bool, mut f: impl FnMut(&mut ExtensionHost) -> Vec<ExtEffect>) -> Effects {
        let has = |p: &Open| p.fed && (on || p.host.extensions.contains_key(ext_id));
        let waiting: BTreeSet<String> = self.open.iter().filter(|(_, p)| has(p)).map(|(f, _)| f.clone()).collect();
        let key = (ext_id.to_owned(), on);
        if waiting.is_empty() {
            return vec![(String::new(), changed(key, None))];
        }
        self.changes.insert(key, Change { waiting: waiting.clone(), error: None });
        waiting.iter().flat_map(|folder| self.with(folder, &mut f)).collect()
    }

    pub fn installed_count(&self) -> usize {
        self.stub_dirs.len()
    }

    pub fn registered_ext_ids(&self) -> HashSet<String> {
        self.open.values().flat_map(|p| p.host.registered_ext_ids()).collect()
    }

    pub fn clipboard_write_ext_ids(&self) -> HashSet<String> {
        self.open.values().flat_map(|p| p.host.clipboard_write_ext_ids()).collect()
    }

    pub fn has_clipboard_write(&self, ext_id: &str) -> bool {
        self.open.values().any(|p| p.host.has_clipboard_write(ext_id))
    }

    pub fn is_loaded_extension(&self, folder: &str, ext_id: &str) -> bool {
        self.open.get(folder).is_some_and(|p| p.host.is_loaded_extension(ext_id))
    }

    pub fn metrics(&self) -> ShimMetrics {
        self.front.as_ref().and_then(|f| self.open.get(f)).map(|p| p.host.metrics.clone()).unwrap_or_default()
    }

    pub fn context_menu_catalog(&self, folder: &str) -> Option<Arc<Mutex<ExtensionContextMenuCatalog>>> {
        self.open.get(folder).map(|p| p.host.context_menu_catalog())
    }

    pub fn set_notifications_enabled(&mut self, enabled: bool) {
        self.open.values_mut().for_each(|p| p.host.set_notifications_enabled(enabled));
    }

    pub fn on_notification_event(&mut self, ext_id: &str, notif_id: &str, clicked: bool, by_user: bool) -> Effects {
        self.with_each(|_, host| {
            let its = host.notifications.get(ext_id).is_some_and(|all| all.iter().any(|id| id == notif_id));
            if its { host.on_notification_event(ext_id, notif_id, clicked, by_user) } else { Vec::new() }
        })
    }

    // A tab's own news goes to its profile's host. One in no profile of ours has none.

    fn host_of(&mut self, tab_id: u64) -> Option<&mut ExtensionHost> {
        let folder = self.tabs.get(&tab_id)?;
        self.open.get_mut(folder).map(|p| &mut p.host)
    }

    /// The host that will hear of the next browser made in `folder`. None before it can.
    pub fn expecting(&mut self, folder: Option<&str>) -> Option<&mut ExtensionHost> {
        self.open.get_mut(folder?).filter(|p| p.id.is_some()).map(|p| &mut p.host)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_tab_opened(
        &mut self,
        folder: &str,
        tab_id: u64,
        url: &str,
        width: i32,
        height: i32,
        active: bool,
        agent_driven: bool,
    ) -> Effects {
        self.tabs.insert(tab_id, folder.to_owned());
        self.with(folder, |host| host.on_tab_opened(tab_id, url, width, height, active, agent_driven))
    }

    pub fn on_tab_closed(&mut self, tab_id: u64) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_closed(tab_id);
        }
        self.tabs.remove(&tab_id);
    }

    pub fn on_tab_hibernated(&mut self, tab_id: u64) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_hibernated(tab_id);
        }
    }

    pub fn is_discarded_tab(&self, tab_id: u64) -> bool {
        let host = self.tabs.get(&tab_id).and_then(|f| self.open.get(f));
        host.is_some_and(|p| p.host.is_discarded_tab(tab_id))
    }

    pub fn on_tab_focused(&mut self, tab_id: u64) {
        for (folder, open) in &mut self.open {
            if self.tabs.get(&tab_id) == Some(folder) {
                open.host.on_tab_focused(tab_id);
            } else {
                open.host.on_window_blurred();
            }
        }
    }

    pub fn on_window_blurred(&mut self) {
        self.open.values_mut().for_each(|p| p.host.on_window_blurred());
    }

    pub fn on_tab_resized(&mut self, tab_id: u64, width: i32, height: i32) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_resized(tab_id, width, height);
        }
    }

    pub fn on_tab_url_changed(&mut self, tab_id: u64, url: &str) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_url_changed(tab_id, url);
        }
    }

    pub fn on_tab_title_changed(&mut self, tab_id: u64, title: &str) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_title_changed(tab_id, title);
        }
    }

    pub fn on_tab_loading_changed(&mut self, tab_id: u64, loading: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_loading_changed(tab_id, loading);
        }
    }

    pub fn on_tab_audible_changed(&mut self, tab_id: u64, audible: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_audible_changed(tab_id, audible);
        }
    }

    pub fn on_web_navigation(&mut self, sig: WebNavSignal) {
        if let Some(host) = self.host_of(sig.tab_id) {
            host.on_web_navigation(sig);
        }
    }

    pub fn set_tab_frozen(&mut self, tab_id: u64, frozen: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.set_tab_frozen(tab_id, frozen);
        }
    }

    pub fn set_tab_agent_driven(&mut self, tab_id: u64, agent_driven: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.set_tab_agent_driven(tab_id, agent_driven);
        }
    }

    pub fn on_context_menu_clicked(&mut self, tab_id: u64, ext_id: &str, item_id: &str, target: &MenuTarget) -> Effects {
        let Some(folder) = self.tabs.get(&tab_id).cloned() else { return Vec::new() };
        self.with(&folder, |host| host.on_context_menu_clicked(tab_id, ext_id, item_id, target))
    }

    pub fn finish_tab_create(&mut self, sid: &str, req_id: i64, ext_id: &str, tab_id: u64) {
        if let Some(open) = self.sessions.get(sid).and_then(|f| self.open.get_mut(f)) {
            open.host.finish_tab_create(sid, req_id, ext_id, tab_id);
        }
    }

    pub fn fail_tab_create(&mut self, sid: &str, req_id: i64, error: &str) {
        if let Some(open) = self.sessions.get(sid).and_then(|f| self.open.get_mut(f)) {
            open.host.fail_tab_create(sid, req_id, error);
        }
    }
}

fn changed((ext_id, on): (String, bool), error: Option<String>) -> ExtEffect {
    let ok = error.is_none();
    if on { ExtEffect::ExtensionReloaded { ext_id, ok, error } } else { ExtEffect::ExtensionUninstalled { ext_id, ok, error } }
}

fn close(browser: Option<Browser>) {
    if let Some(host) = browser.and_then(|b| b.host()) {
        host.close_browser(1);
    }
}

/// An extension's page a tab is to open at, and the id of the extension's own request for it, or 0:
/// from `ContextKind::Preview { grant }`, as `dray-ext:<request>:<address>`.
pub fn page_grant(grant: &str) -> Option<(u64, &str)> {
    let (request, url) = grant.trim().strip_prefix("dray-ext:")?.split_once(':')?;
    let known = is_extension_scheme(url) || url.starts_with("https://") || url.starts_with("http://");
    known.then_some((request.parse().ok()?, url))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(id: i64) -> Value {
        json!({ "id": id, "method": "Extensions.loadUnpacked" })
    }

    /// Runs a pump and says where it went and what it sent.
    fn pump(gate: &mut Gate, now: Instant) -> Vec<String> {
        let log = std::cell::RefCell::new(Vec::new());
        let go = |f: &str| {
            log.borrow_mut().push(format!("at {f:?}"));
            f != "broken"
        };
        gate.pump(now, go, |m| log.borrow_mut().push(m["id"].to_string()));
        log.into_inner()
    }

    #[test]
    fn a_profile_waits_until_the_one_before_it_has_every_answer() {
        let (mut gate, now) = (Gate::default(), Instant::now());
        for (folder, id) in [("a", 1), ("a", 2), ("b", 3)] {
            gate.waiting.push_back((folder.into(), command(id)));
        }
        assert_eq!(pump(&mut gate, now), ["at \"a\"", "1", "2"]);
        assert_eq!(gate.answered(1).as_deref(), Some("a"));
        assert!(pump(&mut gate, now).is_empty(), "2 is still out");
        assert_eq!(gate.answered(2).as_deref(), Some("a"));
        assert_eq!(pump(&mut gate, now), ["at \"b\"", "3"]);
        assert_eq!(gate.answered(9), None);
        assert_eq!(gate.answered(3).as_deref(), Some("b"));
        assert_eq!(pump(&mut gate, now), ["at \"\""], "and then nobody's");
    }

    #[test]
    fn a_command_never_goes_to_a_profile_chromium_would_not_switch_to() {
        let (mut gate, now) = (Gate::default(), Instant::now());
        gate.waiting.push_back(("broken".into(), command(1)));
        gate.waiting.push_back(("a".into(), command(2)));
        assert_eq!(pump(&mut gate, now), ["at \"broken\"", "at \"a\"", "2"]);
        assert_eq!(gate.refused, [("broken".to_string(), 1)]);
    }

    #[test]
    fn an_answer_that_never_comes_holds_the_others_for_a_while_only() {
        let (mut gate, now) = (Gate::default(), Instant::now());
        gate.waiting.push_back(("a".into(), command(1)));
        gate.waiting.push_back(("b".into(), command(2)));
        pump(&mut gate, now);
        assert!(pump(&mut gate, now + COMMAND_WAIT / 2).is_empty());
        assert_eq!(pump(&mut gate, now + COMMAND_WAIT), ["at \"b\"", "2"]);
    }

    #[test]
    fn a_grant_names_a_page_and_who_asked() {
        let page = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/options.html#a:b";
        assert_eq!(page_grant(&format!("dray-ext:0:{page}")), Some((0, page)));
        assert_eq!(page_grant("dray-ext:7:https://x.test/"), Some((7, "https://x.test/")));
        for bad in ["dray", "dray-popup:7", "dray-ext:7", "dray-ext:x:https://x.test/", "dray-ext:0:file:///etc/passwd"] {
            assert_eq!(page_grant(bad), None, "{bad}");
        }
    }
}
