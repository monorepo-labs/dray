//! Closes markdown that is still streaming, so half a `**bold` draws as bold rather than as two stars.
//!
//! A port of the npm package `remend` 1.5.0 with its default options. Every index is a byte offset; the marks it
//! looks for are all ASCII, so a multi-byte character is only ever passed over whole.

use std::borrow::Cow;
use std::cell::LazyCell;
use std::cmp::Reverse;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

const INCOMPLETE_LINK: &str = "](streamdown:incomplete-link)";
const INCOMPLETE_IMAGE: &str = "](streamdown:incomplete-image)";

/// Mending one link can shorten the text and uncover another.
const MAX_LINK_PASSES: usize = 32;
/// Past this many open runs, or a run this long, the text is not emphasis worth guessing at.
const MAX_OPEN_RUNS: usize = 4;
const MAX_CLOSER_LEN: usize = 16;
/// Runs matched over a whole search, which bounds the time a hostile paragraph can take.
const MATCH_BUDGET: usize = 250_000;

/// Completes whatever markdown `text` leaves unfinished at its end: emphasis, code, links, images, tags and math.
pub fn remend(text: &str) -> String {
    let text = drop_single_trailing_space(text);
    let doc = Doc::new(text);
    if !doc.ends_with_live_backslash() {
        return mend(doc);
    }
    // It would escape the first mark added after it, so it goes through as an escaped backslash.
    let escaped = format!("{text}\\");
    let mended = mend(Doc::new(escaped.as_str()));
    if mended == escaped { text.to_owned() } else { mended }
}

fn mend(doc: Doc) -> String {
    type Step = fn(&Doc) -> Option<String>;
    let first: [Step; 5] = [
        escape_single_tildes,
        escape_list_comparisons,
        drop_open_tag,
        break_setext_underline,
        close_links,
    ];
    let doc = first.iter().fold(doc, Doc::apply);
    if ends_with_placeholder(&doc.text) {
        return doc.text.into_owned();
    }
    let last: [Step; 3] = [close_emphasis, close_code_span, close_block_math];
    let doc = last.iter().fold(doc, Doc::apply);
    drop_single_trailing_space(&doc.text).to_owned()
}

/// Two trailing spaces are a line break, one is only the gap before the next word.
fn drop_single_trailing_space(text: &str) -> &str {
    text.strip_suffix(' ')
        .filter(|rest| !rest.ends_with(' '))
        .unwrap_or(text)
}

/// JavaScript's `\s`, which differs from `char::is_whitespace` on two characters.
fn is_space(c: char) -> bool {
    c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{85}')
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `char::is_alphanumeric` also takes combining marks, which are neither letters nor numbers here.
fn is_letter_or_number(c: char) -> bool {
    static CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").unwrap());
    if c.is_ascii() {
        c.is_ascii_alphanumeric()
    } else {
        CLASS.is_match(c.encode_utf8(&mut [0; 4]))
    }
}

fn is_punctuation(c: char) -> bool {
    static CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{P}\p{S}]").unwrap());
    if c.is_ascii() {
        c.is_ascii_punctuation()
    } else {
        CLASS.is_match(c.encode_utf8(&mut [0; 4]))
    }
}

/// Whitespace or a character that only ever marks, so nothing a reader would see as content.
fn is_filler(c: char) -> bool {
    matches!(c, '_' | '~' | '*' | '`') || is_space(c)
}

fn is_escaped(bytes: &[u8], at: usize) -> bool {
    count_back(bytes, at, b'\\') % 2 == 1
}

/// How many `byte`s stand in a row right before `end`.
fn count_back(bytes: &[u8], end: usize, byte: u8) -> usize {
    bytes[..end].iter().rev().take_while(|&&b| b == byte).count()
}

/// The end of the row of `byte`s starting at `from`, never past `end`.
fn skip(bytes: &[u8], from: usize, end: usize, byte: u8) -> usize {
    (from..end).find(|&i| bytes[i] != byte).unwrap_or(from.max(end))
}

fn starts_tag(bytes: &[u8], at: usize) -> bool {
    bytes[at] == b'<' && bytes.get(at + 1).is_some_and(|&b| b.is_ascii_alphabetic() || b == b'/')
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The lines from the line start `from` on, without their `\n`.
fn lines(text: &str, from: usize) -> impl Iterator<Item = Range<usize>> {
    let mut start = from;
    text[from..].split_inclusive('\n').map(move |line| {
        let range = start..start + line.strip_suffix('\n').unwrap_or(line).len();
        start += line.len();
        range
    })
}

/// The length of a `-`, `*`, `+`, `1.` or `1)` that `bytes` opens with.
fn list_marker_len(bytes: &[u8]) -> Option<usize> {
    let digits = bytes.iter().take(9).take_while(|b| b.is_ascii_digit()).count();
    match bytes.get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => Some(1),
        b'.' | b')' if digits > 0 => Some(digits + 1),
        _ => None,
    }
}

/// The quote and list marks a line opens with.
struct Container {
    content_start: usize,
    list_indent: usize,
    quote_depth: usize,
}

