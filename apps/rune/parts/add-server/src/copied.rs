//! `useCopied`: a copy button that wears a check mark just after its press.

use std::time::Duration;

use rune::Tx;
use ui_base::App;
use ui_base::icons::lucide;

use crate::{State, state};

/// How long the check mark stays.
const COPIED: Duration = Duration::from_millis(1600);

/// Puts `text` on the clipboard and marks the button `key` as having done it.
/// A failed write is logged and marks nothing.
pub fn copy(tx: &mut Tx, key: String, text: &str) {
    tx.copy_then(text, move |app: &mut App, wrote, _| {
        if let Err(e) = wrote {
            return log::warn!("could not copy: {e:?}");
        }
        let state = app.part_mut::<State>();
        state.copies += 1;
        let copy = state.copies;
        state.copied.insert(key.clone(), copy);
        let Some(handle) = app.handle() else { return };
        std::thread::spawn(move || {
            std::thread::sleep(COPIED);
            handle.update(move |app: &mut App, _| {
                let copied = &mut app.part_mut::<State>().copied;
                // Copied again meanwhile: that press holds the mark now.
                if copied.get(&key) == Some(&copy) {
                    copied.remove(&key);
                }
            });
        });
    });
}

/// The copy glyph, or its check mark just after a press.
pub fn copy_icon(app: &App, key: &str) -> &'static rune::Icon {
    if state(app).is_some_and(|s| s.copied.contains_key(key)) {
        &lucide::CHECK
    } else {
        &lucide::COPY
    }
}
