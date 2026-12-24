//! Finds Linear's uploads in a description, so they are drawn and not linked.
//!
//! Linear writes both into the markdown, an image as `![](…)` and a file as
//! `[name](…)`, at an address that answers only with the reader's key. React
//! swaps the two elements as it renders. Rune's markdown can swap an image
//! alone, so each upload is rewritten as one whose address is its place in a list.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use rune_markdown::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// An upload named in a description.
#[derive(Clone, Debug, PartialEq)]
pub struct Upload {
    pub url: String,
    pub name: String,
    pub picture: bool,
}

/// A description with its uploads swapped for images to be drawn over, and the list.
#[derive(Debug, PartialEq)]
pub struct Rewritten {
    pub text: String,
    pub found: Vec<Upload>,
}

const SCHEME: &str = "dray-upload:";
const HOST: &str = "uploads.linear.app";
/// How many descriptions are kept rewritten, more than are ever open at once.
const KEPT: usize = 16;

thread_local! {
    /// The newest last. A description is drawn on every redraw and read once.
    static HELD: RefCell<Vec<(String, Rc<Rewritten>)>> = const { RefCell::new(Vec::new()) };
}

/// Which upload a rewritten image stands for.
pub fn index_of(src: &str) -> Option<usize> {
    src.strip_prefix(SCHEME)?.parse().ok()
}

/// `source` rewritten, or `None` where it names no upload.
pub fn read(source: &str) -> Option<Rc<Rewritten>> {
    let host = HOST.as_bytes();
    if !source
        .as_bytes()
        .windows(host.len())
        .any(|w| w.eq_ignore_ascii_case(host))
    {
        return None;
    }
    let read = HELD.with_borrow_mut(|held| {
        if let Some(at) = held.iter().position(|(of, _)| of == source) {
            let kept = held.remove(at);
            held.push(kept);
        } else {
            if held.len() == KEPT {
                held.remove(0);
            }
            held.push((source.into(), Rc::new(rewrite(source))));
        }
        held.last().map(|(_, read)| read.clone())
    });
    read.filter(|r| !r.found.is_empty())
}

/// Whether `url` is one of Linear's uploads. By the whole host, as Rust's
/// `is_upload` has it: `uploads.linear.app.evil.test` passes a prefix test.
fn is_upload(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    let port = if scheme.eq_ignore_ascii_case("https") {
        ":443"
    } else {
        ":80"
    };
    host.strip_suffix(port).unwrap_or(&host) == HOST
}

/// Read by the parser Rune's markdown draws with, so what is code there is code here.
fn rewrite(source: &str) -> Rewritten {
    let options = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::TABLES_INTERRUPT_PARAGRAPH
        | Options::NO_TABLE_CELL_PADDING
        | Options::ENABLE_AUTOLINKS;
    let mut events = Parser::new_ext(source, options).into_offset_iter();
    let mut read = Rewritten {
        text: String::with_capacity(source.len()),
        found: Vec::new(),
    };
    let mut done = 0;
    while let Some((event, mut range)) = events.next() {
        let Event::Start(tag @ (Tag::Image { .. } | Tag::Link { .. })) = event else {
            continue;
        };
        let picture = matches!(tag, Tag::Image { .. });
        let written = &source[range.clone()];
        let bare = matches!(
            &tag,
            Tag::Link {
                link_type: LinkType::Autolink,
                ..
            }
        ) && !written.starts_with('<');
        let (Tag::Image { dest_url, .. } | Tag::Link { dest_url, .. }) = tag else {
            continue;
        };
        if !is_upload(&dest_url) {
            continue;
        }
        let mut url = dest_url.into_owned();
        let label = label(&mut events, picture);
        if bare {
            url = less_its_tail(written).into();
            range.end = range.start + url.len();
        }
        // A file is named by its text, which holds its name, or by its address
        // where that is more than text.
        let name = match picture {
            true => label.said,
            false if bare || label.marked || label.said.is_empty() => url.clone(),
            false => label.said,
        };
        let n = read.found.len();
        read.text.push_str(&source[done..range.start]);
        read.text.push_str(&format!("![{n}]({SCHEME}{n})"));
        read.found.push(Upload { url, name, picture });
        done = range.end;
    }
    read.text.push_str(&source[done..]);
    read
}

