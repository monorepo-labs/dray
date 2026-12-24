//! Where the composer's `&` session menu opens, what a pick writes, and how
//! that text is read back out (`lib/sessionTag.ts`). Bot tags too.
//!
//! The id is in the text because the id is the address: `dray send` matches it
//! exactly, and two sessions can share a title.

use std::collections::HashSet;
use std::sync::LazyLock;

use dray_core::store::SessionIndexItem;
use regex::Regex;

use crate::mention::{place, word_span};
use crate::space::{is_space, trim};
use crate::{Edited, Span};

const ID: &str = "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";

/// Lazy in the title, so the first id closes the tag: a greedy read of two tags
/// in one sentence takes the second into the first one's title.
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^&([^\n\r\u2028\u2029]+?) \(({ID})\)")).expect("a session tag"));

/// `[^@&]`, so a file mention earlier in the sentence never opens a bot's name.
static BOT_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^@([^@&\n]+?) \(({ID})\)")).expect("a bot tag"));

static INNER_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r" \({ID}\)")).expect("an id in brackets"));

/// The tag being typed, or `None` when the caret isn't in one. A bare `&` counts.
pub fn session_span(text: &str, caret: usize) -> Option<Span> {
    word_span(text, caret, '&')
}

/// The text of a tag: the title, then the id in brackets. An id inside the
/// title is dropped, or a click would open the wrong session.
pub fn session_tag(title: &str, id: &str) -> String {
    format!("&{} ({id})", INNER_ID.replace_all(title, ""))
}

/// A placed tag. `head` then `trail` is the run back exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag<'a> {
    pub text: &'a str,
    /// The opener and the title, which is what a reader is shown.
    pub head: &'a str,
    pub trail: &'a str,
    pub id: &'a str,
}

/// A placed session tag at byte `at`.
pub fn parse_session_tag(text: &str, at: usize) -> Option<Tag<'_>> {
    parse_tag(&TAG, text.get(at..)?)
}

/// A placed bot tag at byte `at`.
pub fn parse_bot_tag(text: &str, at: usize) -> Option<Tag<'_>> {
    parse_tag(&BOT_TAG, text.get(at..)?)
}

fn parse_tag<'a>(rule: &Regex, run: &'a str) -> Option<Tag<'a>> {
    let found = rule.captures(run)?;
    let text = found.get(0)?.as_str();
    let (head, trail) = text.split_at(found.get(1)?.end());
    Some(Tag {
        text,
        head,
        trail,
        id: found.get(2)?.as_str(),
    })
}

/// The text with the tag at `span` replaced, one space after it.
pub fn apply_session(text: &str, span: &Span, title: &str, id: &str) -> Edited {
    place(text, span, &session_tag(title, id))
}

/// A bot tag. The name loses any `@`, `&`, newline or bracketed id of its own,
/// since each would end or misdirect the tag read back.
pub fn bot_tag(name: &str, id: &str) -> String {
    let name = INNER_ID.replace_all(name, "").replace(['@', '&'], "");
    let words: Vec<&str> = name.split(is_space).filter(|word| !word.is_empty()).collect();
    format!("@{} ({id})", words.join(" "))
}

/// The text with the `@` token at `span` replaced by a tag for that bot.
pub fn apply_bot(text: &str, span: &Span, name: &str, id: &str) -> Edited {
    place(text, span, &bot_tag(name, id))
}

/// Whether an agent on server `from` could message the session at
/// `session_path`. This Mac reaches every machine; a remote one reaches itself
/// and what it answered to `reachable_sessions`.
pub fn can_tag_from(from: &str, session_id: &str, session_path: &str, reachable: &HashSet<String>) -> bool {
    from == LOCAL || server_of_path(session_path) == from || reachable.contains(session_id)
}

const LOCAL: &str = "local";

/// The server a `dray://<server>/path` lives on; a plain path is This Mac's.
fn server_of_path(path: &str) -> &str {
    path.strip_prefix("dray://")
        .map_or(LOCAL, |rest| rest.split('/').next().unwrap_or(rest))
}

/// What the menu offers out of the sidebar's own list: not the session being
/// typed in, not a settled one, and matched on the title by substring.
pub fn filter_sessions<'a>(
    sessions: impl IntoIterator<Item = &'a SessionIndexItem>,
    self_id: Option<&str>,
    query: &str,
) -> Vec<&'a SessionIndexItem> {
    let needle = trim(query).to_lowercase();
    sessions
        .into_iter()
        .filter(|s| Some(s.session_id.as_str()) != self_id && !s.archived)
        .filter(|s| needle.is_empty() || s.title.to_lowercase().contains(&needle))
        .collect()
}

/// The titles this list holds more than once, whose rows have to say more.
pub fn ambiguous_titles<'a>(sessions: impl IntoIterator<Item = &'a SessionIndexItem>) -> HashSet<&'a str> {
    let mut seen = HashSet::new();
    sessions
        .into_iter()
        .map(|s| s.title.as_str())
        .filter(|title| !seen.insert(*title))
        .collect()
}

#[cfg(test)]
mod tests;
