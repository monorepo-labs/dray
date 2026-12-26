//! Splits a prompt into the runs that get a colour (its leading command, every
//! file, issue, session, bot and URL) and the inline marks a sentence carries
//! (`lib/highlight.ts`).
//!
//! The composer and the transcript both draw from this, so a word can't be
//! coloured in one and plain in the other. Block markup stays the text it was
//! typed as: a prompt is a sentence, not a document.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use crate::borrowed::{OPENERS, parse_identifier, parse_slash_command};
use crate::file_path::find_prompt_paths;
use crate::mention::{mention_path, quoted_mention_at};
use crate::session_tag::{Tag, parse_bot_tag, parse_session_tag};
use crate::space::{char_at, char_before, is_space, space_before, word_end};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    Command,
    Mention,
    Issue,
    Session,
    Bot,
    Url,
    Strong,
    Em,
    Code,
    Strike,
    Link,
    Path,
}

/// The opacity of a URL's underline, over the colour of its own text, and how
/// far below the text it sits.
pub const URL_UNDERLINE: (f32, f32) = (0.6, 2.0);

impl Kind {
    /// The theme variable a run is painted in. `None` inherits, so the composer
    /// and the bubble can sit on different backgrounds. A URL has
    /// [`URL_UNDERLINE`] instead. An inline mark has none: the composer shows it
    /// as typed, and the transcript draws the mark itself.
    pub fn color(self) -> Option<&'static str> {
        match self {
            Kind::Command => Some("--accent-command"),
            Kind::Mention | Kind::Path => Some("--accent-mention"),
            Kind::Issue => Some("--accent-issue"),
            // A bot is another agent the reader can reach, as a session is.
            Kind::Session | Kind::Bot => Some("--accent-session"),
            _ => None,
        }
    }
}

/// One run of a prompt. The `text` of them all, in order, is the prompt exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub kind: Kind,
    pub text: String,
    /// What a surface draws in place of `text`: a mark without its delimiters, a
    /// tag without its id, a path without its locator, or the `#DRA-53` half of
    /// an issue tag with its title joined on.
    pub inner: Option<String>,
    /// Where a link or URL points. A bare host's carries the scheme its text
    /// leaves out.
    pub href: Option<String>,
    /// The line a path's locator names.
    pub line: Option<u32>,
    /// The session or bot a tag addresses.
    pub id: Option<String>,
}

impl Segment {
    /// A run with nothing but its text.
    pub fn new(kind: Kind, text: impl Into<String>) -> Segment {
        Segment {
            kind,
            text: text.into(),
            inner: None,
            href: None,
            line: None,
            id: None,
        }
    }

    fn inner(mut self, inner: impl Into<String>) -> Segment {
        self.inner = Some(inner.into());
        self
    }

    fn href(mut self, href: impl Into<String>) -> Segment {
        self.href = Some(href.into());
        self
    }

    fn tag(kind: Kind, tag: Tag) -> Segment {
        let mut run = Segment::new(kind, tag.text).inner(tag.head);
        run.id = Some(tag.id.to_string());
        run
    }
}

/// A run of a message known to be one file, whatever its name holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClaim {
    pub start: usize,
    pub segment: Segment,
}

/// What only the app knows about a prompt's words.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    /// The commands a `/` past the start may be: without the list, a `/login`
    /// route and a `/pirate` skill look the same.
    pub commands: Option<&'a HashSet<String>>,
    /// Runs already known to be files, taken whole.
    pub claims: &'a [FileClaim],
    /// Whether an id names a bot, which tells its tag from a file mention
    /// followed by some id in brackets.
    pub bot: &'a dyn Fn(&str) -> bool,
    /// Whether an id names an installed tracker plugin.
    pub tracker: &'a dyn Fn(&str) -> bool,
}

impl Default for Known<'_> {
    fn default() -> Self {
        Known {
            commands: None,
            claims: &[],
            bot: &|_| false,
            tracker: &|_| false,
        }
    }
}

/// Punctuation a sentence puts after a URL, not in it.
fn url_tail(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '»' | '›')
}

