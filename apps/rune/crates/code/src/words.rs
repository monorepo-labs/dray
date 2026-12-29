//! Which words of a changed line are new: jsdiff's `diffWordsWithSpace`, joined
//! as `@pierre/diffs`' `word-alt` joins it.

use std::ops::Range;

use crate::myers::{Kind, diff};
use crate::sides::js_space;

/// A longer line is not marked.
const MAX_LINE: usize = 1000;

fn is_word(c: char) -> bool {
    matches!(c,
        'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '\u{ad}' | '\u{c0}'..='\u{d6}'
        | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{2c6}' | '\u{2c8}'..='\u{2d7}'
        | '\u{2de}'..='\u{2ff}' | '\u{1e00}'..='\u{1eff}')
}

/// Words, runs of blanks, and everything else one character at a time.
fn tokens(line: &str) -> Vec<&str> {
    let blank = |c: char| js_space(c) && c != '\n' && c != '\r';
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let run = |keep: fn(char) -> bool| rest.find(|c| !keep(c)).unwrap_or(rest.len());
        let end = if rest.starts_with("\r\n") {
            2
        } else if is_word(first) {
            run(is_word)
        } else if blank(first) {
            run(|c| js_space(c) && c != '\n' && c != '\r')
        } else {
            first.len_utf8()
        };
        let (token, after) = rest.split_at(end);
        out.push(token);
        rest = after;
    }
    out
}

/// One side's spans, alternately changed and not.
#[derive(Default)]
struct Spans(Vec<(bool, Range<usize>)>);

impl Spans {
    /// A lone unchanged character between two changes joins them.
    fn push(&mut self, changed: bool, text: &str, last: bool) {
        let start = self.0.last().map_or(0, |s| s.1.end);
        let end = start + text.len();
        if let Some((before, span)) = self.0.last_mut().filter(|_| !last) {
            let lone = !changed && text.encode_utf16().count() == 1;
            if *before == changed || (*before && lone) {
                span.end = end;
                return;
            }
        }
        self.0.push((changed, start..end));
    }

    fn marks(self) -> Vec<Range<usize>> {
        let changed = self.0.into_iter().filter(|(changed, _)| *changed);
        changed.map(|(_, span)| span).collect()
    }
}

/// The bytes of each line that differ from the other, old side first.
pub fn marks(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let long = |line: &str| line.len() > MAX_LINE && line.encode_utf16().count() > MAX_LINE;
    if long(old) || long(new) {
        return Default::default();
    }
    let (old, new) = (tokens(old), tokens(new));
    let runs = diff(&old, &new);
    let (mut removed, mut added) = (Spans::default(), Spans::default());
    let (mut old_at, mut new_at) = (0, 0);
    for (i, run) in runs.iter().enumerate() {
        let last = i + 1 == runs.len();
        let old_text = || old[old_at..old_at + run.count].concat();
        let new_text = || new[new_at..new_at + run.count].concat();
        match run.kind {
            Kind::Same => {
                let text = new_text();
                removed.push(false, &text, last);
                added.push(false, &text, last);
                old_at += run.count;
                new_at += run.count;
            }
            Kind::Removed => {
                removed.push(true, &old_text(), last);
                old_at += run.count;
            }
            Kind::Added => {
                added.push(true, &new_text(), last);
                new_at += run.count;
            }
        }
    }
    (removed.marks(), added.marks())
}
