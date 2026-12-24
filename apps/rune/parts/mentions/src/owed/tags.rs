//! For `ui-text` (`mention.ts`, `sessionTag.ts`, `prMention.ts`) and `ui-issues`
//! (`issue.ts`): the token under the caret, and what a pick writes over it.
//! Offsets are bytes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use dray_core::issues::parse_identifier;
use dray_core::store::SessionIndexItem;

use super::runs::{Runs, is_id, plain};

/// The token the caret is in, whole, and what follows its mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

/// A composer's text and caret after a pick.
pub type Edit = (String, usize);

fn word(text: &str, caret: usize) -> Option<(usize, usize)> {
    let (before, after) = text.split_at_checked(caret)?;
    let start = before
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let end = after.find(char::is_whitespace).map_or(text.len(), |i| caret + i);
    Some((start, end))
}

fn marked(text: &str, caret: usize, mark: char, openers: &[char]) -> Option<Span> {
    let (start, end) = word(text, caret)?;
    let token = text[start..end].trim_start_matches(openers);
    let start = end - token.len();
    let query = token.strip_prefix(mark)?;
    (caret > 0).then(|| Span {
        start,
        end,
        query: query.into(),
    })
}

/// `mentionSpan`: a bare `@path`, or a quoted one, closed or still being typed.
pub fn mention_span(text: &str, caret: usize) -> Option<Span> {
    text.is_char_boundary(caret).then_some(())?;
    quoted_span(text, caret).or_else(|| marked(text, caret, '@', &[]))
}

fn quoted_span(text: &str, caret: usize) -> Option<Span> {
    let line = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let mut from = line;
    while let Some(start) = text[from..].find("@\"").map(|i| from + i).filter(|s| *s < caret) {
        from = start + 1;
        if text[..start].chars().next_back().is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let closed = quoted_end(text, start);
        let end = closed.unwrap_or(caret);
        if end < caret {
            from = end;
            continue;
        }
        let inner = &text[(start + 2).min(end)..closed.map_or(end, |e| e - 1)];
        return Some(Span {
            start,
            end,
            query: inner.replace("\\\"", "\""),
        });
    }
    None
}

/// Where the quoted mention opening at `at` ends, past its closing quote. An escaped
/// quote is the last resort for one: a path may end in a backslash.
pub(super) fn quoted_end(text: &str, at: usize) -> Option<usize> {
    let inner = text[at + 2..].split('\n').next().filter(|i| !i.starts_with('"'))?;
    let mut last = None;
    for (i, _) in inner.match_indices('"').filter(|(i, _)| *i > 0) {
        last = Some(at + 2 + i + 1);
        if !inner[..i].ends_with('\\') {
            break;
        }
    }
    last
}

/// `path` as a mention, quoted where a bare one would stop short of its end.
pub fn mention_of(path: &str) -> String {
    let plain = !path.starts_with('"') && !path.contains(char::is_whitespace);
    let ends = path.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '/');
    if plain && ends {
        format!("@{path}")
    } else {
        format!("@\"{}\"", path.replace('"', "\\\""))
    }
}

/// `tag` in place of `span`, exactly one space after it and the caret past that.
fn put(text: &str, span: &Span, tag: &str) -> Edit {
    let after = &text[span.end..];
    let space = if after.starts_with(' ') { "" } else { " " };
    let caret = span.start + tag.len() + 1;
    (format!("{}{tag}{space}{after}", &text[..span.start]), caret)
}

pub fn apply_mention(text: &str, span: &Span, path: &str) -> Edit {
    put(text, span, &mention_of(path))
}

pub fn session_span(text: &str, caret: usize) -> Option<Span> {
    marked(text, caret, '&', &[])
}

/// `text` without any ` (id)` of its own, which would end the tag early.
fn without_ids(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(" (") {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let is_id = is_id(&tail[2..]);
        let taken = if is_id { 39 } else { 2 };
        if !is_id {
            out.push_str(&tail[..2]);
        }
        rest = &tail[taken..];
    }
    out + rest
}

