//! What differs by the machine the app runs on (`lib/platform.ts`).

pub const MAC: bool = cfg!(target_os = "macos");
pub const LINUX: bool = cfg!(target_os = "linux");
pub const WINDOWS: bool = cfg!(target_os = "windows");

/// What copy calls the machine the app runs on.
pub const MACHINE: &str = if MAC { "Mac" } else { "machine" };

/// Whether a browser page can be split out beside the chat. On Linux every tab
/// lives in one X11 frame, so a page stays in the main view.
pub const SPLITS_PAGES: bool = MAC || WINDOWS;

/// A click or key with ⌘ held, or Ctrl off a Mac.
pub fn is_mod_click(held: rune::Mods) -> bool {
    let held = crate::Mods::of(held);
    held.meta || (!MAC && held.ctrl)
}
