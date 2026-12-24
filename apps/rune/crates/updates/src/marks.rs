//! Code, bold and links: the only marks a changelog line uses
//! (`components/changelogText.tsx`). Not markdown, since one tab draws a few
//! hundred of these lines.

use rune::{El, Link, Span, TextStyle, rich};
use ui_base::App;
use ui_base::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece<'a> {
    Text(&'a str),
    Code(&'a str),
    Strong(&'a str),
    Link(&'a str, &'a str),
}

/// The mark `s` starts with, and what follows it.
fn mark(s: &str) -> Option<(Piece<'_>, &str)> {
    if let Some(rest) = s.strip_prefix("**") {
        let end = rest.find('*').filter(|&n| n > 0 && rest[n..].starts_with("**"))?;
        return Some((Piece::Strong(&rest[..end]), &rest[end + 2..]));
    }
    if let Some(rest) = s.strip_prefix('`') {
        let end = rest.find('`').filter(|&n| n > 0)?;
        return Some((Piece::Code(&rest[..end]), &rest[end + 1..]));
    }
    let rest = s.strip_prefix('[')?;
    let (label, rest) = rest
        .split_once("](")
        .filter(|(l, _)| !l.is_empty() && !l.contains(']'))?;
    let end = rest.find(|c: char| c == ')' || c.is_whitespace())?;
    (end > 0 && rest[end..].starts_with(')')).then(|| (Piece::Link(label, &rest[..end]), &rest[end + 1..]))
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(next) = text[at..].find(['`', '*', '[']) {
        at += next;
        let Some((piece, rest)) = mark(&text[at..]) else {
            at += 1;
            continue;
        };
        if at > from {
            found.push(Piece::Text(&text[from..at]));
        }
        found.push(piece);
        at = text.len() - rest.len();
        from = at;
    }
    if from < text.len() {
        found.push(Piece::Text(&text[from..]));
    }
    found
}

/// Marks dropped, for a line that cannot carry them.
pub fn plain(text: &str) -> String {
    let bare = text.replace("**", "").replace('`', "");
    let words = pieces(&bare).into_iter().map(|p| match p {
        Piece::Link(label, _) => label,
        Piece::Text(s) | Piece::Code(s) | Piece::Strong(s) => s,
    });
    words.collect()
}

/// `text` with its marks drawn, in the colour of what it sits in.
pub fn inline(look: &Theme, text: &str, font: TextStyle) -> El {
    let mut line = String::new();
    let (mut spans, mut links) = (Vec::new(), Vec::new());
    for piece in pieces(text) {
        let start = line.len();
        let shown = match piece {
            Piece::Text(s) | Piece::Code(s) | Piece::Strong(s) | Piece::Link(s, _) => s,
        };
        line.push_str(shown);
        let span = Span::new(start, line.len());
        match piece {
            Piece::Text(_) => {}
            Piece::Code(_) => spans.push(span.mono().size(font.size * 0.9).bg(look.c.muted, 4.0)),
            Piece::Strong(_) => spans.push(span.weight(500.0).color(look.c.foreground)),
            Piece::Link(_, url) => {
                spans.push(span.color(look.c.foreground).underline(look.c.foreground));
                links.push(Link::new(start..line.len(), url));
            }
        }
    }
    let line = links.into_iter().fold(rich(line, spans), |e, l| e.link(l));
    line.font(font).on_link(|_: &mut App, url, tx| {
        if let Err(e) = tx.open_url(url) {
            log::warn!("could not open a link: {e:?}");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::Piece::*;
    use super::*;

    #[test]
    fn reads_the_three_marks_and_leaves_the_rest() {
        assert_eq!(
            pieces("Run `dray ls`, **now**, or [read](https://drayhq.com/docs) on"),
            [
                Text("Run "),
                Code("dray ls"),
                Text(", "),
                Strong("now"),
                Text(", or "),
                Link("read", "https://drayhq.com/docs"),
                Text(" on"),
            ]
        );
        for odd in ["2 * 3 ** 4", "`", "[x]", "[x](a b)", "[](u)", "****", "a [b"] {
            assert_eq!(pieces(odd), [Text(odd)], "{odd}");
        }
    }

    #[test]
    fn plain_drops_marks_and_keeps_the_words() {
        assert_eq!(plain("**New** `dray` [docs](https://x.y) é"), "New dray docs é");
    }
}
