//! What a reply's markdown gains once parsed (`lib/markdownPlugins.ts`): bare
//! hosts and file paths become links, local pictures are taken out of the web's
//! hands, and a link that can't be followed keeps only its words.
//!
//! React runs these over an HTML tree, so this is that tree cut to what the
//! rules read. A caller with a parser of its own can ask [`file_link`],
//! [`code_path`], [`web_link`] and the rest directly. React's block round each
//! table cell is not here: it only gives CSS an element to cap.

use std::sync::LazyLock;

use regex::Regex;
use url::Url;

use crate::file_path::{find_agent_paths, is_file_path, is_relative_path, split_locator};
use crate::highlight::find_bare_urls;
use crate::space::trim;

/// Parsed markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Element(Element),
    /// A run that opens a file.
    File(FileRun),
    /// A picture on the session's machine. A relative path is against its cwd.
    Picture {
        path: String,
        alt: Option<String>,
    },
    /// Pictures that stood on their own, drawn side by side.
    PictureRow(Vec<Node>),
}

/// An HTML element, by its lower-case tag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub tag: String,
    /// A link's address, `None` once it is judged unsafe.
    pub href: Option<String>,
    /// A picture's source, the same.
    pub src: Option<String>,
    pub alt: Option<String>,
    pub children: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRun {
    pub file: FileRef,
    pub from: FileSource,
    /// The text as written, its locator included.
    pub children: Vec<Node>,
}

/// A file and the line to land on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    /// Maybe relative to the session's cwd. A link's escapes are resolved.
    pub path: String,
    pub line: Option<u32>,
}

impl FileRef {
    fn new(path: impl Into<String>, line: Option<u32>) -> FileRef {
        FileRef {
            path: path.into(),
            // `:0` names no line.
            line: line.filter(|line| *line > 0),
        }
    }
}

/// How a file came to be named, which decides how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSource {
    /// A path in a sentence, drawn as `@name:12`.
    Prose,
    /// A markdown link, which keeps its label and a link's look.
    Link,
    /// Inline code that is a path and nothing else, which keeps its text.
    Code,
}

/// Which files a text's links may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// None: an issue or a review names somebody else's checkout.
    None,
    /// An agent's own reply: links, and paths in its prose.
    Agent,
    /// A document on the reader's machine: the links its author wrote, looser
    /// (`guide.md`, `docs/`), and its prose left alone.
    Written,
}

/// Every pass React runs for `files`, in its order.
pub fn mark(nodes: &mut Vec<Node>, files: Files) {
    if files != Files::None {
        unwrap_file_urls(nodes);
    }
    drop_unsafe_schemes(nodes);
    link_bare_urls(nodes);
    match files {
        Files::None => {}
        Files::Agent => mark_file_paths(nodes),
        Files::Written => mark_file_links(nodes),
    }
    if files != Files::None {
        mark_local_pictures(nodes);
    }
    harden(nodes);
    if files == Files::Agent {
        group_picture_rows(nodes);
    }
}

/// Fences, inline code and links are not prose: a path in a command is copied
/// as written, and one in a link already belongs to it.
fn is_prose(tag: &str) -> bool {
    !matches!(tag, "pre" | "code" | "a" | "script" | "style")
}

fn text(value: &str) -> Node {
    Node::Text(value.to_string())
}

/// `value` with each `found` range replaced by `link`'s node.
fn split_text<T>(
    value: &str,
    found: Vec<T>,
    range: impl Fn(&T) -> (usize, usize),
    link: impl Fn(T) -> Node,
) -> Vec<Node> {
    let mut out = Vec::new();
    let mut at = 0;
    for hit in found {
        let (start, end) = range(&hit);
        if start > at {
            out.push(text(&value[at..start]));
        }
        out.push(link(hit));
        at = end;
    }
    if at < value.len() {
        out.push(text(&value[at..]));
    }
    out
}

/// Turns every bare host in prose into a link, by the rule a prompt's bubble uses.
pub fn link_bare_urls(nodes: &mut Vec<Node>) {
    *nodes = std::mem::take(nodes)
        .into_iter()
        .flat_map(|node| match node {
            Node::Text(value) => {
                let found = find_bare_urls(&value);
                split_text(
                    &value,
                    found,
                    |url| (url.start, url.end),
                    |url| {
                        Node::Element(Element {
                            tag: "a".into(),
                            children: vec![text(&value[url.start..url.end])],
                            href: Some(url.href),
                            ..Element::default()
                        })
                    },
                )
            }
            Node::Element(mut element) => {
                if is_prose(&element.tag) {
                    link_bare_urls(&mut element.children);
                }
                vec![Node::Element(element)]
            }
            other => vec![other],
        })
        .collect();
}

