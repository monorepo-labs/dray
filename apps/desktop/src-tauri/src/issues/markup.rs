//! Issue text between trackers and Dray, which holds Markdown everywhere.
//! A tracker plugin may answer HTML and is given both on a write, so its
//! author needs no converter. Both ways are small on purpose: what they don't
//! know keeps its text and loses its styling, never the other way round.

/// `html` as Markdown. Scripts, styles and unknown tags are dropped, so no
/// tag of the tracker's reaches the page.
pub fn from_html(html: &str) -> String {
    let mut w = Writer::default();
    let mut rest = html;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            w.text(rest);
            break;
        };
        w.text(&rest[..open]);
        rest = &rest[open..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        let named = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let Some(close) = tag_end(rest).filter(|_| named) else {
            w.text("<");
            rest = &rest[1..];
            continue;
        };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        let ending = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        if !ending && matches!(name.as_str(), "script" | "style" | "head" | "template") {
            let end = format!("</{name}");
            // Lowercased ASCII alone, so every offset still fits `rest`.
            let at = rest.to_ascii_lowercase().find(&end);
            rest = at.map_or("", |at| rest[at..].split_once('>').map_or("", |(_, r)| r));
            continue;
        }
        w.tag(&name, ending, tag);
    }
    w.finish()
}

/// Where the tag opening `s` ends, a `>` inside a quoted attribute skipped.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices().skip(1) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|i| i + from) {
        from = at + name.len();
        let opens = tag[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let Some(value) = tag[from..].trim_start().strip_prefix('=').filter(|_| opens) else { continue };
        let value = value.trim_start();
        let raw = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or_default(),
            _ => value.split(|c: char| c.is_whitespace()).next().unwrap_or_default(),
        };
        return Some(entities(raw));
    }
    None
}

#[derive(Default)]
struct Writer {
    out: String,
    /// `None` for a bulleted list, the next number for a numbered one.
    lists: Vec<Option<u32>>,
    links: Vec<Option<String>>,
    quotes: usize,
    pre: bool,
    /// Cells of the table row being read, and whether a header row was drawn.
    row: Option<usize>,
    headed: bool,
}

