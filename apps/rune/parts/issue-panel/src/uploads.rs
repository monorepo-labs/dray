//! Finds Linear's uploads in a description, so they are drawn and not linked.
//!
//! Linear writes both into the markdown, an image as `![](…)` and a file as
//! `[name](…)`, at an address that answers only with the reader's key. React
//! swaps the two elements as it renders. Rune's markdown can swap an image
//! alone, so each upload is rewritten as one whose address is its place in a list.

use ui_markdown::markdown::{Block, parse};

/// An upload named in a description.
#[derive(Clone, Debug, PartialEq)]
pub struct Upload {
    pub url: String,
    pub name: String,
    pub picture: bool,
}

const SCHEME: &str = "dray-upload:";

/// Which upload a rewritten image stands for.
pub fn index_of(src: &str) -> Option<usize> {
    src.strip_prefix(SCHEME)?.parse().ok()
}

/// Whether `url` is one of Linear's uploads. By the whole host, as Rust's
/// `is_upload` has it: `uploads.linear.app.evil.test` passes a prefix test.
fn is_upload(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    let port = if scheme.eq_ignore_ascii_case("https") {
        ":443"
    } else {
        ":80"
    };
    host.strip_suffix(port).unwrap_or(&host) == "uploads.linear.app"
}

/// `source` with its uploads swapped for images to be drawn over, and the list.
pub fn rewrite(source: &str) -> (String, Vec<Upload>) {
    let mut out = String::with_capacity(source.len());
    let mut found = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut prose = String::new();
    for line in source.split_inclusive('\n') {
        let mark = line.trim_start_matches([' ', '\t', '>']);
        let first = mark.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = first.map_or(0, |c| mark.chars().take_while(|m| *m == c).count());
        match fence {
            Some((c, n)) => {
                out.push_str(line);
                if first == Some(c) && run >= n && mark[run..].trim().is_empty() {
                    fence = None;
                }
            }
            // A backtick fence's own line holds no other backtick, or it is code in a sentence.
            None if run >= 3 && !(first == Some('`') && mark[run..].contains('`')) => {
                swap(&prose, &mut out, &mut found);
                prose.clear();
                out.push_str(line);
                fence = first.map(|c| (c, run));
            }
            None => prose.push_str(line),
        }
    }
    swap(&prose, &mut out, &mut found);
    (out, found)
}

fn swap(prose: &str, out: &mut String, found: &mut Vec<Upload>) {
    let mut at = 0;
    while let Some(c) = prose[at..].chars().next() {
        let rest = &prose[at..];
        let mut keep = c.len_utf8();
        match c {
            '\\' => keep += rest[1..].chars().next().map_or(0, char::len_utf8),
            '`' => {
                let run = rest.bytes().take_while(|b| *b == b'`').count();
                keep = code_end(rest, run).unwrap_or(run);
            }
            '!' if rest[1..].starts_with('[') => match link(&rest[1..]) {
                Some((alt, url, len)) if is_upload(&url) => {
                    push(out, found, url, plain(alt).unwrap_or_else(|| alt.to_string()), true);
                    at += 1 + len;
                    continue;
                }
                // The `[` after it is an image's, never a link's.
                _ => keep = 2,
            },
            '[' => {
                if let Some((label, url, len)) = link(rest).filter(|(_, url, _)| is_upload(url)) {
                    // Named by its text, which holds the file's name; by its address
                    // where that is more than text.
                    let name = plain(label).unwrap_or_else(|| url.clone());
                    push(out, found, url, name, false);
                    at += len;
                    continue;
                }
            }
            '<' => {
                let end = rest.find(['>', ' ', '\n']).filter(|e| rest[*e..].starts_with('>'));
                if let Some(url) = end.map(|e| &rest[1..e]).filter(|url| is_upload(url)) {
                    push(out, found, url.into(), url.into(), false);
                    at += url.len() + 2;
                    continue;
                }
            }
            'h' | 'H' if opens_word(&prose[..at]) => {
                if let Some(url) = bare(rest).filter(|url| is_upload(url)) {
                    push(out, found, url.into(), url.into(), false);
                    at += url.len();
                    continue;
                }
            }
            _ => {}
        }
        out.push_str(&rest[..keep]);
        at += keep;
    }
}

fn push(out: &mut String, found: &mut Vec<Upload>, url: String, name: String, picture: bool) {
    let n = found.len();
    out.push_str(&format!("![{n}]({SCHEME}{n})"));
    found.push(Upload { url, name, picture });
}

/// Where the code span opened by `run` backticks ends.
fn code_end(rest: &str, run: usize) -> Option<usize> {
    let mut at = run;
    while let Some(next) = rest[at..].find('`') {
        let start = at + next;
        let len = rest[start..].bytes().take_while(|b| *b == b'`').count();
        // A blank line ends the paragraph, and with it the span.
        if rest[at..start].contains("\n\n") {
            return None;
        }
        at = start + len;
        if len == run {
            return Some(at);
        }
    }
    None
}

