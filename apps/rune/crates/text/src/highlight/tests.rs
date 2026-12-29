use std::time::{Duration, Instant};

use super::Kind::*;
use super::*;

fn runs(text: &str) -> Vec<Segment> {
    highlight_segments(text, &Known::default())
}

fn joined(runs: &[Segment]) -> String {
    runs.iter().map(|s| s.text.as_str()).collect()
}

/// A surface paints these in sequence, so a character lost or written twice
/// shows on screen.
fn round_trips(text: &str) {
    assert!(joined(&runs(text)) == text, "lost in {}", &text[..text.len().min(80)]);
}

/// The runs as `(kind, text)`, with the round trip checked.
fn read(text: &str) -> Vec<(Kind, String)> {
    let runs = runs(text);
    assert_eq!(joined(&runs), text);
    runs.into_iter().map(|s| (s.kind, s.text)).collect()
}

fn check(text: &str, expected: &[(Kind, &str)]) {
    let expected: Vec<_> = expected.iter().map(|(kind, text)| (*kind, text.to_string())).collect();
    assert_eq!(read(text), expected);
}

fn plain(text: &str) {
    check(text, &[(Text, text)]);
}

fn found(text: &str, kind: Kind) -> Segment {
    runs(text).into_iter().find(|s| s.kind == kind).expect("a run")
}

/// Linear work takes milliseconds here even unoptimised; quadratic, minutes.
fn quickly(work: impl FnOnce()) {
    let started = Instant::now();
    work();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(2), "took {took:?}");
}

#[test]
fn leaves_ordinary_prose_as_one_run() {
    plain("just some text");
    assert!(runs("").is_empty());
}

#[test]
fn marks_a_leading_command() {
    check("/compact the history", &[(Command, "/compact"), (Text, " the history")]);
    check(
        "\n \n/compact keep it short",
        &[(Text, "\n \n"), (Command, "/compact"), (Text, " keep it short")],
    );
}

#[test]
fn marks_a_known_command_after_a_space_or_a_newline() {
    let commands = HashSet::from(["pirate".to_string()]);
    let known = Known {
        commands: Some(&commands),
        ..Known::default()
    };
    let marked = highlight_segments("Greet the team /pirate and\n/pirate again", &known);
    assert_eq!(
        marked,
        [
            Segment::new(Text, "Greet the team "),
            Segment::new(Command, "/pirate"),
            Segment::new(Text, " and\n"),
            Segment::new(Command, "/pirate"),
            Segment::new(Text, " again"),
        ]
    );
    for text in ["fix /login now", "open /usr/bin", "src/pirate", "a /pirate, b"] {
        let marked = highlight_segments(text, &known);
        assert!(marked.iter().all(|s| s.kind != Command), "{text}");
        assert_eq!(joined(&marked), text);
    }
    plain("use /pirate");
}

#[test]
fn marks_every_mention_in_the_line() {
    check(
        "diff @a/one.ts against @b/two.ts now",
        &[
            (Text, "diff "),
            (Mention, "@a/one.ts"),
            (Text, " against "),
            (Mention, "@b/two.ts"),
            (Text, " now"),
        ],
    );
    check(
        "/review @src/lib/slash.ts",
        &[(Command, "/review"), (Text, " "), (Mention, "@src/lib/slash.ts")],
    );
}

#[test]
fn marks_a_bare_host_and_gives_it_a_scheme_to_open_under() {
    let text = "try drayhq.com/docs, or localhost:3000.";
    check(
        text,
        &[
            (Text, "try "),
            (Url, "drayhq.com/docs"),
            (Text, ", or "),
            (Url, "localhost:3000"),
            (Text, "."),
        ],
    );
    let hrefs: Vec<_> = runs(text).into_iter().filter_map(|s| s.href).collect();
    assert_eq!(hrefs, ["https://drayhq.com/docs", "http://localhost:3000"]);
    plain("edit README.md, src/foo.com, me@x.com");
}

