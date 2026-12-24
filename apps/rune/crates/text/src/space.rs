//! Whitespace as JavaScript's `\s` reads it, which React's rules were written
//! against: Rust's own set adds U+0085 and leaves out U+FEFF.

/// Whether JavaScript's `\s` takes `c`.
pub fn is_space(c: char) -> bool {
    match c {
        '\u{feff}' => true,
        '\u{85}' => false,
        c => c.is_whitespace(),
    }
}

/// Whether the character at byte `at` is whitespace. False past the end.
pub(crate) fn space_at(text: &str, at: usize) -> bool {
    char_at(text, at).is_some_and(is_space)
}

/// Whether the character ending at byte `at` is whitespace. False at the start.
pub(crate) fn space_before(text: &str, at: usize) -> bool {
    char_before(text, at).is_some_and(is_space)
}

pub(crate) fn char_at(text: &str, at: usize) -> Option<char> {
    text.get(at..)?.chars().next()
}

pub(crate) fn char_before(text: &str, at: usize) -> Option<char> {
    text.get(..at)?.chars().next_back()
}

/// Where the run of non-whitespace holding `from` ends.
pub(crate) fn word_end(text: &str, from: usize) -> usize {
    text[from..].find(is_space).map_or(text.len(), |n| from + n)
}

/// Where the run of non-whitespace reaching back from `to` starts.
pub(crate) fn word_start(text: &str, to: usize) -> usize {
    text[..to]
        .char_indices()
        .rev()
        .find(|(_, c)| is_space(*c))
        .map_or(0, |(at, c)| at + c.len_utf8())
}

pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}
