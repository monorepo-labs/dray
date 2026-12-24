//! Dray's browser tabs, over one [`BrowserHost`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use browser_pane::{
    BrowserHost, BrowserTab, ContextKind, EngineStatus, RestoredTab, installer, set_page_reload_resolver,
    set_page_zoom_resolver,
};
use rune::dirs::AppDirs;
use rune::{El, KeyEvent, Tx, Waker, el};
use serde_json::{Value, json};

use crate::chromium::{Chromium, broken, from_engine};
use crate::keys::{self, BrowserKey};

/// The profile every task shares unless it says otherwise.
pub const SHARED_PROFILE: &str = "default";

/// `ContextKind::Preview { workspace, grant }` as our engine reads them (`engine/patches`): a
/// profile's folder, and whether the tab is for a pop-up.
const PROFILE: &str = "dray-profile:";
const PLAIN: &str = "dray";
const POPUP: &str = "dray-popup:";

/// Page calls OpenCode refuses and our engine takes in an envelope instead.
const PASSED: [&str; 4] = [
    "Emulation.setDeviceMetricsOverride",
    "Emulation.clearDeviceMetricsOverride",
    "Input.dispatchKeyEvent",
    "Runtime.evaluate",
];

const NOT_PUBLISHED: &str = "this build has no browser engine";
const NOT_OURS: &str = "the browser engine isn't Dray's build";

/// What [`Pages::poll`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A page opened a tab, already open beside it. `background` for a middle click.
    Opened { tab: u64, opener: u64, background: bool },
    /// A page closed itself, or the engine refused it.
    Closed { tab: u64 },
    /// The reply to [`Pages::cdp`], under the id it gave.
    Answered { call: u64, reply: Result<Value, String> },
}

struct Tab {
    profile: String,
    opener: Option<u64>,
}

/// The browser: its tabs, its profiles and the engine they run in.
pub struct Pages {
    host: BrowserHost,
    /// The engine's folder, with one inside for each profile.
    profiles: PathBuf,
    open: HashMap<u64, Tab>,
    /// Calls out, and whether anybody waits for the reply.
    calls: HashMap<u64, bool>,
    hello: Option<u64>,
    /// Whether the engine is our build, once it said.
    ours: Option<bool>,
    chromium: Chromium,
    on_disk: Option<(String, u64)>,
    seen: Option<EngineStatus>,
}

/// The folder of a profile, or of a task's own (`profile` is then the session's id).
pub fn profile_folder(profile: &str, own: bool) -> String {
    if own {
        profile.to_string()
    } else {
        format!("profile-{profile}")
    }
}

/// Whether this build, or a debug run's environment, names an engine of its own. Unset, the client
/// would fetch OpenCode's from opencode.ai: a program that isn't ours, from a server that isn't.
fn has_source() -> bool {
    const VAR: &str = "OPENCODE_BROWSER_ENGINE_SOURCE";
    option_env!("OPENCODE_BROWSER_ENGINE_SOURCE").is_some_and(|s| !s.is_empty())
        || cfg!(debug_assertions) && std::env::var_os(VAR).is_some()
}

