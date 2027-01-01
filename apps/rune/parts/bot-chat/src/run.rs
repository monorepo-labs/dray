//! A run of rows folded to one line, which a press opens to a line each.

use rune::{El, Tx, col, el, row};
use ui_base::theme::fade;
use ui_base::{App, opens};

use crate::State;

/// Whether the reader has the run whose row is `key` open.
pub fn is_open(app: &App, key: &str) -> bool {
    app.part::<State>().is_some_and(|s| s.opened.contains(key))
}

/// Opens or folds a run, kept until the chat is left.
pub fn set_open(app: &mut App, key: &str, open: bool) {
    let opened = &mut app.part_mut::<State>().opened;
    if open {
        opened.insert(key.into());
    } else {
        opened.remove(key);
    }
}

/// What a press on a run's line does.
pub fn toggle(app: &mut App, key: &str, tx: &mut Tx) {
    set_open(app, key, !is_open(app, key));
    opens(app, tx);
}

/// The run open under its `head`. Railed and indented as the transcript's own
/// tool groups are, so the lines read as belonging to the one above.
pub fn opened(app: &App, head: El, each: impl IntoIterator<Item = El>) -> El {
    let rail = row()
        .key("run")
        .w_full()
        .child(el().w(1.0).fill(fade(app.look().c.border, 0.6)))
        .child(col().grow(1.0).shrink().pl(12.0).gap(6.0).items_start().children(each));
    col().w_full().items_start().gap(16.0).child(head).child(rail)
}
