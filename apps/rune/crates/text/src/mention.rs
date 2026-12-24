//! Where the composer's `@` file menu opens, and how a pick lands back in the
//! text (`lib/mention.ts`).

use crate::space::{is_space, space_before, word_end, word_start};
use crate::{Edited, Span};

/// `path` as a mention, quoted where Claude Code's bare `@\S+\b` would stop
/// short of its end.
pub fn mention_of(path: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '/');
    if path.ends_with(word) && !path.starts_with('"') && !path.contains(is_space) {
        return format!("@{path}");
    }
    format!("@\"{}\"", path.replace('"', "\\\""))
}

/// The quoted mention opening at byte `at`. `\"` is Dray's own spelling of a
/// quote inside the name.
pub fn quoted_mention_at(text: &str, at: usize) -> Option<&str> {
    let run = text.get(at..)?;
    let body = run.strip_prefix("@\"")?.as_bytes();
    let whole = |quote: usize| &run[..2 + quote + 1];

    let mut last_escaped = None;
    let mut i = 0;
    while let Some(&b) = body.get(i) {
        match b {
            b'\n' => break,
            b'"' => return (i > 0).then(|| whole(i)),
            b'\\' if body.get(i + 1) == Some(&b'"') => {
                last_escaped = Some(i + 1);
                i += 2;
            }
            _ => i += 1,
        }
    }
    // Nothing else closed it, so the last escaped quote does.
    last_escaped.map(whole)
}

/// The path a mention names, its `@` and quotes off.
pub fn mention_path(mention: &str) -> String {
    if quoted_mention_at(mention, 0) == Some(mention) {
        return mention[2..mention.len() - 1].replace("\\\"", "\"");
    }
    mention.get(1..).unwrap_or_default().to_string()
}

/// The quoted mention the caret is inside, closed or still being typed.
fn quoted_span(text: &str, caret: usize) -> Option<Span> {
    let mut from = text[..caret].rfind('\n').map_or(0, |n| n + 1);
    while let Some(start) = text[from..].find("@\"").map(|n| from + n)
        && start < caret
    {
        from = start + 1;
        if start > 0 && !space_before(text, start) {
            continue;
        }
        let closed = quoted_mention_at(text, start);
        let end = closed.map_or(caret, |closed| start + closed.len());
        if end < caret {
            from = end;
            continue;
        }
        let query = match closed {
            Some(closed) => mention_path(closed),
            None => text.get(start + 2..end).unwrap_or_default().replace("\\\"", "\""),
        };
        return Some(Span { start, end, query });
    }
    None
}

/// The mention being typed, or `None` when the caret isn't in one.
pub fn mention_span(text: &str, caret: usize) -> Option<Span> {
    if caret < 1 || !text.is_char_boundary(caret) {
        return None;
    }
    // The walk back stops at whitespace, so landing on the `@` proves it opens
    // a word, which is the whole guard against an email address.
    quoted_span(text, caret).or_else(|| word_span(text, caret, '@'))
}

/// The word round the caret, where `opener` opens it.
pub(crate) fn word_span(text: &str, caret: usize, opener: char) -> Option<Span> {
    if caret < 1 || !text.is_char_boundary(caret) {
        return None;
    }
    let start = word_start(text, caret);
    if !text[start..].starts_with(opener) {
        return None;
    }
    let end = word_end(text, caret);
    let query = text[start + 1..end].to_string();
    Some(Span { start, end, query })
}

/// The text with the mention at `span` replaced by `path`, exactly one space
/// after it: two run together would parse as one.
pub fn apply_mention(text: &str, span: &Span, path: &str) -> Edited {
    place(text, span, &mention_of(path))
}

/// `word` over `span`, one space after it, and the caret past that. A span from
/// before an edit is cut to the text there is now.
pub(crate) fn place(text: &str, span: &Span, word: &str) -> Edited {
    let start = text.floor_char_boundary(span.start);
    let tail = &text[text.floor_char_boundary(span.end).max(start)..];
    let gap = if tail.starts_with(' ') { "" } else { " " };
    Edited {
        text: format!("{}{word}{gap}{tail}", &text[..start]),
        caret: start + word.len() + 1,
    }
}

#[cfg(test)]
mod tests;