/// `[label](address "title")` at the start of `s`: its label, address and length.
fn link(s: &str) -> Option<(&str, String, usize)> {
    let mut depth = 0;
    let mut chars = s.char_indices();
    let close = loop {
        let (i, c) = chars.next()?;
        match c {
            '\\' => drop(chars.next()),
            '[' => depth += 1,
            ']' if depth == 1 => break i,
            ']' => depth -= 1,
            _ => {}
        }
    };
    let inner = s[close + 1..].strip_prefix('(')?;
    let from = close + 2 + (inner.len() - inner.trim_start().len());
    let (url, mut at) = match s[from..].strip_prefix('<') {
        Some(angled) => {
            let end = angled.find(['>', '\n']).filter(|e| angled[*e..].starts_with('>'))?;
            (&angled[..end], from + end + 2)
        }
        None => {
            let mut depth = 0;
            let end = s[from..].find(|c: char| {
                depth += (c == '(') as i32 - (c == ')') as i32;
                depth < 0 || c.is_whitespace()
            })?;
            (&s[from..from + end], from + end)
        }
    };
    let tail = s[at..].trim_start();
    at = s.len() - tail.len();
    let quote = tail.chars().next().filter(|c| matches!(c, '"' | '\'' | '('));
    if let Some(q) = quote {
        let end = if q == '(' { ')' } else { q };
        at += 1 + tail[1..].find(end)? + 1;
        at = s.len() - s[at..].trim_start().len();
    }
    s[at..]
        .starts_with(')')
        .then(|| (&s[1..close], url.to_string(), at + 1))
}

/// Text as it reads, or `None` where it is marked up.
fn plain(label: &str) -> Option<String> {
    // Rune takes `\[` for math, so what is escaped goes past it as another letter.
    const HIDDEN: u32 = 0xE000;
    let mut hidden = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.next_if(|next| c == '\\' && next.is_ascii_punctuation()) {
            Some(next) => hidden.extend(char::from_u32(HIDDEN + next as u32)),
            None => hidden.push(c),
        }
    }
    let shown = |c: char| match (c as u32).checked_sub(HIDDEN) {
        Some(ascii @ 0..128) => ascii as u8 as char,
        _ => c,
    };
    // Behind a word, so a leading `1.` or `#` is not taken for a list or a heading.
    match parse(&format!("x {hidden}")).as_slice() {
        [Block::Para(inline)] if inline.spans.is_empty() && inline.links.is_empty() => {
            Some(inline.text.get(2..).unwrap_or_default().chars().map(shown).collect())
        }
        _ => None,
    }
}

fn opens_word(before: &str) -> bool {
    before
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '('))
}

/// A bare address at the start of `s`, less the punctuation a sentence puts after one.
fn bare(s: &str) -> Option<&str> {
    let starts = |scheme: &str| s.get(..scheme.len()).is_some_and(|h| h.eq_ignore_ascii_case(scheme));
    if !starts("https://") && !starts("http://") {
        return None;
    }
    let end = s.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(s.len());
    let mut url = &s[..end];
    loop {
        let open = url.matches('(').count();
        let cut = match url.chars().next_back() {
            Some('?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"' | ';') => true,
            Some(')') => url.matches(')').count() > open,
            _ => false,
        };
        if !cut {
            return Some(url);
        }
        url = &url[..url.len() - 1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &str = "https://uploads.linear.app/a/b.png";

    fn one(source: &str) -> Upload {
        let (_, found) = rewrite(source);
        assert_eq!(found.len(), 1, "{source}");
        found.into_iter().next().unwrap()
    }

    #[test]
    fn a_picture_and_a_file_are_told_apart() {
        let (out, found) = rewrite(&format!("See ![the panel]({PNG}) and\n\n[crash.log]({PNG} \"x\")."));
        assert_eq!(out, "See ![0](dray-upload:0) and\n\n![1](dray-upload:1).");
        assert_eq!((found[0].name.as_str(), found[0].picture), ("the panel", true));
        assert_eq!((found[1].name.as_str(), found[1].picture), ("crash.log", false));
        assert_eq!(index_of("dray-upload:1"), Some(1));
        assert_eq!(index_of("https://x/1"), None);
    }

    #[test]
    fn only_linears_own_host_counts() {
        for other in [
            "https://uploads.linear.app.evil.test/a",
            "https://evil.test/uploads.linear.app",
            "https://uploads.linear.app@evil.test/a",
            "https://uploads.linear.app:8443/a",
            "/uploads.linear.app/a",
        ] {
            let source = format!("![a]({other}) [b]({other}) {other}");
            assert_eq!(rewrite(&source), (source.clone(), vec![]), "{other}");
        }
    }

    #[test]
    fn code_is_left_as_written() {
        for source in [
            format!("`![a]({PNG})`"),
            format!("``[a`]({PNG})``"),
            format!("```md\n![a]({PNG})\n```\n"),
            format!("~~~\n[a]({PNG})\n~~~"),
            format!("\\[a]({PNG}").replace("https", "x"),
        ] {
            assert_eq!(rewrite(&source).0, source);
        }
        // The fence closed, so what follows is prose again.
        assert_eq!(one(&format!("```\ncode\n```\n![a]({PNG})")).name, "a");
    }

    #[test]
    fn a_file_is_named_by_its_text_or_else_its_address() {
        assert_eq!(
            one(&format!("[my \\[new\\] file.pdf]({PNG})")).name,
            "my [new] file.pdf"
        );
        assert_eq!(one(&format!("[1. notes.txt]({PNG})")).name, "1. notes.txt");
        assert_eq!(one(&format!("[**bold**]({PNG})")).name, PNG);
        assert_eq!(one(&format!("Look at {PNG}.")).name, PNG);
        assert_eq!(one(&format!("<{PNG}>")).name, PNG);
    }

    #[test]
    fn an_unclosed_link_is_text() {
        for source in ["[a](https://uploads.linear.app/a", "![a", "[", "a ` b", "\\"] {
            assert_eq!(
                rewrite(source).0.contains("dray-upload"),
                source.contains("(http"),
                "{source}"
            );
        }
    }
}