impl Container {
    fn of(bytes: &[u8], line: &Range<usize>) -> Self {
        let (mut at, mut quote_end) = (line.start, line.start);
        let (mut quote_depth, mut in_list) = (0, false);
        loop {
            at = skip(bytes, at, line.end, b' ');
            if bytes.get(at) == Some(&b'>') {
                at += if bytes.get(at + 1) == Some(&b' ') { 2 } else { 1 };
                (quote_end, in_list) = (at, false);
                quote_depth += 1;
                continue;
            }
            let rest = if at < line.end { &bytes[at..] } else { &[] };
            match list_marker_len(rest) {
                Some(len) if rest.get(len) == Some(&b' ') => (at, in_list) = (at + len + 1, true),
                _ => break,
            }
        }
        let list_indent = if in_list { at - quote_end } else { 0 };
        Self {
            content_start: at,
            list_indent,
            quote_depth,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Region {
    Prose,
    Fence,
    Code,
    /// A code span with no closing backticks yet.
    OpenCode,
}

struct Fence {
    marker: u8,
    len: usize,
    list_indent: usize,
    quote_depth: usize,
}

impl Fence {
    /// The fence `line` opens, and where its marker starts.
    fn opened_by(text: &str, line: &Range<usize>) -> Option<(Self, usize)> {
        let bytes = text.as_bytes();
        let end = if text[line.clone()].ends_with('\r') {
            line.end - 1
        } else {
            line.end
        };
        let Container {
            content_start,
            list_indent,
            quote_depth,
        } = Container::of(bytes, &(line.start..end));
        let marker = *bytes[..end].get(content_start).filter(|&&b| b == b'`' || b == b'~')?;
        let info_start = skip(bytes, content_start, end, marker);
        let len = info_start - content_start;
        let info = &text[info_start..end];
        let breaks_info = |c| matches!(c, '\r' | '\u{2028}' | '\u{2029}') || (marker == b'`' && c == '`');
        (len >= 3 && !info.contains(breaks_info)).then_some((
            Self {
                marker,
                len,
                list_indent,
                quote_depth,
            },
            content_start,
        ))
    }

    /// Where the fence's own text starts on `line`, or `None` once the line has left its quote or list.
    fn body_start(&self, bytes: &[u8], line: &Range<usize>) -> Option<usize> {
        let mut at = line.start;
        for _ in 0..self.quote_depth {
            at = skip(bytes, at, line.end, b' ');
            if bytes.get(at) != Some(&b'>') {
                return None;
            }
            at += if bytes.get(at + 1) == Some(&b' ') { 2 } else { 1 };
        }
        let text_start = skip(bytes, at, line.end, b' ');
        let is_blank = matches!(&bytes[text_start..line.end], [] | [b'\r']);
        (is_blank || text_start - at >= self.list_indent).then_some(at)
    }

    fn is_closed_by(&self, body: &[u8]) -> bool {
        let marker_start = skip(body, 0, body.len(), b' ');
        let marker_end = skip(body, marker_start, body.len(), self.marker);
        marker_end - marker_start >= self.len && body[marker_end..].iter().all(|b| matches!(b, b' ' | b'\t' | b'\r'))
    }
}

/// Marks every fenced block, and says whether the last one is still open.
fn mark_fences(text: &str, regions: &mut [Region]) -> bool {
    let bytes = text.as_bytes();
    let mut open: Option<Fence> = None;
    for line in lines(text, 0) {
        let past_newline = bytes.len().min(line.end + 1);
        if let Some(fence) = &open
            && let Some(body) = fence.body_start(bytes, &line)
        {
            if fence.is_closed_by(&bytes[body..line.end]) {
                regions[line].fill(Region::Fence);
                open = None;
            } else {
                regions[line.start..past_newline].fill(Region::Fence);
            }
            continue;
        }
        open = Fence::opened_by(text, &line).map(|(fence, start)| {
            regions[start..past_newline].fill(Region::Fence);
            fence
        });
    }
    open.is_some()
}

#[derive(Clone, Copy)]
struct CodeSpan {
    start: usize,
    ticks: usize,
}

/// Marks every code span outside a fence, and returns the one left open at the end.
fn mark_code_spans(bytes: &[u8], regions: &mut [Region]) -> Option<CodeSpan> {
    let mut open: Option<CodeSpan> = None;
    let mut at = 0;
    while at < bytes.len() {
        let Some(CodeSpan { start, ticks }) = open else {
            let start = next_backtick(bytes, regions, at)?;
            at = skip(bytes, start, bytes.len(), b'`');
            open = Some(CodeSpan {
                start,
                ticks: at - start,
            });
            continue;
        };
        if regions[at] != Region::Prose {
            regions[start..at].fill(Region::OpenCode);
            open = None;
        } else if bytes[at] == b'`' {
            let end = skip(bytes, at, bytes.len(), b'`');
            if end - at == ticks {
                regions[start..end].fill(Region::Code);
                open = None;
            }
            at = end;
            continue;
        } else if bytes[at] == b'\n' && is_blank_line(&bytes[at + 1..]) {
            open = None;
        }
        at += 1;
    }
    let span = open?;
    regions[span.start..].fill(Region::OpenCode);
    Some(span)
}

fn next_backtick(bytes: &[u8], regions: &[Region], from: usize) -> Option<usize> {
    let mut start = from;
    loop {
        let at = start + bytes[start..].iter().position(|&b| b == b'`')?;
        let escaped = at > start && regions[at - 1] == Region::Prose && is_escaped(bytes, at);
        if regions[at] == Region::Prose && !escaped {
            return Some(at);
        }
        start = at + 1;
    }
}

/// Whether `rest` opens with a line of nothing, `\n` included.
fn is_blank_line(rest: &[u8]) -> bool {
    rest.iter().find(|b| !matches!(b, b' ' | b'\t' | b'\r')) == Some(&b'\n')
}

/// Whether what stands at a place could still be continued by the next line.
#[derive(Clone, Copy, PartialEq)]
enum Paragraph {
    None,
    Top,
    Contained,
}

/// Where the last block's text starts. Nothing before it can still be open, so nothing before it is touched.
fn find_last_block(text: &str, regions: &[Region]) -> usize {
    let mut block_start = 0;
    let mut quote_depth = 0;
    let mut after_one_liner = false;
    let mut paragraph = Paragraph::None;
    for line in lines(text, 0) {
        let container = Container::of(text.as_bytes(), &line);
        let content = trim(&text[container.content_start..line.end]);
        let is_last = line.end == text.len();
        if is_last && content.is_empty() {
            break;
        }
        let kind = if container.list_indent > 0 || container.quote_depth > 0 {
            Paragraph::Contained
        } else {
            Paragraph::Top
        };
        let is_empty_item = || {
            list_marker_len(content.as_bytes()) == Some(content.len())
                && match paragraph {
                    Paragraph::None => true,
                    Paragraph::Contained => container.quote_depth == 0 && container.content_start == line.start,
                    Paragraph::Top => false,
                }
        };
        let is_one_liner = is_heading(content) || content.starts_with('|');
        if content.is_empty()
            || regions[container.content_start] == Region::Fence
            || is_thematic_break(trim(&text[line.clone()]))
            || is_thematic_break(content)
            || (!after_one_liner && is_setext_underline(content))
            || (!is_last && is_empty_item())
        {
            block_start = text.len().min(line.end + 1);
            after_one_liner = false;
            paragraph = Paragraph::None;
        } else if after_one_liner
            || is_one_liner
            || container.list_indent > 0
            || container.quote_depth > quote_depth
            || matches!(content, "-\u{200B}" | "--\u{200B}")
        {
            block_start = container.content_start;
            after_one_liner = is_one_liner;
            paragraph = if is_one_liner { Paragraph::None } else { kind };
        } else if paragraph == Paragraph::None {
            paragraph = kind;
        }
        quote_depth = container.quote_depth;
    }
    block_start
}

fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    (1..=6).contains(&(line.len() - rest.len())) && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn is_thematic_break(line: &str) -> bool {
    let Some(&marker) = line.as_bytes().first().filter(|b| matches!(b, b'*' | b'-' | b'_')) else {
        return false;
    };
    line.bytes().all(|b| b == marker || b == b' ' || b == b'\t') && line.bytes().filter(|&b| b == marker).count() >= 3
}

fn is_setext_underline(line: &str) -> bool {
    !line.is_empty() && (line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-'))
}

/// A text with what is code in it, and where its last block starts.
struct Doc<'a> {
    text: Cow<'a, str>,
    regions: Vec<Region>,
    in_fence: bool,
    open_span: Option<CodeSpan>,
    block_start: usize,
}

impl<'a> Doc<'a> {
    fn new(text: impl Into<Cow<'a, str>>) -> Self {
        let text = text.into();
        let mut regions = vec![Region::Prose; text.len()];
        let in_fence = mark_fences(&text, &mut regions);
        let open_span = mark_code_spans(text.as_bytes(), &mut regions);
        let block_start = find_last_block(&text, &regions);
        Self {
            text,
            regions,
            in_fence,
            open_span,
            block_start,
        }
    }

    fn apply(self, step: &fn(&Doc) -> Option<String>) -> Self {
        step(&self).map_or(self, Doc::new)
    }

    fn is_prose(&self, at: usize) -> bool {
        self.regions[at] == Region::Prose
    }

    fn ends_with_live_backslash(&self) -> bool {
        let Some(last) = self.text.len().checked_sub(1) else {
            return false;
        };
        self.text.ends_with('\\')
            && !is_escaped(self.text.as_bytes(), last)
            && self.is_prose(last)
            && !mask_has(&self.math_mask(true), last)
    }

    /// Which bytes sit inside math, or an empty mask where the text has none.
    fn math_mask(&self, single_dollars: bool) -> Vec<bool> {
        #[derive(Clone, Copy, PartialEq)]
        enum Math {
            None,
            Dollar,
            DoubleDollar,
            Paren,
            Bracket,
        }
        if !["$", "\\(", "\\["].iter().any(|opener| self.text.contains(opener)) {
            return Vec::new();
        }
        let bytes = self.text.as_bytes();
        let mut mask = vec![false; bytes.len()];
        let mut math = Math::None;
        let mut at = 0;
        while at < bytes.len() {
            mask[at] = math != Math::None;
            let next = bytes.get(at + 1);
            let (after, len) = match (bytes[at], next, math) {
                _ if !self.is_prose(at) => (math, 1),
                (b'\\', Some(b'$'), _) => (math, 2),
                (b'\\', Some(b'('), Math::None) => (Math::Paren, 2),
                (b'\\', Some(b')'), Math::Paren) => (Math::None, 2),
                (b'\\', Some(b'['), Math::None) => (Math::Bracket, 2),
                (b'\\', Some(b']'), Math::Bracket) => (Math::None, 2),
                (b'$', _, Math::Paren | Math::Bracket) => (math, 1),
                (b'$', Some(b'$'), Math::DoubleDollar) => (Math::None, 2),
                (b'$', Some(b'$'), _) => (Math::DoubleDollar, 2),
                (b'$', _, Math::Dollar) if single_dollars => (Math::None, 1),
                (b'$', _, Math::None) if single_dollars => (Math::Dollar, 1),
                _ => (math, 1),
            };
            math = after;
            if len == 2 {
                mask[at + 1] = math != Math::None;
            }
            at += len;
        }
        mask
    }

    /// Which bytes of the last block are a link's or an image's address.
    fn link_url_mask(&self) -> Vec<bool> {
        let bytes = self.text.as_bytes();
        let from = line_start(&self.text, self.block_start);
        if !self.text[from..].contains("](") {
            return Vec::new();
        }
        let mut mask = vec![false; bytes.len()];
        for line in lines(&self.text, from) {
            let Some(last_paren) = line.clone().rev().find(|&i| bytes[i] == b')' && self.is_prose(i)) else {
                continue;
            };
            let mut in_url = false;
            for i in line.start..=last_paren {
                mask[i] = in_url;
                match bytes[i] {
                    b')' if self.is_prose(i) => in_url = false,
                    b'(' if self.is_prose(i) => in_url = i > 0 && bytes[i - 1] == b']',
                    _ => {}
                }
            }
        }
        mask
    }

    /// Which bytes of the last block sit inside an HTML tag, its `<` left out.
    fn tag_mask(&self) -> Vec<bool> {
        let bytes = self.text.as_bytes();
        let from = line_start(&self.text, self.block_start);
        if !self.text[from..].contains('<') {
            return Vec::new();
        }
        let mut mask = vec![false; bytes.len()];
        let mut in_tag = false;
        for i in from..bytes.len() {
            mask[i] = in_tag && bytes[i] != b'\n';
            match bytes[i] {
                b'\n' => in_tag = false,
                b'>' if self.is_prose(i) => in_tag = false,
                b'<' if self.is_prose(i) => in_tag = starts_tag(bytes, i),
                _ => {}
            }
        }
        mask
    }
}

fn mask_has(mask: &[bool], at: usize) -> bool {
    mask.get(at) == Some(&true)
}

/// Escapes a lone `~` between two word characters (`20~25`), which would otherwise strike text through.
fn escape_single_tildes(doc: &Doc) -> Option<String> {
    /// Tags and bare links, whose tildes are part of an address.
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
        let word = r#"[[^\s\x{FEFF}"'<>`()\[\]]\x{85}]"#;
        let url = format!(r"(?:{word}|\({word}*\))*");
        // Only the parts that need it ignore case: on `word` it takes 100 times as long to build.
        let scheme = r"(?i:(?:^|[^a-z])https?://|(?:^|[\t\n\r (*_\[\]~])www\.)";
        let tag = r"(?i:<[a-z][a-z0-9_-]*)[[\s\x{FEFF}]--\x{85}][^<>\n]*>";
        Regex::new(&format!("{tag}|{scheme}{url}")).unwrap()
    });
    // U+0345 folds to a Greek letter, and the original matches without case.
    let is_word = |c| matches!(c, '_' | '\u{345}') || is_letter_or_number(c);

    let text = &*doc.text;
    let mut tildes = text
        .match_indices('~')
        .filter_map(|(at, _)| {
            let (word, before) = text[..at].char_indices().next_back()?;
            let after = text[at + 1..].chars().next()?;
            (is_word(before) && is_word(after)).then_some((word, at))
        })
        .peekable();
    tildes.peek()?;

    let next_address = |from| {
        ADDRESS
            .find_at(text, from)
            .map_or(text.len()..text.len(), |found| found.range())
    };
    let mut address = next_address(0);
    let mut searched = 0;
    let mut escaped = String::new();
    let mut copied = 0;
    for (word, tilde) in tildes {
        while address.start <= word {
            searched = address.end;
            address = next_address(searched);
        }
        if word < searched {
            continue;
        }
        // One left-to-right search takes both, so an address can't start on a character already taken here.
        searched = tilde + 1;
        if address.start < searched {
            address = next_address(searched);
        }
        if doc.is_prose(tilde) {
            escaped += &text[copied..tilde];
            escaped.push('\\');
            copied = tilde;
        }
    }
    (copied > 0).then(|| escaped + &text[copied..])
}

/// Escapes the `>` of a list item that opens with a comparison (`- > 25`), which would otherwise read as a quote.
fn escape_list_comparisons(doc: &Doc) -> Option<String> {
    let text = &*doc.text;
    if !text.contains('>') {
        return None;
    }
    let mut escaped = String::new();
    let (mut copied, mut at) = (0, 0);
    loop {
        // Blank lines belong to the match, and whether it is code is asked of where the match starts.
        let item = text.len() - text[at..].trim_start_matches(is_space).len();
        let mut end = item;
        if let Some((sign, amount)) = find_comparison(&text[item..]) {
            end += amount;
            if doc.is_prose(at) {
                escaped += &text[copied..item + sign];
                escaped.push('\\');
                copied = item + sign;
            }
        }
        let Some((newline, c)) = text[end..]
            .char_indices()
            .find(|(_, c)| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        else {
            break;
        };
        at = end + newline + c.len_utf8();
    }
    (copied > 0).then(|| escaped + &text[copied..])
}

/// Where the `>` and the amount stand in a list item like `- >= $25`.
fn find_comparison(item: &str) -> Option<(usize, usize)> {
    let digits = item.bytes().take_while(u8::is_ascii_digit).count();
    let content = match item.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => &item[1..],
        b'.' | b')' if digits > 0 => &item[digits + 1..],
        _ => return None,
    };
    let compared = content
        .trim_start_matches(' ')
        .strip_prefix('>')
        .filter(|_| content.starts_with(' '))?;
    let amount = compared
        .strip_prefix('=')
        .unwrap_or(compared)
        .trim_start_matches(is_space);
    let amount = amount.strip_prefix('$').unwrap_or(amount);
    let starts = (item.len() - compared.len() - 1, item.len() - amount.len());
    amount.starts_with(|c: char| c.is_ascii_digit()).then_some(starts)
}

/// Drops a tag that has not closed yet, rather than showing half of it.
fn drop_open_tag(doc: &Doc) -> Option<String> {
    let text = &*doc.text;
    let math = LazyCell::new(|| doc.math_mask(true));
    let from = text.rfind('>').map_or(0, |i| i + 1);
    let tag = (from..text.len()).find(|&i| starts_tag(text.as_bytes(), i) && doc.is_prose(i) && !mask_has(&math, i))?;
    Some(trim_end(&text[..tag]).to_owned())
}

/// Keeps a last line of one or two `-` or `=`, most likely a list or a rule to come, from making the line above a
/// heading.
fn break_setext_underline(doc: &Doc) -> Option<String> {
    let (above, line) = doc.text.rsplit_once('\n')?;
    let previous = above
        .rsplit('\n')
        .next()
        .filter(|previous| !trim(previous).is_empty())?;
    let underlines = match line.trim_start_matches(is_space) {
        "-" | "--" => !continues_container(previous, line, above),
        "=" | "==" => true,
        _ => false,
    };
    underlines.then(|| format!("{}\u{200B}", doc.text))
}

/// Whether `previous` is a list item or a quote that `line` stands outside of, so `line` can't underline it.
fn continues_container(previous: &str, line: &str, above: &str) -> bool {
    let Some(marker) = ItemMarker::of(previous) else {
        return opens_quote(previous);
    };
    let indent = line
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .fold(0, |column, c| match c {
            '\t' => column + 4 - column % 4,
            _ => column + 1,
        });
    (marker.number.is_none() || is_in_list(above)) && indent < marker.len
}

/// Whether the numbered line `above` ends with is an item: only `1.` may cut a paragraph short.
fn is_in_list(above: &str) -> bool {
    for line in above.rsplit('\n') {
        match ItemMarker::of(line) {
            Some(ItemMarker { number: Some("1"), .. } | ItemMarker { number: None, .. }) => return true,
            Some(_) => {}
            None => return trim(line).is_empty() || opens_quote(line),
        }
    }
    true
}

fn opens_quote(line: &str) -> bool {
    let quote = line.trim_start_matches(' ');
    quote.starts_with('>') && line.len() - quote.len() <= 3
}

/// A list item's marker, its length taking in the spaces on both sides.
struct ItemMarker<'a> {
    number: Option<&'a str>,
    len: usize,
}