#[test]
fn marks_a_url_and_leaves_the_sentences_punctuation_outside_it() {
    let example = "https://example.com/a?b=1";
    check(
        "see https://example.com/a?b=1). ok",
        &[(Text, "see "), (Url, example), (Text, "). ok")],
    );
    assert_eq!(
        found("see https://example.com/a?b=1). ok", Url).href.as_deref(),
        Some(example)
    );
    check(
        "(https://en.wikipedia.org/wiki/Foo_(bar))",
        &[
            (Text, "("),
            (Url, "https://en.wikipedia.org/wiki/Foo_(bar)"),
            (Text, ")"),
        ],
    );
    check(
        "(see https://example.com/docs.)",
        &[(Text, "(see "), (Url, "https://example.com/docs"), (Text, ".)")],
    );
    plain("nothttps://x.y and http:// alone");
}

#[test]
fn leaves_an_email_address_and_a_bare_at_plain() {
    plain("ping me@example.com about it");
    plain("look at @");
}

#[test]
fn marks_an_issue_tag() {
    check(
        "start on #DRA-53 today",
        &[(Text, "start on "), (Issue, "#DRA-53"), (Text, " today")],
    );
    check(
        "start on #monorepo-labs/dray#121 today",
        &[
            (Text, "start on "),
            (Issue, "#monorepo-labs/dray#121"),
            (Text, " today"),
        ],
    );
    check(
        "see #DRA-53, then stop",
        &[(Text, "see "), (Issue, "#DRA-53"), (Text, ", then stop")],
    );
    check(
        "see (#DRA-53) first",
        &[(Text, "see ("), (Issue, "#DRA-53"), (Text, ") first")],
    );
    assert_eq!(found("say (\"#DRA-53\") now", Issue).text, "#DRA-53");
}

#[test]
fn marks_a_command_a_mention_and_a_tag_together() {
    check(
        "/review #DRA-53 @src/lib/issue.ts",
        &[
            (Command, "/review"),
            (Text, " "),
            (Issue, "#DRA-53"),
            (Text, " "),
            (Mention, "@src/lib/issue.ts"),
        ],
    );
}

#[test]
fn leaves_a_hash_that_is_not_an_identifier_plain() {
    plain("border #fff please");
    plain("# Heading");
    plain("channel#DRA-1");
    plain("call(#DRA-53) now");
}

#[test]
fn marks_the_inline_runs_delimiters_kept_on_the_segment() {
    check(
        "make it **bold** now",
        &[(Text, "make it "), (Strong, "**bold**"), (Text, " now")],
    );
    check(
        "run `pnpm test` first",
        &[(Text, "run "), (Code, "`pnpm test`"), (Text, " first")],
    );
    let marks = runs("*maybe* and ~~not~~ and __also__");
    let inner: Vec<_> = marks
        .iter()
        .filter_map(|s| Some((s.kind, s.inner.as_deref()?)))
        .collect();
    assert_eq!(inner, [(Em, "maybe"), (Strike, "not"), (Strong, "also")]);
}

/// `text` as its bubble draws it, marks inside marks and all.
fn drawn(text: &str) -> String {
    let tag = |name: &str, inner: String| format!("<{name}>{inner}</{name}>");
    let draw = |s: Segment| {
        let inner = s.inner.as_deref().unwrap_or_default();
        match s.kind {
            Strong => tag("strong", drawn(inner)),
            Em => tag("em", drawn(inner)),
            Strike => tag("s", drawn(inner)),
            Link => tag("a", drawn(inner)),
            Code => tag("code", inner.replace('"', "&quot;")),
            _ => s.text.replace('"', "&quot;"),
        }
    };
    highlight_segments(text, &Known::default())
        .into_iter()
        .map(draw)
        .collect()
}