/// Marks every file an agent's reply names: its links, inline code that is a
/// path alone, and paths in its prose.
pub fn mark_file_paths(nodes: &mut Vec<Node>) {
    *nodes = std::mem::take(nodes)
        .into_iter()
        .flat_map(|node| match node {
            Node::Text(value) => split_text(
                &value,
                find_agent_paths(&value),
                |found| (found.start, found.end),
                |found| {
                    Node::File(FileRun {
                        children: vec![text(&value[found.start..found.end])],
                        file: FileRef::new(found.path, found.line),
                        from: FileSource::Prose,
                    })
                },
            ),
            Node::Element(mut element) => {
                if let Some(file) = linked(&element, file_link) {
                    return vec![file_run(file, element.children)];
                }
                if let Some(file) = whole_code_path(&element) {
                    element.children = vec![Node::File(FileRun {
                        file,
                        from: FileSource::Code,
                        children: element.children,
                    })];
                } else if is_prose(&element.tag) {
                    mark_file_paths(&mut element.children);
                }
                vec![Node::Element(element)]
            }
            other => vec![other],
        })
        .collect();
}

/// Marks the links a document's author wrote to files, and leaves its prose alone.
pub fn mark_file_links(nodes: &mut [Node]) {
    for node in nodes {
        let Node::Element(element) = node else { continue };
        if let Some(file) = linked(element, document_link) {
            *node = file_run(file, std::mem::take(&mut element.children));
        } else if is_prose(&element.tag) {
            mark_file_links(&mut element.children);
        }
    }
}

fn linked(element: &Element, rule: impl Fn(&str) -> Option<FileRef>) -> Option<FileRef> {
    if element.tag != "a" {
        return None;
    }
    rule(element.href.as_deref()?)
}

fn file_run(file: FileRef, children: Vec<Node>) -> Node {
    Node::File(FileRun {
        file,
        from: FileSource::Link,
        children,
    })
}

fn whole_code_path(element: &Element) -> Option<FileRef> {
    match element.children.as_slice() {
        [Node::Text(value)] if element.tag == "code" => code_path(value),
        _ => None,
    }
}

/// The file inline code names, where the whole of it is one path. A command
/// holding a path is left alone.
pub fn code_path(code: &str) -> Option<FileRef> {
    match <[_; 1]>::try_from(find_agent_paths(code)) {
        Ok([found]) if found.start == 0 && found.end == code.len() => Some(FileRef::new(found.path, found.line)),
        _ => None,
    }
}

/// The file a link in an agent's reply names, where its address is no page:
/// `[Footer.js](/Users/me/app/Footer.js:12)`. An escaped space is how markdown
/// writes one in a path.
pub fn file_link(href: &str) -> Option<FileRef> {
    let decoded = decoded(href);
    let (path, line) = split_locator(&decoded);
    (is_file_path(path) || is_relative_path(path)).then(|| FileRef::new(path, line))
}

/// The file a document's own link names: any address with no scheme, so
/// `guide.md`, `../README.md` and `docs/` all mean the file beside it. A bare
/// relative path gets `./`, so it still reads as a path.
pub fn document_link(href: &str) -> Option<FileRef> {
    let raw = trim(href);
    let raw = match raw.split_once('?') {
        Some((path, query)) => format!("{path}{}", query.find('#').map_or("", |hash| &query[hash..])),
        None => raw.to_string(),
    };
    if raw.is_empty() || has_scheme(&raw) || raw.starts_with("//") || raw.starts_with('#') {
        return None;
    }
    // A heading's anchor names a place this view cannot scroll to; `#L12` is a line.
    let bare = match raw.split_once('#') {
        Some((path, hash)) if !is_line(hash) => path,
        _ => raw.as_str(),
    };
    let decoded = decoded(bare);
    let (path, line) = split_locator(&decoded);
    if path.is_empty() || path.starts_with(['~', '$']) {
        return None;
    }
    let path = if path.starts_with(['/', '.']) {
        path.to_string()
    } else {
        format!("./{path}")
    };
    Some(FileRef::new(path, line))
}

