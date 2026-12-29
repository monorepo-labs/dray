//! Which runs of ordinary prose name a file, and what absolute path each one
//! resolves to (`lib/filePath.ts`).
//!
//! Nothing here asks whether the file exists, so every rule under-matches: a
//! lost link costs less than one that opens the wrong thing.

use std::sync::LazyLock;

use regex::Regex;

use crate::borrowed::media_kind;
use crate::space::{char_before, is_space, word_end};

/// One path found in a text. `start..end` covers its locator, so the whole
/// reference is the link; `path` never holds it, so what opens is the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePathMatch {
    pub start: usize,
    pub end: usize,
    pub path: String,
    pub line: Option<u32>,
}

/// What a path may open behind. Strict, since `https://host/a/b` and `and/or`
/// both hold a slash with a letter in front of it.
fn opens_path(c: char) -> bool {
    is_space(c) || matches!(c, '(' | '[' | '{' | '<' | '"' | '\'')
}

fn at_opening(text: &str, at: usize) -> bool {
    char_before(text, at).is_none_or(opens_path)
}

/// Punctuation that ends a sentence rather than a filename.
const TRAILING: [char; 12] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\''];

/// `path` and the line its locator names: `:12`, `:12:5`, `:L12`, `#L12`, or a
/// range read as its first line.
pub fn split_locator(raw: &str) -> (&str, Option<u32>) {
    static LOCATOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?::L?([0-9]+)(?:-L?[0-9]+)?(?::[0-9]+)?|#L([0-9]+)(?:-L?[0-9]+)?)$").expect("a line locator")
    });
    let Some(found) = LOCATOR.captures(raw) else {
        return (raw, None);
    };
    let line = found
        .get(1)
        .or(found.get(2))
        .map(|n| n.as_str().parse().unwrap_or(u32::MAX));
    (&raw[..raw.len() - found[0].len()], line)
}

/// Whether `path` is an absolute path worth offering to open: two segments, so
/// `/compact` stays a slash command, and no `//`, which is what is left of a
/// URL after its scheme.
pub fn is_file_path(path: &str) -> bool {
    path.starts_with('/') && !path.contains("//") && path.split('/').filter(|part| !part.is_empty()).count() >= 2
}

/// Whether a path's first segment names a host rather than a directory.
fn names_a_host(segment: &str) -> bool {
    static HOST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i-u)^(?:localhost|[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,24}|[0-9]{1,3}(?:\.[0-9]{1,3}){3})$|:[0-9]+$",
        )
        .expect("a host")
    });
    HOST.is_match(segment)
}

/// Whether `path` is a relative path worth resolving against a working
/// directory. It announces nothing the way a leading slash does, so it has to
/// end in a filename whose extension opens with a letter: that is what keeps
/// `and/or`, `24/7` and `3.5/5.0` out.
pub fn is_relative_path(path: &str) -> bool {
    static NAMES_FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.[A-Za-z][A-Za-z0-9]{0,9}$").expect("a file name"));

    let Some((first, rest)) = path.split_once('/') else {
        return false;
    };
    // `@scope/pkg` is a package, and `~/x` and `$HOME/x` are anchored elsewhere.
    !first.is_empty()
        && !rest.split('/').any(str::is_empty)
        && !first.starts_with(['@', '~', '$'])
        && !names_a_host(first)
        && NAMES_FILE.is_match(rest)
}

/// The run `from..stop` as a match, its sentence punctuation and then its
/// locator read off. That order, so `(src/a.ts:12)` loses the bracket first.
fn trimmed(text: &str, start: usize, from: usize, stop: usize) -> FilePathMatch {
    let run = text[from..stop].trim_end_matches(TRAILING);
    let (path, line) = split_locator(run);
    FilePathMatch {
        start,
        end: from + run.len(),
        path: path.to_string(),
        line,
    }
}

/// Every relative path in `text`, in order.
pub fn find_relative_paths(text: &str) -> Vec<FilePathMatch> {
    let mut found = Vec::new();
    let mut i = 0;
    // Runs between openers, so `open(src/a.ts)` reads as `open`, then `src/a.ts`.
    while let Some(start) = text[i..].find(|c| !opens_path(c)).map(|n| i + n) {
        let stop = text[start..].find(opens_path).map_or(text.len(), |n| start + n);
        i = stop;
        // Most words are no path, and this runs on every one of them.
        if !text[start..stop].contains('/') {
            continue;
        }
        let run = trimmed(text, start, start, stop);
        // A closer left inside is the far half of `app/[slug]/page.tsx`, and `=`
        // the value half of `--flag=a/b.ts`.
        if is_relative_path(&run.path) && !run.path.contains([')', ']', '}', '=']) {
            found.push(run);
        }
    }
    found
}

