use super::*;

#[test]
fn takes_both_spellings_whatever_their_case() {
    for name in ["README.md", "notes.markdown", "README.MD", "NOTES.Markdown"] {
        assert!(is_markdown_path(&format!("/Users/me/app/{name}")), "{name}");
    }
}

#[test]
fn needs_the_extension_at_the_end_of_the_name() {
    for path in ["page.mdx", "README.md.bak", "md/index.ts", "Makefile", "docs/"] {
        assert!(!is_markdown_path(&format!("/Users/me/app/{path}")), "{path}");
    }
}

#[test]
fn cuts_at_every_top_level_heading() {
    assert_eq!(
        split_markdown_sections("# One\na\n\n## Two\nb"),
        ["# One\na\n", "## Two\nb"]
    );
}

#[test]
fn keeps_what_comes_before_the_first_heading() {
    assert_eq!(split_markdown_sections("intro\n\n# One\na"), ["intro\n", "# One\na"]);
}

#[test]
fn gives_one_section_back_for_a_file_with_no_headings() {
    assert_eq!(split_markdown_sections("just\n\nprose"), ["just\n\nprose"]);
}

#[test]
fn does_not_cut_inside_a_fenced_block() {
    assert_eq!(
        split_markdown_sections("# One\n\n```bash\n# not a heading\n```\n\n## Two"),
        ["# One\n\n```bash\n# not a heading\n```\n", "## Two"]
    );
}

#[test]
fn closes_a_fence_only_on_its_own_character() {
    let text = "# One\n\n~~~\n# no\n```\n# still no\n~~~\n\n## Two";
    assert_eq!(split_markdown_sections(text).len(), 2);
}

#[test]
fn wants_a_real_heading() {
    assert_eq!(split_markdown_sections("a\n#foo\nb").len(), 1);
    assert_eq!(split_markdown_sections("a\n   # indented\nb").len(), 1);
}

#[test]
fn does_not_close_a_fence_on_a_line_carrying_an_info_string() {
    let text = "# One\n\n```\n```js\n# still inside\n```\n\n## Two";
    assert_eq!(split_markdown_sections(text).len(), 2);
}

#[test]
fn leaves_a_document_whole_where_cutting_would_change_the_render() {
    for text in [
        "see [docs][d]\n\n# One\n\n[d]: /x",
        "<div>\n\n# One\n\n</div>",
        "---\ntitle: x\n---\n\n# One\n\n# Two",
    ] {
        assert_eq!(split_markdown_sections(text), [text]);
    }
}

#[test]
fn is_not_fooled_by_either_construct_inside_a_fence() {
    let text = "# One\n\n```\n[d]: /x\n<div>\n```\n\n## Two";
    assert_eq!(split_markdown_sections(text).len(), 2);
}

#[test]
fn rejoins_to_the_input() {
    for text in [
        "# One\na\n\n## Two\nb\n",
        "no headings at all",
        "",
        "# One\n\n```\n# fence\n```\n\n### Three\n\ntrailing\n",
    ] {
        assert_eq!(split_markdown_sections(text).join("\n"), text);
    }
}
