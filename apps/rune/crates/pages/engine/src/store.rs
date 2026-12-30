//! The Chrome Web Store, which adds nothing here and takes nothing out. Extensions are the app's to
//! change, on the reader's yes.
//!
//! Chromium gives the store's pages calls of its own to install, switch and remove extensions
//! ([`lock`] takes them away), and to script such a page is an agent's way to them ([`is_store`]).

use cef::{CefString, ImplV8Context, V8Context};

/// What an agent is told of a store page.
pub const AGENTS: &str = "The Chrome Web Store is the user's to use: only they add extensions. They can press Add to Dray in the browser bar on an extension's page there.";

/// The calls, by their name on `chrome`.
const LOCK_JS: &str = r#"(function(){
  "use strict";
  var store = /^https:\/\/(chromewebstore|chrome)\.google\.com$/;
  if (!store.test(globalThis.origin) && !store.test(location.origin)) return;
  // Not there yet on a page with no script, and filled in later: Chromium adds to the one it finds.
  if (!globalThis.chrome) {
    Object.defineProperty(globalThis, "chrome", {
      __proto__: null, value: {}, writable: true, configurable: true, enumerable: true
    });
  }
  var chrome = globalThis.chrome;
  ["management", "webstorePrivate", "webstore"].forEach(function(name){
    Object.defineProperty(chrome, name, {
      __proto__: null, value: undefined, writable: false, configurable: false, enumerable: false
    });
  });
})();"#;

/// Whether an address is one Chromium gives those calls to.
pub fn is_store(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else { return false };
    match url.host_str() {
        Some("chromewebstore.google.com") => true,
        Some("chrome.google.com") => url.path().starts_with("/webstore"),
        _ => false,
    }
}

/// Takes the calls from a document, before any script of its own runs.
pub fn lock(context: Option<&V8Context>) {
    let Some(context) = context.filter(|c| c.enter() != 0) else { return };
    let (mut value, mut thrown) = (None, None);
    let (code, name) = (CefString::from(LOCK_JS), CefString::from("dray-store.js"));
    let _ = context.eval(Some(&code), Some(&name), 1, Some(&mut value), Some(&mut thrown));
    let _ = context.exit();
}

#[cfg(test)]
mod tests {
    use super::is_store;

    #[test]
    fn only_the_stores_own_addresses_are_the_store() {
        for url in [
            "https://chromewebstore.google.com/detail/x/eimadpbcbfnmbkopoojfekhnkhdbieeh?hl=en",
            "https://chromewebstore.google.com/",
            "https://chrome.google.com/webstore/detail/x",
        ] {
            assert!(is_store(url), "{url}");
        }
        for url in ["https://chrome.google.com/", "https://chromewebstore.google.com.a.test/", "about:blank", ""] {
            assert!(!is_store(url), "{url}");
        }
    }
}
