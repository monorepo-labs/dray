//! The trees in `fixtures/*.tree` are the ones the React app's own plugins
//! make from the same Markdown, so a difference here is a difference on screen.

use super::*;

/// Elements laid out in a line with the text round them. Space beside anything
/// else is not drawn, and neither React's nor ours is held to it.
const INLINE: [&str; 21] = [
    "a", "b", "br", "code", "del", "em", "i", "img", "input", "ins", "kbd", "picture", "q", "s", "samp", "source",
    "span", "strong", "sub", "sup", "var",
];

fn is_block(node: Option<&Node>) -> bool {
    match node {
        None => true,
        Some(Node::El(e)) => !INLINE.contains(&e.tag.as_str()),
        Some(Node::Pictures(_)) => true,
        _ => false,
    }
}

fn open(tag: &str, mut attrs: Vec<(&str, &str)>) -> String {
    attrs.retain(|(n, _)| *n != "id");
    attrs.sort();
    let attrs = attrs
        .iter()
        .map(|(n, v)| format!(" {}={}", n.replace('-', ""), quote(v)));
    format!("<{tag}{}>", attrs.collect::<String>())
}

fn quote(text: &str) -> String {
    serde_json::to_string(text).unwrap()
}

/// `nodes` with neighbouring texts joined and an item's only paragraph taken
/// from round what it holds: neither changes what is drawn.
fn settled(nodes: &[Node], parent: &str) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    let only = parent == "li" && nodes.iter().filter(|n| n.is("p")).count() == 1;
    let unwrapped = nodes.iter().flat_map(|n| match n {
        Node::El(e) if only && e.tag == "p" => e.kids.clone(),
        n => vec![n.clone()],
    });
    for node in unwrapped {
        match (out.last_mut(), node) {
            (Some(Node::Text(before)), Node::Text(more)) => before.push_str(&more),
            (_, node) => out.push(node),
        }
    }
    out
}

fn dump(nodes: &[Node], parent: &str, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    let nodes = &settled(nodes, parent);
    let in_block = parent != "pre" && !INLINE.contains(&parent);
    for (i, node) in nodes.iter().enumerate() {
        let (line, tag, kids): (String, &str, &[Node]) = match node {
            Node::Text(t) => {
                let mut t = t.as_str();
                if in_block && is_block(i.checked_sub(1).and_then(|i| nodes.get(i))) {
                    t = t.trim_start();
                }
                if in_block && is_block(nodes.get(i + 1)) {
                    t = t.trim_end();
                }
                if t.is_empty() {
                    continue;
                }
                (quote(t), "", &[])
            }
            Node::El(e) => {
                let attrs = e.attrs.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
                (open(&e.tag, attrs), &e.tag, &e.kids)
            }
            Node::Path { path, line, face, kids } => {
                let class = match face {
                    Face::Prose => "dray-file-path",
                    Face::Code => "dray-file-path dray-file-path-code",
                    Face::Link => "dray-file-path dray-file-path-link",
                };
                let line = line.map(|n| n.to_string());
                let mut attrs = vec![("class", class), ("title", path.as_str())];
                attrs.extend(line.as_deref().map(|n| ("data-line", n)));
                (open("span", attrs), "span", kids)
            }
            Node::Picture { path, alt } => {
                let mut attrs = vec![("class", "dray-local-image"), ("title", path.as_str())];
                attrs.extend((!alt.is_empty()).then_some(("data-alt", alt.as_str())));
                (open("span", attrs), "span", &[])
            }
            Node::Pictures(kids) => (open("div", vec![("class", "dray-image-row")]), "div", kids),
        };
        out.push_str(&format!("{pad}{line}\n"));
        dump(kids, tag, depth + 1, out);
    }
}

