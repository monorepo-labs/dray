//! For `ui-text` (`highlight.ts`): the runs of a prompt an issue tag is never
//! read out of, a code span or another tag among them.

use std::ops::Range;

use super::tags::{OPENERS, quoted_end};

/// Longest first, so `**` is bold and not two empty italics.
const MARKS: [&str; 5] = ["**", "__", "~~", "*", "_"];

/// Walks one text. It holds how far each mark's failed search reached, or every
/// unpaired one would read the rest of its line again.
#[derive(Default)]
pub struct Runs {
    spent: [usize; MARKS.len()],
}

fn before(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}

/// Whether `at` starts the text or follows whitespace.
pub fn opens(text: &str, at: usize) -> bool {
    before(text, at).is_none_or(char::is_whitespace)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

impl Runs {
    /// Where the run opening at `at` ends, if one does.
    pub fn end(&mut self, text: &str, at: usize) -> Option<usize> {
        let rest = &text[at..];
        match rest.chars().next()? {
            '&' if opens(text, at) => tagged(rest, &[]).map(|n| at + n),
            '@' if opens(text, at) => {
                let quoted = || rest.starts_with("@\"").then(|| quoted_end(text, at));
                let word = || rest.find(char::is_whitespace).unwrap_or(rest.len());
                let tag = tagged(rest, &['@', '&']).map(|n| at + n);
                tag.or_else(|| quoted().unwrap_or_else(|| (word() > 1).then(|| at + word())))
            }
            '`' | '[' | '*' | '_' | '~'
                if before(text, at).is_none_or(|c| c.is_whitespace() || OPENERS.contains(&c)) =>
            {
                self.mark(text, at)
            }
            'h' | 'H' => {
                let scheme = |s: &str| rest.get(..s.len()).is_some_and(|r| r.eq_ignore_ascii_case(s));
                let url = opens(text, at) && (scheme("http://") || scheme("https://"));
                url.then(|| at + rest.find(char::is_whitespace).unwrap_or(rest.len()))
            }
            _ => None,
        }
    }

    fn mark(&mut self, text: &str, at: usize) -> Option<usize> {
        let line = &text[at..line_end(text, at)];
        if let Some(inner) = line.strip_prefix('`') {
            return inner.find('`').filter(|i| *i > 0).map(|i| at + i + 2);
        }
        if line.starts_with('[') {
            return link(line).map(|n| at + n);
        }
        for (mark, spent) in MARKS.iter().zip(&mut self.spent) {
            let Some(inner) = line.strip_prefix(mark).filter(|_| at >= *spent) else {
                continue;
            };
            if inner.starts_with(char::is_whitespace) || inner.is_empty() {
                continue;
            }
            match close(inner, mark) {
                Some(i) => return Some(at + mark.len() + i + mark.len()),
                None => *spent = at + line.len(),
            }
        }
        None
    }
}

/// Where `mark` closes what it opened. Not after a space, which is arithmetic,
/// nor on half of a doubled one.
fn close(inner: &str, mark: &str) -> Option<usize> {
    let single = mark.len() == 1;
    let shut = |i: &usize| {
        let ahead = &inner[i + mark.len()..];
        let behind = &inner[..*i];
        !behind.is_empty()
            && !behind.ends_with(char::is_whitespace)
            && !(single && (behind.ends_with(mark) || ahead.starts_with(mark)))
    };
    let found = (0..inner.len()).filter(|i| inner.is_char_boundary(*i) && inner[*i..].starts_with(mark));
    found.into_iter().find(shut)
}

/// The length of the `[label](https://…)` a line opens with.
fn link(line: &str) -> Option<usize> {
    let label = line.find(']').filter(|i| *i > 1)?;
    let href = line[label + 1..].strip_prefix('(')?;
    let mut depth = 0;
    let shut = href.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth < 0
    })?;
    let scheme = href.to_ascii_lowercase();
    let web = scheme.starts_with("http://") || scheme.starts_with("https://");
    web.then_some(label + 2 + shut + 1)
}

/// The length of the `&Title (id)` or `@Name (id)` that `rest` opens with. A
/// title holding any of `not` is none.
fn tagged(rest: &str, not: &[char]) -> Option<usize> {
    let line = &rest[..line_end(rest, 0)];
    let ids = line.match_indices(" (").filter(|(i, _)| *i > 1);
    let end = ids.filter(|(i, _)| is_id(&line[i + 2..])).map(|(i, _)| i).next()?;
    (!line[1..end].contains(not)).then_some(end + 39)
}

/// Whether `text` opens with a session's id and the bracket that closes it.
pub fn is_id(text: &str) -> bool {
    let id = text.get(..36).filter(|_| text[36..].starts_with(')'));
    id.is_some_and(|id| {
        id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
    })
}

/// Whether nothing but plain words stands in `range`.
pub fn plain(text: &str, range: Range<usize>) -> bool {
    let mut runs = Runs::default();
    let mut starts = text[range.clone()].char_indices().map(|(i, _)| range.start + i);
    starts.all(|i| runs.end(text, i).is_none())
}
