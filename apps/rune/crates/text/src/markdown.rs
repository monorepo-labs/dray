//! Which files the document view draws, and how a long one is cut up
//! (`lib/markdown.ts`).

use crate::space::{is_space, trim};

/// Whether this path is one the document view can render. `.mdx` is out: its
/// components would be drawn as prose.
pub fn is_markdown_path(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.ends_with(".md") || name.ends_with(".markdown")
}

/// How many sections a document draws at first, and how many each tick after adds.
pub const FIRST_SECTIONS: usize = 2;
pub const SECTION_STEP: usize = 2;

/// The document cut at its top-level headings, in order, so the top draws at
/// once and the rest behind it. A heading ends every open block, where a blank
/// line would take a loose list apart. Joined with a newline, the pieces are
/// the input exactly.
pub fn split_markdown_sections(text: &str) -> Vec<&str> {
    if !is_splittable(text) {
        return vec![text];
    }
    let mut sections = Vec::new();
    let mut from = 0;
    let mut at = 0;
    let mut fence = Fence::default();
    for line in text.split('\n') {
        if !fence.step(line) && is_heading(line) && at > from {
            sections.push(&text[from..at - 1]);
            from = at;
        }
        at += line.len() + 1;
    }
    sections.push(&text[from..]);
    sections
}

/// An open code fence's marker, followed line by line.
#[derive(Default)]
struct Fence<'a>(Option<&'a str>);

impl<'a> Fence<'a> {
    /// Whether `line` is part of a fence, its own markers included.
    fn step(&mut self, line: &'a str) -> bool {
        let marker = fence_marker(line);
        let Some(open) = self.0 else {
            self.0 = marker.map(|(marker, _)| marker);
            return self.0.is_some();
        };
        // A closing fence takes no info string, so "```js" inside one closes nothing.
        if let Some((marker, rest)) = marker
            && marker.starts_with(&open[..1])
            && marker.len() >= open.len()
            && trim(rest).is_empty()
        {
            self.0 = None;
        }
        true
    }
}

/// The run of backticks or tildes a fence line opens with, and what follows it.
fn fence_marker(line: &str) -> Option<(&str, &str)> {
    let body = unindented(line)?;
    let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = body.len() - body.trim_start_matches(mark).len();
    (len >= 3).then(|| body.split_at(len))
}

/// `line` without up to three spaces of indent; four make it code.
fn unindented(line: &str) -> Option<&str> {
    let body = line.trim_start_matches(' ');
    (line.len() - body.len() <= 3).then_some(body)
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && rest.chars().next().is_none_or(is_space)
}

/// Whether cutting this document at its headings draws what one render would.
/// A link reference definition, an HTML block and front matter all reach across
/// a heading, so one of them anywhere keeps the document whole.
fn is_splittable(text: &str) -> bool {
    let first = text.split('\n').next().unwrap_or_default();
    if first.strip_prefix("---").is_some_and(|rest| trim(rest).is_empty()) {
        return false;
    }
    let mut fence = Fence::default();
    text.split('\n').all(|line| {
        fence.step(line) || !unindented(line).is_some_and(|body| body.starts_with('<') || is_definition(body))
    })
}

fn is_definition(body: &str) -> bool {
    body.strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .is_some_and(|(_, after)| after.starts_with(':'))
}

#[cfg(test)]
mod tests;