impl<'a> ItemMarker<'a> {
    fn of(line: &'a str) -> Option<Self> {
        let item = line.trim_start_matches(' ');
        let indent = line.len() - item.len();
        let marker_len = list_marker_len(item.as_bytes()).filter(|_| indent <= 3)?;
        let rest = &item[marker_len..];
        let gap = if rest.starts_with('\t') {
            1
        } else {
            rest.len() - rest.trim_start_matches(' ').len()
        };
        let number = Some(&item[..marker_len - 1]).filter(|number| !number.is_empty());
        (gap > 0).then_some(Self {
            number,
            len: indent + marker_len + gap,
        })
    }
}

/// Finishes a link or an image, standing a placeholder in for an address that is not all there.
fn close_links(doc: &Doc) -> Option<String> {
    let mended = close_every_link(doc);
    if mended.is_some() || ends_with_placeholder(&doc.text) {
        return mended;
    }
    // A label cut off inside its code needs the code closed first.
    doc.open_span.filter(|span| doc.text[..span.start].contains('['))?;
    let trimmed = trim_end(&doc.text);
    let closed = close_code_span(&Doc::new(trimmed))?;
    Some(close_every_link(&Doc::new(closed))? + &doc.text[trimmed.len()..])
}

fn ends_with_placeholder(text: &str) -> bool {
    text.ends_with(INCOMPLETE_LINK) || text.ends_with(INCOMPLETE_IMAGE)
}