/// Every absolute path in `text`, in order.
pub fn find_file_paths(text: &str) -> Vec<FilePathMatch> {
    find_words(text, '/', |start| {
        let stop = word_end(text, start);
        let run = trimmed(text, start, start, stop);
        (is_file_path(&run.path) && !continues_path(text, stop, &run.path)).then_some(run)
    })
}

/// Every `@` mention of a picture or video in an agent's prose. The match keeps
/// the `@`; `path` does not. The extension is the evidence that lets a single
/// bare name through, since `@foo` alone is a handle.
pub fn find_media_mentions(text: &str) -> Vec<FilePathMatch> {
    find_words(text, '@', |start| {
        let run = trimmed(text, start, start + 1, word_end(text, start));
        is_media_mention(&run.path).then_some(run)
    })
}

/// What `read` makes of each `opener` that opens a word, never two over the
/// same characters.
fn find_words(text: &str, opener: char, read: impl Fn(usize) -> Option<FilePathMatch>) -> Vec<FilePathMatch> {
    let mut found = Vec::new();
    let mut past = 0;
    for (at, _) in text.match_indices(opener) {
        if at < past || !at_opening(text, at) {
            continue;
        }
        if let Some(run) = read(at) {
            past = run.end;
            found.push(run);
        }
    }
    found
}

/// Whether what follows an `@` names a picture or video file: absolute, or
/// relative to the agent's working directory.
pub fn is_media_mention(path: &str) -> bool {
    if media_kind(path).is_none() || path.contains("//") {
        return false;
    }
    if path.starts_with('/') {
        return is_file_path(path);
    }
    if path.starts_with(['~', '$', '@']) || path.contains(['(', ')', '[', ']', '{', '}', '=', '<', '>', '"', '\'']) {
        return false;
    }
    match path.split_once('/') {
        Some((first, rest)) => !first.is_empty() && !rest.split('/').any(str::is_empty) && !names_a_host(first),
        None => true,
    }
}

/// Every path in a prompt the reader wrote, absolute or relative, in order and
/// never overlapping: `/tmp/(src/a.ts)` is found by both scans, and a caller
/// slicing by overlapping ranges would write characters twice.
pub fn find_prompt_paths(text: &str) -> Vec<FilePathMatch> {
    first_wins([find_file_paths(text), find_relative_paths(text)].concat())
}

/// [`find_prompt_paths`] and [`find_media_mentions`], for an agent's own prose.
pub fn find_agent_paths(text: &str) -> Vec<FilePathMatch> {
    first_wins([find_prompt_paths(text), find_media_mentions(text)].concat())
}

/// The earliest of overlapping matches, the longer on a tie.
fn first_wins(mut matches: Vec<FilePathMatch>) -> Vec<FilePathMatch> {
    matches.sort_by_key(|m| (m.start, usize::MAX - m.end));
    let mut at = 0;
    matches.retain(|m| {
        let keep = m.start >= at;
        if keep {
            at = m.end;
        }
        keep
    });
    matches
}

/// Whether what follows `stop` looks like the rest of a path a space cut in
/// half. The next word decides where it can: a slash inside it is the rest of
/// this path, one opening it is a path of its own. Past that word, only a match
/// that doesn't already name a file reads on, to the end of the line.
fn continues_path(text: &str, stop: usize, path: &str) -> bool {
    let last = path.split('/').rfind(|part| !part.is_empty()).unwrap_or_default();
    let finished = last.contains('.');

    let mut at = stop;
    while let Some(gap) = text[at..].chars().next()
        && !matches!(gap, '\r' | '\n')
    {
        let from = at + gap.len_utf8();
        at = word_end(text, from);
        let word = &text[from..at];
        if word.starts_with('/') {
            return false;
        }
        if word.contains('/') {
            return true;
        }
        if finished {
            return false;
        }
    }
    false
}

/// `raw` as something that can be opened. A relative path needs the agent's own
/// working directory, and resolves to nothing without one.
pub fn absolute_path(raw: &str, cwd: Option<&str>) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with('/') {
        return Some(raw.to_string());
    }
    let cwd = cwd.filter(|cwd| !cwd.is_empty())?;
    Some(format!(
        "{}/{}",
        cwd.trim_end_matches('/'),
        raw.strip_prefix("./").unwrap_or(raw)
    ))
}

/// `a/./b/../c/` as `a/c`, so a document's `../README.md` opens the tab the
/// tree's own click would.
pub fn normalize_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." => {}
            // Never past the root, which is an absolute path's empty first segment.
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
            }
            part => out.push(part),
        }
    }
    let joined = out.join("/");
    match joined.trim_end_matches('/') {
        "" => "/".to_string(),
        trimmed => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests;