fn check(source: &str, wanted: &str, paths: Paths) {
    let docs = source.split("\n=====\n").zip(wanted.split("=====\n"));
    let mut wrong = Vec::new();
    for (doc, wanted) in docs {
        let mut got = String::new();
        dump(&parse(doc, paths, false), "", 0, &mut got);
        if got != wanted {
            let at = got
                .lines()
                .zip(wanted.lines())
                .position(|(a, b)| a != b)
                .unwrap_or(got.lines().count().min(wanted.lines().count()));
            let near = |s: &str| {
                s.lines()
                    .skip(at.saturating_sub(2))
                    .take(9)
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            wrong.push(format!(
                "--- {doc}\n--- ours\n{}\n--- React's\n{}",
                near(&got),
                near(wanted)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{paths:?}: {} differ\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}

macro_rules! same_as_react {
    ($($name:ident),*) => {$(
        #[test]
        fn $name() {
            let source = include_str!(concat!("../fixtures/", stringify!($name), ".md"));
            check(source, include_str!(concat!("../fixtures/", stringify!($name), ".plain.tree")), Paths::Off);
            check(source, include_str!(concat!("../fixtures/", stringify!($name), ".paths.tree")), Paths::Found);
            check(source, include_str!(concat!("../fixtures/", stringify!($name), ".written.tree")), Paths::Written);
        }
    )*};
}

same_as_react!(blocks, inline, html, links);

#[test]
fn pictures_share_a_row_only_once_all_of_it_is_in() {
    let source = "![a](https://a.b/1.png)\n\n![b](https://a.b/2.png)";
    let rows = |growing| {
        let nodes = parse(source, Paths::Found, growing);
        nodes.iter().filter(|n| matches!(n, super::Node::Pictures(_))).count()
    };
    assert_eq!((rows(true), rows(false)), (2, 1));
}

/// Every shape a message could hang or crash the app by, had no limit held.
#[test]
fn tags_past_counting_neither_crash_nor_lose_words() {
    const N: usize = 20_000;
    let again = |open: &str, shut: &str| format!("{}deep{}", open.repeat(N), shut.repeat(N));
    let coloured: String = (0..N).map(|i| format!("<p><font color=c{i}></p>")).collect();
    let named: String = (0..N).map(|i| format!(" n{i}")).collect();
    let sources = [
        again("<div>", "</div>"),
        again("<div><b>", "</b>"),
        format!("<div>{}<div>deep{}", "<b>".repeat(N), "</b>".repeat(N)),
        format!("<div>{}<div>deep", "<b><i><div>".repeat(N)) + &"</b></i>".repeat(N),
        again("<span>", "</x>"),
        again("<a><div>", "</a>"),
        again("<b><p>", "</b>"),
        again("<p><b><i><u></p>", "</b>"),
        again("<table><td>", "</td>"),
        again("<table><tr>", "</table>"),
        again("<li><ul>", "</li>"),
        format!("<table>{}deep", "<br>".repeat(N)),
        format!("deep{}", " </p>".repeat(N)),
        format!("{coloured}deep"),
        format!("<p{named}>deep"),
        format!("{}deep", "> ".repeat(N)),
        format!("deep{}", "<style>".repeat(N)),
        format!("deep {}", "a@b.co ".repeat(N / 4)),
    ];
    for source in sources {
        let began = std::time::Instant::now();
        let nodes = parse(&source, Paths::Found, false);
        let words: String = nodes.iter().map(super::Node::text).collect();
        assert!(words.contains("deep"), "{}", &source[..40]);
        let took = began.elapsed();
        println!("{took:>10.1?} {}", source[..40].escape_debug());
        assert!(took.as_secs() < 5, "{took:?} {}", &source[..40]);
    }
}

#[test]
fn a_stray_closing_tag_never_shuts_the_message() {
    for tag in [
        "title",
        "style",
        "textarea",
        "xmp",
        "iframe",
        "noframes",
        "p",
        "plaintext",
    ] {
        parse(&format!("a <{tag}> b\n\n</{tag}><b><div>x</b>"), Paths::Off, false);
        parse(
            &format!("a <{tag}>\n\n</p></{tag}></{tag}></p><b><div>x</b>"),
            Paths::Off,
            false,
        );
    }
}
