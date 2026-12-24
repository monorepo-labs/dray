//! Where the composer's `#` opens, what a pick writes, and how the issues page
//! groups what it lists (`lib/issue.ts`). Places in a text are byte offsets.

use dray_core::issues::{Issue, IssueRef, IssueStateKind, IssueTracker};

use crate::model::Row;
use crate::plugins::{Plugins, address_tracker, in_key};

/// The tag token the caret is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueSpan {
    pub start: usize,
    pub end: usize,
    /// Everything after the `#` to the end of the token, not to the caret, so
    /// backing up to fix a typo filters on the corrected whole.
    pub query: String,
}

/// Punctuation a tag can open behind: the same set the core's `issue_tags`
/// trims, or a word painted as a tag would link nothing.
pub const OPENERS: [char; 4] = ['(', '[', '"', '\''];

/// The tag being typed, or `None` when the caret isn't in one. A bare `#`
/// counts: it opens the reader's own assigned issues.
pub fn issue_span(text: &str, caret: usize) -> Option<IssueSpan> {
    if caret < 1 || !text.is_char_boundary(caret) {
        return None;
    }
    let word = text[..caret]
        .rfind(char::is_whitespace)
        .map_or(0, |at| at + text[at..].chars().next().map_or(0, char::len_utf8));
    // The walk stops at a space or the text's start, so a `#` here opens a word:
    // that is what keeps `color:#fff` out.
    let start = text.len() - text[word..].trim_start_matches(OPENERS).len();
    if !text[start..].starts_with('#') {
        return None;
    }
    let end = text[caret..]
        .find(char::is_whitespace)
        .map_or(text.len(), |at| caret + at);
    Some(IssueSpan {
        start,
        end,
        query: text.get(start + 1..end).unwrap_or_default().to_string(),
    })
}

/// The text of a tag: the identifier, then the title, as the core's `tag_text`
/// writes it for `--issue`.
pub fn issue_tag(identifier: &str, title: &str) -> String {
    if title.is_empty() {
        format!("#{identifier}")
    } else {
        format!("#{identifier} {title}")
    }
}

/// The text with the tag at `span` replaced, and where the caret goes after.
/// A space follows it, bar where one already does.
pub fn apply_issue(text: &str, span: &IssueSpan, identifier: &str, title: &str) -> (String, usize) {
    let tag = issue_tag(identifier, title);
    let after = &text[span.end..];
    let space = if after.starts_with(' ') { "" } else { " " };
    (
        format!("{}{tag}{space}{after}", &text[..span.start]),
        span.start + tag.len() + 1,
    )
}

/// [`apply_issue`] for a pick that keeps the list open: the tag goes in front
/// of the token, so the caret stays in `#query`.
pub fn insert_issue(text: &str, span: &IssueSpan, caret: usize, identifier: &str, title: &str) -> (String, usize) {
    let tag = format!("{} ", issue_tag(identifier, title));
    let (before, after) = text.split_at(span.start);
    (format!("{before}{tag}{after}"), caret + tag.len())
}

/// The text with `start..end` taken out and one space beside it, so removing a
/// tag leaves no double gap. The caret moves with the text it sat in.
pub fn cut_range(text: &str, caret: usize, mut start: usize, mut end: usize) -> (String, usize) {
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

impl Plugins {
    /// `DRA-53` out of a token, or `None` when it opens with no identifier.
    ///
    /// The core's `parse_identifier`, asked of this server's plugins: this
    /// decides what is painted as a tag, that one what is linked.
    pub fn parse_identifier(&self, text: &str) -> Option<String> {
        repo_identifier(text)
            .or_else(|| self.parse_address(text))
            .or_else(|| key_identifier(text))
    }

    /// Whether two identifiers name one issue. A link saved before GitLab hosts
    /// were lowercased keeps its host's case, so both are read afresh.
    pub fn same_issue(&self, a: &str, b: &str) -> bool {
        if address_tracker(a).is_some() {
            return a.eq_ignore_ascii_case(b);
        }
        let read = |id: &str| self.parse_identifier(id).unwrap_or_else(|| id.to_string());
        read(a) == read(b)
    }

    /// Whether a tag written `identifier` names the issue `linked`. A bare
    /// `#WEB-12` can name a plugin's `jira:WEB-12`.
    pub fn tag_names(&self, linked: &str, identifier: &str) -> bool {
        self.same_issue(linked, identifier)
            || (address_tracker(linked).is_some() && short_identifier(linked).eq_ignore_ascii_case(identifier))
    }

    /// The linked issue a tag names, one spelled exactly so first: a Linear
    /// `WEB-12` wins over a `jira:WEB-12` beside it.
    pub fn tagged_issue<'a>(&self, issues: &'a [IssueRef], identifier: &str) -> Option<&'a IssueRef> {
        issues
            .iter()
            .find(|i| self.same_issue(&i.identifier, identifier))
            .or_else(|| issues.iter().find(|i| self.tag_names(&i.identifier, identifier)))
    }

    /// Whether two links name one issue, by address or identifier. A nested
    /// GitLab project was once saved with no host, and only the address can say
    /// the two spellings are one.
    pub fn same_ref(&self, a: &IssueRef, b: &IssueRef) -> bool {
        (!a.url.is_empty() && a.url == b.url) || self.same_issue(&a.identifier, &b.identifier)
    }
}