impl Writer {
    fn text(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let text = entities(raw);
        if self.pre {
            self.out.push_str(&text);
            return;
        }
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !self.out.is_empty() && !self.out.ends_with([' ', '\n']) {
                    self.out.push(' ');
                }
            } else {
                if self.row.is_some() && c == '|' {
                    self.out.push('\\');
                }
                self.out.push(if c == '\u{a0}' { ' ' } else { c });
            }
        }
    }

    /// Ends the line and leaves `lines` newlines, the quote marks after them.
    fn stop(&mut self, lines: usize) {
        if self.row.is_some() {
            return;
        }
        let kept = self.out.trim_end_matches([' ', '\n', '>']).len();
        self.out.truncate(kept);
        if self.out.is_empty() {
            self.out.push_str(&"> ".repeat(self.quotes));
            return;
        }
        for _ in 0..lines {
            self.out.push('\n');
            self.out.push_str(&"> ".repeat(self.quotes));
        }
    }

    fn block(&mut self) {
        // Inside a list item a paragraph is the item's own line.
        let at_marker = self.out.ends_with("- ") || self.out.ends_with(". ") || self.out.ends_with("] ");
        if !self.lists.is_empty() && at_marker {
            return;
        }
        self.stop(if self.lists.is_empty() { 2 } else { 1 });
        if !self.lists.is_empty() {
            self.out.push_str(&"  ".repeat(self.lists.len()));
        }
    }

    /// A mark either side of text, never around nothing.
    fn mark(&mut self, mark: &str, ending: bool) {
        if self.pre {
            return;
        }
        if ending {
            if self.out.ends_with(mark) && !self.out.ends_with(&format!("\\{mark}")) {
                let kept = self.out.len() - mark.len();
                self.out.truncate(kept);
                return;
            }
            let spaced = self.out.ends_with(' ');
            let kept = self.out.trim_end_matches(' ').len();
            self.out.truncate(kept);
            self.out.push_str(mark);
            if spaced {
                self.out.push(' ');
            }
        } else {
            self.out.push_str(mark);
        }
    }

    fn tag(&mut self, name: &str, ending: bool, tag: &str) {
        match name {
            "p" | "div" | "section" | "article" | "figure" | "table" => {
                self.block();
                if name == "table" {
                    self.headed = false;
                }
            }
            "br" => {
                if self.row.is_some() {
                    self.out.push(' ');
                } else {
                    let kept = self.out.trim_end_matches(' ').len();
                    self.out.truncate(kept);
                    self.out.push('\n');
                    self.out.push_str(&"> ".repeat(self.quotes));
                    if !self.pre {
                        self.out.push_str(&"  ".repeat(self.lists.len()));
                    }
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.stop(2);
                if !ending {
                    let level = usize::from(name.as_bytes()[1] - b'0');
                    self.out.push_str(&"#".repeat(level));
                    self.out.push(' ');
                }
            }
            "strong" | "b" => self.mark("**", ending),
            "em" | "i" => self.mark("_", ending),
            "s" | "del" | "strike" => self.mark("~~", ending),
            "code" if !self.pre => self.mark("`", ending),
            "pre" => {
                if ending {
                    let kept = self.out.trim_end_matches('\n').len();
                    self.out.truncate(kept);
                    self.out.push_str("\n```");
                    self.pre = false;
                    self.stop(2);
                } else {
                    self.stop(2);
                    self.out.push_str("```\n");
                    self.pre = true;
                }
            }
            "blockquote" => {
                if ending {
                    self.quotes = self.quotes.saturating_sub(1);
                    self.stop(2);
                } else {
                    self.stop(2);
                    self.quotes += 1;
                    self.out.push_str("> ");
                }
            }
            "ul" | "ol" => {
                if ending {
                    self.lists.pop();
                    if self.lists.is_empty() {
                        self.stop(2);
                    }
                } else {
                    if self.lists.is_empty() {
                        self.stop(2);
                    }
                    self.lists.push((name == "ol").then_some(1));
                }
            }
            "li" if !ending => {
                self.stop(if self.lists.len() == 1 && self.out.ends_with("\n\n") { 2 } else { 1 });
                self.out.push_str(&"  ".repeat(self.lists.len().saturating_sub(1)));
                match self.lists.last_mut() {
                    Some(Some(n)) => {
                        self.out.push_str(&format!("{n}. "));
                        *n += 1;
                    }
                    _ => self.out.push_str("- "),
                }
            }
            "input" if attribute(tag, "type").as_deref() == Some("checkbox") => {
                let ticked = tag.to_ascii_lowercase().split_whitespace().any(|w| w.starts_with("checked"));
                self.out.push_str(if ticked { "[x] " } else { "[ ] " });
            }
            "a" => {
                if ending {
                    if let Some(Some(href)) = self.links.pop() {
                        self.out.push_str(&format!("]({href})"));
                    }
                } else {
                    let href = attribute(tag, "href").filter(|h| h.starts_with("http://") || h.starts_with("https://") || h.starts_with("mailto:"));
                    let href = href.map(|h| h.replace(' ', "%20").replace(')', "%29"));
                    if href.is_some() {
                        self.out.push('[');
                    }
                    self.links.push(href);
                }
            }
            "img" => {
                if let Some(src) = attribute(tag, "src").filter(|s| s.starts_with("https://") || s.starts_with("http://")) {
                    let alt = attribute(tag, "alt").unwrap_or_default().replace(['[', ']', '\n'], " ");
                    self.out.push_str(&format!("![{alt}]({})", src.replace(' ', "%20").replace(')', "%29")));
                }
            }
            "hr" => {
                self.stop(2);
                self.out.push_str("---");
                self.stop(2);
            }
            "tr" => {
                if ending {
                    let cells = self.row.take().unwrap_or(0);
                    self.out.push('\n');
                    if !self.headed && cells > 0 {
                        self.out.push_str(&format!("|{}\n", " --- |".repeat(cells)));
                        self.headed = true;
                    }
                } else {
                    self.row = Some(0);
                    self.out.push('|');
                }
            }
            "td" | "th" => match &mut self.row {
                Some(cells) if ending => {
                    *cells += 1;
                    self.out.push_str(" |");
                }
                Some(_) => self.out.push(' '),
                None => {}
            },
            _ => {}
        }
    }

    fn finish(mut self) -> String {
        if self.pre {
            self.out.push_str("\n```");
        }
        self.out.trim_matches(['\n', ' ']).to_string()
    }
}