#[test]
fn draws_marks_inside_marks() {
    let cases = [
        ("***both***", "<em><strong>both</strong></em>"),
        ("___both___", "<em><strong>both</strong></em>"),
        ("say ***both*** now", "say <em><strong>both</strong></em> now"),
        ("***both*, bold**", "<strong><em>both</em>, bold</strong>"),
        ("***both**, italic*", "<em><strong>both</strong>, italic</em>"),
        ("**bold *both***", "<strong>bold <em>both</em></strong>"),
        ("*italic **both***", "<em>italic <strong>both</strong></em>"),
        ("**a *b* c**", "<strong>a <em>b</em> c</strong>"),
        ("*a **b** c*", "<em>a <strong>b</strong> c</em>"),
        (
            "**_both_** and _**both**_",
            "<strong><em>both</em></strong> and <em><strong>both</strong></em>",
        ),
        (
            "~~**gone**~~ and **~~gone~~**",
            "<s><strong>gone</strong></s> and <strong><s>gone</s></strong>",
        ),
        ("~~***all***~~", "<s><em><strong>all</strong></em></s>"),
        (
            "**a ~~b **c** d~~ e**",
            "<strong>a <s>b <strong>c</strong> d</s> e</strong>",
        ),
        ("**a **b** c**", "<strong>a <strong>b</strong> c</strong>"),
        ("*a *b* c*", "<em>a <em>b</em> c</em>"),
        ("*a *b**", "<em>a <em>b</em></em>"),
        ("_a _b__, c", "<em>a <em>b</em></em>, c"),
        (
            "*a *b (**!c**) d* e*",
            "<em>a <em>b (<strong>!c</strong>) d</em> e</em>",
        ),
        ("**a (**!b**) c**", "<strong>a (<strong>!b</strong>) c</strong>"),
        (
            "**use (**--force**) or \"**-f**\" now**",
            "<strong>use (<strong>--force</strong>) or &quot;<strong>-f</strong>&quot; now</strong>",
        ),
        (
            "**a ~~**--b**~~ c**",
            "<strong>a <s><strong>--b</strong></s> c</strong>",
        ),
        (
            "*a (*b*) \"**c**\", d*",
            "<em>a (<em>b</em>) &quot;<strong>c</strong>&quot;, d</em>",
        ),
        ("~~**_all_**~~.", "<s><strong><em>all</em></strong></s>."),
        ("**note:**text", "<strong>note:</strong>text"),
        ("*args and *x*", "*args and <em>x</em>"),
        ("*a ~~b* c~~", "<em>a ~~b</em> c~~"),
        ("~~**!a**~~", "<s><strong>!a</strong></s>"),
        ("**`code` in bold**", "<strong><code>code</code> in bold</strong>"),
        ("[**bold** label](https://a.com)", "<a><strong>bold</strong> label</a>"),
        ("**see [docs](https://a.com)**", "<strong>see <a>docs</a></strong>"),
        (
            "*a [**b `c`**](https://a.com)*",
            "<em>a <a><strong>b <code>c</code></strong></a></em>",
        ),
    ];
    for (text, html) in cases {
        assert_eq!(drawn(text), html, "{text}");
    }
}

#[test]
fn keeps_a_lone_symbol_as_text() {
    let cases = [
        ("**Use *args here**", "<strong>Use *args here</strong>"),
        ("**2*3**", "<strong>2*3</strong>"),
        ("*a**b*", "<em>a**b</em>"),
        ("*a *b**c* d*", "<em>a <em>b**c</em> d</em>"),
        ("Press **[**.", "Press <strong>[</strong>."),
        (
            "**use [**, *then (\"*.",
            "<strong>use [</strong>, <em>then (&quot;</em>.",
        ),
        ("*a **b*", "<em>a **b</em>"),
        ("***args** x", "*<strong>args</strong> x"),
        (
            "**!important** and **...**",
            "<strong>!important</strong> and <strong>...</strong>",
        ),
        (
            "say (**\"a\"**, *b*).",
            "say (<strong>&quot;a&quot;</strong>, <em>b</em>).",
        ),
    ];
    for (text, html) in cases {
        assert_eq!(drawn(text), html, "{text}");
    }
}

