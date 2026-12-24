//! Every icon the React app draws, as Rune icons.
//!
//! [`lucide`], [`hero`] and [`dray`] are generated from the React app's own
//! imports by `node scripts/icons.mjs`; run it again when a part needs an icon
//! React has gained since. Draw one with `rune::icon(&lucide::PLUS, 16.0)`.

mod generated;
pub use generated::*;
