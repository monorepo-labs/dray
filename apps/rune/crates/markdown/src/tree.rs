//! A message as the tree of elements React draws it from.
//!
//! Streamdown turns Markdown into HTML elements, lets the raw HTML in it join
//! them, then cleans the result. The passes run in the same order here, so a
//! link in a badge or a list in a `<details>` comes out as the same elements.

use crate::html::Builder;
use crate::{clean, marks};
use rune_markdown::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

/// Which paths in a message open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Paths {
    /// None: the text came from somebody else's checkout.
    #[default]
    Off,
    /// Every path the agent names, and its pictures.
    Found,
    /// The file links a document's author wrote, and its local images.
    Written,
}

/// How a path came to be one, which is how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// Found in a sentence, drawn `@name`.
    Prose,
    /// Inline code holding a path and nothing else.
    Code,
    /// A link its author wrote.
    Link,
}

#[derive(Clone, Debug, PartialEq, Hash)]
pub enum Node {
    Text(String),
    El(Element),
    Path {
        path: String,
        line: Option<u32>,
        face: Face,
        kids: Vec<Node>,
    },
    /// An image that is a file on the session's machine.
    Picture {
        path: String,
        alt: String,
    },
    /// Pictures standing on their own, side by side.
    Pictures(Vec<Node>),
}

#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct Element {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
}

impl Element {
    pub fn new(tag: &str, kids: Vec<Node>) -> Element {
        Element {
            tag: tag.into(),
            kids,
            ..Element::default()
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, name: &str, value: impl Into<String>) {
        self.attrs.retain(|(n, _)| n != name);
        self.attrs.push((name.into(), value.into()));
    }
}

impl Node {
    pub fn el(&self) -> Option<&Element> {
        match self {
            Node::El(e) => Some(e),
            _ => None,
        }
    }

    pub fn is(&self, tag: &str) -> bool {
        self.el().is_some_and(|e| e.tag == tag)
    }

    pub fn is_blank(&self) -> bool {
        matches!(self, Node::Text(t) if t.trim().is_empty())
    }

    /// The text inside, as a page's `textContent`.
    pub fn text(&self) -> String {
        match self {
            Node::Text(t) => t.clone(),
            Node::El(Element { kids, .. }) | Node::Path { kids, .. } => kids.iter().map(Node::text).collect(),
            Node::Picture { .. } | Node::Pictures(_) => String::new(),
        }
    }
}

const SYNTAX: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_AUTOLINKS);

/// `source` as elements, cleaned and with its links and paths marked. `growing`
/// says there is more of it to come.
pub fn parse(source: &str, paths: Paths, growing: bool) -> Vec<Node> {
    let mut nodes = read(source);
    if paths != Paths::Off {
        marks::unwrap_file_urls(&mut nodes);
    }
    let mut nodes = clean::sanitize(nodes);
    marks::link_bare_urls(&mut nodes);
    match paths {
        Paths::Off => {}
        Paths::Found => marks::mark_paths(&mut nodes),
        Paths::Written => marks::mark_written(&mut nodes),
    }
    if paths != Paths::Off {
        marks::mark_pictures(&mut nodes);
    }
    marks::harden(&mut nodes);
    if paths == Paths::Found {
        marks::group_pictures(&mut nodes, growing);
    }
    nodes
}

type Events<'a> = Vec<Event<'a>>;

/// The notes a message defines, and the ones it has pointed at so far.
#[derive(Default)]
struct Notes<'a> {
    bodies: Vec<(String, Events<'a>)>,
    /// Label and how many times it was pointed at, in the order first met.
    used: Vec<(String, usize)>,
}

