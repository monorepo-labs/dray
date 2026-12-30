//! The manager's side of `crate::dray`: its calls, and taking in the pop-ups pages open.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use cef::{ImplBrowser, ImplBrowserHost, ImplCookieManager, ImplFrame, ImplRequestContext};
use serde_json::{Value, json};

use super::EngineManager;
use crate::context::ContextPool;
use crate::dray;
use crate::extensions::profiles::{Profiles, page_grant};
use crate::wire::{ContextKind, EngineMsg, HostMsg};

/// How long a tab waits for its profile. Past it the tab opens anyway, and is refused.
const PROFILE_WAIT: Duration = Duration::from_secs(10);

/// Tabs whose profile Chromium still reads from the disk, and what the app said to them since. A
/// browser can't be made on one before that.
#[derive(Default)]
pub(super) struct Held {
    tabs: HashMap<u64, (ContextKind, Instant)>,
    msgs: Vec<HostMsg>,
}

/// The tab a message is for, of those the app sends to one it only just opened.
fn target(msg: &HostMsg) -> Option<u64> {
    match msg {
        HostMsg::OpenTab { tab_id, .. }
        | HostMsg::CloseTab { tab_id }
        | HostMsg::FocusTab { tab_id }
        | HostMsg::SetTabUnthrottled { tab_id, .. }
        | HostMsg::HibernateTab { tab_id }
        | HostMsg::Navigate { tab_id, .. }
        | HostMsg::Reload { tab_id, .. }
        | HostMsg::Stop { tab_id }
        | HostMsg::SetZoom { tab_id, .. }
        | HostMsg::SetAudioMuted { tab_id, .. }
        | HostMsg::Resize { tab_id, .. }
        | HostMsg::Emulate { tab_id, .. }
        | HostMsg::SetAgentDriven { tab_id, .. }
        | HostMsg::CdpCall { tab_id, .. }
        | HostMsg::TypedCdpCall { tab_id, .. } => Some(*tab_id),
        _ => None,
    }
}

/// Whether this is a call the engine answers itself, without asking the page.
pub(super) fn is_own_call(msg: &HostMsg) -> bool {
    let HostMsg::TypedCdpCall { method, params, .. } = msg else { return false };
    dray::call(method, params).is_some_and(|call| call["op"] != "cdp")
}

/// Whether a tab's profile still comes up, its extensions included: a page that loads before an ad
/// blocker shows its ads.
fn loads(contexts: &mut ContextPool, extensions: &mut Option<Profiles>, context: &ContextKind) -> bool {
    let Some(folder) = dray::profile(context) else { return false };
    contexts.loads_profile(context)
        || extensions.as_mut().is_some_and(|e| !e.ready(folder, contexts.profile_context(context)))
}

/// Whether one of `dray::PASSED` stays out of the extensions: their pages, their frames in a page,
/// and the worlds their scripts have beside a page's own.
fn agent_may(t: &super::ManagedTab, method: &str, params: &Value) -> Result<(), &'static str> {
    let surface = super::classify_surface(Some(&t.browser), t.is_popup, &t.snap, &t.prompts, &t.cdp_ledger);
    if surface == super::Surface::WholeTab {
        return Err(crate::cdp_ledger::EXTENSION_SURFACE);
    }
    if params.get("contextId").is_some() || params.get("uniqueContextId").is_some() {
        return Err("Only the page's own world can be scripted.");
    }
    if method.starts_with("Input.") {
        crate::input_guard::check_focused_frame(&t.browser, &t.cdp_ledger, &t.prompts)?;
    }
    Ok(())
}

impl EngineManager {
    /// Keeps a message to a tab whose profile isn't up yet; answers any other.
    pub(super) fn hold_for_profile(&mut self, msg: HostMsg) -> Option<HostMsg> {
        if let HostMsg::OpenTab { tab_id, context, .. } = &msg
            && !self.held.tabs.contains_key(tab_id)
            && loads(&mut self.contexts, &mut self.extensions, context)
        {
            self.held.tabs.insert(*tab_id, (context.clone(), Instant::now()));
        }
        if self.held.tabs.is_empty() {
            return Some(msg);
        }
        if target(&msg).is_some_and(|id| self.held.tabs.contains_key(&id)) {
            self.held.msgs.push(msg);
            return None;
        }
        // Said of every tab at once, so the waiting ones hear it again.
        if let HostMsg::SetVisibleTabs { tab_ids } = &msg {
            self.held.msgs.push(HostMsg::SetVisibleTabs { tab_ids: tab_ids.clone() });
        }
        Some(msg)
    }

