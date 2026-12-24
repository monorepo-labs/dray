//! The browser engine: Dray's pages over OpenCode's `browser-pane`, which runs Chromium as a
//! program of its own and hands its frames to Rune.
//!
//! The client is theirs, unchanged. The engine is theirs with [our patches](../engine), for what
//! Dray's browser does and theirs doesn't: profiles that last, a page shown at a set size,
//! DevTools, and pop-ups that keep their opener.

mod chromium;
mod keys;
mod pages;

pub use browser_pane;
pub use chromium::{Chromium, chromium_busy, chromium_percent, describe_chromium};
pub use keys::{BrowserKey, browser_key, goes_to_app};
pub use pages::{Event, Pages, SHARED_PROFILE, profile_folder};
