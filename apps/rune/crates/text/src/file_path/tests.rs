use super::*;

fn paths(text: &str) -> Vec<String> {
    find_file_paths(text).into_iter().map(|m| m.path).collect()
}

fn check(cases: &[(&str, &[&str])]) {
    for (text, expected) in cases {
        assert_eq!(paths(text), *expected, "{text}");
    }
}

#[test]
fn finds_a_path_in_a_sentence() {
    check(&[
        (
            "I changed /Users/yogesh/app/Footer.js for you",
            &["/Users/yogesh/app/Footer.js"],
        ),
        ("/etc/hosts is the file", &["/etc/hosts"]),
        ("/a/one.ts and /b/two.ts", &["/a/one.ts", "/b/two.ts"]),
        // A directory opens too.
        ("in /Users/me/ there", &["/Users/me/"]),
    ]);
}

#[test]
fn leaves_a_url_and_a_slash_inside_a_word_alone() {
    check(&[
        ("see https://example.com/a/b for more", &[]),
        ("read and/or write, plus src/lib/a.ts", &[]),
    ]);
}

#[test]
fn needs_two_segments() {
    check(&[("run /compact now", &[]), ("under /tmp somewhere", &[])]);
}

#[test]
fn keeps_bracketing_punctuation_out_of_the_path() {
    check(&[(
        "(/Users/me/a.ts) and /Users/me/b.ts.",
        &["/Users/me/a.ts", "/Users/me/b.ts"],
    )]);
}

#[test]
fn reports_where_each_run_sits() {
    let text = "at /a/b.ts now";
    let found = find_file_paths(text);
    assert_eq!(
        found,
        [FilePathMatch {
            start: 3,
            end: 10,
            path: "/a/b.ts".into(),
            line: None
        }]
    );
    assert_eq!(&text[3..10], "/a/b.ts");
}

#[test]
fn drops_a_path_a_space_cut_in_half() {
    check(&[
        ("open /Users/me/My Project/file.ts now", &[]),
        ("open /Users/me/My Project Sub/file.ts now", &[]),
        // A dotted directory: the word straight after the break still decides.
        ("in /Users/me/project.v2 source/file.ts here", &[]),
        ("open /Users/me/My\u{a0}Project/x.ts now", &[]),
        ("open /Users/me/My\tProject/x.ts now", &[]),
        ("open /Users/me/My\u{202f}Project/x.ts now", &[]),
    ]);
}

#[test]
fn keeps_a_path_that_names_a_file_past_the_first_word() {
    check(&[
        ("Updated /a/b/x.ts and src/foo.ts", &["/a/b/x.ts"]),
        ("open /a/b now and see /c/d", &["/a/b", "/c/d"]),
    ]);
}

/// The cost of the rule: losing a link is the side to be wrong on.
#[test]
fn also_drops_one_followed_by_a_word_holding_a_slash() {
    check(&[("see /a/b and/or c", &[]), ("see /a/b and c", &["/a/b"])]);
}

#[test]
fn is_not_fooled_across_a_newline() {
    check(&[
        ("open /a/b.ts\nthen /c/d.ts", &["/a/b.ts", "/c/d.ts"]),
        ("open /a/b.ts\r\nthen /c/d.ts", &["/a/b.ts", "/c/d.ts"]),
    ]);
}

#[test]
fn drops_a_line_locator_keeping_the_path() {
    check(&[
        ("fix /a/b.ts:12 now", &["/a/b.ts"]),
        ("fix /a/b.ts:12:5 now", &["/a/b.ts"]),
        ("fix /a/b.ts#L12 now", &["/a/b.ts"]),
        ("fix (/a/b.ts:12).", &["/a/b.ts"]),
        // Stripped before the path is judged, so one segment is still refused.
        ("see /a:12 there", &[]),
        ("see /12/34 there", &["/12/34"]),
    ]);
}

#[test]
fn keeps_the_locator_in_the_match_and_reads_its_line() {
    let text = "fix (/a/b.ts:12:5).";
    let found = &find_file_paths(text)[0];
    assert_eq!(&text[found.start..found.end], "/a/b.ts:12:5");
    for (text, line) in [
        (text, Some(12)),
        ("fix /a/b.ts#L7", Some(7)),
        ("fix /a/b.ts now", None),
        ("see /a/b.ts:12-20 there", Some(12)),
        ("see /a/b.ts#L12-L20 there", Some(12)),
    ] {
        let found = &find_file_paths(text)[0];
        assert_eq!((found.path.as_str(), found.line), ("/a/b.ts", line), "{text}");
    }
}