    /// Opens the tabs whose profile came up, then tells them the rest.
    pub(super) fn release_held(&mut self) {
        let (contexts, extensions) = (&mut self.contexts, &mut self.extensions);
        let before = self.held.tabs.len();
        self.held.tabs.retain(|_, (context, since)| since.elapsed() < PROFILE_WAIT && loads(contexts, extensions, context));
        if self.held.tabs.len() == before {
            return;
        }
        for msg in std::mem::take(&mut self.held.msgs) {
            match target(&msg) {
                Some(id) if self.held.tabs.contains_key(&id) => self.held.msgs.push(msg),
                _ => {
                    self.handle_msg(msg);
                }
            }
        }
    }

    /// Answers one of Dray's calls on a tab.
    pub(super) fn handle_dray_call(&mut self, tab_id: u64, request_id: u64, call: Value) {
        let Some(t) = self.tabs.get(&tab_id) else { return };
        let reply = |ok: bool, result: Value| {
            crate::cdp_ledger::send_cdp_reply(&self.out_tx, tab_id, request_id, ok, result);
        };
        if let Some(reason) = self.tab_not_ready(tab_id) {
            return reply(false, json!({ "message": reason }));
        }
        match call.get("op").and_then(Value::as_str) {
            Some("hello") => reply(true, json!({ "dray": dray::VERSION })),
            Some("devtools") => {
                dray::show_dev_tools(tab_id, &t.host);
                reply(true, json!({}));
            }
            // `by` steps one level, as Ctrl+= does; `level` sets it; neither resets it.
            Some("zoom") => {
                let level = match call.get("by").and_then(Value::as_f64) {
                    Some(by) => t.host.zoom_level() + by,
                    None => call.get("level").and_then(Value::as_f64).unwrap_or(0.0),
                };
                let level = level.clamp(dray::ZOOM_LEVELS.0, dray::ZOOM_LEVELS.1);
                t.host.set_zoom_level(level);
                t.snap.lock().unwrap().zoom = dray::factor(level);
                reply(true, json!({ "zoom": dray::factor(level) }));
            }
            // The reader is at this tab: the bar's extensions, and a click on one, are about it.
            Some("front") => {
                reply(true, json!({}));
                let effects = self.extensions.as_mut().map(|e| e.come_to_front(tab_id)).unwrap_or_default();
                self.run_ext_effects(effects);
            }
            // Which extensions there are and which are on. The pages stay as they are.
            Some("extensions") => {
                reply(true, json!({}));
                let words = |name: &str| call[name].as_array().into_iter().flatten().filter_map(Value::as_str);
                let on = words("on").filter_map(crate::extensions::integrity::parse_spec).collect();
                let off: Vec<_> = words("off").map(str::to_owned).collect();
                let effects = self.extensions.as_mut().map(|e| e.want(on, &off)).unwrap_or_default();
                self.run_ext_effects(effects);
            }
            Some("flush") => {
                let out_tx = self.out_tx.clone();
                let mut done = crate::cookies::completion_cb(move || {
                    crate::cdp_ledger::send_cdp_reply(&out_tx, tab_id, request_id, true, json!({}));
                });
                let cookies = t.host.request_context().and_then(|ctx| ctx.cookie_manager(None));
                if cookies.is_none_or(|c| c.flush_store(Some(&mut done)) == 0) {
                    reply(false, json!({ "message": "the profile has no cookies to write" }));
                }
            }
            Some("cdp") => {
                let method = call.get("method").and_then(Value::as_str).unwrap_or_default();
                if !dray::PASSED.contains(&method) {
                    return reply(false, json!({ "message": format!("'{method}' is not one of Dray's calls") }));
                }
                let params = call.get("params").cloned().unwrap_or_else(|| json!({}));
                // Whoever doesn't say it is the reader is held to what an agent may do.
                let readers = call["by"] == "reader" && method == dray::READERS;
                if !readers && let Err(why) = agent_may(t, method, &params) {
                    return reply(false, json!({ "message": why }));
                }
                // The app's own script, which tells it the page's colour.
                let own = call["by"] == "app" && !crate::fills::holds(tab_id);
                if !readers && !own && !self.may_ask(tab_id, request_id, method, call["by"] == "script") {
                    return;
                }
                let post = crate::frame_authority::Post::None;
                crate::cdp_ledger::send_dray_cdp(tab_id, request_id, t, &self.next_cdp_id, &self.out_tx, method, params, post);
            }
            _ => reply(false, json!({ "message": "unknown Dray call" })),
        }
    }

    /// A page closed itself, or its opener closed it: its tab goes too. A close the app asked for
    /// has taken the tab out already, and a woken tab holds another browser.
    pub fn on_page_closed(&mut self, tab_id: u64, browser_id: i32) {
        let Some(t) = self.tabs.get_mut(&tab_id) else { return };
        if t.browser.identifier() != browser_id {
            return;
        }
        t.gone = true;
        self.close_managed_tab(tab_id);
    }

