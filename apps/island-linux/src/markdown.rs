//! A message's markdown: its blocks and the runs inside one, as the Mac
//! island and the iOS app read them (`Markdown.swift`), which leans on
//! Foundation for the runs. Keep the two in step.

use gpui::SharedString;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Prose(String),
    Heading(usize, String),
    Quote(String),
    Rule,
    Code(String),
    List(Vec<Item>),
    /// Cells by row, the first being the header.
    Table(Vec<Vec<String>>),
    /// A line holding one image and nothing else; an image inside a sentence stays text.
    Image(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub marker: String,
    pub text: String,
    pub indent: usize,
}

static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^!\[[^\]]*\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)$"#).unwrap());
static DELIMITER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$").unwrap());

/// `| a | b |` → ["a", "b"]; `\|` is a pipe inside a cell, not a border.
fn cells(line: &str) -> Vec<String> {
    let line = line.replace("\\|", "\0");
    let line = line.strip_prefix('|').unwrap_or(&line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|').map(|c| c.replace('\0', "|").trim().to_string()).collect()
}

fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// What follows a marker and its spaces: `# x`, `- x`, `1. x`.
fn after_space(rest: &str) -> Option<&str> {
    let text = rest.trim_start_matches(blank);
    (text.len() < rest.len() && !text.is_empty()).then_some(text)
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&level).then(|| after_space(&line[level..]).map(|t| (level, t))).flatten()
}

fn bullet(line: &str) -> Option<&str> {
    after_space(line.strip_prefix(['-', '*', '+'])?)
}

fn numbered(line: &str) -> Option<(&str, &str)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix(['.', ')'])?;
    (digits > 0).then(|| after_space(rest).map(|t| (&line[..digits], t))).flatten()
}

fn is_rule(line: &str) -> bool {
    line.len() >= 3 && ["-", "*", "_"].iter().any(|c| line.trim_start_matches(c).is_empty())
}

/// The block being gathered, ended by a line that is not of it.
#[derive(Default)]
struct Open<'a> {
    prose: Vec<&'a str>,
    list: Vec<Item>,
    quote: Vec<&'a str>,
    table: Vec<Vec<String>>,
    /// Set once the header's delimiter is skipped, so a data row of dashes stays a row.
    delimited: bool,
}