fn label(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn read(source: &str) -> Vec<Node> {
    let mut notes = Notes::default();
    let mut body = Vec::new();
    // Notes can sit inside other notes' bodies, so each is lifted out whole.
    let mut open: Vec<(String, Events)> = Vec::new();
    let mut in_code = false;
    for event in Parser::new_ext(source, SYNTAX) {
        match event {
            Event::Start(Tag::FootnoteDefinition(name)) => open.push((label(&name), Vec::new())),
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some((name, events)) = open.pop()
                    && !notes.bodies.iter().any(|(n, _)| *n == name)
                {
                    notes.bodies.push((name, events));
                }
            }
            event => {
                let to = open.last_mut().map_or(&mut body, |(_, events)| events);
                match event {
                    Event::Start(Tag::CodeBlock(_)) => in_code = true,
                    Event::End(TagEnd::CodeBlock) => in_code = false,
                    _ => {}
                }
                // An address split over two events would never be found.
                match (to.last_mut(), event) {
                    (Some(Event::Text(before)), Event::Text(more)) if !in_code => {
                        *before = format!("{before}{more}").into()
                    }
                    (_, event) => to.push(event),
                }
            }
        }
    }
    let mut out = Builder::default();
    write(&mut out, &body, &mut notes);
    write_notes(&mut out, &mut notes);
    out.finish()
}

fn write_notes(out: &mut Builder, notes: &mut Notes) {
    if notes.used.is_empty() {
        return;
    }
    out.start(
        "section",
        vec![
            ("data-footnotes".into(), String::new()),
            ("class".into(), "footnotes".into()),
        ],
    );
    out.start("h2", vec![("class".into(), "sr-only".into())]);
    out.text("Footnotes");
    out.end("h2");
    out.start("ol", Vec::new());
    let mut at = 0;
    // A note's own body can point at another, which lengthens the list.
    while let Some((name, _)) = notes.used.get(at).cloned() {
        let events = notes
            .bodies
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, e)| e.clone())
            .unwrap_or_default();
        out.start("li", vec![("id".into(), format!("fn-{}", encode(&name)))]);
        // The way back sits in the note's last paragraph, not under it.
        let tail = matches!(events.last(), Some(Event::End(TagEnd::Paragraph)));
        write(out, &events[..events.len() - usize::from(tail)], notes);
        let times = notes.used[at].1;
        for n in 1..=times {
            if tail || n > 1 {
                out.text(" ");
            }
            let again = if n > 1 { format!("-{n}") } else { String::new() };
            let href = format!("#user-content-fnref-{}{again}", encode(&name));
            let name = format!("Back to reference {}{again}", at + 1);
            let attrs = [
                ("href", href),
                ("data-footnote-backref", String::new()),
                ("aria-label", name),
                ("class", "data-footnote-backref".into()),
            ];
            out.start("a", attrs.map(|(n, v)| (n.into(), v)).into());
            out.text("↩");
            if n > 1 {
                out.start("sup", Vec::new());
                out.text(&n.to_string());
                out.end("sup");
            }
            out.end("a");
        }
        if tail {
            out.end("p");
        }
        out.end("li");
        at += 1;
    }
    out.end("ol");
    out.end("section");
}