fn is_folder(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.eq_ignore_ascii_case("default")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn context(folder: &str, opener: Option<u64>) -> ContextKind {
    ContextKind::Preview {
        workspace: format!("{PROFILE}{folder}"),
        grant: opener.map_or_else(|| PLAIN.to_string(), |id| format!("{POPUP}{id}")),
    }
}

impl Pages {
    /// The browser, keeping everything under `root`. One per process, since the client's folders
    /// are. Never today's `~/.dray/browser`: the two Chromiums would fight over its profiles.
    pub fn new(root: &Path) -> Pages {
        installer::set_home(AppDirs::rooted(root, "engine"));
        set_page_zoom_resolver(keys::no_zoom);
        set_page_reload_resolver(keys::reload);
        let mut host = BrowserHost::new();
        host.set_shell_shortcut(keys::leaves_page);
        let profiles = host.engine_profile_dir().unwrap_or_else(|| root.join("profiles"));
        follow(&profiles);
        let mut pages = Pages {
            host,
            profiles,
            open: HashMap::new(),
            calls: HashMap::new(),
            hello: None,
            ours: None,
            chromium: Chromium::Absent,
            on_disk: None,
            seen: None,
        };
        pages.read_status();
        pages
    }

    /// OpenCode's own host, for what needs no help from here: find, prompts, downloads, menus.
    /// Open, close and wake tabs through [`Pages`], which keeps their profiles.
    pub fn host(&self) -> &BrowserHost {
        &self.host
    }

    /// As [`Pages::host`], to change.
    pub fn host_mut(&mut self) -> &mut BrowserHost {
        &mut self.host
    }

    /// Where the download stands.
    pub fn chromium(&self) -> &Chromium {
        &self.chromium
    }

    /// Why pages can't show although Chromium is there. [`Pages::download`] tries again.
    pub fn trouble(&self) -> Option<String> {
        if self.ours == Some(false) {
            Some(NOT_OURS.into())
        } else {
            broken(&self.host.status())
        }
    }

    /// Fetches the engine quietly, a while after launch, where there is none.
    pub fn download_in_background(&self) {
        if has_source() {
            self.host.fetch_in_background();
        }
    }

    /// Download, Retry, and starting an engine that broke.
    pub fn download(&mut self) {
        if has_source() {
            self.host.start_install();
            self.read_status();
        }
    }

    /// Wakes the window when a page paints or the engine has something to say.
    pub fn set_waker(&mut self, waker: Waker) {
        self.host.set_waker(waker);
    }

    fn check(&self) -> Result<(), String> {
        match (&self.chromium, self.ours) {
            _ if !has_source() => Err(NOT_PUBLISHED.into()),
            (_, Some(false)) => Err(NOT_OURS.into()),
            (Chromium::Ready { .. }, _) => Ok(()),
            (status, _) => Err(crate::describe_chromium(status)),
        }
    }

    /// Opens a tab on the profile in `folder` ([`profile_folder`]).
    pub fn open(&mut self, folder: &str, url: &str) -> Result<u64, String> {
        self.check()?;
        if !is_folder(folder) {
            return Err(format!("\"{folder}\" can't name a profile"));
        }
        Ok(self.open_in(folder.to_string(), url, None))
    }

    fn open_in(&mut self, profile: String, url: &str, opener: Option<u64>) -> u64 {
        let context = context(&profile, opener);
        let tab = self.host.open_tab_with_context(url, Vec::new(), context, false, false);
        self.open.insert(tab, Tab { profile, opener });
        tab
    }

    /// Puts back a tab from the last run, asleep: it loads at [`Pages::wake`].
    pub fn restore(&mut self, folder: &str, url: &str, title: &str, favicon: Option<String>) -> Result<u64, String> {
        if !is_folder(folder) {
            return Err(format!("\"{folder}\" can't name a profile"));
        }
        let tab = self.host.alloc_restored_tab_id();
        let context = context(folder, None);
        let saved = RestoredTab {
            url: url.into(),
            title: title.into(),
            favicon,
            zoom: None,
            context,
            agent_driven: false,
        };
        self.host.restore_hibernated_tab_with_id(tab, saved);
        self.open.insert(
            tab,
            Tab {
                profile: folder.to_string(),
                opener: None,
            },
        );
        Ok(tab)
    }

    /// Closes a tab.
    pub fn close(&mut self, tab: u64) {
        self.host.close_tab(tab);
        self.open.remove(&tab);
    }

    /// A tab as it stands: address, title, favicon, loading, history, error.
    pub fn tab(&self, tab: u64) -> Option<&BrowserTab> {
        self.host.tab(tab)
    }

    /// The tab that opened this one, while both are open.
    pub fn opener(&self, tab: u64) -> Option<u64> {
        self.open.get(&tab)?.opener.filter(|id| self.open.contains_key(id))
    }

    /// Puts a sleeping tab's page back, afresh.
    pub fn wake(&mut self, tab: u64) -> Result<(), String> {
        self.check()?;
        self.host.wake_tab(tab, false);
        Ok(())
    }

    /// Whether a tab's page can go without the reader missing it: not one loading, one that
    /// failed (a stopped server's page is hidden while the reader waits on it), one on screen, or
    /// half of a pop-up and its opener, who may still talk.
    pub fn can_discard(&self, tab: u64) -> bool {
        let Some(t) = self.host.tab(tab) else { return false };
        t.has_engine_tab()
            && !t.loading
            && t.load_error.is_none()
            && !self.host.visible_tabs().contains(&tab)
            && self.opener(tab).is_none()
            && !self.open.values().any(|other| other.opener == Some(tab))
    }

    /// Lets a tab's page go and keeps its entry, where [`Pages::can_discard`] says so.
    pub fn discard(&mut self, tab: u64) -> bool {
        self.can_discard(tab) && self.host.hibernate_tab(tab)
    }

    /// Which tabs are on screen. The others stop painting.
    pub fn show(&mut self, tabs: &[u64]) {
        self.host.set_visible_tabs(tabs);
    }

    /// Goes to `url` in a tab.
    pub fn navigate(&mut self, tab: u64, url: &str) {
        self.host.navigate_with_policy(tab, url, false);
    }

    /// Reloads, or with `hard` fetches everything again.
    pub fn reload(&mut self, tab: u64, hard: bool) {
        if hard {
            self.host.reload_ignore_cache(tab)
        } else {
            self.host.reload(tab)
        }
    }

    /// Steps the zoom a level up or down, or back to 100% with 0.
    pub fn zoom(&mut self, tab: u64, step: i32) {
        self.quietly(
            tab,
            if step == 0 {
                json!({ "op": "zoom" })
            } else {
                json!({ "op": "zoom", "by": step })
            },
        );
    }

    /// Zooms to a factor: 1.0 is 100%.
    pub fn set_zoom(&mut self, tab: u64, factor: f64) {
        self.quietly(
            tab,
            json!({ "op": "zoom", "level": factor.max(0.01).ln() / 1.2f64.ln() }),
        );
    }

    /// Opens DevTools in a window of its own.
    pub fn dev_tools(&mut self, tab: u64) {
        self.quietly(tab, json!({ "op": "devtools" }));
    }

    /// Sends a DevTools call to a page. Its reply is an [`Event::Answered`] under the id returned.
    /// Those Dray makes are allowed, each named in `browser-policy` or [`PASSED`].
    pub fn cdp(&mut self, tab: u64, method: &str, params: Value) -> Result<u64, String> {
        self.check()?;
        let call = if PASSED.contains(&method) {
            self.dray(tab, json!({ "op": "cdp", "method": method, "params": params }))?
        } else {
            self.host.send_typed_cdp(tab, method, params, None)?
        };
        self.calls.insert(call, true);
        Ok(call)
    }

    /// Gives up on a call's reply.
    pub fn forget_call(&mut self, call: u64) {
        if self.calls.remove(&call).is_some() {
            self.host.cancel_cdp(call);
        }
    }

    /// A call of ours, in the params of one the client lets through and Chromium takes none for.
    fn dray(&mut self, tab: u64, call: Value) -> Result<u64, String> {
        self.host
            .send_typed_cdp(tab, "Page.getLayoutMetrics", json!({ "dray": call }), None)
    }

    fn quietly(&mut self, tab: u64, call: Value) {
        match self.dray(tab, call) {
            Ok(id) => {
                self.calls.insert(id, false);
            }
            Err(why) => log::warn!("browser tab {tab}: {why}"),
        }
    }

    /// Where a profile keeps its data, to copy from.
    pub fn profile_dir(&self, folder: &str) -> Option<PathBuf> {
        is_folder(folder).then(|| self.profiles.join(folder))
    }

    /// Whether any tab is open on a profile, asleep or not.
    pub fn in_use(&self, folder: &str) -> bool {
        self.open.values().any(|t| t.profile == folder)
    }

    /// Deletes a profile's data. Its tabs must be closed, and a moment past: Chromium still writes
    /// into the folder as they go.
    pub fn delete_profile(&self, folder: &str) -> Result<(), String> {
        let dir = self
            .profile_dir(folder)
            .ok_or_else(|| format!("\"{folder}\" can't name a profile"))?;
        if self.in_use(folder) {
            return Err("a tab is open on that profile".into());
        }
        match std::fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// Takes in what the engine said. Call it when the waker fires, and once a frame.
    pub fn poll(&mut self) -> Vec<Event> {
        self.host.poll();
        // Nothing here follows page events, and a reply waits behind the ones before it.
        self.host.clear_cdp_events();
        self.read_status();
        let mut events = Vec::new();
        let popups: Vec<_> = self.host.drain_popup_opens().collect();
        for popup in popups {
            let opener = popup.opener_tab_id;
            // A tab closed since has no profile to open its pop-up on. The engine drops it.
            let Some(profile) = self.open.get(&opener).map(|t| t.profile.clone()) else {
                continue;
            };
            let tab = self.open_in(profile, &popup.url, Some(opener));
            events.push(Event::Opened {
                tab,
                opener,
                background: popup.background,
            });
        }
        let closed: Vec<u64> = self.host.drain_closed_tabs().map(|(tab, _)| tab).collect();
        for tab in closed {
            if self.open.remove(&tab).is_some() {
                events.push(Event::Closed { tab });
            }
        }
        self.greet(&mut events);
        let answered: Vec<u64> = self.calls.keys().copied().collect();
        for call in answered {
            let Some(reply) = self.host.take_cdp_response(call) else {
                continue;
            };
            let reply = reply.map_err(|e| said(&e));
            if self.calls.remove(&call) == Some(true) {
                events.push(Event::Answered { call, reply });
            } else if let Err(why) = reply {
                log::warn!("browser: {why}");
            }
        }
        events
    }

    /// Asks the engine once whether it is ours. Another would show the pages but forget every
    /// sign-in at the end, so its tabs are closed.
    fn greet(&mut self, events: &mut Vec<Event>) {
        if self.ours.is_some() {
            return;
        }
        if let Some(reply) = self.hello.and_then(|id| self.host.take_cdp_response(id)) {
            self.hello = None;
            // An error is a page that wasn't ready to be asked. The next poll asks again.
            if let Ok(value) = reply {
                self.ours = Some(value.get("dray").is_some());
                if self.ours == Some(false) {
                    for tab in std::mem::take(&mut self.open).into_keys() {
                        self.host.close_tab(tab);
                        events.push(Event::Closed { tab });
                    }
                }
                return;
            }
        }
        if self.hello.is_none()
            && let Some(tab) = self.host.tabs().iter().find(|t| t.engine_confirmed()).map(|t| t.id)
        {
            self.hello = self.dray(tab, json!({ "op": "hello" })).ok();
        }
    }

    fn read_status(&mut self) {
        let status = self.host.status();
        if self.seen.as_ref() == Some(&status) {
            return;
        }
        if !has_source() {
            self.chromium = Chromium::Failed {
                message: NOT_PUBLISHED.into(),
            };
        } else {
            // On disk or not only changes with an install, and measuring it walks 100 files.
            let mid_install = matches!(status, EngineStatus::Downloading { .. } | EngineStatus::Verifying);
            if self.on_disk.is_none() && !mid_install {
                self.on_disk = on_disk();
            }
            self.chromium = from_engine(&status, self.on_disk.as_ref());
        }
        self.seen = Some(status);
    }

    /// The page's element, filling what holds it. `scale` is the window's, `zoom` the app's own.
    /// `pages` and `host` both reach this browser from the app's state.
    #[allow(clippy::too_many_arguments)]
    pub fn view<S: 'static>(
        &self,
        key: &str,
        tab: u64,
        scale: f32,
        zoom: f32,
        pages: fn(&mut S) -> &mut Pages,
        host: fn(&mut S) -> &mut BrowserHost,
        pressed: fn(&mut S, u64),
    ) -> El {
        let page = self
            .host
            .surface_el(format!("{key}-{tab}-page"), tab, tab, scale, zoom, host, pressed);
        // The tab is in the key, or Rune takes the next tab's element for this one's and keeps its input.
        el().key(format!("{key}-{tab}")).w_full().h_full().child(page).on_key(
            move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                let Some(key) = crate::browser_key(ev) else {
                    return false;
                };
                let pages = pages(s);
                match key {
                    BrowserKey::ZoomIn => pages.zoom(tab, 1),
                    BrowserKey::ZoomOut => pages.zoom(tab, -1),
                    BrowserKey::ZoomReset => pages.zoom(tab, 0),
                    BrowserKey::DevTools => pages.dev_tools(tab),
                }
                true
            },
        )
    }
}

