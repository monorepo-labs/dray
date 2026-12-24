use serde_json::Value;

use super::*;

fn element(tag: &str, children: Vec<Node>) -> Node {
    Node::Element(Element {
        tag: tag.into(),
        children,
        ..Element::default()
    })
}

fn link(href: &str, children: Vec<Node>) -> Node {
    Node::Element(Element {
        tag: "a".into(),
        href: Some(href.into()),
        children,
        ..Element::default()
    })
}

/// `child` in a paragraph, with an agent's file paths marked.
fn marked(child: Node) -> Vec<Node> {
    let mut nodes = vec![element("p", vec![child])];
    mark_file_paths(&mut nodes);
    match nodes.remove(0) {
        Node::Element(paragraph) => paragraph.children,
        other => panic!("not a paragraph: {other:?}"),
    }
}

fn file(path: &str, line: Option<u32>, from: FileSource, label: &str) -> Node {
    Node::File(FileRun {
        file: FileRef {
            path: path.into(),
            line,
        },
        from,
        children: vec![text(label)],
    })
}

fn prose(path: &str, line: Option<u32>, label: &str) -> Node {
    file(path, line, FileSource::Prose, label)
}

#[test]
fn unwraps_a_bare_fragment_link_without_annotating_it() {
    let badge = Node::Element(Element {
        tag: "img".into(),
        src: Some("https://greptile-static-assets.s3.amazonaws.com/badges/p1.svg".into()),
        alt: Some("P1".into()),
        ..Element::default()
    });
    let mut nodes = vec![link("#", vec![badge.clone()])];
    mark(&mut nodes, Files::None);
    assert_eq!(nodes, [element("span", vec![badge])]);
}

#[test]
fn leaves_a_relative_path_as_its_own_text() {
    let mut nodes = vec![link("src/lib/pr.ts", vec![text("src/lib/pr.ts")])];
    mark(&mut nodes, Files::None);
    assert_eq!(nodes, [element("span", vec![text("src/lib/pr.ts")])]);
}

#[test]
fn keeps_a_real_link_a_link() {
    let mut nodes = vec![link("https://example.com/x", vec![text("x")])];
    let before = nodes.clone();
    mark(&mut nodes, Files::None);
    assert_eq!(nodes, before);
}

#[test]
fn refuses_an_address_that_leads_nowhere_safe() {
    for href in [
        "#",
        "",
        "docs",
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "data:text/html,x",
        "file:///etc/passwd",
        "vscode://file/a",
        "https://",
    ] {
        assert_eq!(web_link(href), None, "{href}");
    }
    for (href, opens) in [
        ("#top", "#top"),
        ("https://Example.com", "https://example.com/"),
        ("mailto:me@x.com", "mailto:me@x.com"),
        ("/compact", "/compact"),
        ("./a/../b?q#h", "/b?q#h"),
        ("/a/..//host/x", "/.//host/x"),
    ] {
        assert_eq!(web_link(href).as_deref(), Some(opens), "{href}");
    }
    assert_eq!(web_picture("data:image/png;base64,AA"), None);
    assert_eq!(web_picture("mailto:me@x.com"), None);
}

#[test]
fn splits_a_path_out_of_a_sentence_and_marks_it() {
    assert_eq!(
        marked(text("I changed /a/b/Footer.js today")),
        [
            text("I changed "),
            prose("/a/b/Footer.js", None, "/a/b/Footer.js"),
            text(" today")
        ]
    );
}

#[test]
fn puts_the_path_and_only_the_path_inside_the_run() {
    assert_eq!(marked(text("see (/a/b.ts)."))[1], prose("/a/b.ts", None, "/a/b.ts"));
}

#[test]
fn keeps_a_locator_in_the_label_and_off_the_path() {
    let parts = marked(text("see /a/b.ts:12 there"));
    assert_eq!(parts[1], prose("/a/b.ts", Some(12), "/a/b.ts:12"));
    assert_eq!(parts[2], text(" there"));
}

#[test]
fn marks_a_mention_of_a_picture_or_video_keeping_the_at() {
    let parts = marked(text(
        "Proof: @shot.png, @/home/u/out/demo.mp4 and @out/b.webm. Ping @me about @foo.ts",
    ));
    let files: Vec<_> = parts.into_iter().filter(|n| matches!(n, Node::File(_))).collect();
    assert_eq!(
        files,
        [
            prose("shot.png", None, "@shot.png"),
            prose("/home/u/out/demo.mp4", None, "@/home/u/out/demo.mp4"),
            prose("out/b.webm", None, "@out/b.webm"),
        ]
    );
}

#[test]
fn marks_a_relative_path_as_written_and_leaves_prose_alone() {
    assert_eq!(
        marked(text("edit src/lib/a.ts:12 and/or 24/7")),
        [
            text("edit "),
            prose("src/lib/a.ts", Some(12), "src/lib/a.ts:12"),
            text(" and/or 24/7")
        ]
    );
}

#[test]
fn converts_a_link_whose_address_is_a_path_keeping_its_label() {
    for (href, path, line) in [
        ("src/a.ts", "src/a.ts", None),
        ("/Users/me/app/Footer.js", "/Users/me/app/Footer.js", None),
        // An escape is resolved before the path is judged.
        ("/Users/me/My%20Project/x.ts", "/Users/me/My Project/x.ts", None),
        // One that won't decode is still a link.
        ("/Users/me/100%/x.ts", "/Users/me/100%/x.ts", None),
        ("/a/b.ts:12", "/a/b.ts", Some(12)),
        ("src/a.ts:12", "src/a.ts", Some(12)),
        ("src/a.ts:L12", "src/a.ts", Some(12)),
        ("/a/b.ts", "/a/b.ts", None),
    ] {
        assert_eq!(
            marked(link(href, vec![text("x")])),
            [file(path, line, FileSource::Link, "x")],
            "{href}"
        );
    }
}

