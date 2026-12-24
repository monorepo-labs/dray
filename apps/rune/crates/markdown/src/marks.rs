//! The passes over a message's tree that turn what it names into things that
//! open: bare hosts, file paths, local pictures (`lib/markdownPlugins.ts`).

use crate::tree::{Element, Face, Node};
use ui_text::file_path::find_agent_paths;
use ui_text::highlight::find_bare_urls;
use ui_text::marks::{FileRef, code_path, document_link, file_link, local_picture, web_link, web_picture};

/// Tags whose text is not prose, so not searched.
fn is_prose(tag: &str) -> bool {
    !matches!(tag, "pre" | "code" | "a" | "script" | "style")
}

/// Turns every bare host in prose into a link.
pub fn link_bare_urls(nodes: &mut Vec<Node>) {
    split_text(nodes, &|text| {
        let found = find_bare_urls(text).into_iter();
        let link = |label: &str, href: String| {
            let mut a = Element::new("a", vec![Node::Text(label.into())]);
            a.set("href", href);
            Node::El(a)
        };
        found
            .map(|u| (u.start, u.end, link(&text[u.start..u.end], u.href)))
            .collect()
    });
}

type Cut = (usize, usize, Node);

/// Cuts every run of prose at what `find` names, and keeps the text between.
fn split_text(nodes: &mut Vec<Node>, find: &dyn Fn(&str) -> Vec<Cut>) {
    let mut at = 0;
    while at < nodes.len() {
        let cuts = match &mut nodes[at] {
            Node::Text(text) => find(text),
            Node::El(e) => {
                if is_prose(&e.tag) {
                    split_text(&mut e.kids, find);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        if cuts.is_empty() {
            at += 1;
            continue;
        }
        let Node::Text(text) = nodes.remove(at) else { return };
        let mut from = 0;
        for (start, end, node) in cuts {
            if start > from {
                nodes.insert(at, Node::Text(text[from..start].into()));
                at += 1;
            }
            nodes.insert(at, node);
            at += 1;
            from = end;
        }
        if from < text.len() {
            nodes.insert(at, Node::Text(text[from..].into()));
            at += 1;
        }
    }
}

/// Marks every path an agent names: in its prose, alone in inline code, or as
/// a link it wrote.
pub fn mark_paths(nodes: &mut Vec<Node>) {
    mark_links(nodes, &|e| link(e, file_link).or_else(|| code(e)));
    split_text(nodes, &|text| {
        let found = find_agent_paths(text).into_iter();
        found
            .map(|p| {
                let kids = vec![Node::Text(text[p.start..p.end].into())];
                let (path, line, face) = (p.path, p.line, Face::Prose);
                (p.start, p.end, Node::Path { path, line, face, kids })
            })
            .collect()
    });
}

/// Marks the file links a document's author wrote, and leaves its prose alone.
pub fn mark_written(nodes: &mut [Node]) {
    mark_links(nodes, &|e| link(e, document_link));
}

fn mark_links(nodes: &mut [Node], read: &dyn Fn(&mut Element) -> Option<Node>) {
    for node in nodes {
        let Node::El(e) = node else { continue };
        if let Some(path) = read(e) {
            *node = path;
        } else if is_prose(&e.tag) {
            mark_links(&mut e.kids, read);
        }
    }
}

fn link(e: &mut Element, rule: fn(&str) -> Option<FileRef>) -> Option<Node> {
    let file = rule(e.attr("href").filter(|_| e.tag == "a")?)?;
    Some(path(file, Face::Link, std::mem::take(&mut e.kids)))
}

fn path(file: FileRef, face: Face, kids: Vec<Node>) -> Node {
    let FileRef { path, line } = file;
    Node::Path { path, line, face, kids }
}

/// Inline code whose whole text is one path. A command holding one is left alone.
fn code(e: &mut Element) -> Option<Node> {
    let [Node::Text(text)] = e.kids.as_slice() else {
        return None;
    };
    let file = code_path(text).filter(|_| e.tag == "code")?;
    let marked = path(file, Face::Code, std::mem::take(&mut e.kids));
    Some(Node::El(Element::new("code", vec![marked])))
}

/// Turns an image's `file:///a/b.png` into `/a/b.png`, before the cleaning
/// drops it for its scheme.
pub fn unwrap_file_urls(nodes: &mut [Node]) {
    for node in nodes {
        let Node::El(e) = node else { continue };
        if e.tag == "img"
            && let Some(src) = e.attr("src").map(str::trim)
            && src.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("file:///"))
        {
            let path = src[7..].to_string();
            e.set("src", path);
        }
        unwrap_file_urls(&mut e.kids);
    }
}

/// Swaps every image naming a local file for the picture it is.
pub fn mark_pictures(nodes: &mut [Node]) {
    for node in nodes {
        let kids = match node {
            Node::El(e) if e.tag == "img" => {
                if let Some(path) = e.attr("src").and_then(local_picture) {
                    let alt = e.attr("alt").unwrap_or_default().to_string();
                    *node = Node::Picture { path, alt };
                }
                continue;
            }
            Node::El(e) => &mut e.kids,
            Node::Path { kids, .. } => kids,
            _ => continue,
        };
        mark_pictures(kids);
    }
}

/// A paragraph's pictures where it holds nothing else. One inside a link is
/// not one: a badge row is links, and the link is what a click there means.
fn pictures_of(node: &mut Node) -> Option<Vec<Node>> {
    let Node::El(e) = node else { return None };
    let gap = |n: &Node| n.is_blank() || n.is("br");
    let picture = |n: &Node| n.is("img") || matches!(n, Node::Picture { .. });
    let only = e.tag == "p" && e.kids.iter().all(|n| gap(n) || picture(n)) && e.kids.iter().any(picture);
    only.then(|| std::mem::take(&mut e.kids).into_iter().filter(picture).collect())
}

/// Gathers each run of paragraphs that hold only pictures into one row. A
/// message still being written has a row for each: Streamdown draws every
/// block of it apart.
pub fn group_pictures(nodes: &mut Vec<Node>, growing: bool) {
    let mut out: Vec<Node> = Vec::with_capacity(nodes.len());
    let mut row: Option<usize> = None;
    for mut node in std::mem::take(nodes) {
        if let Some(mut found) = pictures_of(&mut node) {
            if let Some(Node::Pictures(all)) = row.filter(|_| !growing).and_then(|i| out.get_mut(i)) {
                all.append(&mut found);
            } else {
                row = Some(out.len());
                out.push(Node::Pictures(found));
            }
            continue;
        }
        // The newline between two paragraphs does not end a run.
        if row.is_none() || !(node.is_blank() || node.is("br")) {
            row = None;
            match &mut node {
                Node::El(e) => group_pictures(&mut e.kids, growing),
                Node::Path { kids, .. } => group_pictures(kids, growing),
                _ => {}
            }
        }
        out.push(node);
    }
    *nodes = out;
}

/// Unwraps every link that can't be followed to its own words, and every
/// picture that can't be fetched to its alt text.
pub fn harden(nodes: &mut Vec<Node>) {
    nodes.retain_mut(|node| {
        let e = match node {
            Node::El(e) => e,
            Node::Path { kids, .. } => {
                harden(kids);
                return true;
            }
            _ => return true,
        };
        harden(&mut e.kids);
        match e.tag.as_str() {
            "a" => match e.attr("href").and_then(web_link) {
                Some(url) => e.set("href", url),
                None => *e = Element::new("span", std::mem::take(&mut e.kids)),
            },
            "img" => match e.attr("src").and_then(web_picture) {
                Some(url) => e.set("src", url),
                None => {
                    let Some(alt) = e.attr("alt").filter(|alt| !alt.is_empty()) else {
                        return false;
                    };
                    *e = Element::new("span", vec![Node::Text(alt.into())]);
                }
            },
            _ => {}
        }
        true
    });
}
