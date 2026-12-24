//! Every icon the React app draws, as Rune icons.
//!
//! [`lucide`], [`hero`] and [`dray`] are generated from the React app's own
//! imports by `node scripts/icons.mjs`; run it again when a part needs an icon
//! React has gained since. Draw one with `rune::icon(&lucide::PLUS, 16.0)`.

mod generated;
pub use generated::*;

/// Lucide's folder with `fill-current`, which the generated outline can't be given.
pub static FOLDER_FILLED: rune::Icon = rune::Icon::svg(
    "lucide-folder-filled",
    r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path></svg>"##,
);