fn close_every_link(doc: &Doc) -> Option<String> {
    let mut mended = close_last_link(doc)?;
    for _ in 1..MAX_LINK_PASSES {
        if !mended.is_shorter {
            break;
        }
        let Some(next) = close_last_link(&Doc::new(&*mended.text)) else {
            break;
        };
        mended = next;
    }
    Some(mended.text)
}

struct MendedLink {
    text: String,
    is_shorter: bool,
}

fn close_last_link(doc: &Doc) -> Option<MendedLink> {
    let text = &*doc.text;
    let bytes = text.as_bytes();
    let is_image = |label: usize| label > 0 && bytes[label - 1] == b'!';
    let placeholder = |label| {
        if is_image(label) {
            INCOMPLETE_IMAGE
        } else {
            INCOMPLETE_LINK
        }
    };

    if let Some(label_end) = text.rfind("](").filter(|&i| i >= doc.block_start && doc.is_prose(i))
        && !text[label_end..].contains(')')
        && let Some(label) = label_start(doc, label_end).filter(|&i| i >= doc.block_start && doc.is_prose(i))
    {
        let placeholder = placeholder(label);
        // Counted as JavaScript does, since whether it got shorter decides if there is another pass.
        let is_shorter = text[label_end..].encode_utf16().count() > placeholder.len();
        return Some(MendedLink {
            text: text[..label_end].to_owned() + placeholder,
            is_shorter,
        });
    }

    let last_paren = text.rfind(')');
    let mut unmatched_ends = Vec::new();
    let mut seen_finished_link = false;
    for i in (doc.block_start..text.len())
        .rev()
        .filter(|&i| doc.regions[i] != Region::Code)
    {
        if bytes[i] == b']' {
            unmatched_ends.push(i);
        }
        if bytes[i] != b'[' {
            continue;
        }
        let label_end = unmatched_ends.pop();
        let is_link = !is_image(i) && doc.regions[i] != Region::Fence;
        if is_link && seen_finished_link {
            continue;
        }
        let is_finished =
            is_link && label_end.is_some_and(|end| bytes.get(end + 1) == Some(&b'(') && last_paren >= Some(end + 2));
        seen_finished_link |= is_finished;
        if label_end.is_none() && doc.is_prose(i) {
            return Some(MendedLink {
                text: text.to_owned() + placeholder(i),
                is_shorter: false,
            });
        }
    }
    None
}