impl Open<'_> {
    fn flush(&mut self, out: &mut Vec<Block>) {
        let open = std::mem::take(self);
        let prose = open.prose.join("\n");
        let prose = prose.trim_matches('\n');
        if !prose.is_empty() {
            out.push(Block::Prose(prose.to_string()));
        }
        if !open.list.is_empty() {
            out.push(Block::List(open.list));
        }
        if !open.quote.is_empty() {
            out.push(Block::Quote(open.quote.join("\n")));
        }
        if !open.table.is_empty() {
            out.push(Block::Table(open.table));
        }
    }
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open = Open::default();
    let mut code: Option<Vec<&str>> = None;
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    for (i, line) in lines.iter().copied().enumerate() {
        let trimmed = line.trim_matches(blank);
        if trimmed.starts_with("```") {
            match code.take() {
                Some(lines) => out.push(Block::Code(lines.join("\n"))),
                None => {
                    open.flush(&mut out);
                    code = Some(Vec::new());
                }
            }
            continue;
        }
        if let Some(code) = &mut code {
            code.push(line);
            continue;
        }
        // A table opens only on a header with its delimiter line under it, so
        // prose that happens to start with a pipe stays prose.
        let delimiter = |l: &str| DELIMITER.is_match(l.trim_matches(blank));
        if trimmed.starts_with('|') && (!open.table.is_empty() || lines.get(i + 1).is_some_and(|l| delimiter(l))) {
            if open.table.is_empty() {
                open.flush(&mut out);
            }
            if open.table.len() == 1 && !open.delimited && delimiter(trimmed) {
                open.delimited = true;
            } else {
                open.table.push(cells(trimmed));
            }
            continue;
        }
        if !open.table.is_empty() {
            open.flush(&mut out);
        }
        let indent = line.bytes().take_while(|b| *b == b' ').count() / 2;
        let item = bullet(trimmed).map(|t| ("•".to_string(), t)).or_else(|| numbered(trimmed).map(|(n, t)| (format!("{n}."), t)));
        if let Some(m) = trimmed.starts_with("![").then(|| IMAGE.captures(trimmed)).flatten() {
            open.flush(&mut out);
            out.push(Block::Image(m[1].to_string()));
        } else if let Some((level, text)) = heading(trimmed) {
            open.flush(&mut out);
            out.push(Block::Heading(level, text.to_string()));
        } else if let Some((marker, text)) = item {
            if !open.prose.is_empty() || !open.quote.is_empty() {
                open.flush(&mut out);
            }
            open.list.push(Item { marker, text: text.to_string(), indent });
        } else if let Some(rest) = trimmed.strip_prefix('>') {
            if !open.prose.is_empty() || !open.list.is_empty() {
                open.flush(&mut out);
            }
            open.quote.push(rest.strip_prefix(blank).unwrap_or(rest));
        } else if is_rule(trimmed) {
            open.flush(&mut out);
            out.push(Block::Rule);
        } else if trimmed.is_empty() {
            open.flush(&mut out);
        } else if indent > 0 && let Some(item) = open.list.last_mut() {
            // A wrapped list item's continuation.
            item.text.push(' ');
            item.text.push_str(trimmed);
        } else {
            if !open.list.is_empty() || !open.quote.is_empty() {
                open.flush(&mut out);
            }
            open.prose.push(line);
        }
    }
    // An unclosed fence still shows what it holds.
    if let Some(code) = code.filter(|c| !c.is_empty()) {
        out.push(Block::Code(code.join("\n")));
    }
    open.flush(&mut out);
    out
}

/// How a run of a line is set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Set {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

/// One block's text with its marks read out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    pub text: SharedString,
    pub runs: Vec<(Range<usize>, Set)>,
    pub links: Vec<(Range<usize>, SharedString)>,
}

/// A stretch of text, or a run of `*`, `_` or `~` still looking for its pair.
#[derive(Default)]
struct Node {
    text: String,
    set: Set,
    link: Option<usize>,
    mark: Option<Mark>,
}

struct Mark {
    c: char,
    left: usize,
    opens: bool,
    closes: bool,
}

/// Bold, italics, strikes, code spans and links inside one block.
pub fn inline(s: &str) -> Inline {
    let mut urls = Vec::new();
    let nodes = read(s, &mut urls);
    let mut out = Inline::default();
    let mut text = String::new();
    for node in nodes {
        let start = text.len();
        text.push_str(&node.text);
        if let Some(m) = &node.mark {
            text.extend(std::iter::repeat_n(m.c, m.left));
        }
        let range = start..text.len();
        if range.is_empty() {
            continue;
        }
        if node.set != Set::default() {
            match out.runs.last_mut() {
                Some((r, set)) if *set == node.set && r.end == range.start => r.end = range.end,
                _ => out.runs.push((range.clone(), node.set)),
            }
        }
        if let Some(n) = node.link {
            let url: &SharedString = &urls[n];
            match out.links.last_mut() {
                Some((r, held)) if held == url && r.end == range.start => r.end = range.end,
                _ => out.links.push((range, url.clone())),
            }
        }
    }
    out.text = text.into();
    out
}

