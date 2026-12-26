//! The manager's side of `crate::dray`: its calls, and taking in the pop-ups pages open.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use cef::{ImplBrowser, ImplBrowserHost, ImplCookieManager, ImplRequestContext};
use serde_json::{Value, json};

use super::EngineManager;
use crate::dray;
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

impl EngineManager {
    /// Keeps a message to a tab whose profile isn't up yet; answers any other.
    pub(super) fn hold_for_profile(&mut self, msg: HostMsg) -> Option<HostMsg> {
        if let HostMsg::OpenTab { tab_id, context, .. } = &msg
            && !self.held.tabs.contains_key(tab_id)
            && self.contexts.loads_profile(context)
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
        let contexts = &mut self.contexts;
        let before = self.held.tabs.len();
        self.held.tabs.retain(|_, (context, since)| since.elapsed() < PROFILE_WAIT && contexts.loads_profile(context));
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
                crate::cdp_ledger::send_dray_cdp(tab_id, request_id, t, &self.next_cdp_id, &self.out_tx, method, params);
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
            popup => Ok(popup),
        }
    }

    /// Closes the pop-ups the app never opened a tab for.
    pub fn sweep_popups(&self) {
        for browser in dray::expired(Instant::now()) {
            if let Some(host) = browser.host() {
                host.close_browser(1);
            }
        }
    }
}
