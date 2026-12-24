//! For `ui-issues` (`issue.ts`): the `#` token under the caret, what a pick
//! writes over it, and the tags already in a text. Offsets are bytes.

use std::cell::RefCell;
use std::collections::HashMap;

use ui_text::borrowed::OPENERS;
use ui_text::highlight::{Kind, Known, highlight_segments, with_issue_titles};
use ui_text::{Edited, Span};

pub fn issue_span(text: &str, caret: usize) -> Option<Span> {
    let (before, after) = text.split_at_checked(caret).filter(|_| caret > 0)?;
    let word = before.char_indices().rfind(|(_, c)| c.is_whitespace());
    let start = word.map_or(0, |(i, c)| i + c.len_utf8());
    let end = after.find(char::is_whitespace).map_or(text.len(), |i| caret + i);
    let token = text[start..end].trim_start_matches(|c: char| OPENERS.contains(&c));
    Some(Span {
        start: end - token.len(),
        end,
        query: token.strip_prefix('#')?.into(),
    })
}

pub fn issue_tag(identifier: &str, title: &str) -> String {
    if title.is_empty() {
        format!("#{identifier}")
    } else {
        format!("#{identifier} {title}")
    }
}

pub fn apply_issue(text: &str, span: &Span, identifier: &str, title: &str) -> Edited {
    let tag = issue_tag(identifier, title);
    let after = &text[span.end..];
    let space = if after.starts_with(' ') { "" } else { " " };
    Edited {
        text: format!("{}{tag}{space}{after}", &text[..span.start]),
        caret: span.start + tag.len() + 1,
    }
}

/// A pick that keeps the menu open: the tag goes in front of the token.
pub fn insert_issue(text: &str, span: &Span, caret: usize, identifier: &str, title: &str) -> Edited {
    let tag = issue_tag(identifier, title) + " ";
    let (before, after) = text.split_at(span.start);
    Edited {
        text: format!("{before}{tag}{after}"),
        caret: caret + tag.len(),
    }
}

/// The text without `start..end`, and without one space beside it.
pub fn cut_range(text: &str, caret: usize, mut start: usize, mut end: usize) -> Edited {
    if text[end..].starts_with(' ') {
        end += 1;
    } else if text[..start].ends_with(' ') {
        start -= 1;
    }
    let caret = if caret >= end {
        caret - (end - start)
    } else {
        caret.min(start)
    };
    Edited {
        text: format!("{}{}", &text[..start], &text[end..]),
        caret,
    }
}

/// `#12` for `owner/repo#12`, `WEB-12` for `jira:WEB-12`: every row beside it
/// is in the same place.
pub fn short_identifier(identifier: &str) -> &str {
    if let Some((tracker, key)) = identifier.split_once(':')
        && tracker.starts_with(|c: char| c.is_ascii_lowercase())
        && tracker.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && !key.contains(['/', '#', ':'])
    {
        return key;
    }
    identifier.rfind('#').map_or(identifier, |at| &identifier[at..])
}

/// A tag already in the text: its identifier lowercased, and where it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub identifier: String,
    pub start: usize,
    pub end: usize,
}

thread_local! {
    /// Titles this app has written after a `#`, which nothing in the text closes.
    static TITLES: RefCell<HashMap<String, String>> = RefCell::default();
}

pub fn remember_title(identifier: &str, title: &str) {
    if !title.is_empty() {
        TITLES.with_borrow_mut(|t| t.insert(identifier.into(), title.into()));
    }
}

/// The issue tags in `text`, each with the title this app wrote after it.
/// `installed` says whether an id names a tracker plugin.
pub fn issue_tags(text: &str, bot: &dyn Fn(&str) -> bool, installed: &dyn Fn(&str) -> bool) -> Vec<Tag> {
    let known = Known {
        bot,
        tracker: installed,
        ..Known::default()
    };
    let runs = with_issue_titles(highlight_segments(text, &known), |id| {
        TITLES.with_borrow(|t| t.get(id).cloned())
    });
    let mut at = 0;
    let mut tags = Vec::new();
    for run in runs {
        let start = at;
        at += run.text.len();
        if run.kind == Kind::Issue {
            let tag = run.inner.as_deref().unwrap_or(&run.text);
            tags.push(Tag {
                identifier: tag[1..].to_lowercase(),
                start,
                end: at,
            });
        }
    }
    tags
}

#[cfg(test)]
mod tests;
