//! Editing a markdown file: the drafts, their rules, and the controls drawn
//! over them (`hooks/useDocs.ts`, `components/DocEditing.tsx`).
//!
//! The Docs tab, the Files view and a bot's Library all edit through this, so
//! no two can differ on what is saved, what is stale and what a close costs.

mod editing;
mod store;
#[cfg(test)]
mod tests;

pub use editing::{controls, discard_confirm, dot, editor, mode_toggle, save_button, stale_strip, tab_icon};
pub use store::*;