/// Takes over the profiles of the one app that kept them here before, where `mine` has none: the
/// client names the folder after the app's path, so an app that moved would find itself signed out.
fn follow(mine: &Path) {
    let Some((dir, name)) = mine.parent().zip(mine.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let Some(stem) = name.rfind('-').map(|at| &name[..=at]) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let kin: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(stem)))
        .map(|e| e.path())
        .collect();
    let [other] = kin.as_slice() else { return };
    // The engine holds this lock for its life.
    let held = std::fs::File::open(other.join("engine.lock")).is_ok_and(|f| f.try_lock().is_err());
    if other != mine
        && !held
        && let Err(why) = std::fs::rename(other, mine)
    {
        log::warn!("browser profiles stay in {}: {why}", other.display());
    }
}

/// The message of a DevTools error, or all of it.
fn said(error: &Value) -> String {
    error
        .get("message")
        .and_then(Value::as_str)
        .map_or_else(|| error.to_string(), str::to_string)
}

/// The engine on disk: Chromium's version, and what it takes up.
fn on_disk() -> Option<(String, u64)> {
    let found = installer::installed()?;
    let version = found
        .version
        .map(|v| v.cef.map(|n| n.to_string()).join("."))
        .unwrap_or_else(|| "local".into());
    let dir = found
        .bin
        .ancestors()
        .find(|p| found.version.is_some_and(|v| p.ends_with(v.to_string())));
    Some((version, dir_size(dir.or(found.bin.parent())?)))
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let size = |e: std::fs::DirEntry| match e.metadata() {
        Ok(m) if m.is_dir() => dir_size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    };
    entries.flatten().map(size).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profiles_folder_is_the_one_todays_app_uses() {
        assert_eq!(profile_folder(SHARED_PROFILE, false), "profile-default");
        assert_eq!(profile_folder("ab12", false), "profile-ab12");
        assert_eq!(profile_folder("0193-session", true), "0193-session");
    }

    #[test]
    fn a_folder_is_a_plain_name() {
        for name in ["profile-default", "0193f0aa-1b2c-7d3e-8f4a-5b6c7d8e9f00", "a_b"] {
            assert!(is_folder(name), "{name}");
        }
        for name in [
            "",
            "..",
            "a/b",
            "a\\b",
            "a b",
            "Default",
            "default",
            "é",
            &"a".repeat(101),
        ] {
            assert!(!is_folder(name), "{name}");
        }
    }

    #[test]
    fn a_popups_tab_shares_its_openers_profile() {
        let ContextKind::Preview { workspace, grant } = context("profile-default", Some(7)) else {
            panic!()
        };
        assert_eq!(
            (workspace.as_str(), grant.as_str()),
            ("dray-profile:profile-default", "dray-popup:7")
        );
    }

    #[test]
    fn a_moved_app_keeps_its_profiles() {
        let root = std::env::temp_dir().join(format!("ui-pages-follow-{}", std::process::id()));
        let (old, new) = (root.join("browser-profile-aa"), root.join("browser-profile-bb"));
        std::fs::create_dir_all(old.join("profile-default")).unwrap();

        let lock = std::fs::File::create(old.join("engine.lock")).unwrap();
        lock.lock().unwrap();
        follow(&new);
        assert!(old.exists() && !new.exists(), "an engine still runs in it");

        drop(lock);
        follow(&new);
        assert!(new.join("profile-default").exists() && !old.exists());

        // With two to choose from, neither is taken.
        std::fs::create_dir_all(&old).unwrap();
        follow(&root.join("browser-profile-cc"));
        assert!(old.exists() && new.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_error_is_its_message() {
        assert_eq!(said(&json!({ "code": -32000, "message": "no" })), "no");
        assert_eq!(said(&json!("odd")), "\"odd\"");
    }
}