/// The `[` that the `]` at `label_end` closes.
fn label_start(doc: &Doc, label_end: usize) -> Option<usize> {
    let mut depth = 1;
    (0..label_end)
        .rev()
        .filter(|&i| doc.regions[i] != Region::Code)
        .find(|&i| {
            match doc.text.as_bytes()[i] {
                b']' => depth += 1,
                b'[' => depth -= 1,
                _ => {}
            }
            depth == 0
        })
}

fn close_code_span(doc: &Doc) -> Option<String> {
    let text = &*doc.text;
    let CodeSpan { start, ticks } = doc
        .open_span
        .filter(|span| !doc.in_fence && span.start >= doc.block_start)?;
    let end = trim_end(text).len();
    if text[start + ticks..end].chars().all(is_filler) {
        return None;
    }
    let typed = count_back(text.as_bytes(), end, b'`');
    if typed >= ticks {
        return None;
    }
    let content_end = end - typed;
    let is_alone = typed > 0 && trim(&text[line_start(text, content_end)..content_end]).is_empty();
    // Three or more on a line of their own would read as a fence, so the closer goes beside them instead.
    let closer = if is_alone && ticks >= 3 {
        format!(" {}", "`".repeat(ticks))
    } else {
        "`".repeat(ticks - typed)
    };
    Some([&text[..end], &closer, &text[end..]].concat())
}

fn close_block_math(doc: &Doc) -> Option<String> {
    let text = &*doc.text;
    let bytes = text.as_bytes();
    let (mut at, mut is_open) = (0, false);
    while let Some(found) = text[at..].find("$$") {
        at += found;
        let is_prose = doc.is_prose(at);
        is_open ^= is_prose;
        at += if is_prose { 2 } else { 1 };
    }
    if !is_open {
        return None;
    }
    let is_half_closed = count_back(bytes, bytes.len(), b'$') == 1;
    let spans_lines = text.find("$$").is_some_and(|opener| text[opener..].contains('\n'));
    let closer = match (is_half_closed, spans_lines && !text.ends_with('\n')) {
        (true, _) => "$",
        (false, true) => "\n$$",
        (false, false) => "$$",
    };
    Some(format!("{text}{closer}"))
}

/// A row of one emphasis mark.
#[derive(Clone, Copy)]
struct Run {
    marker: u8,
    start: usize,
    len: usize,
    /// Marks not yet paired.
    left: usize,
    prev: Option<char>,
    next: Option<char>,
    /// The start of the finished link label it sits in, which emphasis can't cross.
    label: Option<usize>,
    can_open: bool,
    can_close: bool,
    pairs_opened: usize,
    pairs_closed: usize,
    /// Whether the last run it closed still has marks left.
    closes_partially: bool,
}

impl Run {
    fn new(marker: u8, span: Range<usize>, prev: Option<char>, next: Option<char>, label: Option<usize>) -> Self {
        let mut run = Self {
            marker,
            start: span.start,
            len: span.len(),
            left: span.len(),
            prev,
            next,
            label,
            can_open: false,
            can_close: false,
            pairs_opened: 0,
            pairs_closed: 0,
            closes_partially: false,
        };
        run.set_flanks();
        run
    }

    /// CommonMark's flanking rules, but another emphasis mark beside the run counts as text.
    fn set_flanks(&mut self) {
        let (before, after) = (Side::of(self.prev), Side::of(self.next));
        let touches = |c: Option<char>| self.marker != b'~' && matches!(c, Some('*' | '_' | '~'));
        let flanks = |neighbour, near, far| {
            touches(neighbour) || near == Side::Text || (near == Side::Punctuation && far != Side::Text)
        };
        let opens = flanks(self.next, after, before);
        let closes = flanks(self.prev, before, after);
        (self.can_open, self.can_close) = match self.marker {
            b'_' => (
                opens && (!closes || before == Side::Punctuation),
                closes && (!opens || after == Side::Punctuation),
            ),
            b'~' if self.len > 2 => (false, false),
            _ => (opens, closes),
        };
    }

    fn end(&self) -> usize {
        self.start + self.len
    }

    fn is_strike(&self) -> bool {
        self.marker == b'~'
    }

    fn opens_for(&self, closer: &Run) -> bool {
        if self.marker != closer.marker {
            return false;
        }
        if closer.is_strike() {
            return self.left == closer.left;
        }
        // CommonMark's rule of three.
        let is_ambiguous = closer.can_open || self.can_close;
        !(is_ambiguous && (self.left + closer.left).is_multiple_of(3) && !self.left.is_multiple_of(3))
    }
}

/// What stands beside a run. The text's own edges count as space.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Space,
    Punctuation,
    Text,
}

impl Side {
    fn of(c: Option<char>) -> Self {
        match c {
            Some(c) if is_punctuation(c) => Self::Punctuation,
            Some(c) if !is_space(c) => Self::Text,
            _ => Self::Space,
        }
    }
}

/// The last block's text as emphasis sees it, with math, addresses and tags masked out.
struct Inline<'a> {
    doc: &'a Doc<'a>,
    math: Vec<bool>,
    link_url: Vec<bool>,
    tag: Vec<bool>,
}

impl<'a> Inline<'a> {
    fn new(doc: &'a Doc) -> Self {
        Self {
            doc,
            math: doc.math_mask(false),
            link_url: doc.link_url_mask(),
            tag: doc.tag_mask(),
        }
    }

    fn is_text(&self, at: usize) -> bool {
        matches!(self.doc.regions[at], Region::Prose | Region::OpenCode)
            && ![&self.math, &self.link_url, &self.tag]
                .iter()
                .any(|mask| mask_has(mask, at))
    }

    fn runs(&self) -> Vec<Run> {
        let text = &*self.doc.text;
        let bytes = text.as_bytes();
        let labels = self.link_labels();
        let mut coming_labels = labels.iter().peekable();
        let mut open_labels: Vec<&Range<usize>> = Vec::new();
        let mut runs = Vec::new();
        let mut at = self.doc.block_start;
        while at < bytes.len() {
            let marker = bytes[at];
            if !matches!(marker, b'*' | b'_' | b'~') || !self.is_text(at) {
                at += 1;
                continue;
            }
            let end = (at + 1..bytes.len())
                .find(|&i| bytes[i] != marker || !self.is_text(i))
                .unwrap_or(bytes.len());
            let escaped = is_escaped(bytes, at);
            let start = at + usize::from(escaped);
            if start < end {
                while let Some(label) = coming_labels.next_if(|label| label.start < start) {
                    open_labels.push(label);
                }
                while open_labels.pop_if(|label| label.end <= start).is_some() {}
                let prev = text[..start].chars().next_back();
                let next = text[end..].chars().next();
                runs.push(Run::new(
                    marker,
                    start..end,
                    prev,
                    next,
                    open_labels.last().map(|label| label.start),
                ));
            }
            at = end;
        }
        runs
    }

