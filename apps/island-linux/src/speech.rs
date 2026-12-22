//! A reply as it should sound, and in what pieces: the Mac island's
//! `speak.py`, ported line for line so both islands read a reply alike.

use std::sync::LazyLock;

use regex::Regex;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// A reply as it should sound: no code blocks, tables, URLs or markup.
pub fn speakable(md: &str) -> String {
    static FENCES: LazyLock<[Regex; 2]> =
        LazyLock::new(|| [re(r"(?ms)^\s*```.*?^\s*```[^\n]*$"), re(r"(?ms)^\s*~~~.*?^\s*~~~[^\n]*$")]);
    static UNCLOSED: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)(```|~~~).*$"));
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        vec![
            (re(r"!\[[^\]]*\]\([^)]*\)"), " "),
            // A link says its label, never its address.
            (re(r"\[([^\]]*)\]\([^)]*\)"), "$1"),
            (re(r"<https?://[^>]*>|https?://\S+"), " "),
            (re(r"<[^>]+>"), " "),
            (re(r"`([^`]*)`"), "$1"),
            (re(r"(?m)^\s{0,3}(#{1,6}|>|[-*+]|\d+[.)])\s+"), ""),
            (re(r"(\*\*|__|\*|~~)"), ""),
            (re(r"(?m)^\s*([-*_]\s*){3,}$"), " "),
        ]
    });
    static SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
    let mut text = md.to_string();
    for fence in FENCES.iter() {
        text = fence.replace_all(&text, " ").into_owned();
    }
    // An unclosed fence at the end is still code.
    text = UNCLOSED.replace(&text, " ").into_owned();
    text = text.lines().filter(|l| !l.trim_start().starts_with('|')).collect::<Vec<_>>().join("\n");
    for (rule, with) in RULES.iter() {
        text = rule.replace_all(&text, *with).into_owned();
    }
    SPACE.replace_all(&text, " ").trim().to_string()
}

fn ends_clause(c: char) -> bool {
    matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…')
}

fn ends_sentence(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// Sentences gathered up to `most` characters: long text is where the model
/// slips. The first clause goes alone, so the voice starts on it while the
/// rest is made.
pub fn chunks(text: &str, most: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    // `^(.{12,60}?[,;:.!?…])\s+(?=\S)`: the shortest clause of 13 to 61 characters.
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for i in 12..chars.len().min(61) {
        let (at, c) = chars[i];
        let next = chars.get(i + 1).map(|p| p.1);
        if ends_clause(c) && next.is_some_and(char::is_whitespace) {
            let after = &text[at + c.len_utf8()..];
            if after.trim_start().is_empty() {
                break;
            }
            out.push(text[..at + c.len_utf8()].to_string());
            rest = after.trim_start();
            break;
        }
    }
    let mut cur = String::new();
    for s in sentences(rest) {
        if !cur.is_empty() && cur.chars().count() + s.chars().count() + 1 > most {
            out.push(std::mem::take(&mut cur));
            cur = s.to_string();
        } else {
            cur = format!("{cur} {s}").trim().to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Split after `.`, `!`, `?` or `…` where whitespace follows.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<char> = None;
    let mut iter = text.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if c.is_whitespace() && prev.is_some_and(ends_sentence) {
            out.push(&text[start..i]);
            while let Some((_, w)) = iter.peek() {
                if !w.is_whitespace() {
                    break;
                }
                iter.next();
            }
            start = iter.peek().map_or(text.len(), |(j, _)| *j);
        }
        prev = Some(c);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// A reply drawn in its bubble: the markup's marks gone, its words kept.
pub fn bubble_text(md: &str) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        vec![
            (re(r"!\[([^\]]*)\]\([^)]*\)"), "$1"),
            (re(r"\[([^\]]*)\]\([^)]*\)"), "$1"),
            (re(r"(?m)^\s{0,3}#{1,6}\s+"), ""),
            (re(r"(?m)^(\s*)[-*+]\s+"), "$1• "),
            (re(r"(\*\*|__|~~)"), ""),
            (re(r"`+"), ""),
        ]
    });
    let mut text = md.trim().to_string();
    for (rule, with) in RULES.iter() {
        text = rule.replace_all(&text, *with).into_owned();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `speak.py --check`'s own cases, so the two cleanings cannot drift.
    #[test]
    fn cleans_a_reply_as_the_mac_does() {
        let md = "Done. I opened [PR #12](https://github.com/x/y/pull/12) for it.\n\n\
                  ```bash\nrm -rf /\n```\n\n\
                  | a | b |\n|---|---|\n| 1 | 2 |\n\n\
                  - **Tests** pass, see https://example.com/log\n\
                  Run `pnpm test` next.";
        assert_eq!(speakable(md), "Done. I opened PR #12 for it. Tests pass, see Run pnpm test next.");
        assert_eq!(speakable("Before\n```\nunclosed code"), "Before");
    }

    #[test]
    fn chunks_as_the_mac_does() {
        assert_eq!(chunks("One. Two. Three.", 9), ["One. Two.", "Three."]);
        assert_eq!(chunks("The sea keeps time, rising slowly. It rests.", 220), ["The sea keeps time,", "rising slowly. It rests."]);
        assert_eq!(chunks("Short.", 220), ["Short."]);
        assert!(chunks("", 220).is_empty());
    }

    #[test]
    fn a_bubble_keeps_the_words() {
        assert_eq!(bubble_text("**Done.** See [the PR](https://x.y/1) and `pnpm test`."), "Done. See the PR and pnpm test.");
        assert_eq!(bubble_text("## Plan\n- one\n- two"), "Plan\n• one\n• two");
    }
}
