//! The editor's own undo stack, and the one range two strings differ over.
//!
//! Rune's stack records edits to what is drawn, and a chip appearing rewrites
//! that, so it can't be used here any more than a browser's could.

/// Where `next` differs from `prev`: bytes `start..end` of `prev` became `text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span<'a> {
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
}

/// The one range two strings differ over, what they share at both ends cut away.
pub fn diff_range<'a>(prev: &str, next: &'a str) -> Span<'a> {
    let same = |a: char, b: char| (a == b).then_some(a.len_utf8());
    let start: usize = prev.chars().zip(next.chars()).map_while(|(a, b)| same(a, b)).sum();
    let tail: usize = prev[start..]
        .chars()
        .rev()
        .zip(next[start..].chars().rev())
        .map_while(|(a, b)| same(a, b))
        .sum();
    Span {
        start,
        end: prev.len() - tail,
        text: &next[start..next.len() - tail],
    }
}

/// The kind of keystroke that made a state, where it was one character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Insert,
    Delete,
}

/// One state the editor has been in, and how it got there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub text: String,
    pub caret: usize,
    /// `None` for a paste, a pick, a space: it ends a run, so undo lands on words.
    pub run: Option<Stroke>,
}

/// The most states kept.
const HISTORY_MAX: usize = 200;

/// One character, as JavaScript counts them. An emoji is two there, and so
/// never joins a run.
fn one_unit(text: &str) -> bool {
    text.encode_utf16().count() == 1
}

/// Files `text` as the newest state, and answers its index.
///
/// Single characters of one kind in a row join one entry, so undo takes back a
/// word. An edit after an undo drops the states ahead of it.
pub fn push_entry(history: &mut Vec<Entry>, at: usize, text: &str, caret: usize) -> usize {
    let top = &mut history[at];
    if top.text == text {
        // Undoing back here lands the caret where the reader left it.
        top.caret = caret;
        return at;
    }

    let edit = diff_range(&top.text, text);
    let removed = &top.text[edit.start..edit.end];
    let run = if removed.is_empty() && one_unit(edit.text) && !edit.text.contains(char::is_whitespace) {
        Some(Stroke::Insert)
    } else if edit.text.is_empty() && one_unit(removed) {
        Some(Stroke::Delete)
    } else {
        None
    };
    let joins = run == top.run
        && match run {
            Some(Stroke::Insert) => edit.start == top.caret,
            Some(Stroke::Delete) => edit.end == top.caret,
            None => false,
        };

    let entry = Entry {
        text: text.to_string(),
        caret,
        run,
    };
    history.truncate(at + 1);
    if joins {
        history[at] = entry;
        return at;
    }
    history.push(entry);
    if history.len() > HISTORY_MAX {
        history.remove(0);
        return at;
    }
    at + 1
}