/// Every TLD here is one that is no common file extension, or `README.md` would
/// link to a stranger's site.
const TLDS: [&str; 19] = [
    "com", "org", "net", "io", "dev", "ai", "co", "me", "gg", "xyz", "info", "edu", "gov", "uk", "de", "fr", "jp",
    "ca", "au",
];

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// How long the bare host at byte `at` is, port, path and all: `drayhq.com/docs`
/// or `localhost:3000`. A local address needs its port, or the word "localhost"
/// would link.
fn bare_host(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    // Never from inside a path segment, an email or a longer word.
    if at > 0 && (word_byte(bytes[at - 1]) || b"@./:-".contains(&bytes[at - 1])) {
        return None;
    }
    // Nor up to the middle of one: `config.dev.ts` is a file.
    let stands = |end: &usize| match bytes.get(*end) {
        Some(b'-') => false,
        Some(b'.') => !bytes.get(end + 1).is_some_and(|b| word_byte(*b)),
        Some(b) => !word_byte(*b),
        None => true,
    };
    let port = |from: usize| {
        let digits = bytes[from..].iter().skip(1).take_while(|b| b.is_ascii_digit()).count();
        (bytes.get(from) == Some(&b':') && (2..=5).contains(&digits)).then_some(from + 1 + digits)
    };

    let mut labels = Vec::new();
    let mut end = at;
    loop {
        let len = bytes[end..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-')
            .count();
        let label = &text[end..end + len];
        if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
            return None;
        }
        labels.push(label);
        end += len;
        let more = bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_alphanumeric);
        if !more {
            break;
        }
        end += 1;
    }

    let named = labels.len() > 1
        && TLDS
            .iter()
            .any(|tld| labels.last().is_some_and(|l| l.eq_ignore_ascii_case(tld)));
    let host = if named {
        port(end).filter(stands).or(Some(end).filter(stands))?
    } else if is_local(&labels) {
        port(end).filter(stands)?
    } else {
        return None;
    };
    let path = match bytes.get(host) {
        Some(b'/' | b'?' | b'#') => text[host..]
            .find(|c| is_space(c) || matches!(c, '<' | '>'))
            .unwrap_or(text.len() - host),
        _ => 0,
    };
    Some(host + path - at)
}

/// `localhost` or an IPv4 address, whose every label is up to three digits.
fn is_local(labels: &[&str]) -> bool {
    let number = |l: &&str| l.len() <= 3 && l.bytes().all(|b| b.is_ascii_digit());
    match labels {
        [one] => one.eq_ignore_ascii_case("localhost"),
        four => four.len() == 4 && four.iter().all(number),
    }
}

/// A bare host as written and with the scheme it opens under: `http` for a
/// local address, which serves none of them over TLS.
fn bare_url(run: &str) -> (&str, String) {
    let url = trim_url_tail(run);
    let host = url.split(['/', '?', '#', ':']).next().unwrap_or(url);
    let local = url[host.len()..].starts_with(':') && is_local(&host.split('.').collect::<Vec<_>>());
    (url, format!("{}://{url}", if local { "http" } else { "https" }))
}

/// One bare host in a text, and the address it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BareUrl {
    pub start: usize,
    pub end: usize,
    pub href: String,
}

/// Every bare host in `text`, for prose where a parser already found the URLs
/// written with a scheme.
pub fn find_bare_urls(text: &str) -> Vec<BareUrl> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find(|c: char| c.is_ascii_alphanumeric()).map(|n| at + n) {
        let Some(len) = bare_host(text, start) else {
            // Past the whole word: no host starts inside one.
            let rest = text[start..].find(|c: char| !c.is_ascii_alphanumeric());
            at = rest.map_or(text.len(), |n| start + n);
            continue;
        };
        let (url, href) = bare_url(&text[start..start + len]);
        found.push(BareUrl {
            start,
            end: start + url.len(),
            href,
        });
        at = start + len;
    }
    found
}