fn write<'a>(out: &mut Builder, events: &[Event<'a>], notes: &mut Notes<'a>) {
    let mut align: Vec<Vec<Alignment>> = Vec::new();
    let mut cell = 0;
    let mut head = false;
    let mut links = 0;
    let mut at = 0;
    while let Some(event) = events.get(at) {
        at += 1;
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.start("p", Vec::new()),
                Tag::Heading { level, .. } => out.start(HEADINGS[*level as usize - 1], Vec::new()),
                Tag::BlockQuote(_) => out.start("blockquote", Vec::new()),
                Tag::CodeBlock(kind) => {
                    let mut code = String::new();
                    while let Some(Event::Text(t)) = events.get(at) {
                        code.push_str(t);
                        at += 1;
                    }
                    at += 1;
                    write_code(out, kind, code);
                }
                Tag::HtmlBlock => {
                    // One raw block, or a tag cut by a line end would be lost.
                    let mut raw = String::new();
                    while let Some(Event::Html(t) | Event::Text(t)) = events.get(at) {
                        raw.push_str(t);
                        at += 1;
                    }
                    at += 1;
                    out.raw(&raw);
                }
                Tag::List(start) => {
                    let attrs = start.filter(|n| *n != 1).map(|n| ("start".into(), n.to_string()));
                    let mut attrs: Vec<_> = attrs.into_iter().collect();
                    if has_tasks(&events[at..]) {
                        attrs.push(("class".into(), "contains-task-list".into()));
                    }
                    out.start(if start.is_some() { "ol" } else { "ul" }, attrs);
                }
                Tag::Item => {
                    let task = matches!(events.get(at), Some(Event::TaskListMarker(_)))
                        || matches!(
                            (events.get(at), events.get(at + 1)),
                            (Some(Event::Start(Tag::Paragraph)), Some(Event::TaskListMarker(_)))
                        );
                    let class = task.then(|| ("class".into(), "task-list-item".into()));
                    out.start("li", class.into_iter().collect());
                }
                Tag::Table(columns) => {
                    align.push(columns.clone());
                    out.start("table", Vec::new());
                }
                Tag::TableHead => {
                    (cell, head) = (0, true);
                    out.start("thead", Vec::new());
                    out.start("tr", Vec::new());
                }
                Tag::TableRow => {
                    cell = 0;
                    // One body for every row, not one each.
                    if !matches!(events.get(at.wrapping_sub(2)), Some(Event::End(TagEnd::TableRow))) {
                        out.start("tbody", Vec::new());
                    }
                    out.start("tr", Vec::new());
                }
                Tag::TableCell => {
                    let side = match align.last().and_then(|a| a.get(cell)) {
                        Some(Alignment::Left) => Some("left"),
                        Some(Alignment::Center) => Some("center"),
                        Some(Alignment::Right) => Some("right"),
                        _ => None,
                    };
                    let side = side.map(|s| ("align".into(), s.into()));
                    out.start(if head { "th" } else { "td" }, side.into_iter().collect());
                }
                Tag::Emphasis => out.start("em", Vec::new()),
                Tag::Strong => out.start("strong", Vec::new()),
                Tag::Strikethrough => out.start("del", Vec::new()),
                Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    ..
                } => {
                    links += 1;
                    let href = match link_type {
                        LinkType::Email => encode(&format!("mailto:{dest_url}")),
                        _ => encode(dest_url),
                    };
                    let mut attrs = vec![("href".into(), href)];
                    if !title.is_empty() {
                        attrs.push(("title".into(), title.to_string()));
                    }
                    out.start("a", attrs);
                }
                Tag::Image { dest_url, title, .. } => {
                    let mut alt = String::new();
                    let mut depth = 1;
                    while let Some(event) = events.get(at) {
                        at += 1;
                        match event {
                            Event::Start(Tag::Image { .. }) => depth += 1,
                            Event::End(TagEnd::Image) => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            Event::Text(t) | Event::Code(t) => alt.push_str(t),
                            Event::SoftBreak | Event::HardBreak => alt.push('\n'),
                            _ => {}
                        }
                    }
                    let mut attrs = vec![("src".into(), encode(dest_url)), ("alt".into(), alt)];
                    if !title.is_empty() {
                        attrs.push(("title".into(), title.to_string()));
                    }
                    out.start("img", attrs);
                }
                Tag::FootnoteDefinition(_) => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => out.end("p"),
                TagEnd::Heading(level) => out.end(HEADINGS[*level as usize - 1]),
                TagEnd::BlockQuote(_) => out.end("blockquote"),
                TagEnd::List(ordered) => out.end(if *ordered { "ol" } else { "ul" }),
                TagEnd::Item => out.end("li"),
                TagEnd::Table => {
                    align.pop();
                    out.end("table");
                }
                TagEnd::TableHead => {
                    head = false;
                    out.end("tr");
                    out.end("thead");
                }
                TagEnd::TableRow => {
                    out.end("tr");
                    if !matches!(events.get(at), Some(Event::Start(Tag::TableRow))) {
                        out.end("tbody");
                    }
                }
                TagEnd::TableCell => {
                    cell += 1;
                    out.end(if head { "th" } else { "td" });
                }
                TagEnd::Emphasis => out.end("em"),
                TagEnd::Strong => out.end("strong"),
                TagEnd::Strikethrough => out.end("del"),
                TagEnd::Link => {
                    links -= 1;
                    out.end("a");
                }
                TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::Image | TagEnd::FootnoteDefinition => {}
            },
            Event::Text(t) if links > 0 => out.text(t),
            Event::Text(t) => write_text(out, t),
            Event::Code(t) => {
                out.start("code", Vec::new());
                out.text(t);
                out.end("code");
            }
            Event::Html(t) | Event::InlineHtml(t) => out.raw(t),
            Event::InlineMath(t) | Event::DisplayMath(t) => out.text(t),
            Event::SoftBreak => out.text("\n"),
            Event::HardBreak => {
                out.start("br", Vec::new());
                out.text("\n");
            }
            Event::Rule => out.start("hr", Vec::new()),
            Event::TaskListMarker(done) => {
                let mut attrs = vec![("type".into(), "checkbox".into()), ("disabled".into(), String::new())];
                if *done {
                    attrs.push(("checked".into(), String::new()));
                }
                out.start("input", attrs);
                out.text(" ");
            }
            Event::FootnoteReference(name) => write_note_link(out, name, notes),
        }
    }
}

