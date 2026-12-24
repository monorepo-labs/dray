//! `PageSearch.tsx` and `useDebouncedSearch.ts`: a list page's search field.

use std::time::Duration;

use rune::{AppHandle, El, Key, KeyEvent, TextEdit, TextStyle, Tx, icon, row, text_input};
use ui_icons::lucide;

use crate::{Look, kbd};

const TEXT: TextStyle = TextStyle {
    line_height: 20.0,
    ..TextStyle::new(14.0, 400.0)
};

/// The search row over a list. No fill and no border: it is always in the same
/// place, so it needs no edge to be found.
///
/// `caps` is the chord that reaches it, none where it is unbound. `at` finds the
/// field in the app's state and `on_change` hears every new query.
pub fn page_search<S: 'static>(
    look: &Look,
    key: &str,
    edit: &TextEdit,
    placeholder: &str,
    caps: &[String],
    at: impl Fn(&mut S) -> &mut TextEdit + Clone + 'static,
    on_change: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let c = &look.c;
    let (clear, changed) = (at.clone(), on_change.clone());
    let field = text_input(edit, TEXT)
        .key(format!("{key}/text"))
        .single_line()
        .spellcheck(false)
        .color(c.foreground)
        .placeholder(placeholder, c.muted_foreground)
        .label(placeholder)
        .grow(1.0)
        // The whole row's height takes the caret, not its line of text alone.
        .py(12.0)
        .no_focus_ring()
        .on_edit(at)
        .on_input_change(move |s: &mut S, tx: &mut Tx| on_change(s, tx))
        // Drops the query and keeps the caret: the field is always drawn, so
        // there is nothing to close.
        .on_input_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
            let edit = clear(s);
            if ev.key != Key::Escape || edit.text.is_empty() {
                return false;
            }
            edit.replace_text("");
            changed(s, tx);
            true
        });
    // Whichever key does something here, which turns on focus alone.
    let caps = match (edit.focused, edit.text.is_empty()) {
        (true, true) => Vec::new(),
        (true, false) => vec![kbd(look, "Esc")],
        (false, _) => caps.iter().map(|cap| kbd(look, cap)).collect(),
    };
    let has_caps = !caps.is_empty();
    row()
        .key(key)
        .h(44.0)
        .w_full()
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(icon(&lucide::SEARCH, 16.0).color(c.muted_foreground))
        .child(field)
        .children(has_caps.then(|| row().gap(4.0).children(caps)))
}

/// What the chord does: takes the field and selects all of it, so typing
/// replaces the last query. Only for the page that is showing.
pub fn select_page_search(key: &str, edit: &mut TextEdit, tx: &mut Tx) {
    edit.set_selection(0, edit.text.len());
    tx.focus(format!("{key}/text"), false);
}

/// How long typing settles before the search runs. Longer than the composer
/// picker's 200ms: a phrase gets typed here before the answer is wanted.
pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(300);

/// A query once it has stopped changing.
#[derive(Default)]
pub struct Debounced {
    settled: String,
    turn: u64,
}

impl Debounced {
    /// What to search for while the field holds `value`. Clearing lands at once.
    pub fn read(&self, value: &str) -> &str {
        if value.is_empty() { "" } else { &self.settled }
    }

    /// The field holds something new. Answers which turn to wait out, or `None`
    /// for an empty field, which settles now.
    fn typed(&mut self, value: &str) -> Option<u64> {
        self.turn += 1;
        if value.is_empty() {
            self.settled.clear();
            return None;
        }
        Some(self.turn)
    }

    /// Lands `value` if nothing was typed since `turn`.
    fn settle(&mut self, turn: u64, value: String) -> bool {
        let due = self.turn == turn;
        if due {
            self.settled = value;
        }
        due
    }
}

/// Settles `value` into the [`Debounced`] that `at` finds once typing stops, then
/// calls `ready`. With no window to wait in, as in a snapshot, it settles now.
pub fn debounce<S: 'static>(
    s: &mut S,
    tx: &mut Tx,
    handle: Option<AppHandle<S>>,
    value: &str,
    at: impl Fn(&mut S) -> &mut Debounced + Send + 'static,
    ready: impl Fn(&mut S, &mut Tx) + Send + 'static,
) {
    let Some(turn) = at(s).typed(value) else {
        return ready(s, tx);
    };
    let value = value.to_owned();
    let Some(handle) = handle else {
        at(s).settle(turn, value);
        return ready(s, tx);
    };
    std::thread::spawn(move || {
        std::thread::sleep(SEARCH_DEBOUNCE);
        handle.update(move |s, tx| {
            if at(s).settle(turn, value) {
                ready(s, tx);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_of_a_burst_settles() {
        let mut search = Debounced::default();
        let (a, ab) = (search.typed("a"), search.typed("ab"));
        assert_eq!(search.read("ab"), "");
        assert!(!search.settle(a.expect("a turn"), "a".into()));
        assert!(search.settle(ab.expect("a turn"), "ab".into()));
        assert_eq!(search.read("ab"), "ab");
        assert_eq!(search.read("abc"), "ab", "the last answer stays up meanwhile");
    }

    #[test]
    fn clearing_lands_at_once_and_takes_the_wait_with_it() {
        let mut search = Debounced::default();
        let a = search.typed("a").expect("a turn");
        assert_eq!(search.typed(""), None);
        assert_eq!(search.read(""), "");
        assert!(!search.settle(a, "a".into()));
        assert_eq!(search.read("b"), "", "the old query never comes back");
    }
}