/// The URL starting at byte `at`: an `http(s)://` one read to the next space,
/// or a bare host.
fn url_at(text: &str, at: usize) -> Option<Segment> {
    let schemed = ["http://", "https://"].iter().any(|scheme| {
        let head = text.as_bytes().get(at..at + scheme.len());
        head.is_some_and(|head| head.eq_ignore_ascii_case(scheme.as_bytes()))
            && char_at(text, at + scheme.len()).is_some_and(|c| !is_space(c))
    });
    if schemed {
        let url = trim_url_tail(&text[at..word_end(text, at)]);
        return Some(Segment::new(Kind::Url, url).href(url));
    }
    let (url, href) = bare_url(&text[at..at + bare_host(text, at)?]);
    Some(Segment::new(Kind::Url, url).href(href))
}

/// `url` without the sentence punctuation after it, and without a closing
/// bracket it never opened: Wikipedia's own links carry a pair.
fn trim_url_tail(url: &str) -> &str {
    let mut unopened = url.matches(')').count().saturating_sub(url.matches('(').count());
    let mut out = url;
    // Until neither bites: `docs.)` loses its bracket and then has a dot to lose.
    loop {
        out = out.trim_end_matches(url_tail);
        match out.strip_suffix(')') {
            Some(shorter) if unopened > 0 => {
                unopened -= 1;
                out = shorter;
            }
            _ => return out,
        }
    }
}

/// A mention split into the directory, which only tells it apart, and the name
/// worth reading. `dir` keeps the `@` and the trailing slash.
pub fn split_mention(mention: &str) -> (String, String) {
    let text = format!("@{}", mention_path(mention));
    let cut = text.rfind('/').map_or(1, |slash| slash + 1);
    (text[..cut].to_string(), text[cut..].to_string())
}

/// A literal `\n`, the backslash and the letter, turned into the break it was
/// meant to be: an agent's `dray send` message comes through a shell string.
/// For drawing alone; the composer keeps what was typed.
pub fn with_line_breaks(text: &str) -> String {
    text.replace("\\n", "\n")
}

/// Each issue tag joined with the title written after it, where `title_of`
/// knows one. Nothing closes a title, so its end has to come from whoever wrote
/// it, and it is checked against the text: one since edited is not claimed.
pub fn with_issue_titles(segments: Vec<Segment>, title_of: impl Fn(&str) -> Option<String>) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::with_capacity(segments.len());
    for segment in segments {
        let joined = out
            .last_mut()
            .filter(|last| last.kind == Kind::Issue && last.inner.is_none() && segment.kind == Kind::Text)
            .and_then(|tag| {
                let title = title_of(&tag.text[1..]).filter(|title| !title.is_empty())?;
                let rest = segment.text.strip_prefix(' ')?.strip_prefix(title.as_str())?;
                // A title has to end where a word does, or `Fix` claims `Fixed`.
                if rest.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) {
                    return None;
                }
                let whole = format!("{} {title}", tag.text);
                tag.inner = Some(std::mem::replace(&mut tag.text, whole));
                Some(rest.to_string())
            });
        match joined {
            None => out.push(segment),
            Some(rest) if rest.is_empty() => {}
            Some(rest) => out.push(Segment { text: rest, ..segment }),
        }
    }
    out
}

/// The face an issue chip or tag shows: the `#`, then the title where one was
/// joined on, else the identifier it already was.
pub fn issue_face(segment: &Segment) -> String {
    match &segment.inner {
        Some(tag) => format!("#{}", segment.text.get(tag.len() + 1..).unwrap_or_default()),
        None => segment.text.clone(),
    }
}

/// The same runs with every bare path in the plain text pulled out as its own.
/// Not for the composer, where a path colouring itself mid-word is noise.
pub fn with_paths(segments: Vec<Segment>) -> Vec<Segment> {
    let mut out = Vec::with_capacity(segments.len());
    for segment in segments {
        if segment.kind != Kind::Text {
            out.push(segment);
            continue;
        }
        let text = &segment.text;
        let mut at = 0;
        for found in find_prompt_paths(text) {
            if found.start > at {
                out.push(Segment::new(Kind::Text, &text[at..found.start]));
            }
            let mut path = Segment::new(Kind::Path, &text[found.start..found.end]).inner(found.path);
            path.line = found.line;
            out.push(path);
            at = found.end;
        }
        if at < text.len() {
            out.push(Segment::new(Kind::Text, &text[at..]));
        }
    }
    out
}