/// Text with the addresses the parser leaves alone linked: every bare email,
/// and a URL after a mark such as a quote.
fn write_text(out: &mut Builder, text: &str) {
    let mut from = 0;
    // Kept while it lies ahead, or a line of emails reads the rest again for each.
    let mut url = find_url(text, 0);
    loop {
        let email = find_email(text, from).map(|(start, end)| (start, end, "mailto:"));
        if url.is_some_and(|(start, ..)| start < from) {
            url = find_url(text, from);
        }
        let found = match (email, url) {
            (Some(e), Some(u)) => Some(if u.0 <= e.0 { u } else { e }),
            (e, u) => e.or(u),
        };
        let Some((start, end, scheme)) = found else { break };
        out.text(&text[from..start]);
        out.start(
            "a",
            vec![("href".into(), encode(&format!("{scheme}{}", &text[start..end])))],
        );
        out.text(&text[start..end]);
        out.end("a");
        from = end;
    }
    out.text(&text[from..]);
}

/// GFM's autolink as `mdast-util-gfm-autolink-literal` finds it in plain text.
fn find_url(text: &str, from: usize) -> Option<(usize, usize, &'static str)> {
    let mut at = from;
    while at < text.len() {
        let rest = &text[at..];
        let starts = |p: &str| rest.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
        let (skip, scheme) = match () {
            () if starts("https://") => (8, ""),
            () if starts("http://") => (7, ""),
            () if starts("www.") => (0, "http://"),
            () => {
                at += rest.chars().next().map_or(1, char::len_utf8);
                continue;
            }
        };
        let before = text[..at].chars().next_back();
        let body = &rest[skip..];
        let host = body
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')))
            .unwrap_or(body.len());
        if before.is_none_or(|c| !c.is_alphanumeric()) && is_domain(&body[..host]) {
            let end = body.find([' ', '\t', '\r', '\n']).unwrap_or(body.len());
            let kept = without_tail(&body[..end]);
            if kept > 0 {
                return Some((at, at + skip + kept, scheme));
            }
        }
        if skip > 0
            && let Some(len) = undotted(&text[..at], body)
        {
            return Some((at, at + skip + len, scheme));
        }
        at += skip.max(3);
    }
    None
}

/// The rule `micromark-extension-gfm-autolink-literal` tries first, which takes
/// a host with no dot, such as `localhost:3000`. Off inside an open bracket.
fn undotted(before: &str, body: &str) -> Option<usize> {
    let open = before.chars().fold(0usize, |open, c| match c {
        '[' => open + 1,
        ']' => open.saturating_sub(1),
        _ => open,
    });
    let named = body.starts_with(char::is_alphanumeric);
    if open > 0 || !named || before.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let host = body
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '.' | '_')))
        .unwrap_or(body.len());
    if body[..host]
        .trim_end_matches(['.', '_'])
        .rsplit('.')
        .take(2)
        .any(|part| part.contains('_'))
    {
        return None;
    }
    let end = body.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(body.len());
    Some(without_tail(body[..end].trim_end_matches(['*', '_', '~'])))
}

fn is_domain(host: &str) -> bool {
    let sound =
        |part: &str| part.is_empty() || !part.contains('_') && part.contains(|c: char| c.is_ascii_alphanumeric());
    let mut parts = host.rsplit('.');
    let last = parts.next().is_some_and(sound);
    last && parts.next().is_some_and(sound)
}