    /// The label of every finished link and image, outermost first.
    fn link_labels(&self) -> Vec<Range<usize>> {
        if self.link_url.is_empty() {
            return Vec::new();
        }
        let bytes = self.doc.text.as_bytes();
        let mut labels = Vec::new();
        let mut open = Vec::new();
        let mut last_link = None;
        for i in self.doc.block_start..bytes.len() {
            if !matches!(bytes[i], b'[' | b']') || is_escaped(bytes, i) || !self.is_text(i) {
                continue;
            }
            if bytes[i] == b'[' {
                open.push(i);
                continue;
            }
            // A link can't hold another, so a `[` before the last link's own is only text.
            let Some(start) = open.pop().filter(|&start| Some(start) > last_link) else {
                continue;
            };
            if bytes.get(i + 1) == Some(&b'(') && mask_has(&self.link_url, i + 2) {
                labels.push(start..i);
                if start == 0 || bytes[start - 1] != b'!' || is_escaped(bytes, start - 1) {
                    last_link = Some(start);
                }
            }
        }
        labels.sort_unstable_by_key(|label| label.start);
        labels
    }
}

/// Two runs that emphasise what is between them, as indices into the runs.
struct Pair {
    opener: usize,
    closer: usize,
    used: usize,
}

struct Matched {
    runs: Vec<Run>,
    pairs: Vec<Pair>,
    /// The runs outside any label that still want a closer, last one first.
    open: Vec<Run>,
}

impl Matched {
    fn new(mut runs: Vec<Run>) -> Self {
        // Whichever kind comes first pairs first, and the other then can't cross it.
        let strike_first = runs
            .iter()
            .find(|run| !run.is_strike() || run.len <= 2)
            .is_some_and(Run::is_strike);
        let mut by_label: Vec<_> = runs.iter().enumerate().map(|(i, run)| (run.label, i)).collect();
        by_label.sort_unstable();
        let mut pairs = Vec::new();
        let mut open = Vec::new();
        for group in by_label.chunk_by(|a, b| a.0 == b.0) {
            for strikes in [strike_first, !strike_first] {
                let left_open = pair_up(&mut runs, group, strikes, &mut pairs);
                if group[0].0.is_none() {
                    open.extend(left_open);
                }
            }
        }
        open.sort_unstable_by_key(|&i| Reverse(i));
        let open = open.into_iter().map(|i| runs[i]).collect();
        Self { runs, pairs, open }
    }

    /// How many marks would show as plain characters.
    fn literal(&self) -> usize {
        self.runs.iter().map(|run| run.left).sum()
    }

    fn index_of(&self, start: usize) -> Option<usize> {
        self.runs.binary_search_by_key(&start, |run| run.start).ok()
    }

    /// Whether a mark added at `insert_at` nests an emphasis straight inside another of its own kind.
    fn nests_twice(&self, insert_at: usize) -> bool {
        let ends_new = |pair: &Pair| self.runs[pair.closer].end() > insert_at;
        let hugs_word = |pair: &Pair| {
            let opener = &self.runs[pair.opener];
            Side::of(opener.prev) == Side::Punctuation && Side::of(opener.next) == Side::Text
        };
        let is_same_kind = |a: &Pair, b: &Pair| {
            let (marker, other) = (self.runs[a.opener].marker, self.runs[b.opener].marker);
            marker == other && (marker == b'~' || a.used == b.used)
        };
        let mut pairs: Vec<&Pair> = self.pairs.iter().collect();
        pairs.sort_by_key(|pair| (pair.opener, Reverse(pair.closer)));
        let mut enclosing: Vec<(&Pair, Option<&Pair>)> = Vec::new();
        for pair in pairs {
            while enclosing.pop_if(|(outer, _)| outer.closer < pair.closer).is_some() {}
            let parent = match enclosing.last() {
                Some(&(outer, parent)) if outer.opener == pair.opener => parent,
                outer => outer.map(|&(outer, _)| outer),
            };
            if let Some(parent) = parent
                && is_same_kind(parent, pair)
                && (ends_new(pair) || (ends_new(parent) && !hugs_word(pair)))
            {
                return true;
            }
            if !enclosing
                .last()
                .is_some_and(|(outer, _)| (outer.opener, outer.closer) == (pair.opener, pair.closer))
            {
                enclosing.push((pair, parent));
            }
        }
        false
    }
}

/// A stretch the other kind's pairs can't be crossed from, with where to stop looking for each class of closer: a
/// search that failed once fails again below that point.
struct Scope {
    base: usize,
    floors: [usize; 14],
}

impl Scope {
    fn new(base: usize) -> Self {
        Self {
            base,
            floors: [base; 14],
        }
    }

    fn cap(&mut self, classes: Range<usize>, height: usize) {
        for floor in &mut self.floors[classes] {
            *floor = height.min(*floor);
        }
    }

    /// Closers of one class look for the same openers.
    fn class(closer: &Run) -> usize {
        match closer.marker {
            b'~' => 11 + closer.left,
            marker => Self::classes(marker).start + if closer.can_open { 3 } else { 0 } + closer.left % 3,
        }
    }

    fn classes(marker: u8) -> Range<usize> {
        match marker {
            b'~' => 12..14,
            b'_' => 6..12,
            _ => 0..6,
        }
    }
}

/// Pairs the runs of one kind, strikes or emphasis, in one label, and returns the ones left open.
fn pair_up(runs: &mut [Run], group: &[(Option<usize>, usize)], strikes: bool, pairs: &mut Vec<Pair>) -> Vec<usize> {
    let mut openers: Vec<usize> = Vec::new();
    let mut scopes = vec![Scope::new(0)];
    for &(_, i) in group {
        let run = runs[i];
        if run.is_strike() != strikes {
            for _ in 0..run.pairs_closed {
                openers.truncate(scopes.pop().map_or(0, |scope| scope.base));
                if let Some(outer) = scopes.last_mut() {
                    outer.cap(0..14, openers.len());
                }
            }
            scopes.extend((0..run.pairs_opened).map(|_| Scope::new(openers.len())));
            continue;
        }
        if run.can_close
            && let Some(scope) = scopes.last_mut()
        {
            close_with(runs, i, &mut openers, scope, pairs);
        }
        if run.can_open && runs[i].left > 0 {
            openers.push(i);
        }
    }
    openers
}

fn close_with(runs: &mut [Run], closer: usize, openers: &mut Vec<usize>, scope: &mut Scope, pairs: &mut Vec<Pair>) {
    while runs[closer].left > 0 {
        let class = Scope::class(&runs[closer]);
        let floor = scope.base.max(scope.floors[class]);
        let Some(found) = (floor..openers.len())
            .rev()
            .find(|&i| runs[openers[i]].opens_for(&runs[closer]))
        else {
            scope.floors[class] = openers.len();
            return;
        };
        let opener = openers[found];
        let used = match (runs[closer].is_strike(), runs[opener].left.min(runs[closer].left)) {
            (true, all) => all,
            (false, left) => left.min(2),
        };
        runs[opener].left -= used;
        runs[opener].pairs_opened += 1;
        let has_left = runs[opener].left > 0;
        runs[closer].left -= used;
        runs[closer].pairs_closed += 1;
        runs[closer].closes_partially = has_left;
        pairs.push(Pair { opener, closer, used });
        if has_left {
            scope.cap(Scope::classes(runs[opener].marker), found);
        }
        openers.truncate(found + usize::from(has_left));
        scope.cap(0..14, openers.len());
    }
}