/// Named entities a tracker writes, and any numbered one.
fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // Ten bytes hold the longest one read here.
        let end = rest.bytes().take(10).position(|b| b == b';');
        let read = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "hellip" => '…',
                "ndash" => '–',
                "mdash" => '—',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                "bull" => '•',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        match read {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Markdown as the HTML trackers take: paragraphs, headings, lists, quotes,
/// fences and the inline marks. Everything is escaped first, so HTML written
/// into the Markdown arrives as text.
pub fn to_html(markdown: &str) -> String {
    let mut out = String::new();
    let mut lines = markdown.lines().peekable();
    let mut paragraph: Vec<&str> = Vec::new();
    let flush = |paragraph: &mut Vec<&str>, out: &mut String| {
        if !paragraph.is_empty() {
            let body: Vec<String> = paragraph.drain(..).map(inline).collect();
            out.push_str(&format!("<p>{}</p>", body.join("<br/>")));
        }
    };
    while let Some(line) = lines.next() {
        let t = line.trim();
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            flush(&mut paragraph, &mut out);
            let mut code = Vec::new();
            for l in lines.by_ref() {
                if l.trim().starts_with(fence) {
                    break;
                }
                code.push(escape(l));
            }
            out.push_str(&format!("<pre><code>{}</code></pre>", code.join("\n")));
            continue;
        }
        if t.is_empty() {
            flush(&mut paragraph, &mut out);
            continue;
        }
        let hashes = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            flush(&mut paragraph, &mut out);
            out.push_str(&format!("<h{hashes}>{}</h{hashes}>", inline(t[hashes..].trim())));
            continue;
        }
        if t.len() >= 3 && ["-", "*", "_"].iter().any(|c| t.replace(c, "").is_empty()) {
            flush(&mut paragraph, &mut out);
            out.push_str("<hr/>");
            continue;
        }
        if t.starts_with('>') {
            flush(&mut paragraph, &mut out);
            let mut quoted = vec![t[1..].trim()];
            while let Some(next) = lines.next_if(|l| l.trim().starts_with('>')) {
                quoted.push(next.trim()[1..].trim());
            }
            out.push_str(&format!("<blockquote>{}</blockquote>", to_html(&quoted.join("\n"))));
            continue;
        }
        if let Some((ordered, first)) = item(t) {
            flush(&mut paragraph, &mut out);
            let tag = if ordered { "ol" } else { "ul" };
            out.push_str(&format!("<{tag}><li>{}</li>", inline(first)));
            // One level: a nested item joins the list, its words kept.
            while let Some(next) = lines.next_if(|l| item(l.trim()).is_some_and(|(o, _)| o == ordered)) {
                out.push_str(&format!("<li>{}</li>", inline(item(next.trim()).map_or("", |(_, w)| w))));
            }
            out.push_str(&format!("</{tag}>"));
            continue;
        }
        paragraph.push(t);
    }
    flush(&mut paragraph, &mut out);
    out
}