/// Whether the part after a `#` is a line, `L12`.
fn is_line(hash: &str) -> bool {
    hash.strip_prefix('L')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `url` opens with a scheme.
fn has_scheme(url: &str) -> bool {
    static SCHEME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("an address's scheme"));
    SCHEME.is_match(url)
}

/// `href` with its escapes resolved, or as it is where they don't resolve: a
/// link nobody can decode is still a link.
fn decoded(href: &str) -> String {
    let mut bytes = Vec::with_capacity(href.len());
    let mut rest = href.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first != b'%' {
            bytes.push(*first);
            continue;
        }
        let hex = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
        let (Some(high), Some(low)) = (hex(tail.first()), hex(tail.get(1))) else {
            return href.to_string();
        };
        bytes.push((high * 16 + low) as u8);
        rest = &tail[2..];
    }
    String::from_utf8(bytes).unwrap_or_else(|_| href.to_string())
}

/// The file a picture's source names. `None` for a web address, a `data:` one,
/// and `~/` or `$HOME/`, which nothing here has a home to resolve against.
pub fn local_picture(src: &str) -> Option<String> {
    let raw = decoded(trim(src));
    let elsewhere = has_scheme(&raw) || raw.starts_with("//") || raw.starts_with(['#', '~', '$']);
    (!raw.is_empty() && !elsewhere).then_some(raw)
}

fn each_element(nodes: &mut [Node], visit: &mut impl FnMut(&mut Element)) {
    for node in nodes {
        match node {
            Node::Element(element) => {
                visit(element);
                each_element(&mut element.children, visit);
            }
            Node::File(FileRun { children, .. }) | Node::PictureRow(children) => each_element(children, visit),
            Node::Text(_) | Node::Picture { .. } => {}
        }
    }
}

/// A picture's `file:///a/b.png` as `/a/b.png`, before its scheme drops it.
fn unwrap_file_urls(nodes: &mut [Node]) {
    each_element(nodes, &mut |element| {
        let Some(src) = element.src.as_deref().filter(|_| element.tag == "img").map(trim) else {
            return;
        };
        if src
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:///"))
        {
            element.src = Some(src[7..].to_string());
        }
    });
}

/// The half of React's sanitiser that reads addresses. Dropping tags is for
/// whoever parses the HTML.
fn drop_unsafe_schemes(nodes: &mut [Node]) {
    each_element(nodes, &mut |element| {
        element.href = element.href.take().filter(|href| scheme_allowed(href, &LINK_SCHEMES));
        element.src = element.src.take().filter(|src| scheme_allowed(src, &PICTURE_SCHEMES));
    });
}

const LINK_SCHEMES: [&str; 8] = ["http", "https", "irc", "ircs", "mailto", "xmpp", "tel", "streamdown"];
const PICTURE_SCHEMES: [&str; 3] = ["http", "https", "streamdown"];

/// Whether `url` has one of `schemes` or none at all: a colon past the first
/// `/`, `?` or `#` opens no scheme.
fn scheme_allowed(url: &str, schemes: &[&str]) -> bool {
    match url.find([':', '/', '?', '#']) {
        Some(at) if url[at..].starts_with(':') => schemes.contains(&&url[..at]),
        _ => true,
    }
}

/// Takes every picture naming a local file out of the web's hands.
pub fn mark_local_pictures(nodes: &mut [Node]) {
    for node in nodes {
        match node {
            Node::Element(element) => {
                let src = element.src.as_deref().filter(|_| element.tag == "img");
                if let Some(path) = src.and_then(local_picture) {
                    let alt = element.alt.take().filter(|alt| !alt.is_empty());
                    *node = Node::Picture { path, alt };
                } else {
                    mark_local_pictures(&mut element.children);
                }
            }
            Node::File(FileRun { children, .. }) => mark_local_pictures(children),
            _ => {}
        }
    }
}