/// `owner/repo#12`, and GitLab's `host/group/sub/project#12`.
fn repo_identifier(text: &str) -> Option<String> {
    let (repo, rest) = text.split_once('#')?;
    let number = digits(rest)?;
    let mut parts = repo.split('/');
    let (first, more) = (parts.next()?, parts.clone().count());
    let (name, port) = first.split_once(':').map_or((first, None), |(n, p)| (n, Some(p)));
    let whole = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(in_key)
        && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && more > 0
        && parts.all(|p| !p.is_empty() && p.chars().all(in_key));
    whole.then(|| format!("{}#{number}", host_lowered(repo)))
}

/// `dra-53` as `DRA-53`.
fn key_identifier(text: &str) -> Option<String> {
    let (key, rest) = text.split_once('-')?;
    let key_ok = key.starts_with(|c: char| c.is_ascii_alphabetic()) && key.bytes().all(|b| b.is_ascii_alphanumeric());
    let number = digits(rest).filter(|_| key_ok)?;
    Some(format!("{}-{number}", key.to_ascii_uppercase()))
}

/// The digits `text` opens with.
fn digits(text: &str) -> Option<&str> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    (end > 0).then(|| &text[..end])
}

/// A GitLab repo's leading host lowercased, its path as typed, as the core
/// names the issue. A first segment holding a dot or a port is a host when the
/// repo has three segments or more; a GitHub owner never holds a dot.
fn host_lowered(repo: &str) -> String {
    match repo.split_once('/') {
        Some((host, path)) if path.contains('/') && host.contains(['.', ':']) => {
            format!("{}/{path}", host.to_ascii_lowercase())
        }
        _ => repo.to_string(),
    }
}

/// What a row calls an issue when every row beside it is in the same
/// repository: `#12` for `owner/repo#12`, `WEB-12` for `jira:WEB-12`.
pub fn short_identifier(identifier: &str) -> &str {
    if let Some(plugin) = address_tracker(identifier) {
        return &identifier[plugin.len() + 1..];
    }
    identifier.rfind('#').map_or(identifier, |hash| &identifier[hash..])
}

/// Which tracker an identifier belongs to, off its shape alone. Three path
/// segments or more is GitLab: a GitHub repo is always `owner/name`.
pub fn tracker_of(identifier: &str) -> IssueTracker {
    if let Some(plugin) = address_tracker(identifier) {
        return crate::model::tracker_of_id(plugin);
    }
    match identifier.rsplit_once('#') {
        None => IssueTracker::Linear,
        Some((repo, _)) if repo.split('/').count() >= 3 => IssueTracker::Gitlab,
        Some(_) => IssueTracker::Github,
    }
}

/// The status groups the page draws, in its order: work under way first and
/// finished last. By the state's kind, since its name is each team's own prose.
pub const GROUPS: [(IssueStateKind, &str); 7] = [
    (IssueStateKind::Started, "In Progress"),
    (IssueStateKind::Triage, "Triage"),
    (IssueStateKind::Unstarted, "Todo"),
    (IssueStateKind::Backlog, "Backlog"),
    (IssueStateKind::Completed, "Done"),
    (IssueStateKind::Canceled, "Cancelled"),
    // Only ever a state the tracker added and Dray doesn't model.
    (IssueStateKind::Other, "Other"),
];

/// Whether the work is over, either way it went.
pub fn is_settled(kind: IssueStateKind) -> bool {
    matches!(kind, IssueStateKind::Completed | IssueStateKind::Canceled)
}

/// One status group and its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct IssueGrouping {
    pub kind: IssueStateKind,
    pub label: &'static str,
    pub issues: Vec<Row>,
}

/// `issues` by status, empty groups dropped. Order within one is left as it came.
pub fn group_issues(issues: &[Row]) -> Vec<IssueGrouping> {
    GROUPS
        .iter()
        .map(|&(kind, label)| IssueGrouping {
            kind,
            label,
            issues: issues.iter().filter(|i| i.state.kind == kind).cloned().collect(),
        })
        .filter(|g| !g.issues.is_empty())
        .collect()
}

/// `issues` whose identifier or title holds `query`. The tracker also matches
/// descriptions, so this stands in only until its own answer lands.
pub fn filter_issues(issues: &[Row], query: &str) -> Vec<Row> {
    let needle = query.trim().to_lowercase();
    let holds = |i: &Issue| i.identifier.to_lowercase().contains(&needle) || i.title.to_lowercase().contains(&needle);
    issues
        .iter()
        .filter(|i| needle.is_empty() || holds(i))
        .cloned()
        .collect()
}