/// What a scan has already proved absent, by the delimiter it looked for, and
/// how far that search reached. An opener before that point can't do better, and
/// without this a run of unpaired ones is quadratic on every keystroke.
type Exhausted = HashMap<&'static str, usize>;

fn line_end(text: &str, from: usize) -> usize {
    text[from..].find('\n').map_or(text.len(), |n| from + n)
}

/// One matched mark: where its text starts, and where that text and the whole run end.
struct Pair {
    kind: Kind,
    from: usize,
    to: usize,
    end: usize,
}

/// A run of one symbol still to be closed.
struct Open {
    symbol: usize,
    at: usize,
    count: usize,
}

const SYMBOLS: [char; 3] = ['*', '_', '~'];

/// The openers a closing run of each length can take. Never one symbol of a pair,
/// so `**2*3**` and `**Use *args here**` are bold to their end.
fn takes(count: usize) -> &'static [usize] {
    match count {
        1 => &[1, 3],
        2 => &[2, 3],
        _ => &[1, 2, 3],
    }
}

/// Every bold, italic and strikethrough in `text`, keyed by where each starts.
///
/// One pass, each closer taking the nearest opener of its own symbol, which is
/// markdown's own rule and what puts a mark inside another of its kind:
/// `**a **b** c**`. Whatever opened in between and never closed stays text.
///
/// Written to under-match. A closer cannot follow a space, since `a * b * c` is
/// arithmetic, and an opener has to start a word, or `snake_case_name` is an
/// italic. A mark cannot cross a line: an unpaired `*` would otherwise reach
/// down the message and emphasize half of it.
fn mark_pairs(text: &str) -> HashMap<usize, Pair> {
    let bytes = text.as_bytes();
    let mut pairs = HashMap::new();
    let mut links = Exhausted::new();
    let mut open: Vec<Open> = Vec::new();
    // How many runs of each symbol and length are open, so a closer with none to
    // take looks no further.
    let mut waiting = [[0usize; 4]; 3];
    let mut next_tick = 0;
    let mut stop = 0;
    // Whether nothing but quotes and symbols stand between here and the space or
    // bracket before the word, so a run here is at its start and not its end.
    let mut fresh = true;

    let mut at = 0;
    while let Some(c) = char_at(text, at) {
        let start = at;
        at += c.len_utf8();
        if c == '\n' {
            open.clear();
            waiting = Default::default();
            fresh = true;
            continue;
        }
        let symbol = SYMBOLS.iter().position(|s| *s == c);
        if symbol.is_none() && !matches!(c, '`' | '[') {
            if is_space(c) || c == '(' {
                fresh = true;
            } else if !matches!(c, '"' | '\'') {
                fresh = false;
            }
            continue;
        }
        let before = char_before(text, start).unwrap_or(' ');
        let starts_word = is_space(before) || OPENERS.contains(&before) || SYMBOLS.contains(&before);

        // Nothing inside a code span or a link closes a mark around it.
        let Some(symbol) = symbol else {
            if c == '[' {
                let link = if starts_word {
                    link_at(text, start, &mut links)
                } else {
                    None
                };
                fresh = link.is_none();
                at = link.map_or(at, |link| start + link.text.len());
                continue;
            }
            fresh = false;
            if starts_word {
                if next_tick <= start {
                    next_tick = text[at..].find('`').map_or(text.len(), |n| at + n);
                }
                if stop <= start {
                    stop = line_end(text, start);
                }
                if next_tick > at && next_tick < stop {
                    at = next_tick + 1;
                }
            }
            continue;
        };

        while bytes.get(at) == Some(&(c as u8)) {
            at += 1;
        }
        let mut count = at - start;
        if if c == '~' { count != 2 } else { count > 3 } {
            continue;
        }
        let next = char_at(text, at).unwrap_or(' ');
        let opens = starts_word && !is_space(next);
        // At a word's start a run only opens, unless no word follows: `**use [**.`
        // Bounded, so text without a space is not read again at every run.
        let word = fresh && opens && {
            let mut ahead = text[at..].chars().take(39).take_while(|c| !is_space(*c));
            ahead.any(|c| c.is_alphanumeric() || SYMBOLS.contains(&c))
        };
        let closes = !is_space(before) && !word && !(c == '_' && next.is_alphanumeric());

        let mut matched = false;
        while closes && count > 0 {
            let mut takes = takes(count);
            if !takes.iter().any(|n| waiting[symbol][*n] > 0) {
                // Two singles closed at once, as in `*a *b**`.
                if count != 2 || opens || next.is_alphanumeric() || waiting[symbol][1] < 2 {
                    break;
                }
                takes = &[1];
            }
            let opener = loop {
                let Some(top) = open.pop() else { return pairs };
                waiting[top.symbol][top.count] -= 1;
                if top.symbol == symbol && takes.contains(&top.count) {
                    break top;
                }
            };
            matched = true;
            let used = opener.count.min(count).min(2);
            let left = opener.count - used;
            let to = at - count;
            pairs.insert(
                opener.at + left,
                Pair {
                    kind: match (c, used) {
                        ('~', _) => Kind::Strike,
                        (_, 2) => Kind::Strong,
                        _ => Kind::Em,
                    },
                    from: opener.at + left + used,
                    to,
                    end: to + used,
                },
            );
            count -= used;
            if left > 0 {
                waiting[symbol][left] += 1;
                open.push(Open { count: left, ..opener });
            }
        }
        if opens && !matched {
            waiting[symbol][count] += 1;
            open.push(Open {
                symbol,
                at: start,
                count,
            });
        }
    }
    pairs
}

