//! Extensions in Dray's profiles: an [`ExtensionHost`] for each one that is open, over the engine's
//! one DevTools pipe. OpenCode has a single host, for Chromium's `Default` profile alone.
//!
//! Chromium tells of every profile's targets on that pipe, and loads an extension into whichever
//! profile it calls the last used. So this hands each message to the host it is for, and lets one
//! profile at a time send its `Extensions.*` commands.
//!
//! The app says which extensions there are and which are on ([`Profiles::want`]), whenever that
//! changes, and each profile goes there by itself: no page loads again for it.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cef::{Browser, ImplBrowser, ImplBrowserHost, RequestContext};
use serde_json::{Value, json};

use super::context_menus::{ExtensionContextMenuCatalog, MenuTarget};
use super::integrity::{ExtensionCandidate, StartupExtensions, VerifiedExtension, verify_candidates_parallel};
use super::manifest::{extension_id_from_target_url, is_extension_scheme};
use super::pipe::{CdpPipe, PipeInbound};
use super::switch;
use super::web_nav::WebNavSignal;
use super::{ExtEffect, ExtensionActionSnapshot, ExtensionHost, ShimMetrics};
use crate::dray;

/// How long Chromium has to answer an `Extensions.*` command before another profile may go.
const COMMAND_WAIT: Duration = Duration::from_secs(15);
/// How long one step of a change may take in a profile before it counts as failed.
const STEP_WAIT: Duration = Duration::from_secs(20);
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
    /// Its host was told which extensions there are.
    fed: bool,
    /// Its pages waited for what is on now, so a change from here on is one the reader made.
    up: bool,
    has: HashMap<String, Has>,
    doing: HashMap<String, Doing>,
    switch: Switch,
}

/// What a profile has of an extension: the copy that runs, or that couldn't be loaded, or one
/// Chromium knows and keeps off.
#[derive(PartialEq)]
enum Has {
    On(PathBuf),
    Off,
    Failed(PathBuf),
}

/// One step of a change to an extension in a profile.
struct Doing {
    step: Step,
    /// The copy that is to run after it.
    files: PathBuf,
    since: Instant,
    /// The page that turns it on or off.
    page: Option<Browser>,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Load,
    TurnOn,
    /// With what [`ExtensionHost::left`] takes.
    TurnOff(i64),
    Remove,
}

impl Step {
    fn turns(self) -> bool {
        matches!(self, Self::TurnOn | Self::TurnOff(_))
    }
}

/// The extension of ours that turns the others on and off. A profile has it for that long.
#[derive(PartialEq)]
enum Switch {
    None,
    Loading,
    Loaded(String),
}

/// What an answer to a command of [`Profiles`]' own is to.
enum Asked {
    Switch,
    Removed(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Want {
    On,
    Off,
    Gone,
}

/// An extension the app named since the engine started.
struct Known {
    want: Want,
    /// The sum of the files the app means.
    sum: String,
    /// A copy of them, once they were found to be those.
    files: Option<VerifiedExtension>,
}

impl Known {
    fn new(sum: String) -> Self {
        Self { want: Want::On, sum, files: None }
    }

    fn ready(&self) -> Option<&VerifiedExtension> {
        self.files.as_ref().filter(|f| f.sha256 == self.sum)
    }
}

/// Checks extensions' files and copies them to where Chromium loads them from, off this thread.
/// [`Profiles::checked`] takes what comes of it.
pub fn check(all: Vec<ExtensionCandidate>, root: Option<PathBuf>, events: Sender<crate::Event>) {
    if all.is_empty() {
        return;
    }
    let work = move || {
        let checked = verify_candidates_parallel(all, root.as_deref());
        let _ = events.send(crate::Event::ExtensionsVerified(checked));
    };
    let _ = std::thread::Builder::new().name("engine-ext-verify".into()).spawn(work);
}

/// Where a profile says which version of an extension it has: Chromium forgets, as each start loads
/// a copy of its own.
fn seen(folder: &str, ext_id: &str) -> Option<PathBuf> {
    dray::folder(folder).map(|dir| dir.join("dray-extensions").join(ext_id))
}

fn note_seen(folder: &str, ext_id: &str, version: Option<String>) {
    let Some(file) = seen(folder, ext_id) else { return };
    let done = match version {
        Some(version) if std::fs::read_to_string(&file).is_ok_and(|was| was == version) => Ok(()),
        // Whole or not at all: the engine may be stopped at any moment.
        Some(version) => file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
            let new = file.with_extension("new");
            std::fs::write(&new, version)?;
            std::fs::rename(&new, &file)
        }),
        None => std::fs::remove_file(&file),
    };
    if let Err(e) = done
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("extension {ext_id} in {folder}: {e}");
    }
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
    /// Where the copies are that Chromium loads.
    root: Option<PathBuf>,
    gate: Arc<Mutex<Gate>>,
    known: BTreeMap<String, Known>,
    /// What was there as the engine started has been checked.
    started: bool,
    /// Commands of its own that wait for their answer, with the profile each went to.
    commands: HashMap<i64, (String, Asked)>,
    open: BTreeMap<String, Open>,
    /// The profile the reader is at, which a click on an extension is for.
    front: Option<String>,
    /// DevTools sessions, by profile.
    sessions: HashMap<String, String>,
    tabs: HashMap<u64, String>,
    early: Vec<Value>,
    late: Effects,
    next_id: i64,
    opened: i64,
}