/// Unwraps every link that can't be followed to its own words, and every
/// picture that can't be fetched to its alt text. Nothing is added beside them:
/// `<a href="#">` round a badge is an ordinary thing for a review bot to write.
fn harden(nodes: &mut Vec<Node>) {
    nodes.retain_mut(|node| {
        let element = match node {
            Node::Element(element) => element,
            Node::File(FileRun { children, .. }) => {
                harden(children);
                return true;
            }
            _ => return true,
        };
        harden(&mut element.children);
        match element.tag.as_str() {
            "a" => {
                element.href = element.href.as_deref().and_then(web_link);
                if element.href.is_none() {
                    element.tag = "span".into();
                }
            }
            "img" => {
                element.src = element.src.as_deref().and_then(web_picture);
                if element.src.is_none() {
                    let Some(alt) = element.alt.take().filter(|alt| !alt.is_empty()) else {
                        return false;
                    };
                    element.tag = "span".into();
                    element.children = vec![text(&alt)];
                }
            }
            _ => {}
        }
        true
    });
}

/// The address a link may open, spelled as a browser would, or `None` where it
/// leads nowhere safe or nowhere at all: a bare `#`, a bare `src/a.ts`.
pub fn web_link(href: &str) -> Option<String> {
    if !scheme_allowed(href, &LINK_SCHEMES) {
        return None;
    }
    if let Some(written) = href.strip_prefix('#') {
        let hash = Url::parse(BASE).ok()?.join(href).ok()?.fragment().map(str::to_string)?;
        return (!hash.is_empty() && written == hash).then(|| href.to_string());
    }
    resolved(href)
}

/// The address a picture may be fetched from, or `None`. Ask [`local_picture`]
/// first: a file's path reads as an address here.
pub fn web_picture(src: &str) -> Option<String> {
    if !scheme_allowed(src, &PICTURE_SCHEMES) {
        return None;
    }
    resolved(src)
}

const BASE: &str = "http://example.com";

fn resolved(address: &str) -> Option<String> {
    if let Ok(url) = Url::parse(address) {
        return Some(url.to_string());
    }
    if !["/", "./", "../"].iter().any(|opening| address.starts_with(opening)) {
        return None;
    }
    let url = Url::parse(BASE).ok()?.join(address).ok()?;
    let mut path = url.path().to_string();
    // `//host/x` on its own would name another machine.
    if path.starts_with("//") {
        path.insert_str(0, "/.");
    }
    let query = url
        .query()
        .filter(|q| !q.is_empty())
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let hash = url
        .fragment()
        .filter(|f| !f.is_empty())
        .map(|f| format!("#{f}"))
        .unwrap_or_default();
    Some(path + &query + &hash)
}

/// Gathers every run of picture-only paragraphs into one row, so four
/// screenshots on four lines sit side by side. Last, since a picture that was
/// blocked is text by then and ends the run.
fn group_picture_rows(nodes: &mut Vec<Node>) {
    let mut out: Vec<Node> = Vec::with_capacity(nodes.len());
    let mut open_row = None;
    for mut node in std::mem::take(nodes) {
        if let Some(pictures) = take_pictures(&mut node) {
            let at = *open_row.get_or_insert(out.len());
            match out.get_mut(at) {
                Some(Node::PictureRow(row)) => row.extend(pictures),
                _ => out.push(Node::PictureRow(pictures)),
            }
            continue;
        }
        // The newline between two paragraphs does not end a run.
        if open_row.is_none() || !is_gap(&node) {
            open_row = None;
            if let Node::Element(Element { children, .. }) | Node::File(FileRun { children, .. }) = &mut node {
                group_picture_rows(children);
            }
        }
        out.push(node);
    }
    *nodes = out;
}

/// A paragraph's pictures where it holds nothing else. One inside a link is not
/// one: a badge row is links, and the link is what a click there means.
fn take_pictures(node: &mut Node) -> Option<Vec<Node>> {
    let Node::Element(paragraph) = node else { return None };
    if paragraph.tag != "p" || !paragraph.children.iter().any(is_picture) {
        return None;
    }
    if !paragraph
        .children
        .iter()
        .all(|child| is_picture(child) || is_gap(child))
    {
        return None;
    }
    paragraph.children.retain(is_picture);
    Some(std::mem::take(&mut paragraph.children))
}

fn is_picture(node: &Node) -> bool {
    match node {
        Node::Picture { .. } => true,
        Node::Element(element) => element.tag == "img",
        _ => false,
    }
}

fn is_gap(node: &Node) -> bool {
    match node {
        Node::Text(value) => trim(value).is_empty(),
        Node::Element(element) => element.tag == "br",
        _ => false,
    }
}

#[cfg(test)]
mod tests;