/// The code or link opening at byte `at`, which must open a word.
fn inline_at(text: &str, at: usize, exhausted: &mut Exhausted) -> Option<Segment> {
    if !char_before(text, at).is_none_or(|c| is_space(c) || OPENERS.contains(&c)) {
        return None;
    }
    match text.as_bytes()[at] {
        b'`' => {
            if exhausted.get("`").is_some_and(|reached| at < *reached) {
                return None;
            }
            // A fence stays literal: its ``` closes on its own second backtick
            // and is refused for holding nothing.
            let Some(inner) = text[at + 1..].split_once('`').map(|(inner, _)| inner) else {
                exhausted.insert("`", text.len());
                return None;
            };
            if inner.is_empty() || inner.contains('\n') {
                return None;
            }
            Some(Segment::new(Kind::Code, &text[at..at + inner.len() + 2]).inner(inner))
        }
        _ => link_at(text, at, exhausted),
    }
}

/// The `[label](href)` opening at byte `at`, over `http(s)` only and on one line.
fn link_at(text: &str, at: usize, exhausted: &mut Exhausted) -> Option<Segment> {
    if exhausted.get("]").is_some_and(|reached| at < *reached) {
        return None;
    }
    let bound = line_end(text, at);
    let Some(label) = text[at + 1..bound].find(']').map(|n| at + 1 + n) else {
        exhausted.insert("]", bound);
        return None;
    };
    // Settled by the label's end and the href alone, so it holds for every
    // opener before them too.
    let href = text[label + 1..]
        .strip_prefix('(')
        .and_then(|rest| Some(&rest[..href_end(rest)?]))
        .filter(|href| has_http(href));
    let Some(href) = href else {
        exhausted.insert("]", label + 1);
        return None;
    };
    // Never remembered: an empty label is this opener's own.
    if label == at + 1 {
        return None;
    }
    let run = &text[at..label + 2 + href.len() + 1];
    Some(Segment::new(Kind::Link, run).inner(&text[at + 1..label]).href(href))
}

fn has_http(url: &str) -> bool {
    let scheme = url.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|s| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
}