pub fn session_tag(title: &str, id: &str) -> String {
    format!("&{} ({id})", without_ids(title))
}

pub fn apply_session(text: &str, span: &Span, title: &str, id: &str) -> Edit {
    put(text, span, &session_tag(title, id))
}

/// A bot's tag, its name losing what would end or misdirect it.
pub fn bot_tag(name: &str, id: &str) -> String {
    let name = without_ids(name).replace(['@', '&'], "");
    let name: Vec<_> = name.split_whitespace().collect();
    format!("@{} ({id})", name.join(" "))
}

pub fn apply_bot(text: &str, span: &Span, name: &str, id: &str) -> Edit {
    put(text, span, &bot_tag(name, id))
}

/// The tasks a `&` offers: not the one being typed in, nor a settled one.
pub fn filter_sessions<'a>(
    sessions: impl IntoIterator<Item = &'a SessionIndexItem>,
    own: Option<&str>,
    query: &str,
) -> Vec<&'a SessionIndexItem> {
    let needle = query.trim().to_lowercase();
    sessions
        .into_iter()
        .filter(|s| Some(s.session_id.as_str()) != own && !s.archived)
        .filter(|s| needle.is_empty() || s.title.to_lowercase().contains(&needle))
        .collect()
}

/// The titles more than one of these carries.
pub fn ambiguous_titles<'a>(sessions: &[&'a SessionIndexItem]) -> HashSet<&'a str> {
    let mut seen = HashSet::new();
    sessions
        .iter()
        .map(|s| s.title.as_str())
        .filter(|t| !seen.insert(*t))
        .collect()
}

pub(super) const OPENERS: &[char] = &['(', '[', '"', '\''];

pub fn issue_span(text: &str, caret: usize) -> Option<Span> {
    marked(text, caret, '#', OPENERS)
}

pub fn issue_tag(identifier: &str, title: &str) -> String {
    if title.is_empty() {
        format!("#{identifier}")
    } else {
        format!("#{identifier} {title}")
    }
}

pub fn apply_issue(text: &str, span: &Span, identifier: &str, title: &str) -> Edit {
    put(text, span, &issue_tag(identifier, title))
}

/// A pick that keeps the menu open: the tag goes in front of the token.
pub fn insert_issue(text: &str, span: &Span, caret: usize, identifier: &str, title: &str) -> Edit {
    let tag = issue_tag(identifier, title) + " ";
    let (before, after) = text.split_at(span.start);
    (format!("{before}{tag}{after}"), caret + tag.len())
}

/// The text without `start..end`, and without one space beside it.
pub fn cut_range(text: &str, caret: usize, mut start: usize, mut end: usize) -> Edit {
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
    (format!("{}{}", &text[..start], &text[end..]), caret)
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
pub fn issue_tags(text: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut runs = Runs::default();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if let Some(end) = runs.end(text, at) {
            at = end;
        } else if let Some(tag) = tag_at(text, at) {
            at = tag.end;
            tags.push(tag);
        } else {
            at += c.len_utf8();
        }
    }
    tags
}

fn tag_at(text: &str, start: usize) -> Option<Tag> {
    let token = text[start..].strip_prefix('#')?;
    let opens = text[..start].trim_end_matches(OPENERS);
    if opens.chars().next_back().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let token = token.split(char::is_whitespace).next()?;
    let stop = start + 1 + parse_identifier(token)?.len();
    let identifier = &text[start + 1..stop];
    let title = TITLES.with_borrow(|t| t.get(identifier).cloned());
    let titled = title.and_then(|title| {
        let rest = text[stop..].strip_prefix(' ')?.strip_prefix(title.as_str())?;
        let ends = !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let end = text.len() - rest.len();
        (ends && plain(text, stop + 1..end)).then_some(end)
    });
    Some(Tag {
        identifier: identifier.to_lowercase(),
        start,
        end: titled.unwrap_or(stop),
    })
}

#[cfg(test)]
mod tests;