    /// The pop-up a tab is being opened for. `Err` when it closed before the app got to it.
    pub(super) fn take_popup(&mut self, tab_id: u64, context: &crate::wire::ContextKind, url: &str) -> Result<Option<dray::Popup>, ()> {
        let Some(opener) = dray::opener(context) else { return Ok(None) };
        match dray::take(opener, url) {
            Some(popup) if popup.browser.is_none() => {
                crate::input_fps::remove_pane(tab_id);
                self.release_tab_context(tab_id);
                let _ = self.out_tx.send(EngineMsg::TabClosed { tab_id });
                Err(())
            }
            popup => {
                if popup.is_some() {
                    crate::fills::opened(tab_id, opener);
                }
                Ok(popup)
            }
        }
    }

    /// Whether an agent may ask something of a tab: not in the extension store, nor where an extension
    /// filled the page. Answers it if not.
    pub(super) fn may_ask(&self, tab_id: u64, request_id: u64, method: &str, script: bool) -> bool {
        let reply = |why| crate::cdp_ledger::send_cdp_reply(&self.out_tx, tab_id, request_id, false, json!({ "message": why }));
        let url = self.tabs.get(&tab_id).and_then(|t| t.browser.main_frame()).map(|f| cef::CefString::from(&f.url()).to_string());
        if url.is_some_and(|url| crate::store::is_store(&url)) {
            reply(crate::store::AGENTS);
            return false;
        }
        if method == "Page.captureScreenshot" && let Err(why) = crate::fills::may_picture(tab_id) {
            reply(why);
            return false;
        }
        let first = match crate::fills::may_ask(tab_id, script) {
            Ok(first) => first,
            Err(why) => {
                reply(why);
                return false;
            }
        };
        for (tab, msg) in first {
            if let Some(t) = self.tabs.get(&tab) {
                t.host.send_dev_tools_message(Some(msg.as_bytes()));
            }
        }
        true
    }

    /// What a tab opened for an extension shows: the page a grant names, with the request of the
    /// extension's it answers, and the profile. The client knows no profile for an extension's
    /// pop-up, which is the reader's own.
    pub(super) fn extension_page(&self, context: ContextKind, is_popup: bool) -> (Option<(u64, String)>, ContextKind) {
        if is_popup && let Some(front) = self.extensions.as_ref().and_then(Profiles::front) {
            return (None, dray::context_for(front));
        }
        let ContextKind::Preview { grant, .. } = &context else { return (None, context) };
        let page = page_grant(grant).map(|(request, url)| (request, url.to_owned()));
        match (page, dray::profile(&context)) {
            (Some(page), Some(folder)) => (Some(page), dray::context_for(folder)),
            _ => (None, context),
        }
    }

    /// For a tab that got here without waiting for its profile, as after the GPU gave out.
    pub(super) fn start_profile_extensions(&mut self, context: &ContextKind) {
        if let Some(folder) = dray::profile(context)
            && let Some(extensions) = &mut self.extensions
        {
            extensions.ready(folder, self.contexts.profile_context(context));
        }
    }

    /// Lets the tabs that are open show the frames and pages of an extension that came since.
    pub(super) fn allow_in_open_tabs(&self) {
        let Some(extensions) = &self.extensions else { return };
        for t in self.tabs.values() {
            let agents = t.prompts.agent_driven.load(std::sync::atomic::Ordering::Acquire);
            if t.allow_extension_pages && !t.isolated && !agents && let Some(folder) = dray::profile(&t.context) {
                *t.allowed_ext_ids.lock().unwrap() = extensions.ids_in(folder);
            }
        }
    }

    pub(super) fn close_profile_extensions(&mut self, workspace: &str) {
        let Some(folder) = dray::folder_name(workspace).map(str::to_owned) else { return };
        if let Some(probe) = self.seed_probe.remove(&folder) {
            probe.close_browser(1);
        }
        if let Some(extensions) = &mut self.extensions {
            extensions.close(&folder);
        }
    }

    /// Closes the pop-ups the app never opened a tab for, and lets the pages go on that opened one.
    pub fn sweep_popups(&self) {
        if crate::fills::waiting() {
            crate::cef_runtime::post_ui_task(crate::fills::overdue);
        }
        for opener in dray::stuck_openers(Instant::now()) {
            if let Some(t) = self.tabs.get(&opener) {
                dray::go_on(&t.host);
            }
        }
        for browser in dray::expired(Instant::now()) {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
    }
}
