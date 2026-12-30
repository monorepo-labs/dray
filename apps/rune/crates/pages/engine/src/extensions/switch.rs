//! Turns an extension off and on while Chromium runs, with all it saved kept: DevTools can only
//! uninstall one, which deletes that.
//!
//! Chromium takes the call from an extension that may manage the others, so a profile gets one of
//! ours the first time it is needed, with nothing in it but an empty page. The call is made from
//! there, unseen, and the page closes again. It is no tab and no extension the app knows, so
//! neither the app nor an agent can name it, and what is installed never sees it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use cef::rc::Rc as _;
use cef::{
    Browser, Callback, CefString, Client, DevToolsMessageObserver, Frame, ImplBrowser, ImplBrowserHost, ImplClient,
    ImplDevToolsMessageObserver, ImplFrame, ImplLoadHandler, ImplRenderHandler, ImplRequest, ImplRequestHandler,
    ImplResourceRequestHandler, LoadHandler, Rect, RenderHandler, Request, RequestContext, RequestHandler,
    ResourceRequestHandler, ReturnValue, WindowInfo, WrapClient, WrapDevToolsMessageObserver, WrapLoadHandler,
    WrapRenderHandler, WrapRequestHandler, WrapResourceRequestHandler, wrap_client, wrap_dev_tools_message_observer,
    wrap_load_handler, wrap_render_handler, wrap_request_handler, wrap_resource_request_handler,
};
use serde_json::{Value, json};

const PAGE: &str = "switch.html";
const CALL: i32 = 1;

/// Writes the extension that switches the others under `root`, and answers its folder.
pub fn write(root: &Path) -> Option<PathBuf> {
    let dir = root.join("_switch");
    let manifest = json!({ "manifest_version": 3, "name": "Dray", "version": "1", "permissions": ["management"] });
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).ok()?;
    std::fs::write(dir.join(PAGE), "<!doctype html>").ok()?;
    Some(dir)
}

/// One switched, or why it wasn't.
pub struct Turned {
    pub folder: String,
    pub ext_id: String,
    pub on: bool,
    pub done: Result<(), String>,
}

static TURNED: Mutex<Vec<Turned>> = Mutex::new(Vec::new());

/// Those that were answered since the last call.
pub fn turned() -> Vec<Turned> {
    std::mem::take(&mut TURNED.lock().unwrap())
}

/// Asks Chromium to turn one off or on in a profile where `switch`, the extension [`write`] made, is
/// loaded. [`turned`] has the answer. The page is there until what this gives back is closed.
pub fn turn(
    folder: &str,
    context: &mut RequestContext,
    switch: &str,
    ext_id: &str,
    on: bool,
    events: Sender<crate::Event>,
) -> Option<Browser> {
    let page = format!("chrome-extension://{switch}/{PAGE}");
    let id = json!(ext_id);
    // One that isn't there is as good as off.
    let script = format!(
        "(async () => {{
            const is = () => chrome.management.get({id}).then((e) => e.enabled, () => false);
            if (await is() !== {on}) await chrome.management.setEnabled({id}, {on});
            return await is() === {on};
        }})()"
    );
    let window = WindowInfo::default().set_as_windowless(Default::default());
    let mut client = SwitchClient::new(page.clone(), script);
    let settings = cef::BrowserSettings { windowless_frame_rate: 1, ..Default::default() };
    let browser = cef::browser_host_create_browser_sync(
        Some(&window), Some(&mut client), Some(&CefString::from(page.as_str())), Some(&settings), None, Some(context),
    )?;
    crate::dray::made_browser();
    let host = browser.host()?;
    host.was_hidden(1);
    let registered = Arc::new(Mutex::new(None));
    let mut answer = SwitchAnswer::new(folder.to_owned(), ext_id.to_owned(), on, events, registered.clone());
    *registered.lock().unwrap() = host.add_dev_tools_message_observer(Some(&mut answer));
    Some(browser)
}

wrap_client! {
    struct SwitchClient {
        page: String,
        script: String,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(SwitchRender::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(SwitchLoad::new(self.page.clone(), self.script.clone()))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(SwitchRequest::new(self.page.clone()))
        }
    }
}

wrap_render_handler! {
    struct SwitchRender;

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = Rect { x: 0, y: 0, width: 1, height: 1 };
            }
        }
    }
}

wrap_load_handler! {
    struct SwitchLoad {
        page: String,
        script: String,
    }

    impl LoadHandler {
        fn on_load_end(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: ::std::os::raw::c_int) {
            let there = frame.is_some_and(|f| CefString::from(&f.url()).to_string() == self.page);
            let Some(host) = browser.filter(|_| there).and_then(|b| b.host()) else { return };
            let params = json!({ "expression": self.script, "awaitPromise": true, "returnByValue": true, "userGesture": true });
            let call = json!({ "id": CALL, "method": "Runtime.evaluate", "params": params });
            host.send_dev_tools_message(Some(call.to_string().as_bytes()));
        }
    }
}

wrap_dev_tools_message_observer! {
    struct SwitchAnswer {
        folder: String,
        ext_id: String,
        on: bool,
        events: Sender<crate::Event>,
        // Its registration, kept for as long as the page is there.
        _registered: Arc<Mutex<Option<cef::Registration>>>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            _success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            if message_id != CALL {
                return;
            }
            let answer: Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            let done = if answer["result"]["value"] == true { Ok(()) } else { Err(answer.to_string()) };
            let (folder, ext_id) = (self.folder.clone(), self.ext_id.clone());
            TURNED.lock().unwrap().push(Turned { folder, ext_id, on: self.on, done });
            let _ = self.events.send(crate::Event::Pump(0));
        }
    }
}

wrap_request_handler! {
    struct SwitchRequest {
        page: String,
    }

    impl RequestHandler {
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(SwitchResource::new(self.page.clone()))
        }
    }
}

wrap_resource_request_handler! {
    struct SwitchResource {
        page: String,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let ours = request.is_some_and(|r| CefString::from(&r.url()).to_string() == self.page);
            if ours { ReturnValue::CONTINUE } else { ReturnValue::CANCEL }
        }
    }
}