fn read(s: &str, urls: &mut Vec<SharedString>) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut plain = String::new();
    let mut at = 0;
    fn put(nodes: &mut Vec<Node>, plain: &mut String) {
        if !plain.is_empty() {
            nodes.push(Node { text: std::mem::take(plain), ..Default::default() });
        }
    }
    while let Some(c) = s[at..].chars().next() {
        let rest = &s[at..];
        let before = s[..at].chars().next_back();
        match c {
            '\\' if rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) => {
                plain.push_str(&rest[1..2]);
                at += 2;
            }
            '`' => {
                let ticks = rest.len() - rest.trim_start_matches('`').len();
                match code_end(&rest[ticks..], ticks) {
                    Some(end) => {
                        put(&mut nodes, &mut plain);
                        let code = &rest[ticks..ticks + end];
                        let padded = code.len() > 2 && code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty();
                        let code = if padded { &code[1..code.len() - 1] } else { code };
                        nodes.push(Node { text: code.replace('\n', " "), set: Set { code: true, ..Default::default() }, ..Default::default() });
                        at += 2 * ticks + end;
                    }
                    None => {
                        plain.push_str(&rest[..ticks]);
                        at += ticks;
                    }
                }
            }
            '[' | '!' if let Some((label, url, len)) = link(rest) => {
                put(&mut nodes, &mut plain);
                // An image inside a sentence is its description alone.
                let n = (c == '[').then(|| {
                    urls.push(url.to_string().into());
                    urls.len() - 1
                });
                nodes.extend(read(label, urls).into_iter().map(|mut node| {
                    node.link = node.link.or(n);
                    // Its marks have already found their pairs, or never will.
                    if let Some(m) = node.mark.take() {
                        node.text.extend(std::iter::repeat_n(m.c, m.left));
                    }
                    node
                }));
                at += len;
            }
            '*' | '_' | '~' => {
                let count = rest.len() - rest.trim_start_matches(c).len();
                let after = rest[count..].chars().next();
                let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
                let mark = |c: Option<char>| c.is_some_and(|c| c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_whitespace() && !c.is_ascii()));
                let left = !space(after) && (!mark(after) || space(before) || mark(before));
                let right = !space(before) && (!mark(before) || space(after) || mark(after));
                let (opens, closes) = if c == '_' { (left && (!right || mark(before)), right && (!left || mark(after))) } else { (left, right) };
                put(&mut nodes, &mut plain);
                nodes.push(Node { mark: Some(Mark { c, left: count, opens, closes }), ..Default::default() });
                at += count;
            }
            'h' | 'w' | '<' if let Some((url, len)) = bare_url(rest, before) => {
                put(&mut nodes, &mut plain);
                urls.push(if url.starts_with("www.") { format!("http://{url}").into() } else { url.to_string().into() });
                nodes.push(Node { text: url.to_string(), link: Some(urls.len() - 1), ..Default::default() });
                at += len;
            }
            '&' if let Some((c, len)) = entity(rest) => {
                plain.push(c);
                at += len;
            }
            _ => {
                plain.push(c);
                at += c.len_utf8();
            }
        }
    }
    put(&mut nodes, &mut plain);
    pair(&mut nodes);
    nodes
}

/// Where a code span opened by `ticks` backticks ends: the next run of just as many.
fn code_end(s: &str, ticks: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(i) = s[at..].find('`') {
        let start = at + i;
        let run = s[start..].len() - s[start..].trim_start_matches('`').len();
        if run == ticks {
            return Some(start);
        }
        at = start + run;
    }
    None
}