/// How much of `url` is left once the marks that end a sentence come off. A
/// bracket the address opened is its own.
fn without_tail(url: &str) -> usize {
    let mut kept = url
        .trim_end_matches(['!', '"', '&', '\'', ')', ',', '.', ':', ';', '<', '>', '?', ']', '}'])
        .len();
    let count = |c| url[..kept].matches(c).count();
    let (opened, mut closed) = (count('('), count(')'));
    while let Some(next) = url[kept..].find(')').filter(|_| opened > closed) {
        kept += next + 1;
        closed += 1;
    }
    kept
}

fn find_email(text: &str, from: usize) -> Option<(usize, usize)> {
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '+');
    let host = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    for (at, _) in text[from..].match_indices('@') {
        let at = from + at;
        let run = text[from..at].trim_end_matches(name).len() + from;
        // A name starts after a space or a mark, and not after a slash.
        let start = (run..at).find(|&i| {
            let before = text[..i].chars().next_back();
            before.is_none_or(|c| !c.is_alphanumeric() && c != '/')
        });
        let mut end = at + 1;
        let mut labels = 0;
        loop {
            let label = text[end..].find(|c| !host(c)).unwrap_or(text.len() - end);
            if label == 0 {
                break;
            }
            (end, labels) = (end + label, labels + 1);
            let more = text[end..].strip_prefix('.').is_some_and(|rest| rest.starts_with(host));
            if !more {
                break;
            }
            end += 1;
        }
        let sound = labels > 1 && text[..end].ends_with(|c: char| c.is_ascii_alphabetic());
        if let Some(start) = start.filter(|_| sound) {
            return Some((start, end));
        }
    }
    None
}

const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];

/// Whether the list just opened holds a task item of its own.
fn has_tasks(rest: &[Event]) -> bool {
    let mut depth = 0;
    for (i, event) in rest.iter().enumerate() {
        match event {
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) if depth == 0 => return false,
            Event::End(TagEnd::List(_)) => depth -= 1,
            Event::TaskListMarker(_) if depth == 0 => {
                // Not one in a quote inside the item, which is another list's.
                let before = rest[..i].last();
                return matches!(before, Some(Event::Start(Tag::Item | Tag::Paragraph)));
            }
            _ => {}
        }
    }
    false
}

fn write_code(out: &mut Builder, kind: &CodeBlockKind, mut code: String) {
    // One the text ends before closing still ends its last line.
    if !code.is_empty() && !code.ends_with('\n') {
        code.push('\n');
    }
    let info = match kind {
        CodeBlockKind::Fenced(info) => info.trim(),
        CodeBlockKind::Indented => "",
    };
    let lang = info.split_whitespace().next().unwrap_or_default();
    let class = (!lang.is_empty()).then(|| ("class".into(), format!("language-{lang}")));
    out.start("pre", Vec::new());
    out.start("code", class.into_iter().collect());
    out.text(&code);
    out.end("code");
    out.end("pre");
}

fn write_note_link(out: &mut Builder, raw: &str, notes: &mut Notes) {
    let name = label(raw);
    if !notes.bodies.iter().any(|(n, _)| *n == name) {
        return out.text(&format!("[^{raw}]"));
    }
    let at = notes.used.iter().position(|(n, _)| *n == name).unwrap_or_else(|| {
        notes.used.push((name.clone(), 0));
        notes.used.len() - 1
    });
    notes.used[at].1 += 1;
    let times = notes.used[at].1;
    let id = encode(&name);
    let again = if times > 1 { format!("-{times}") } else { String::new() };
    let attrs = [
        ("href", format!("#user-content-fn-{id}")),
        ("id", format!("user-content-fnref-{id}{again}")),
        ("data-footnote-ref", String::new()),
    ];
    out.start("sup", Vec::new());
    out.start("a", attrs.map(|(n, v)| (n.into(), v)).into());
    out.text(&(at + 1).to_string());
    out.end("a");
    out.end("sup");
}

/// micromark's `normalizeUri`: escapes what a URL can't hold and leaves the
/// escapes already there.
fn encode(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    let bytes = url.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        let escape = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_alphanumeric);
        let kept = match b {
            b'%' => escape(i + 1) && escape(i + 2),
            _ => b.is_ascii_alphanumeric() || b"!#$&'()*+,-./:;=?@_~".contains(&b),
        };
        if kept {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