/// Closes emphasis left open, code first where a span is open too.
fn close_emphasis(doc: &Doc) -> Option<String> {
    if doc.open_span.is_none() {
        return close_runs(doc);
    }
    match close_code_span(doc) {
        Some(closed) => close_runs(&Doc::new(closed)),
        None => close_runs(doc).filter(|mended| close_code_span(&Doc::new(mended.as_str())).is_none()),
    }
}

fn close_runs(doc: &Doc) -> Option<String> {
    let text = &*doc.text;
    let inline = Inline::new(doc);
    let runs = inline.runs();
    let last_end = runs.last()?.end();
    let insertion = Insertion::new(&inline, runs);
    let at = insertion.at;
    let matched = Matched::new(insertion.runs.clone());
    let trailing = matched.runs.last().copied().filter(|_| last_end == at);
    let mut budget = Budget(MATCH_BUDGET / (insertion.runs.len() + 1));
    let search = Search {
        insertion: &insertion,
        matched: &matched,
        literal: matched.literal(),
        trailing,
    };
    let mut best = search.run(&matched.open, Vec::new(), &mut budget);

    // The marks at the very end may be the first half of a longer closer, not the closer they just matched as.
    if let Some(run) = trailing.filter(|run| run.left < run.len) {
        let is_paired = run.left > 0 || run.closes_partially;
        let run = Run { left: run.len, ..run };
        let mut before = Matched::new(Inline::new(&Doc::new(&text[..run.start])).runs());
        let literal = before.literal() + run.left;
        let open = std::mem::take(&mut before.open);
        before.runs.push(run);
        let search = Search {
            insertion: &insertion,
            matched: &before,
            literal,
            trailing: Some(run),
        };
        let targets = if is_paired { Vec::new() } else { vec![run.start] };
        let rejoined = search.run(&open, targets, &mut budget)?;
        let keeps_the_rest = || {
            insertion.matched_with(&rejoined.closers).runs.iter().all(|after| {
                after.start >= run.start
                    || rejoined.targets.contains(&after.start)
                    || matched
                        .index_of(after.start)
                        .is_some_and(|i| matched.runs[i].left == after.left)
            })
        };
        if best.as_ref().is_some_and(|best| rejoined.literal < best.literal) && keeps_the_rest() {
            best = Some(rejoined);
        }
    }
    let closers = best.map(|fix| fix.closers).filter(|closers| !closers.is_empty())?;
    Some([&text[..at], &closers, &text[at..]].concat())
}

/// Tries closers at the end of the text without reading all of it again.
struct Insertion<'a> {
    text: &'a str,
    at: usize,
    /// The text's runs, not yet paired.
    runs: Vec<Run>,
    /// Whether the closers could be read as something other than emphasis there, which takes a fresh read to tell.
    needs_reread: bool,
    /// Whether the last line has no content, so closers there would close nothing on it.
    is_line_blank: bool,
    /// Where the last character that is more than a mark or a space ends.
    content_end: usize,
}

impl<'a> Insertion<'a> {
    fn new(inline: &'a Inline, runs: Vec<Run>) -> Self {
        let doc = inline.doc;
        let text = &*doc.text;
        let bytes = text.as_bytes();
        let mut at = trim_end(text).len();
        if at > 0 && bytes[at - 1] == b'\\' && !is_escaped(bytes, at - 1) {
            at -= 1;
        }
        let needs_reread = doc.block_start > at
            || at.checked_sub(1).is_some_and(|last| {
                mask_has(&inline.tag, last) || mask_has(&inline.math, last) || doc.regions[last] == Region::Fence
            });
        let line = line_start(text, at)..at;
        let content = text
            .get(Container::of(bytes, &line).content_start..at)
            .unwrap_or_default();
        let is_line_blank = content.chars().all(|c| c != '`' && is_filler(c));
        let content_end = text[..at].trim_end_matches(is_filler).len();
        Self {
            text,
            at,
            runs,
            needs_reread,
            is_line_blank,
            content_end,
        }
    }

    fn matched_with(&self, closers: &str) -> Matched {
        let (before, after) = self.text.split_at(self.at);
        if self.needs_reread {
            return Matched::new(Inline::new(&Doc::new([before, closers, after].concat())).runs());
        }
        let next = |at: usize| closers[at - self.at..].chars().next().or(after.chars().next());
        let mut runs = self.runs.clone();
        let mut start = self.at;
        if let Some(last) = runs
            .last_mut()
            .filter(|last| last.label.is_none() && last.end() == start)
        {
            start += closers.bytes().take_while(|&b| b == last.marker).count();
            *last = Run::new(last.marker, last.start..start, last.prev, next(start), None);
        }
        for marks in closers.as_bytes()[start - self.at..].chunk_by(|a, b| a == b) {
            let prev = closers[..start - self.at]
                .chars()
                .next_back()
                .or(before.chars().next_back());
            let end = start + marks.len();
            runs.push(Run::new(marks[0], start..end, prev, next(end), None));
            start = end;
        }
        Matched::new(runs)
    }
}

/// Matches left to try. `None` from `spend`, and from whatever spends, means the search gave up.
struct Budget(usize);

impl Budget {
    fn spend(&mut self) -> Option<()> {
        self.0 = self.0.checked_sub(1)?;
        Some(())
    }
}

/// Closers to add, how many marks then stay plain characters, and the runs they were added for.
#[derive(Clone)]
struct Fix {
    closers: String,
    literal: usize,
    targets: Vec<usize>,
}

/// Looks for the closers that leave the fewest marks as plain characters, and pair no run they weren't meant for.
struct Search<'a> {
    insertion: &'a Insertion<'a>,
    /// The text as it pairs up with nothing added.
    matched: &'a Matched,
    literal: usize,
    /// The run right where closers go, which they would grow.
    trailing: Option<Run>,
}