/// `[label](url "title")`, or an image's, as its label, its URL and its length.
fn link(s: &str) -> Option<(&str, &str, usize)> {
    let lead = if s.starts_with("![") { 2 } else { usize::from(s.starts_with('[')) };
    if lead == 0 {
        return None;
    }
    let (mut depth, mut at, bytes) = (1, lead, s.as_bytes());
    while depth > 0 {
        match bytes.get(at)? {
            b'\\' => at += 1,
            b'[' => depth += 1,
            b']' => depth -= 1,
            b'`' => {
                let ticks = s[at..].len() - s[at..].trim_start_matches('`').len();
                at += ticks - 1 + code_end(&s[at + ticks..], ticks).map_or(0, |end| end + ticks);
            }
            _ => {}
        }
        at += 1;
    }
    let label = s.get(lead..at - 1)?;
    let to = s.get(at..)?.strip_prefix('(')?;
    let inner = to.trim_start();
    let (url, tail) = if let Some(rest) = inner.strip_prefix('<') {
        let end = rest.find(['>', '\n']).filter(|i| rest[*i..].starts_with('>'))?;
        (&rest[..end], &rest[end + 1..])
    } else {
        let mut depth = 0;
        let end = inner.find(|c: char| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            depth < 0 || c.is_whitespace()
        })?;
        inner.split_at(end)
    };
    let mut tail = tail.trim_start();
    if let Some(q) = tail.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        tail = tail[1..].split_once(q)?.1.trim_start();
    }
    let tail = tail.strip_prefix(')')?;
    Some((label, url, s.len() - tail.len()))
}

/// A URL written out, or one in `<…>`, and the length it takes up.
fn bare_url(s: &str, before: Option<char>) -> Option<(&str, usize)> {
    let web = |s: &str| s.starts_with("http://") || s.starts_with("https://");
    if let Some(inner) = s.strip_prefix('<') {
        let url = &inner[..inner.find(['>', ' ', '\n']).filter(|i| inner[*i..].starts_with('>'))?];
        return (web(url) || url.starts_with("mailto:")).then_some((url, url.len() + 2));
    }
    if before.is_some_and(char::is_alphanumeric) || !(web(s) || s.starts_with("www.")) {
        return None;
    }
    let mut url = &s[..s.find(|c: char| c.is_whitespace() || c == '<' || c == '`').unwrap_or(s.len())];
    loop {
        let shorter = url.trim_end_matches(['?', '!', '.', ',', ':', ';', '*', '_', '~', '\'', '"']);
        // A bracket closing one opened before the URL is the sentence's.
        let shorter = match shorter.strip_suffix(')') {
            Some(cut) if shorter.matches(')').count() > shorter.matches('(').count() => cut,
            _ => shorter,
        };
        if shorter.len() == url.len() {
            break;
        }
        url = shorter;
    }
    (url.split("//").last().is_some_and(|host| host.contains(|c: char| c.is_alphanumeric()))).then_some((url, url.len()))
}