/// Code is literal, and a link's address is no text to close a mark in.
#[test]
fn keeps_what_is_no_mark() {
    let cases = [
        ("`**raw**`", "<code>**raw**</code>"),
        ("*the `*args` option*", "<em>the <code>*args</code> option</em>"),
        ("_see [docs](https://a.com/a_b_)_", "<em>see <a>docs</a></em>"),
        ("_use snake_case here_", "<em>use snake_case here</em>"),
        (
            "**see https://a.com/(_x_)**",
            "<strong>see https://a.com/(_x_)</strong>",
        ),
    ];
    for (text, html) in cases {
        assert_eq!(drawn(text), html, "{text}");
    }
}

#[test]
fn drops_no_character_of_a_mark_left_open() {
    for text in [
        "***",
        "***half",
        "**half *open",
        "**bold***",
        "*args, **kwargs",
        "Use *args, **kwargs",
        "2 ** 3 ** 4",
    ] {
        round_trips(text);
        let html = drawn(text);
        let words: String = html
            .split('<')
            .map(|s| s.split_once('>').map_or(s, |(_, s)| s))
            .collect();
        assert_eq!(words, if text == "**bold***" { "bold*" } else { text });
    }
}

#[test]
fn marks_a_link_and_keeps_its_href_off_the_label() {
    let text = "see [the docs](https://example.com/a) here";
    check(
        text,
        &[
            (Text, "see "),
            (Link, "[the docs](https://example.com/a)"),
            (Text, " here"),
        ],
    );
    let link = found(text, Link);
    assert_eq!(link.inner.as_deref(), Some("the docs"));
    assert_eq!(link.href.as_deref(), Some("https://example.com/a"));

    let wiki = found("[the page](https://en.wikipedia.org/wiki/Foo_(bar))", Link);
    assert_eq!(wiki.href.as_deref(), Some("https://en.wikipedia.org/wiki/Foo_(bar)"));
}

#[test]
fn leaves_prose_that_only_looks_like_markup_alone() {
    for text in [
        "Use *args, **kwargs",
        "read snake_case_name closely",
        "2 * 3 * 4",
        "a * b and c * d",
        "* first\n* second",
        "half of an *emphasis",
        "one *line\nnext* line",
        "[label](mailto:me@example.com)",
        "```\nfenced\n```",
        "# Heading\n- one\n- two",
    ] {
        plain(text);
    }
    check(
        "[label] (https://example.com)",
        &[(Text, "[label] ("), (Url, "https://example.com"), (Text, ")")],
    );
}

#[test]
fn concatenates_back_to_the_original() {
    for text in [
        "/review @src/lib/slash.ts and @src/lib/mention.ts please",
        "ping me@example.com",
        "@a @b @c",
        "/compact",
        "/review #DRA-53 @src/lib/issue.ts",
        "see (#DRA-53), and #fff, and #DRA-9.",
        "#",
        "**bold** and *em* and `code` and ~~gone~~",
        "see [docs](https://example.com) and #DRA-53 in @src/a.ts",
        "2 * 3 * 4 and snake_case_name and ```fence```",
        "*unclosed and **also",
        "see (#a/b#1), and @src/lib/issue.ts",
        "#monorepo-labs/dray#12 Some title",
        "*é* «https://x.com/é» \u{202f}@файл _я_ и так",
    ] {
        round_trips(text);
    }
}

#[test]
fn stays_linear_on_unpaired_openers() {
    let texts = [
        "*a ".repeat(24_000),
        format!("{}]x", "[".repeat(40_000)),
        format!("{}](mailto:x)", "[".repeat(40_000)),
        "[bad\n".repeat(80_000),
        "*a b*** ".repeat(8_000),
        "***a** ".repeat(8_000),
        "**a *b ".repeat(8_000),
        "*a `b ".repeat(8_000),
        "_a [b ".repeat(8_000),
        "\"**".repeat(24_000),
    ];
    for text in texts {
        quickly(|| round_trips(&text));
    }
}

#[test]
fn an_opener_on_one_line_does_not_eat_a_link_on_the_next() {
    let text = "[bad\nnewline [good](https://example.com)";
    assert_eq!(found(text, Link).text, "[good](https://example.com)");
    round_trips(text);

    let text = "[open\nlabel](https://example.com)";
    assert!(runs(text).iter().all(|s| s.kind != Link));
    round_trips(text);
}