impl Profiles {
    /// No profile open yet, and the extensions Chromium was `asked` to run.
    pub fn new(
        pipe: CdpPipe,
        inbound: Receiver<PipeInbound>,
        wake: Arc<AtomicBool>,
        asked: Vec<(String, String)>,
        root: Option<PathBuf>,
        events: Sender<crate::Event>,
    ) -> Self {
        Self {
            pipe: Arc::new(pipe),
            inbound,
            wake,
            events,
            root,
            gate: Arc::default(),
            started: asked.is_empty(),
            known: asked.into_iter().map(|(id, sum)| (id, Known::new(sum))).collect(),
            commands: HashMap::new(),
            open: BTreeMap::new(),
            front: None,
            sessions: HashMap::new(),
            tabs: HashMap::new(),
            early: Vec::new(),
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
        let Some(open) = self.open.get_mut(folder) else { return false };
        open.up |= open.fed && open.doing.is_empty();
        open.up
    }

    fn start(&mut self, folder: &str, mut context: RequestContext) {
        let (tx, rx) = mpsc::channel();
        let pipe = HostPipe { pipe: self.pipe.clone(), gate: self.gate.clone(), folder: folder.to_owned() };
        let storage = dray::folder(folder).map(|dir| dir.join("opencode-ext-menus"));
        let mut host =
            ExtensionHost::new(pipe, rx, Arc::default(), HashMap::new(), self.root.clone(), storage);
        host.next_cdp_id = IDS * (1 + self.opened % ID_RANGES);
        self.opened += 1;
        dray::in_context(&context, || {
            crate::context::lockdown_global_native_messaging();
            crate::context::allow_reloads();
        });
        let asked = dray::ask_context_id(folder, &mut context, self.events.clone());
        self.open.insert(
            folder.to_owned(),
            Open {
                host,
                inbound: tx,
                context,
                id: None,
                asked,
                fed: false,
                up: false,
                has: HashMap::new(),
                doing: HashMap::new(),
                switch: Switch::None,
            },
        );
    }

    /// The profile's last tab closed, and Chromium lets go of it.
    pub fn close(&mut self, folder: &str) {
        let Some(gone) = self.open.remove(folder) else { return };
        close(gone.asked);
        gone.doing.into_values().for_each(|d| close(d.page));
        self.commands.retain(|_, (f, _)| f != folder);
        self.gate.lock().unwrap().forget(folder);
        self.sessions.retain(|_, f| f != folder);
        self.tabs.retain(|_, f| f != folder);
        if self.front.as_deref() == Some(folder) {
            self.front = None;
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
            ExtEffect::ExtensionUninstalled { ext_id, ok, error }
            | ExtEffect::ExtensionReloaded { ext_id, ok, error } => {
                self.answered(folder, &ext_id, if ok { Ok(()) } else { Err(error.unwrap_or_default()) });
                return None;
            }
            effect => effect,
        };
        Some((folder.to_owned(), effect))
    }

    /// Takes in what the check of files on the disk found.
    pub fn checked(&mut self, found: StartupExtensions) -> Effects {
        let mut effects: Effects = Vec::new();
        for files in found.verified {
            if let Some(known) = self.known.get_mut(&files.id).filter(|k| k.sum == files.sha256) {
                known.files = Some(files);
            }
        }
        for ext_id in found.rejected_ids {
            if let Some(known) = self.known.get_mut(&ext_id).filter(|k| k.want == Want::On && k.ready().is_none()) {
                known.want = Want::Off;
                effects.push((String::new(), ExtEffect::IntegrityFailed { ext_id }));
            }
        }
        if !std::mem::replace(&mut self.started, true) {
            // A tab waits here for its own profile, so the app has nothing to hold back.
            effects.push((String::new(), ExtEffect::FiltersReady));
        }
        effects.extend(self.settle_all());
        effects
    }

    /// The extensions there are from now on: those that are on, and the ids of those that are off. Any
    /// other is removed, with what it saved.
    pub fn want(&mut self, on: Vec<ExtensionCandidate>, off: &[String]) -> Effects {
        for (id, known) in &mut self.known {
            known.want = if off.contains(id) { Want::Off } else { Want::Gone };
        }
        let mut unchecked = Vec::new();
        for one in on {
            let known = self.known.entry(one.id.clone()).or_insert_with(|| Known::new(String::new()));
            known.want = Want::On;
            known.sum.clone_from(&one.sha256);
            if known.ready().is_none() {
                unchecked.push(one);
            }
        }
        check(unchecked, self.root.clone(), self.events.clone());
        self.settle_all()
    }

    fn settle_all(&mut self) -> Effects {
        let folders: Vec<String> = self.open.keys().cloned().collect();
        folders.iter().flat_map(|folder| self.settle(folder)).collect()
    }

    /// Starts what is left between what a profile has and what is wanted.
    fn settle(&mut self, folder: &str) -> Effects {
        let Some(open) = self.open.get(folder).filter(|p| p.fed) else { return Vec::new() };
        let mut steps = Vec::new();
        for (id, known) in &self.known {
            if open.doing.contains_key(id) {
                continue;
            }
            let has = open.has.get(id);
            match (known.want, known.ready()) {
                (Want::On, Some(files)) => {
                    let tried = |h: &Has| matches!(h, Has::On(dir) | Has::Failed(dir) if *dir == files.load_dir);
                    if !has.is_some_and(tried) {
                        steps.push((id.clone(), Step::Load, Some(files.clone())));
                    }
                }
                // One that failed may have come later.
                (Want::Off, _) if has.is_some_and(|h| *h != Has::Off) => {
                    steps.push((id.clone(), Step::TurnOff(0), None));
                }
                (Want::Gone, _) if has.is_some() => steps.push((id.clone(), Step::Remove, None)),
                _ => {}
            }
        }
        // An ad blocker is there ahead of what takes long.
        steps.sort_by_key(|(_, _, files)| files.as_ref().is_none_or(|f| !f.manifest.is_filter_extension()));
        let mut effects = Vec::new();
        for (id, step, files) in steps {
            let copy = files.as_ref().map(|f| f.load_dir.clone()).unwrap_or_default();
            self.start_step(folder, &id, step, copy);
            match (step, files) {
                (Step::Load, Some(files)) => {
                    let had = seen(folder, &id).and_then(|file| std::fs::read_to_string(file).ok());
                    effects.extend(self.with(folder, |host| {
                        host.had.extend(had.map(|version| (id, version)));
                        host.load_checked(&files)
                    }));
                }
                (Step::Remove, _) => effects.extend(self.remove(folder, &id)),
                _ => {}
            }
        }
        self.turn(folder);
        effects
    }

    fn start_step(&mut self, folder: &str, ext_id: &str, mut step: Step, files: PathBuf) {
        let Some(open) = self.open.get_mut(folder) else { return };
        if let Step::TurnOff(id) = &mut step {
            *id = open.host.leave(ext_id);
        }
        open.doing.insert(ext_id.to_owned(), Doing { step, files, since: Instant::now(), page: None });
    }

    fn remove(&mut self, folder: &str, ext_id: &str) -> Effects {
        if self.open.get(folder).is_some_and(|p| p.host.is_loaded_extension(ext_id)) {
            return self.with(folder, |host| host.uninstall_extension(ext_id));
        }
        self.command(folder, Asked::Removed(ext_id.to_owned()), "Extensions.uninstall", json!({ "id": ext_id }));
        Vec::new()
    }

    fn command(&mut self, folder: &str, asked: Asked, method: &str, params: Value) {
        let id = self.id();
        self.commands.insert(id, (folder.to_owned(), asked));
        self.send(folder, &json!({ "id": id, "method": method, "params": params }));
    }

    fn send(&self, folder: &str, msg: &Value) {
        if let Some(open) = self.open.get(folder) {
            open.host.pipe.send(msg);
        }
    }

    /// Opens a page for each extension that is to be turned on or off, once there is one to open it in.
    fn turn(&mut self, folder: &str) {
        let Some(open) = self.open.get_mut(folder) else { return };
        let any = open.doing.values().any(|d| d.step.turns());
        match &open.switch {
            Switch::None if any => {
                let Some(dir) = self.root.as_deref().and_then(switch::write) else { return };
                let Some(path) = crate::context::canonical_extension_load_path(&dir) else { return };
                open.switch = Switch::Loading;
                self.command(folder, Asked::Switch, "Extensions.loadUnpacked", json!({ "path": path }));
            }
            Switch::Loaded(id) if any => {
                for (ext_id, doing) in open.doing.iter_mut().filter(|(_, d)| d.step.turns() && d.page.is_none()) {
                    // The host takes the next page of the profile for one of its own otherwise.
                    open.host.expect_web_tab();
                    let on = doing.step == Step::TurnOn;
                    doing.page = switch::turn(folder, &mut open.context, id, ext_id, on, self.events.clone());
                    if doing.page.is_none() {
                        open.host.cancel_expected_target();
                    }
                }
            }
            Switch::Loaded(id) => {
                let gone = json!({ "id": id });
                open.switch = Switch::None;
                let id = self.id();
                self.send(folder, &json!({ "id": id, "method": "Extensions.uninstall", "params": gone }));
            }
            _ => {}
        }
    }

    /// One step is done in a profile, or failed.
    fn answered(&mut self, folder: &str, ext_id: &str, done: Result<(), String>) {
        let Some(open) = self.open.get_mut(folder) else { return };
        let Some(Doing { step, files, page, .. }) = open.doing.remove(ext_id) else { return };
        close(page);
        let live = open.up;
        // Chromium keeps one off that was, whoever loads it.
        let off = |open: &Open| dray::in_context(&open.context, || crate::context::extension_is_off(ext_id));
        if done.is_ok() && step == Step::Load && off(open) {
            self.start_step(folder, ext_id, Step::TurnOn, files);
            return self.turn(folder);
        }
        let has = match (step, &done) {
            (Step::Load | Step::TurnOn, Ok(())) => Some(Has::On(files)),
            (Step::Load | Step::TurnOn, Err(_)) => Some(Has::Failed(files)),
            (Step::TurnOff(_), _) => Some(Has::Off),
            (Step::Remove, _) => None,
        };
        if done.is_ok() {
            match step {
                Step::Load | Step::TurnOn => note_seen(folder, ext_id, open.host.version(ext_id)),
                Step::Remove => {
                    open.host.had.remove(ext_id);
                    note_seen(folder, ext_id, None);
                }
                _ => {}
            }
        }
        match has {
            Some(has) => drop(open.has.insert(ext_id.to_owned(), has)),
            None => drop(open.has.remove(ext_id)),
        }
        let on = matches!(step, Step::Load | Step::TurnOn);
        if let Err(why) = &done {
            eprintln!("extension {ext_id} did not {} in {folder}: {why}", if on { "load" } else { "stop" });
        }
        // The app hears of a change once every profile has it, and of a failure at once.
        let last = self.open.values().all(|p| !p.doing.contains_key(ext_id));
        if (last && done.is_ok()) || (live && done.is_err()) {
            let (ext_id, ok, error) = (ext_id.to_owned(), done.is_ok(), done.err());
            let told = if on {
                ExtEffect::ExtensionReloaded { ext_id, ok, error }
            } else {
                ExtEffect::ExtensionUninstalled { ext_id, ok, error }
            };
            self.late.push((String::new(), told));
        }
        if self.front.as_deref() == Some(folder) {
            let actions = self.list_actions();
            self.late.push((folder.to_owned(), ExtEffect::ExtensionsSynced(actions)));
        }
        let more = self.settle(folder);
        self.late.extend(more);
    }

    /// One of the steps Chromium's pipe says nothing of is done, or any of them failed.
    fn ended(&mut self, folder: &str, ext_id: &str, done: Result<(), String>) {
        let Some(doing) = self.open.get(folder).and_then(|p| p.doing.get(ext_id)) else { return };
        let Step::TurnOff(id) = doing.step else { return self.answered(folder, ext_id, done) };
        if let Err(why) = &done {
            eprintln!("extension {ext_id} did not stop in {folder}: {why}");
        }
        // The host answers for it.
        let effects = self.with(folder, |host| host.left(id, done.is_ok()));
        self.late.extend(effects);
    }

    /// Takes in what the pages that turn extensions on and off said, and ends what takes too long.
    fn take_turned(&mut self) {
        let turned = switch::turned().into_iter();
        let mut ended: Vec<_> = turned.map(|t| (t.folder, t.ext_id, Some(t.on), t.done)).collect();
        for (folder, open) in &self.open {
            let late = open.doing.iter().filter(|(_, d)| d.since.elapsed() > STEP_WAIT);
            ended.extend(late.map(|(id, _)| (folder.clone(), id.clone(), None, Err("it took too long".to_owned()))));
        }
        for (folder, ext_id, on, done) in ended {
            let Some(doing) = self.open.get(&folder).and_then(|p| p.doing.get(&ext_id)) else { continue };
            if on.is_none_or(|on| on == (doing.step == Step::TurnOn)) {
                self.ended(&folder, &ext_id, done);
            }
        }
    }

    /// Whether the app may load pages: from here on each waits for its own profile.
    pub fn filters_ready(&self) -> bool {
        self.started
    }

    fn feed(&mut self, folder: &str) -> Effects {
        let mut effects = self.with(folder, |host| host.on_startup_verified(StartupExtensions::default()));
        if let Some(open) = self.open.get_mut(folder) {
            // Opened again, it may still have what was there the last time.
            let left = self.known.iter().filter(|(_, k)| k.want != Want::On);
            open.has.extend(left.map(|(id, _)| (id.clone(), Has::On(PathBuf::new()))));
            open.fed = true;
        }
        effects.extend(self.settle(folder));
        effects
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
                let ours = extension_id_from_target_url(url).filter(|id| self.known.contains_key(*id));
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
            return folder.into_iter().for_each(|folder| self.reply(&folder, id, msg.clone()));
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

    /// Hands the answer to an `Extensions.*` command to who sent it.
    fn reply(&mut self, folder: &str, id: i64, msg: Value) {
        match self.commands.remove(&id) {
            Some((_, Asked::Removed(ext_id))) => self.answered(folder, &ext_id, Ok(())),
            Some((_, Asked::Switch)) => {
                let loaded = msg["result"]["id"].as_str().map(str::to_owned);
                if let Some(open) = self.open.get_mut(folder) {
                    open.switch = loaded.map_or(Switch::None, Switch::Loaded);
                }
                let failed = self.open.get(folder).is_some_and(|p| p.switch == Switch::None);
                let turns = self.open.get(folder).into_iter().flat_map(|p| &p.doing).filter(|(_, d)| d.step.turns());
                let stuck: Vec<String> = turns.filter(|_| failed).map(|(id, _)| id.clone()).collect();
                for ext_id in stuck {
                    self.ended(folder, &ext_id, Err(msg["error"].to_string()));
                }
                self.turn(folder);
            }
            None => {
                if let Some(open) = self.open.get(folder) {
                    let _ = open.inbound.send(PipeInbound::Message(msg));
                }
            }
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
        if self.started {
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
            self.reply(&folder, id, json!({ "id": id, "error": { "message": "the profile could not be reached" } }));
        }
        effects.extend(self.with_each(|_, host| {
            let (effects, hit_cap) = host.drain_inbound();
            more |= hit_cap;
            effects
        }));
        self.take_turned();
        effects.append(&mut self.late);
        (effects, more)
    }

    /// Whether any profile waits on an answer or has something to do.
    pub fn has_in_flight(&self) -> bool {
        self.wake.load(Ordering::Acquire) || self.open.values().any(|p| !p.fed || !p.doing.is_empty() || p.host.has_in_flight())
    }

    /// Closes the pipe to Chromium, as the engine ends.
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

    /// The profile the reader is at.
    pub fn front(&self) -> Option<&str> {
        self.front.as_deref()
    }

    /// An open profile's context.
    pub fn context(&self, folder: &str) -> Option<RequestContext> {
        self.open.get(folder).map(|p| p.context.clone())
    }

    /// Clicks an extension's button in the profile in front.
    pub fn click_extension(&mut self, ext_id: &str) -> Effects {
        let Some(folder) = self.front.clone() else { return Vec::new() };
        self.with(&folder, |host| host.click_extension(ext_id))
    }

    /// The buttons of the profile in front.
    pub fn list_actions(&self) -> Vec<ExtensionActionSnapshot> {
        self.front.as_ref().and_then(|f| self.open.get(f)).map(|p| p.host.list_actions()).unwrap_or_default()
    }

    /// The extensions a profile has, by id.
    pub fn ids_in(&self, folder: &str) -> Vec<String> {
        self.open.get(folder).map(|p| p.host.extensions.keys().cloned().collect()).unwrap_or_default()
    }

    /// Removes one from every profile, those opened later included.
    pub fn uninstall_extension(&mut self, ext_id: &str) -> Effects {
        self.set(ext_id, Want::Gone)
    }

    /// Has one run that was there since the engine started.
    pub fn reload_extension(&mut self, ext_id: &str) -> Effects {
        self.set(ext_id, Want::On)
    }

    fn set(&mut self, ext_id: &str, want: Want) -> Effects {
        if let Some(known) = self.known.get_mut(ext_id) {
            known.want = want;
        }
        self.settle_all()
    }

    /// How many extensions there are.
    pub fn installed_count(&self) -> usize {
        self.known.values().filter(|k| k.want != Want::Gone).count()
    }

    /// The extensions running in any profile.
    pub fn registered_ext_ids(&self) -> HashSet<String> {
        self.open.values().flat_map(|p| p.host.registered_ext_ids()).collect()
    }

    /// Those that may write to the clipboard.
    pub fn clipboard_write_ext_ids(&self) -> HashSet<String> {
        self.open.values().flat_map(|p| p.host.clipboard_write_ext_ids()).collect()
    }

    /// Whether this one may write to the clipboard.
    pub fn has_clipboard_write(&self, ext_id: &str) -> bool {
        self.open.values().any(|p| p.host.has_clipboard_write(ext_id))
    }

    /// Whether a profile runs this extension.
    pub fn is_loaded_extension(&self, folder: &str, ext_id: &str) -> bool {
        self.open.get(folder).is_some_and(|p| p.host.is_loaded_extension(ext_id))
    }

    /// What the front profile's shim counted.
    pub fn metrics(&self) -> ShimMetrics {
        self.front.as_ref().and_then(|f| self.open.get(f)).map(|p| p.host.metrics.clone()).unwrap_or_default()
    }

    /// What a profile's extensions put in the page's menu.
    pub fn context_menu_catalog(&self, folder: &str) -> Option<Arc<Mutex<ExtensionContextMenuCatalog>>> {
        self.open.get(folder).map(|p| p.host.context_menu_catalog())
    }

    /// Lets every profile show notifications, or none.
    pub fn set_notifications_enabled(&mut self, enabled: bool) {
        self.open.values_mut().for_each(|p| p.host.set_notifications_enabled(enabled));
    }

    /// Tells an extension its notification was clicked or closed.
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

    /// Tells a profile of a tab opened in it.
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

    /// Tells a tab's profile that it closed, and forgets it.
    pub fn on_tab_closed(&mut self, tab_id: u64) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_closed(tab_id);
        }
        self.tabs.remove(&tab_id);
    }

    /// Tells a tab's profile that it sleeps.
    pub fn on_tab_hibernated(&mut self, tab_id: u64) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_hibernated(tab_id);
        }
    }

    /// Whether a tab sleeps.
    pub fn is_discarded_tab(&self, tab_id: u64) -> bool {
        let host = self.tabs.get(&tab_id).and_then(|f| self.open.get(f));
        host.is_some_and(|p| p.host.is_discarded_tab(tab_id))
    }

    /// Tells a profile that the reader is at one of its tabs, and the others that they left.
    pub fn on_tab_focused(&mut self, tab_id: u64) {
        for (folder, open) in &mut self.open {
            if self.tabs.get(&tab_id) == Some(folder) {
                open.host.on_tab_focused(tab_id);
            } else {
                open.host.on_window_blurred();
            }
        }
    }

    /// Tells every profile that the reader left the window.
    pub fn on_window_blurred(&mut self) {
        self.open.values_mut().for_each(|p| p.host.on_window_blurred());
    }

    /// Tells a tab's profile its new size.
    pub fn on_tab_resized(&mut self, tab_id: u64, width: i32, height: i32) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_resized(tab_id, width, height);
        }
    }

    /// Tells a tab's profile its new address.
    pub fn on_tab_url_changed(&mut self, tab_id: u64, url: &str) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_url_changed(tab_id, url);
        }
    }

    /// Tells a tab's profile its new title.
    pub fn on_tab_title_changed(&mut self, tab_id: u64, title: &str) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_title_changed(tab_id, title);
        }
    }

    /// Tells a tab's profile that it loads, or is done.
    pub fn on_tab_loading_changed(&mut self, tab_id: u64, loading: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_loading_changed(tab_id, loading);
        }
    }

    /// Tells a tab's profile that it makes sound, or stopped.
    pub fn on_tab_audible_changed(&mut self, tab_id: u64, audible: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.on_tab_audible_changed(tab_id, audible);
        }
    }

    /// Tells a tab's profile where a frame went.
    pub fn on_web_navigation(&mut self, sig: WebNavSignal) {
        if let Some(host) = self.host_of(sig.tab_id) {
            host.on_web_navigation(sig);
        }
    }

    /// Tells a tab's profile that it is frozen, or runs again.
    pub fn set_tab_frozen(&mut self, tab_id: u64, frozen: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.set_tab_frozen(tab_id, frozen);
        }
    }

    /// Tells a tab's profile that an agent drives it, or stopped.
    pub fn set_tab_agent_driven(&mut self, tab_id: u64, agent_driven: bool) {
        if let Some(host) = self.host_of(tab_id) {
            host.set_tab_agent_driven(tab_id, agent_driven);
        }
    }

    /// Tells an extension that its line in a page's menu was picked.
    pub fn on_context_menu_clicked(&mut self, tab_id: u64, ext_id: &str, item_id: &str, target: &MenuTarget) -> Effects {
        let Some(folder) = self.tabs.get(&tab_id).cloned() else { return Vec::new() };
        self.with(&folder, |host| host.on_context_menu_clicked(tab_id, ext_id, item_id, target))
    }

    /// Answers `tabs.create` with the tab made for it.
    pub fn finish_tab_create(&mut self, sid: &str, req_id: i64, ext_id: &str, tab_id: u64) {
        if let Some(open) = self.sessions.get(sid).and_then(|f| self.open.get_mut(f)) {
            open.host.finish_tab_create(sid, req_id, ext_id, tab_id);
        }
    }

    /// Answers `tabs.create` with why there is no tab.
    pub fn fail_tab_create(&mut self, sid: &str, req_id: i64, error: &str) {
        if let Some(open) = self.sessions.get(sid).and_then(|f| self.open.get_mut(f)) {
            open.host.fail_tab_create(sid, req_id, error);
        }
    }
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