fn entity(s: &str) -> Option<(char, usize)> {
    [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&#39;", '\''), ("&nbsp;", '\u{a0}')]
        .into_iter()
        .find(|(name, _)| s.starts_with(name))
        .map(|(name, c)| (c, name.len()))
}

/// CommonMark's emphasis: each closing run takes the nearest open one of its
/// kind, two marks for bold and one for italics.
fn pair(nodes: &mut [Node]) {
    for close in 0..nodes.len() {
        while let Some(m) = nodes[close].mark.as_ref().filter(|m| m.closes && m.left > 0) {
            let (c, left, both) = (m.c, m.left, m.opens);
            let open = nodes[..close].iter().rposition(|n| {
                n.mark.as_ref().is_some_and(|o| {
                    o.c == c
                        && o.opens
                        && o.left > 0
                        && if c == '~' {
                            o.left == left && left <= 2
                        } else {
                            !((both || o.closes) && (o.left + left).is_multiple_of(3) && !(o.left.is_multiple_of(3) && left.is_multiple_of(3)))
                        }
                })
            });
            let Some(open) = open else { break };
            let take = if c == '~' { left } else { left.min(nodes[open].mark.as_ref().map_or(1, |o| o.left)).min(2) };
            for node in &mut nodes[open + 1..close] {
                match (c, take) {
                    ('~', _) => node.set.strike = true,
                    (_, 2) => node.set.bold = true,
                    _ => node.set.italic = true,
                }
                // A run between the two can no longer pair across them.
                if let Some(m) = &mut node.mark {
                    (m.opens, m.closes) = (false, false);
                }
            }
            for end in [open, close] {
                if let Some(m) = &mut nodes[end].mark {
                    m.left -= take;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_splits_into_the_blocks_the_mac_draws() {
        let text = "Intro\nstill it\n\n## Next\n- one\n  goes on\n  - two\n1) three\n> said\n> more\n---\n```rust\nfn a() {}\n\n```\n![shot](/tmp/a.png)\n| a | b\\|c |\n|---|:-:|\n| --- | 2 |\nend";
        let item = |marker: &str, text: &str, indent| Item { marker: marker.into(), text: text.into(), indent };
        assert_eq!(
            blocks(text),
            [
                Block::Prose("Intro\nstill it".into()),
                Block::Heading(2, "Next".into()),
                Block::List(vec![item("•", "one goes on", 0), item("•", "two", 1), item("1.", "three", 0)]),
                Block::Quote("said\nmore".into()),
                Block::Rule,
                Block::Code("fn a() {}\n".into()),
                Block::Image("/tmp/a.png".into()),
                Block::Table(vec![vec!["a".into(), "b|c".into()], vec!["---".into(), "2".into()]]),
                Block::Prose("end".into()),
            ]
        );
    }

    #[test]
    fn half_written_blocks_still_show() {
        assert_eq!(blocks("```\nlet a"), [Block::Code("let a".into())]);
        assert_eq!(blocks("```"), []);
        // A pipe with no delimiter line under it is a sentence.
        assert_eq!(blocks("| maybe | a table"), [Block::Prose("| maybe | a table".into())]);
        assert_eq!(blocks("#hash and -dash"), [Block::Prose("#hash and -dash".into())]);
    }

    fn marks(s: &str) -> (String, Vec<(String, &'static str)>) {
        let i = inline(s);
        let name = |set: Set| match set {
            Set { bold: true, italic: true, .. } => "both",
            Set { bold: true, .. } => "bold",
            Set { italic: true, .. } => "italic",
            Set { strike: true, .. } => "strike",
            _ => "code",
        };
        (i.text.to_string(), i.runs.iter().map(|(r, set)| (i.text[r.clone()].to_string(), name(*set))).collect())
    }

    #[test]
    fn emphasis_pairs_as_commonmark_pairs_it() {
        let own = |list: &[(&str, &'static str)]| list.iter().map(|(t, n)| (t.to_string(), *n)).collect::<Vec<_>>();
        assert_eq!(marks("a **b** *c* `d*` ~~e~~"), ("a b c d* e".into(), own(&[("b", "bold"), ("c", "italic"), ("d*", "code"), ("e", "strike")])));
        assert_eq!(marks("***x***"), ("x".into(), own(&[("x", "both")])));
        assert_eq!(marks("snake_case_name and 2 * 3 * 4"), ("snake_case_name and 2 * 3 * 4".into(), vec![]));
        assert_eq!(marks(r"\*not\* **open"), ("*not* **open".into(), vec![]));
        assert_eq!(marks("``a ` b``"), ("a ` b".into(), own(&[("a ` b", "code")])));
        assert_eq!(marks("**é «ok»**"), ("é «ok»".into(), own(&[("é «ok»", "bold")])));
    }

    #[test]
    fn links_keep_their_words_and_their_address() {
        let i = inline("see [the **docs**](https://a.b/c_(d) \"t\"), https://x.y/z?q=1. (www.k.dev) ![alt](p.png)");
        assert_eq!(i.text, "see the docs, https://x.y/z?q=1. (www.k.dev) alt");
        let links: Vec<_> = i.links.iter().map(|(r, u)| (&i.text[r.clone()], u.as_ref())).collect();
        assert_eq!(links, [("the docs", "https://a.b/c_(d)"), ("https://x.y/z?q=1", "https://x.y/z?q=1"), ("www.k.dev", "http://www.k.dev")]);
        assert_eq!(inline("[ ] todo [x](").text, "[ ] todo [x](");
        assert_eq!(inline("&lt;b&gt; & http://").text, "<b> & http://");
    }
}