#[test]
fn is_file_path_rejects_a_relative_path_and_what_is_left_of_a_url() {
    assert!(!is_file_path("src/lib/a.ts"));
    assert!(!is_file_path("//example.com/a"));
}

#[test]
fn absolute_path_anchors_a_relative_one_on_the_cwd() {
    let at = |raw: &str, cwd: Option<&str>| absolute_path(raw, cwd).unwrap_or_default();
    assert_eq!(at("/Users/me/a.ts", Some("/repo")), "/Users/me/a.ts");
    assert_eq!(at("src/a.ts", Some("/repo")), "/repo/src/a.ts");
    assert_eq!(at("./src/a.ts", Some("/repo/")), "/repo/src/a.ts");
    assert_eq!(absolute_path("src/a.ts", None), None);
    assert_eq!(absolute_path("", Some("/repo")), None);
}

#[test]
fn normalize_path_folds_dot_segments_and_a_trailing_slash() {
    assert_eq!(normalize_path("/repo/docs/../README.md"), "/repo/README.md");
    assert_eq!(normalize_path("/repo/docs/./guide.md"), "/repo/docs/guide.md");
    assert_eq!(normalize_path("/repo/docs/"), "/repo/docs");
}

#[test]
fn normalize_path_never_climbs_past_the_root() {
    assert_eq!(normalize_path("/a/../../b"), "/b");
    assert_eq!(normalize_path("/.."), "/");
}

fn mentions(text: &str) -> Vec<String> {
    find_media_mentions(text).into_iter().map(|m| m.path).collect()
}

#[test]
fn reads_a_mention_of_a_picture_or_video_in_any_folder() {
    assert_eq!(
        mentions("see @shot.png, @/tmp/a/demo.MP4 and (@out/c.jpeg)."),
        ["shot.png", "/tmp/a/demo.MP4", "out/c.jpeg"]
    );
}

#[test]
fn leaves_handles_emails_packages_hosts_and_other_files_alone() {
    let text = "@yogesh me@x.png @types/node @github.com/a.png @~/a.png @a.ts @.png @//h/a.png";
    assert!(mentions(text).is_empty());
}

/// `mention.test.ts`: the scan splits at an opener, so these used to link the
/// half after it.
#[test]
fn find_prompt_paths_under_matches() {
    let found = |text: &str| find_prompt_paths(text).into_iter().map(|m| m.path).collect::<Vec<_>>();
    for text in [
        "see apps/web/src/app/[slug]/page.tsx now",
        "see apps/web/src/app/(marketing)/page.tsx now",
        "read ~/.dray/parse_failures.jsonl after",
        "read $HOME/x/a.ts after",
        "run --filter=apps/web/x.ts",
    ] {
        assert!(found(text).is_empty(), "{text}");
    }
    assert_eq!(found("open (src/a.ts) and [src/b.ts]"), ["src/a.ts", "src/b.ts"]);
    // Both scans find this one, and the absolute reading wins whole.
    assert_eq!(found("open /tmp/(src/a.ts) now"), ["/tmp/(src/a.ts"]);
    assert_eq!(found("open(src/a.ts) now"), ["src/a.ts"]);
}

#[test]
fn refuses_a_host_or_a_package_for_a_first_segment() {
    for path in [
        "github.com/org/repo/a.ts",
        "example.co.uk/a/b.ts",
        "localhost:3000/api/schema.json",
        "127.0.0.1/api/schema.json",
        "192.168.1.10:8080/a/b.json",
        "localhost/api/schema.json",
        "LocalHost/api/schema.json",
        "@scope/pkg/index.js",
        "@anthropic-ai/sdk/index.js",
    ] {
        assert!(!is_relative_path(path), "{path}");
    }
    for path in [
        ".github/workflows/ci.yml",
        "apps/desktop/src/lib/highlight.ts",
        "src/lib/filePath.ts",
    ] {
        assert!(is_relative_path(path), "{path}");
    }
}