#[test]
fn leaves_every_other_link_whole() {
    for (href, label) in [
        ("https://example.com/a/b", "the docs"),
        // A path in a real link's label belongs to that link.
        ("https://example.com", "see /a/b.ts"),
        ("https://example.com/a/b", "https://example.com/a/b"),
        // The path has to be the whole address.
        ("see src/a.ts here", "x"),
        ("#anchor", "x"),
    ] {
        let node = link(href, vec![text(label)]);
        assert_eq!(marked(node.clone()), [node]);
    }
}

#[test]
fn leaves_fences_and_commands_as_written() {
    let fence = element("pre", vec![element("code", vec![text("open /a/b.ts")])]);
    assert_eq!(marked(fence.clone()), [fence]);
    let command = "! boat ssh bx_r2n3rxr7 -t /home/user/.local/bin/fx login grok";
    let code = element("code", vec![text(command)]);
    assert_eq!(marked(code.clone()), [code]);
}

#[test]
fn leaves_a_tree_with_no_path_in_it_untouched() {
    assert_eq!(marked(text("nothing here")), [text("nothing here")]);
}

#[test]
fn a_zero_line_is_no_line() {
    let line = |file: Option<FileRef>| file.expect("a file").line;
    assert_eq!(line(file_link("/a/b.ts:0")), None);
    assert_eq!(line(code_path("src/b.ts:0")), None);
    assert_eq!(line(document_link("docs/x.md#L0")), None);
    assert_eq!(marked(text("src/a.ts:0")), [prose("src/a.ts", None, "src/a.ts:0")]);
}

#[test]
fn marks_inline_code_that_is_one_path_and_nothing_else() {
    assert_eq!(
        marked(element("code", vec![text("src/a.ts:12")])),
        [element(
            "code",
            vec![file("src/a.ts", Some(12), FileSource::Code, "src/a.ts:12")]
        )]
    );
}

#[test]
fn wraps_a_bare_host_in_prose_but_not_in_code_or_a_link() {
    let code = element("code", vec![text("drayhq.com")]);
    let site = link("https://x.com", vec![text("x.com")]);
    let mut nodes = vec![text("go to drayhq.com now"), code.clone(), site.clone()];
    link_bare_urls(&mut nodes);
    let made = link("https://drayhq.com", vec![text("drayhq.com")]);
    assert_eq!(nodes, [text("go to "), made, text(" now"), code, site]);
}

#[test]
fn reads_which_sources_name_a_file() {
    assert_eq!(local_picture("/a/b.png").as_deref(), Some("/a/b.png"));
    assert_eq!(local_picture("/a/My%20b.png").as_deref(), Some("/a/My b.png"));
    assert_eq!(local_picture("shot.png").as_deref(), Some("shot.png"));
    for src in [
        "https://x.com/a.png",
        "data:image/png;base64,AA",
        "//cdn/a.png",
        "~/a.png",
        "$HOME/a.png",
        "#x",
        "",
    ] {
        assert_eq!(local_picture(src), None, "{src}");
    }
}

/// React's HTML tree, as `fixtures/marks.json` holds it.
fn from_hast(node: &Value) -> Node {
    if let Some(value) = node["value"].as_str() {
        return text(value);
    }
    let props = &node["properties"];
    let prop = |name: &str| props[name].as_str().map(str::to_string);
    let children: Vec<Node> = node["children"]
        .as_array()
        .into_iter()
        .flatten()
        .map(from_hast)
        .collect();
    let classes: Vec<&str> = props["className"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let has = |class: &str| classes.contains(&class);
    if has("dray-file-path") {
        return Node::File(FileRun {
            file: FileRef {
                path: prop("title").expect("a path"),
                line: prop("dataLine").map(|n| n.parse().expect("a line")),
            },
            from: match () {
                () if has("dray-file-path-link") => FileSource::Link,
                () if has("dray-file-path-code") => FileSource::Code,
                () => FileSource::Prose,
            },
            children,
        });
    }
    if has("dray-local-image") {
        return Node::Picture {
            path: prop("title").expect("a path"),
            alt: prop("dataAlt"),
        };
    }
    if has("dray-image-row") {
        return Node::PictureRow(children);
    }
    Node::Element(Element {
        tag: node["tagName"].as_str().expect("a tag").into(),
        href: prop("href"),
        src: prop("src"),
        alt: prop("alt"),
        children,
    })
}

/// A case's tree as these passes leave it, and as React's do.
fn both(case: &Value) -> (Vec<Node>, Vec<Node>) {
    let files = match case["files"].as_str() {
        Some("agent") => Files::Agent,
        Some("written") => Files::Written,
        _ => Files::None,
    };
    let read = |side: &str| {
        case[side]
            .as_array()
            .expect(side)
            .iter()
            .map(from_hast)
            .collect::<Vec<_>>()
    };
    let mut nodes = read("before");
    mark(&mut nodes, files);
    (nodes, read("after"))
}

/// `markdownPlugins.test.ts` runs its last cases through Streamdown whole.
/// Each fixture is one of those texts as React's parser hands it to these
/// passes, and as React's own passes leave it.
#[test]
fn leaves_the_same_tree_react_does() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../fixtures/marks.json")).expect("the fixtures");
    assert!(!cases.is_empty());
    for case in &cases {
        let (ours, react) = both(case);
        assert_eq!(ours, react, "{}", case["markdown"]);
    }
}