/// The `)` closing an href, its own pairs balanced: stopping at the first one
/// links to a truncated Wikipedia page that looks exactly right.
fn href_end(href: &str) -> Option<usize> {
    let mut depth = 0;
    for (at, b) in href.bytes().enumerate() {
        match b {
            b'\n' => return None,
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(at),
            b')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The runs of `text` in order.
pub fn highlight_segments(text: &str, known: &Known) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut exhausted = Exhausted::new();
    let pairs = OnceCell::new();
    let mut plain_from = 0;
    let mut at = 0;

    // Blank lines before a command still count as the start: the send trims them.
    let lead = text.len() - text.trim_start_matches(is_space).len();
    if let Some((name, _)) = parse_slash_command(&text[lead..]) {
        if lead > 0 {
            segments.push(Segment::new(Kind::Text, &text[..lead]));
        }
        segments.push(Segment::new(Kind::Command, format!("/{name}")));
        at = lead + 1 + name.len();
        plain_from = at;
    }

    while at < text.len() {
        let Some(run) = run_at(text, at, known, &mut exhausted, &pairs) else {
            at += char_at(text, at).map_or(1, char::len_utf8);
            continue;
        };
        if at > plain_from {
            segments.push(Segment::new(Kind::Text, &text[plain_from..at]));
        }
        at += run.text.len();
        plain_from = at;
        segments.push(run);
    }
    if plain_from < text.len() {
        segments.push(Segment::new(Kind::Text, &text[plain_from..]));
    }
    segments
}

/// The coloured run starting at byte `at`, or `None` where it is prose.
fn run_at(
    text: &str,
    at: usize,
    known: &Known,
    exhausted: &mut Exhausted,
    pairs: &OnceCell<HashMap<usize, Pair>>,
) -> Option<Segment> {
    // A claim made before an edit no longer fits, and its words are prose again.
    let holds = |run: &str| !run.is_empty() && text[at..].starts_with(run);
    if let Some(claim) = known
        .claims
        .iter()
        .find(|claim| claim.start == at && holds(&claim.segment.text))
    {
        return Some(claim.segment.clone());
    }
    let opener = text.as_bytes()[at];
    let opens_word = at == 0 || space_before(text, at);
    match opener {
        b if b.is_ascii_alphanumeric() => {
            let behind = opens_word || char_before(text, at).is_some_and(|c| OPENERS.contains(&c));
            if behind { url_at(text, at) } else { None }
        }
        // Whitespace alone goes before one, and only the list says it is one.
        b'/' if at > 0 && opens_word => {
            let end = word_end(text, at);
            let installed = known.commands?.contains(&text[at + 1..end]);
            installed.then(|| Segment::new(Kind::Command, &text[at..end]))
        }
        b'*' | b'_' | b'~' => {
            let pair = pairs.get_or_init(|| mark_pairs(text)).get(&at)?;
            Some(Segment::new(pair.kind, &text[at..pair.end]).inner(&text[pair.from..pair.to]))
        }
        b'`' | b'[' => inline_at(text, at, exhausted),
        b'&' if opens_word => parse_session_tag(text, at).map(|tag| Segment::tag(Kind::Session, tag)),
        b'@' if opens_word => {
            if let Some(tag) = parse_bot_tag(text, at).filter(|tag| (known.bot)(tag.id)) {
                return Some(Segment::tag(Kind::Bot, tag));
            }
            let run = match quoted_mention_at(text, at) {
                Some(quoted) => quoted,
                // Its close still to be typed: a chip for the first word alone
                // would leave the rest of the name behind it as prose.
                None if text[at..].starts_with("@\"") => return None,
                None => &text[at..word_end(text, at)],
            };
            // A lone `@` is someone starting to type, so the colour waits.
            (run.len() > 1).then(|| Segment::new(Kind::Mention, run))
        }
        b'#' => {
            // Brackets may open the word for a tag, since the server links those
            // too, but only where they open it themselves: not `call(#DRA-53)`.
            let before = text[..at].trim_end_matches(|c| OPENERS.contains(&c));
            if !before.is_empty() && !before.ends_with(is_space) {
                return None;
            }
            let identifier = parse_identifier(&text[at + 1..word_end(text, at)], known.tracker)?;
            Some(Segment::new(Kind::Issue, &text[at..at + 1 + identifier.len()]))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
