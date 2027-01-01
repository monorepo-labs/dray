//! The browser engine: Dray's pages over OpenCode's `browser-pane`, which runs Chromium as a
//! program of its own and hands its frames to Rune.
//!
//! The client is theirs, unchanged. The engine is theirs with [our patches](../engine), for what
//! Dray's browser does and theirs doesn't: profiles that last, a page shown at a set size,
//! DevTools, and pop-ups that keep their opener.

mod chromium;
pub mod extensions;
mod keys;
mod memory;
mod pages;

pub use browser_pane;
pub use keys::{BrowserKey, browser_key, goes_to_app};
pub use memory::memory;
pub use pages::{Event, POPUP_KEY, Pages, SHARED_PROFILE, has_source, profile_folder};
pub use ui_base::Chromium;