#[test]
fn takes_a_claimed_file_whole() {
    let text = "read My Notes (final).txt now";
    let claims = [FileClaim {
        start: 5,
        segment: Segment::new(Mention, "My Notes (final).txt"),
    }];
    let known = Known {
        claims: &claims,
        ..Known::default()
    };
    let marked = highlight_segments(text, &known);
    assert_eq!(joined(&marked), text);
    assert_eq!(marked[1], claims[0].segment);
    // One the text has moved on from is dropped.
    assert_eq!(
        joined(&highlight_segments("read éééééééééééé", &known)),
        "read éééééééééééé"
    );
}

#[test]
fn split_mention_cuts_at_the_last_slash_and_rejoins() {
    for (mention, dir, name) in [
        ("@src/components/ChatInput.tsx", "@src/components/", "ChatInput.tsx"),
        ("@CLAUDE.md", "@", "CLAUDE.md"),
        ("@src/li", "@src/", "li"),
        ("@src/", "@src/", ""),
        ("@a/b/c/d/e.rs", "@a/b/c/d/", "e.rs"),
        ("@", "@", ""),
    ] {
        assert_eq!(split_mention(mention), (dir.to_string(), name.to_string()));
        assert_eq!(format!("{dir}{name}"), mention);
    }
}

#[test]
fn turns_a_literal_backslash_n_into_a_break() {
    assert_eq!(with_line_breaks("one\\ntwo"), "one\ntwo");
    assert_eq!(with_line_breaks("a.\\n\\nThe next bit"), "a.\n\nThe next bit");
    assert_eq!(with_line_breaks("one\ntwo"), "one\ntwo");
}

fn titled(text: &str, title: &str) -> Vec<Segment> {
    let joined = with_issue_titles(runs(text), |id| (id == "DRA-1").then(|| title.to_string()));
    assert_eq!(super::tests::joined(&joined), text);
    joined
}

#[test]
fn joins_an_issue_tag_with_its_title() {
    let runs = titled("do #DRA-1 Fix the login, then rest", "Fix the login");
    assert_eq!(runs[1].text, "#DRA-1 Fix the login");
    assert_eq!(runs[1].inner.as_deref(), Some("#DRA-1"));
    assert_eq!(issue_face(&runs[1]), "#Fix the login");
    assert_eq!(runs[2].text, ", then rest");
    // Nothing empty is left where the tag ended the prompt.
    assert_eq!(titled("#DRA-1 Fix", "Fix").len(), 1);
}

#[test]
fn claims_no_title_the_text_does_not_end_on() {
    for (text, title) in [
        ("#DRA-1 Fixed the login", "Fix"),
        ("#DRA-1 Other", "Fix"),
        ("#DRA-1 x", ""),
    ] {
        let runs = titled(text, title);
        assert_eq!((runs[0].text.as_str(), runs.len()), ("#DRA-1", 2), "{text}");
        assert_eq!(issue_face(&runs[0]), "#DRA-1");
    }
}

fn links(text: &str) -> Vec<(String, String, Option<u32>)> {
    let runs = with_paths(runs(text));
    assert_eq!(joined(&runs), text);
    let path = |s: Segment| (s.kind == Path).then(|| (s.text, s.inner.unwrap_or_default(), s.line));
    runs.into_iter().filter_map(path).collect()
}

fn paths_in(text: &str) -> Vec<String> {
    links(text).into_iter().map(|(text, ..)| text).collect()
}

#[test]
fn finds_a_relative_path_and_an_absolute_one() {
    assert_eq!(
        paths_in("open apps/desktop/src/lib/highlight.ts now"),
        ["apps/desktop/src/lib/highlight.ts"]
    );
    assert_eq!(
        paths_in("see /Users/me/app/Footer.js please"),
        ["/Users/me/app/Footer.js"]
    );
}