/// A bare address less the punctuation a sentence puts after one. Rune's reader
/// leaves a quote and a semicolon on, where GitHub's rule takes them off.
fn less_its_tail(url: &str) -> &str {
    let count = |c: char| url.matches(c).count();
    let mut unopened = count(')').saturating_sub(count('('));
    let past = |c: char| match c {
        ')' if unopened > 0 => {
            unopened -= 1;
            true
        }
        c => matches!(c, '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' | '"' | ';'),
    };
    url.trim_end_matches(past)
}

struct Label {
    said: String,
    /// Whether anything in it is more than text.
    marked: bool,
}

/// Reads the words of the link or image just opened, up to its end.
fn label<'a>(events: &mut impl Iterator<Item = (Event<'a>, Range<usize>)>, picture: bool) -> Label {
    let mut label = Label {
        said: String::new(),
        marked: false,
    };
    // An image's words can hold another image, a link's never another link.
    let mut images = usize::from(picture);
    for (event, _) in events {
        match event {
            Event::Text(text) => {
                label.said.push_str(&text);
                continue;
            }
            Event::SoftBreak => {
                label.said.push(' ');
                continue;
            }
            Event::HardBreak => label.said.push(' '),
            Event::Code(text) => label.said.push_str(&text),
            Event::Start(Tag::Image { .. }) => images += 1,
            Event::End(TagEnd::Image) => {
                images -= 1;
                if picture && images == 0 {
                    break;
                }
            }
            Event::End(TagEnd::Link) if !picture => break,
            _ => {}
        }
        label.marked = true;
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &str = "https://uploads.linear.app/a/b.png";

    fn one(source: &str) -> Upload {
        let found = rewrite(source).found;
        assert_eq!(found.len(), 1, "{source}");
        found.into_iter().next().unwrap()
    }

    #[test]
    fn a_picture_and_a_file_are_told_apart() {
        let Rewritten { text, found } = rewrite(&format!("See ![the panel]({PNG}) and\n\n[crash.log]({PNG} \"x\")."));
        assert_eq!(text, "See ![0](dray-upload:0) and\n\n![1](dray-upload:1).");
        assert_eq!((found[0].name.as_str(), found[0].picture), ("the panel", true));
        assert_eq!((found[1].name.as_str(), found[1].picture), ("crash.log", false));
        assert_eq!(index_of("dray-upload:1"), Some(1));
        assert_eq!(index_of("https://x/1"), None);
    }

    #[test]
    fn only_linears_own_host_counts() {
        for other in [
            "https://uploads.linear.app.evil.test/a",
            "https://evil.test/uploads.linear.app",
            "https://uploads.linear.app@evil.test/a",
            "https://uploads.linear.app:8443/a",
            "/uploads.linear.app/a",
        ] {
            let source = format!("![a]({other}) [b]({other}) {other}");
            let read = rewrite(&source);
            assert_eq!((read.text, read.found), (source, vec![]), "{other}");
        }
        assert_eq!(one("![a](HTTPS://Uploads.Linear.App/a)").name, "a");
    }

    #[test]
    fn code_is_left_as_written() {
        for source in [
            format!("`![a]({PNG})`"),
            format!("``[a`]({PNG})``"),
            format!("```md\n![a]({PNG})\n```\n"),
            format!("~~~\n[a]({PNG})\n~~~"),
            format!("Like so:\n\n    ![a]({PNG})\n"),
            format!("- ```\n  ![a]({PNG})\n  ```\n"),
            format!("1. ~~~md\n   {PNG}\n   ~~~\n"),
            format!("> ```\n> ![a]({PNG})\n> ```\n"),
            format!("- One\n\n      [a]({PNG})\n"),
        ] {
            let read = rewrite(&source);
            assert_eq!((read.text, read.found), (source, vec![]));
        }
    }

    #[test]
    fn what_follows_code_is_prose_again() {
        for code in [
            "```\ncode\n```\n",
            "- ```\n  code\n  ```\n\n",
            "- ```\n  never closed\n\n",
            "1. ~~~\n   code\n   ~~~\n2. ",
            "Like so:\n\n    code\n\n",
        ] {
            let read = rewrite(&format!("{code}![a]({PNG})"));
            assert_eq!(read.text, format!("{code}![0](dray-upload:0)"));
            assert_eq!(read.found[0].name, "a");
        }
        // Indented as far, a sentence's second line is still the sentence.
        assert_eq!(one(&format!("See\n    ![a]({PNG})")).name, "a");
    }

    #[test]
    fn a_file_is_named_by_its_text_or_else_its_address() {
        assert_eq!(
            one(&format!("[my \\[new\\] file.pdf]({PNG})")).name,
            "my [new] file.pdf"
        );
        assert_eq!(one(&format!("[1. notes.txt]({PNG})")).name, "1. notes.txt");
        assert_eq!(one(&format!("[a_b_c &amp; d.txt]({PNG})")).name, "a_b_c & d.txt");
        assert_eq!(one(&format!("[**bold**]({PNG})")).name, PNG);
        assert_eq!(one(&format!("[]({PNG})")).name, PNG);
        assert_eq!(one(&format!("[![a](https://x.test/a.png)]({PNG})")).name, PNG);
        assert_eq!(one(&format!("Look at {PNG}.")).name, PNG);
        assert_eq!(one(&format!("(see {PNG})")).name, PNG);
        assert_eq!(one(&format!("<{PNG}>")).name, PNG);
        assert_eq!(one(&format!("[{PNG}]({PNG})")).name, PNG);
        assert_eq!(one(&format!("[the log][1]\n\n[1]: {PNG}")).name, "the log");
    }

    #[test]
    fn a_sentences_punctuation_is_not_the_addresss() {
        for (before, after) in [
            ("\"see ", "\" yesterday"),
            ("'see ", "'."),
            ("(", ".)"),
            ("See ", "; then"),
            ("**", "**"),
        ] {
            let read = rewrite(&format!("{before}{PNG}{after}"));
            assert_eq!(read.text, format!("{before}![0](dray-upload:0){after}"));
            assert_eq!((read.found[0].url.as_str(), read.found[0].name.as_str()), (PNG, PNG));
        }
        assert_eq!(one(&format!("{PNG}?a=(b)")).url, format!("{PNG}?a=(b)"));
    }

    #[test]
    fn a_picture_is_named_by_its_words_alone() {
        assert_eq!(one(&format!("![the **new** `panel`]({PNG})")).name, "the new panel");
        assert_eq!(one(&format!("![]({PNG})")).name, "");
        let read = rewrite(&format!("[![a]({PNG})](https://x.test)"));
        assert_eq!(read.text, "[![0](dray-upload:0)](https://x.test)");
    }

    #[test]
    fn an_unclosed_link_is_text() {
        for source in ["![a", "[", "a ` b", "\\", "\\[a](b)"] {
            assert_eq!(rewrite(source).text, source);
        }
        assert_eq!(
            one("[a](https://uploads.linear.app/a").name,
            "https://uploads.linear.app/a"
        );
    }

    #[test]
    fn a_description_is_read_once_and_only_where_it_names_an_upload() {
        assert!(read("![a](https://x.test/a.png)").is_none());
        assert!(read("uploads.linear.app is down").is_none());
        let source = format!("![a]({PNG})");
        let first = read(&source).unwrap();
        for n in 0..KEPT - 1 {
            read(&format!("{n} {PNG}"));
        }
        assert!(Rc::ptr_eq(&first, &read(&source).unwrap()));
        assert_eq!(HELD.with_borrow(Vec::len), KEPT);
    }

    /// Each `[` was once searched to the end of the text, for minutes on this.
    #[test]
    fn a_text_of_open_brackets_is_read_at_once() {
        for open in ["[", "![", "[a](", "`", "<", "- [", "[a]["] {
            let source = format!("{}{PNG}", open.repeat(65_000 / open.len()));
            let began = std::time::Instant::now();
            rewrite(&source);
            let took = began.elapsed();
            assert!(took.as_secs() < 5, "{open} took {took:?}");
        }
    }
}