impl Search<'_> {
    fn run(&self, open: &[Run], targets: Vec<usize>, budget: &mut Budget) -> Option<Fix> {
        let unfixed = Fix {
            closers: String::new(),
            literal: self.literal,
            targets,
        };
        let mut fix = self.improve(&unfixed, open, budget)?;
        while !fix.closers.is_empty() {
            budget.spend()?;
            let mut open = self.insertion.matched_with(&fix.closers).open;
            open.retain(|run| run.start < self.insertion.at);
            let next = self.improve(&fix, &open, budget)?;
            if next.closers == fix.closers {
                return Some(next);
            }
            fix = next;
        }
        Some(fix)
    }

    /// The best fix that also closes some of `open`, or `fix` as it was.
    fn improve(&self, fix: &Fix, open: &[Run], budget: &mut Budget) -> Option<Fix> {
        let mut wanted = open
            .iter()
            .filter(|run| run.len <= MAX_CLOSER_LEN && !self.is_plain_text(run))
            .copied()
            .collect::<Vec<_>>();
        if wanted.len() > MAX_OPEN_RUNS || !keep_unpaired(&mut wanted) {
            return Some(fix.clone());
        }
        wanted.retain(|run| !self.has_later_line(run));
        let mut best = fix.clone();
        for subset in (1..1_u32 << wanted.len()).rev() {
            let picked: Vec<Run> = wanted
                .iter()
                .enumerate()
                .filter(|(i, _)| subset & (1 << i) != 0)
                .map(|(_, run)| *run)
                .collect();
            let candidate = self.close_all(fix, &picked, budget)?;
            if candidate.literal < best.literal {
                best = candidate;
            }
        }
        Some(best)
    }

    /// Closes as many of `runs` at once as it can, else one by one.
    fn close_all(&self, fix: &Fix, runs: &[Run], budget: &mut Budget) -> Option<Fix> {
        let mut fix = fix.clone();
        for i in 0..runs.len() {
            if i + 1 < runs.len() && self.close_together(&mut fix, &runs[i..], budget)? {
                break;
            }
            self.close_together(&mut fix, &runs[i..=i], budget)?;
        }
        Some(fix)
    }

    /// Adds the closers that close all of `runs` to `fix`, and says whether there were any.
    fn close_together(&self, fix: &mut Fix, runs: &[Run], budget: &mut Budget) -> Option<bool> {
        let already_typed = match self.trailing {
            Some(run) if fix.closers.is_empty() && run.marker == runs[0].marker => run.left.min(runs[0].left - 1),
            _ => 0,
        };
        let mut targets = fix.targets.clone();
        targets.extend(runs.iter().map(|run| run.start));
        let mut best: Option<Fix> = None;
        for closers in closer_candidates(runs, already_typed) {
            budget.spend()?;
            let closers = fix.closers.clone() + &closers;
            if let Some(literal) = self.literal_with(&closers, &targets)
                && best.as_ref().is_none_or(|best| literal < best.literal)
            {
                best = Some(Fix {
                    closers,
                    literal,
                    targets: targets.clone(),
                });
            }
        }
        let found = best.is_some();
        if let Some(best) = best {
            *fix = best;
        }
        Some(found)
    }

    /// How many marks stay plain once `closers` are added, or `None` where they do anything but close `targets`.
    fn literal_with(&self, closers: &str, targets: &[usize]) -> Option<usize> {
        if self.insertion.is_line_blank {
            return None;
        }
        let after = self.insertion.matched_with(closers);
        let literal = after.literal();
        if literal + closers.len() > self.literal {
            return None;
        }
        let mut before = self.matched.runs.iter().peekable();
        let closes_only_targets = after.runs.iter().all(|run| {
            while before.next_if(|old| old.start < run.start).is_some() {}
            let left_before = before
                .peek()
                .filter(|old| old.start == run.start)
                .map_or(0, |old| old.left);
            let is_target = run.end() > self.insertion.at || targets.contains(&run.start);
            run.left == if is_target { 0 } else { left_before }
        });
        (closes_only_targets && !after.nests_twice(self.insertion.at)).then_some(literal)
    }

    /// Whether an open run is better left as characters than closed.
    fn is_plain_text(&self, run: &Run) -> bool {
        let bytes = self.insertion.text.as_bytes();
        let after = &self.insertion.text[run.end()..];
        let before = self.insertion.text[..run.start].chars().next_back();
        run.end() >= self.insertion.content_end
            || (run.is_strike() && run.left == 1)
            || (run.marker == b'_' && run.len >= 4)
            || self.is_mid_word(run)
            || (before.is_none_or(is_space) && after.starts_with([',', ';']))
            || (before == Some(char::from(run.marker)) && is_escaped(bytes, run.start - 1))
    }

    /// Whether a `*` stands inside a word, like `2*3`, and doesn't follow an emphasis closed in that word.
    fn is_mid_word(&self, run: &Run) -> bool {
        let text = self.insertion.text;
        let bytes = text.as_bytes();
        let follows_word = |at: usize| at > 0 && bytes[at - 1].is_ascii_alphanumeric();
        let precedes_word = text[run.end()..].starts_with(is_letter_or_number);
        if run.marker != b'*' || !follows_word(run.start) || !precedes_word {
            return false;
        }
        let runs = &self.matched.runs;
        let previous = self
            .matched
            .index_of(run.start)
            .and_then(|i| i.checked_sub(1))
            .filter(|&i| {
                runs[i].marker == b'*' && bytes[runs[i].end()..run.start].iter().all(u8::is_ascii_alphanumeric)
            });
        let Some(previous) = previous else { return true };
        let closed = self.matched.pairs.iter().find(|pair| pair.closer == previous);
        closed.is_some_and(|pair| follows_word(runs[pair.opener].start))
    }

    /// Whether there is text on a line after the run's own.
    fn has_later_line(&self, run: &Run) -> bool {
        let after = &self.insertion.text[run.end()..];
        after.split_once('\n').is_some_and(|(_, later)| !trim(later).is_empty())
    }
}

/// Drops the runs that pair up among themselves. False where the mix of marks is too uneven to say which do.
fn keep_unpaired(runs: &mut Vec<Run>) -> bool {
    let is_like = |a: &Run, b: &Run| (a.marker, a.left) == (b.marker, b.left);
    let is_repeat = |(i, run)| runs[..i].iter().any(|earlier| is_like(earlier, run));
    let repeats = runs.iter().enumerate().filter(|&(i, run)| is_repeat((i, run))).count();
    if repeats == 0 {
        return true;
    }
    if repeats + 1 < runs.len() || runs[0].left == 1 || runs[0].is_strike() {
        return false;
    }
    let last = runs
        .iter()
        .max_by_key(|run| run.start)
        .copied()
        .filter(|_| runs.len() % 2 == 1);
    *runs = Vec::from_iter(last);
    true
}

/// What could close `runs`, the innermost first, when `already_typed` marks of the first closer are there.
fn closer_candidates(runs: &[Run], already_typed: usize) -> Vec<String> {
    let mark = |run: &Run, count: usize| char::from(run.marker).to_string().repeat(count);
    let first = &runs[0];
    let mut closers = mark(first, first.left - already_typed);
    closers.extend(runs[1..].iter().map(|run| mark(run, run.left)));
    if closers.len() > MAX_CLOSER_LEN {
        Vec::new()
    } else if runs.iter().all(|run| run.marker == first.marker) {
        (1..=closers.len() + already_typed + 2)
            .map(|count| mark(first, count))
            .collect()
    } else {
        (0..=already_typed).map(|count| mark(first, count) + &closers).collect()
    }
}

#[cfg(test)]
#[path = "remend_tests.rs"]
mod tests;