/// A list item's words, and whether its list is numbered.
fn item(line: &str) -> Option<(bool, &str)> {
    if let Some(words) = ["- ", "* ", "+ "].iter().find_map(|m| line.strip_prefix(m)) {
        return Some((false, words));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let words = line[digits..].strip_prefix(". ").or_else(|| line[digits..].strip_prefix(") "))?;
    (1..=9).contains(&digits).then_some((true, words))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some((code, after)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')).filter(|(c, _)| !c.is_empty()) {
            out.push_str(&format!("<code>{}</code>", escape(code)));
            rest = after;
            continue;
        }
        let image = rest.starts_with("![");
        if c == '[' || image {
            let body = &rest[if image { 2 } else { 1 }..];
            let link = body.split_once("](").and_then(|(words, r)| r.split_once(')').map(|(url, after)| (words, url, after)));
            if let Some((words, url, after)) = link.filter(|(w, u, _)| !w.contains('[') && (u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:"))) {
                match image {
                    true => out.push_str(&format!("<img src=\"{}\" alt=\"{}\"/>", escape(url), escape(words))),
                    false => out.push_str(&format!("<a href=\"{}\">{}</a>", escape(url), inline(words))),
                }
                rest = after;
                continue;
            }
        }
        let opens = !out.ends_with(|p: char| p.is_alphanumeric());
        let marked = [("**", "strong"), ("__", "strong"), ("~~", "s"), ("*", "em"), ("_", "em")].iter().find_map(|(m, tag)| {
            let (words, after) = rest.strip_prefix(m)?.split_once(m)?;
            let snug = !words.is_empty() && !words.starts_with(' ') && !words.ends_with(' ');
            // `snake_case_name` is a word, not emphasis.
            let word = m.starts_with('_') && (!opens || after.starts_with(|n: char| n.is_alphanumeric()));
            (snug && !word).then_some((words, *tag, after))
        });
        if let Some((words, tag, after)) = marked {
            out.push_str(&format!("<{tag}>{}</{tag}>", inline(words)));
            rest = after;
            continue;
        }
        out.push_str(&escape(c.encode_utf8(&mut [0; 4])));
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_reads_as_markdown() {
        for (html, md) in [
            ("<p>One</p><p>Two &amp; <strong>three</strong></p>", "One\n\nTwo & **three**"),
            ("<h2>Steps</h2><ul><li>a</li><li><p>b</p></li></ul><p>after</p>", "## Steps\n\n- a\n- b\n\nafter"),
            ("<ol><li>a<ul><li>in</li></ul></li><li>b</li></ol>", "1. a\n  - in\n2. b"),
            ("<p>x <a href=\"https://a.b/c?d=1&amp;e=2\">link</a></p>", "x [link](https://a.b/c?d=1&e=2)"),
            ("<pre><code>if a &lt; b {\n  c\n}</code></pre>", "```\nif a < b {\n  c\n}\n```"),
            ("<blockquote><p>said</p></blockquote><p>next</p>", "> said\n\nnext"),
            ("a<br>b<br/>c", "a\nb\nc"),
            ("plain 3 < 4 and &#8217; &#x2019; &bogus;", "plain 3 < 4 and ’ ’ &bogus;"),
            ("<p></p>", ""),
            ("<strong></strong>x", "x"),
        ] {
            assert_eq!(from_html(html), md, "{html}");
        }
    }

    #[test]
    fn html_never_carries_a_script_or_a_scheme_through() {
        let md = from_html("<script>alert('<b>')</script><style>p{}</style><a href=\"javascript:x()\">go</a><img src=\"data:x\"><iframe src=\"https://x\"></iframe>ok");
        assert_eq!(md, "gook");
        assert_eq!(from_html("<!-- <p>no</p> -->yes"), "yes");
        // Never a panic, however it is cut.
        let whole = "<p>é <a href='x\">ü</p><li><ul></ol></a><pre>&#x;<";
        for i in (0..=whole.len()).filter(|i| whole.is_char_boundary(*i)) {
            from_html(&whole[..i]);
            from_html(&whole[i..]);
        }
    }

    #[test]
    fn a_table_keeps_its_columns() {
        let html = "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td><p>2</p></td></tr></table>";
        assert_eq!(from_html(html), "| A | B |\n| --- | --- |\n| 1 | 2 |");
    }

    #[test]
    fn markdown_goes_out_as_escaped_html() {
        for (md, html) in [
            ("One\ntwo\n\nThree", "<p>One<br/>two</p><p>Three</p>"),
            ("# H\n- a\n- **b**\n\n1. x", "<h1>H</h1><ul><li>a</li><li><strong>b</strong></li></ul><ol><li>x</li></ol>"),
            ("see [it](https://a.b) and `a<b`", "<p>see <a href=\"https://a.b\">it</a> and <code>a&lt;b</code></p>"),
            ("<script>x</script> snake_case_name 2 * 3 * 4", "<p>&lt;script&gt;x&lt;/script&gt; snake_case_name 2 * 3 * 4</p>"),
            ("[x](javascript:y)", "<p>[x](javascript:y)</p>"),
            ("> q\n\n```\na\n```", "<blockquote><p>q</p></blockquote><pre><code>a</code></pre>"),
        ] {
            assert_eq!(to_html(md), html, "{md}");
        }
    }
}
