//! What may stay in a message: GitHub's list of tags and attributes.

use crate::tree::{Element, Node};

const TAGS: [&str; 55] = [
    "a",
    "b",
    "blockquote",
    "br",
    "code",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "li",
    "ol",
    "p",
    "picture",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "source",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "tt",
    "ul",
    "var",
    // Dropped with what they hold, so listed to be told from an unknown tag.
    "script",
    "",
];

/// The attributes this renderer reads, out of those GitHub allows anywhere.
const ATTRS: [&str; 13] = [
    "align", "alt", "checked", "colspan", "height", "id", "open", "reversed", "rowspan", "start", "title", "value",
    "width",
];

/// `nodes` with every unsafe tag replaced by what it holds, and every
/// attribute GitHub would not allow gone.
pub fn sanitize(nodes: Vec<Node>) -> Vec<Node> {
    inside(nodes, false)
}

fn inside(nodes: Vec<Node>, in_table: bool) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        let Node::El(mut e) = node else {
            out.push(node);
            continue;
        };
        if e.tag == "script" {
            continue;
        }
        let kids = inside(std::mem::take(&mut e.kids), in_table || e.tag == "table");
        let cell = matches!(e.tag.as_str(), "tbody" | "td" | "th" | "thead" | "tfoot" | "tr");
        if !TAGS.contains(&e.tag.as_str()) || cell && !in_table {
            out.extend(kids);
            continue;
        }
        let tag = std::mem::take(&mut e.tag);
        let mut attrs: Vec<_> = e
            .attrs
            .into_iter()
            .filter(|(name, value)| keeps(&tag, name, value))
            .collect();
        if tag == "input" {
            attrs.retain(|(n, _)| n != "type" && n != "disabled");
            attrs.push(("type".into(), "checkbox".into()));
            attrs.push(("disabled".into(), String::new()));
        }
        out.push(Node::El(Element { tag, attrs, kids }));
    }
    out
}

fn keeps(tag: &str, name: &str, value: &str) -> bool {
    match (tag, name) {
        ("a", "href") => has_scheme(
            value,
            &["http", "https", "irc", "ircs", "mailto", "xmpp", "tel", "streamdown"],
        ),
        ("img", "src") => has_scheme(value, &["http", "https", "streamdown"]),
        ("a", "data-footnote-ref" | "data-footnote-backref") | ("section", "data-footnotes") => true,
        ("input", "type" | "disabled") => true,
        ("a" | "img", "aria-label") => true,
        ("a", "class") => value == "data-footnote-backref",
        ("code", "class") => value.starts_with("language-"),
        ("h2", "class") => value == "sr-only",
        ("li", "class") => value == "task-list-item",
        ("ol" | "ul", "class") => value == "contains-task-list",
        ("section", "class") => value == "footnotes",
        _ => ATTRS.contains(&name),
    }
}

/// Whether `url` names no scheme, or one of `allowed`.
fn has_scheme(url: &str, allowed: &[&str]) -> bool {
    let end = url.find(['/', '?', '#']).unwrap_or(url.len());
    url[..end]
        .find(':')
        .is_none_or(|colon| allowed.contains(&&url[..colon]))
}
