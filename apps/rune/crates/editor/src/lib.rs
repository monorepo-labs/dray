//! The rich text field: chips, paste, undo, IME, history.
//!
//! [`Editor`] holds a plain string and a caret, and draws every finished tag in
//! it as a chip. [`Field`] is that on screen. The string is what is sent, so a
//! chip only ever shortens what is shown.
//!
//! ```ignore
//! let editor = Editor::new(parse);
//! Field::new("composer/editor", &app.editor, |app: &mut App| Some(&mut app.editor))
//!     .placeholder("Follow-up. @files. /skills.")
//!     .on_change(|app, _| app.note_typing())
//!     .build(look);
//! ```

mod chip;
mod copy;
mod drawn;
mod editor;
mod field;
mod focus;
mod history;
mod run;

pub use chip::{Placed, chip_label, place};
pub use copy::{Chip, spell_chips, text_with_chips};
pub use editor::{Editor, Parse, Paste};
pub use field::Field;
pub use focus::{hands_over, take_key};
pub use history::{Entry, Span, Stroke, diff_range, push_entry};
pub use run::{Kind, Run, issue_face, mention_name, mention_path};
