//! Comment bodies as bots and people write them, cut to what a row can say.

use std::sync::LazyLock;

use regex::Regex;

/// How much of a body the preview reads: it draws one line, so the tail of a
/// long comment can say nothing.
const PREVIEW_LIMIT: usize = 4000;

/// A tag's attributes, quotes respected, so `alt="Build > tests"` does not end it.
const ATTRS: &str = r#"[^>"']*(?:(?:"[^"]*"|'[^']*')[^>"']*)*"#;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern")
}

/// It must open with a letter, `/` or `!`, so a bare `<` in prose stays.
static TAG: LazyLock<Regex> = LazyLock::new(|| re(&format!("<[a-zA-Z/!]{ATTRS}>")));
static ENTITY: LazyLock<Regex> = LazyLock::new(|| re("&(amp|lt|gt|quot|#39|nbsp);"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| re(r"^#{1,6}\s+"));
static LINKED: LazyLock<Regex> = LazyLock::new(|| re(r"!?\[([^\]]*)\]\([^)]*\)"));
/// A link whole, in HTML or markdown.
static LINKS: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"(?i)<a\b{ATTRS}>[\s\S]*?</a>|\[[^\]]*\]\([^)]*\)")));
static MARKER_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?im)^\[[a-z-]+\]: #[^\n]*\n?"));
static HTML_COMMENT: LazyLock<Regex> = LazyLock::new(|| re(r"<!--[\s\S]*?-->"));

/// One line of a comment body as plain text: tags, link targets and marks off.
fn plain(line: &str) -> String {
    // A tag becomes a space, or the words either side of it run together.
    let line = TAG.replace_all(line, " ");
    let line = ENTITY.replace_all(&line, |found: &regex::Captures| match &found[1] {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "#39" => "'",
        _ => " ",
    });
    let line = SPACES.replace_all(&line, " ");
    let line = HEADING.replace(line.trim(), "");
    let line = LINKED.replace_all(&line, "$1");
    line.replace(['*', '_', '`'], "").trim().to_string()
}

/// `text` with every link blanked where it stands, newlines kept. An image is
/// not one: its alt text is a badge's state, which is the comment's news.
fn without_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = LINKS.find_at(text, at) {
        if text[..found.start()].ends_with('!') && found.as_str().starts_with('[') {
            out.push_str(&text[at..found.start() + 1]);
            at = found.start() + 1;
            continue;
        }
        out.push_str(&text[at..found.start()]);
        out.extend(found.as_str().chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
        at = found.end();
    }
    out + &text[at..]
}

/// `said` as HTML lays it out: its line breaks and runs of spaces are one space.
pub fn one_line(said: &str) -> String {
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first line worth showing of a collapsed comment. A line that is nothing
/// but links is skipped, since it names the author the row already names, bar
/// where the whole body is links.
pub fn first_line(body: &str) -> String {
    let end = body.char_indices().nth(PREVIEW_LIMIT).map_or(body.len(), |(at, _)| at);
    let head = &body[..end];
    let blanked = without_links(head);
    let prose = head
        .split('\n')
        .zip(blanked.split('\n'))
        .find(|(_, blanked)| !plain(blanked).is_empty());
    match prose {
        Some((line, _)) => plain(line),
        None => head
            .split('\n')
            .map(plain)
            .find(|line| !line.is_empty())
            .unwrap_or_default(),
    }
}

/// What an inline thread's row calls the place it hangs: the filename and the
/// line. The whole path goes in the row's tooltip.
pub fn thread_label(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit('/').next() {
        Some(name) if !name.is_empty() => name,
        _ => path,
    }
}

/// A body without the machinery bots hide their state in: Vercel's `[vc]: #…`
/// line and the HTML comments reviewers wrap their badges in.
pub fn strip_bot_markers(body: &str) -> String {
    let body = MARKER_LINE.replace_all(body, "");
    HTML_COMMENT.replace_all(&body, "").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_the_machinery_bots_address_to_github() {
        let body = "[vc]: #abc=:eyJ0eXBlIjoiZ2l0aHViIn0=\nThe latest updates.";
        assert_eq!(strip_bot_markers(body), "The latest updates.");
    }

    #[test]
    fn drops_html_comments_wrapping_a_badge() {
        assert_eq!(
            strip_bot_markers("## Done\n<!-- badge-begin -->\n<!-- badge-end -->"),
            "## Done"
        );
    }

    #[test]
    fn leaves_an_ordinary_comment_untouched() {
        assert_eq!(strip_bot_markers("Looks good to me."), "Looks good to me.");
    }

    #[test]
    fn an_error_of_two_lines_reads_as_one() {
        assert_eq!(
            one_line("error connecting\ncheck your internet \n"),
            "error connecting check your internet"
        );
    }

    #[test]
    fn the_first_line_worth_showing() {
        for (body, line) in [
            (
                "\n## Devin Review: No Issues Found\n\nDetails follow.",
                "Devin Review: No Issues Found",
            ),
            ("\n\n", ""),
            (
                "Learn more about [Vercel for GitHub](https://vercel.link/x).",
                "Learn more about Vercel for GitHub.",
            ),
            ("![Ready](https://vercel.com/ready.svg)", "Ready"),
            ("**Deploy** failed on `main`", "Deploy failed on main"),
            ("<h2>Greptile overview</h2>", "Greptile overview"),
            (
                "<h2><a href=\"https://app.greptile.com/api/retrigger?id=1\">Greptile</a></h2>\n<p>2 issues found.</p>",
                "2 issues found.",
            ),
            ("[Open the run](https://ci.test/1)", "Open the run"),
            (
                "<a href=\"https://x.test\">\nGreptile\n</a>\n2 issues found.",
                "2 issues found.",
            ),
            ("<img alt=\"Build > tests\" src=\"x.svg\"> passed", "passed"),
            (
                "<h2><a href=\"https://app.greptile.com/api/retrigger?id=1\"><img alt=\"Retrigger\" src=\"r.svg\" align=\"right\"></a>Confidence Score: 4/5</h2>",
                "Confidence Score: 4/5",
            ),
            ("fails when x < y and y > z", "fails when x < y and y > z"),
            ("<p>Ann &amp; Bob said &quot;ship&quot;</p>", "Ann & Bob said \"ship\""),
            ("<details>\n<summary>Findings</summary>", "Findings"),
        ] {
            assert_eq!(first_line(body), line, "{body}");
        }
    }

    #[test]
    fn an_image_beside_a_link_keeps_its_own_line() {
        assert_eq!(first_line("[Run](https://x.test)\n![Failed](f.svg)\nmore"), "Failed");
        assert_eq!(first_line("![a [b](c)\nnext"), "a [b");
    }

    #[test]
    fn a_long_body_is_cut_between_characters() {
        assert_eq!(first_line(&"é".repeat(5000)).chars().count(), PREVIEW_LIMIT);
    }

    #[test]
    fn keeps_the_filename_and_the_line_and_drops_the_directory() {
        assert_eq!(thread_label("apps/desktop/src/hooks/useRepo.ts:80"), "useRepo.ts:80");
        assert_eq!(thread_label("apps/desktop/src/lib/pr.ts"), "pr.ts");
        assert_eq!(thread_label("README.md"), "README.md");
    }
}