#[test]
fn leaves_what_only_looks_like_a_path_alone() {
    for text in [
        "read and/or write",
        "TCP/IP and 24/7 and 9/9/2026",
        "rated 3.5/5.0 overall",
        "@src/lib/issue.ts",
        "see https://example.com/a/b.ts",
        // `:L` and a word is no line number.
        "src/a.ts:Login",
    ] {
        assert!(paths_in(text).is_empty(), "{text}");
    }
}

#[test]
fn reads_every_locator_spelling() {
    let link = |text: &str, path: &str, line| (text.to_string(), path.to_string(), line);
    assert_eq!(
        links("(src/lib/highlight.ts:126)"),
        [link("src/lib/highlight.ts:126", "src/lib/highlight.ts", Some(126))]
    );
    assert_eq!(
        links("apps/desktop/src/lib/highlight.ts:L2"),
        [link(
            "apps/desktop/src/lib/highlight.ts:L2",
            "apps/desktop/src/lib/highlight.ts",
            Some(2)
        )]
    );
    assert_eq!(
        links("see src/a.ts:12 and src/b.ts:12:5 and src/c.ts#L9 now"),
        [
            link("src/a.ts:12", "src/a.ts", Some(12)),
            link("src/b.ts:12:5", "src/b.ts", Some(12)),
            link("src/c.ts#L9", "src/c.ts", Some(9)),
        ]
    );
    assert_eq!(
        links("open /Users/me/app/Footer.js:L188 there"),
        [link(
            "/Users/me/app/Footer.js:L188",
            "/Users/me/app/Footer.js",
            Some(188)
        )]
    );
    assert_eq!(links("open src/a.ts now"), [link("src/a.ts", "src/a.ts", None)]);
}

/// `links` checks that the runs still join to the text.
#[test]
fn paths_never_overlap() {
    for text in [
        "open /tmp/(src/a.ts) now",
        "open (/tmp/src/a.ts) now",
        "see /tmp/[src/a.ts] and src/b.ts",
        "open /tmp/\"src/a.ts\" now",
        "see (apps/desktop/src/lib/highlight.ts:L2) and /Users/me/a.ts:12:5.",
        "/review @src/a.ts #DRA-53 src/b.ts",
    ] {
        assert!(!links(text).is_empty(), "{text}");
    }
    let nested = format!("{}/x", "(a".repeat(20_000));
    quickly(|| {
        links(&nested);
    });
}

fn hrefs(text: &str) -> Vec<String> {
    find_bare_urls(text).into_iter().map(|u| u.href).collect()
}

/// `markdownPlugins.test.ts`, "findBareUrls".
#[test]
fn links_a_bare_host_minus_the_sentences_punctuation() {
    assert_eq!(
        hrefs("See drayhq.com/docs, then docs.github.com."),
        ["https://drayhq.com/docs", "https://docs.github.com"]
    );
    assert_eq!(hrefs("(example.co.uk)"), ["https://example.co.uk"]);
    assert_eq!(
        hrefs("example.com?q=1 example.com#top localhost:3000?x=1"),
        [
            "https://example.com?q=1",
            "https://example.com#top",
            "http://localhost:3000?x=1"
        ]
    );
}

#[test]
fn links_a_local_address_only_with_a_port_over_http() {
    assert_eq!(
        hrefs("open localhost:3000/app or 127.0.0.1:8080"),
        ["http://localhost:3000/app", "http://127.0.0.1:8080"]
    );
    assert!(hrefs("runs on localhost").is_empty());
    assert_eq!(hrefs("on the LAN at 192.168.1.20:5173"), ["http://192.168.1.20:5173"]);
}

#[test]
fn opens_a_host_that_merely_starts_with_a_digit_over_https() {
    assert_eq!(
        hrefs("see 1password.com and 37signals.com/shape-up"),
        ["https://1password.com", "https://37signals.com/shape-up"]
    );
}

#[test]
fn leaves_file_names_paths_emails_and_versions_alone() {
    let text = "README.md main.rs app.py Dray.app libx.so Node.js Makefile.in config.h.in src/foo.com \
                me@example.com v1.2.3 e.g. example.community config.dev.ts";
    assert!(hrefs(text).is_empty(), "{:?}", hrefs(text));
}
