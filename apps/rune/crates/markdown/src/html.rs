//! Raw HTML and Markdown's own elements, joined into one tree by the rules a
//! browser parses a page by: what closes what, and where a stray tag goes.

use rune_markdown::{Event, Options, Parser};

use crate::tree::{Element, Node};

type Attrs = Vec<(String, String)>;

/// Tags with nothing inside them.
const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];
/// Tags whose inside is text until their own closing tag.
const RAW_TEXT: [&str; 8] = [
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
];
/// Blocks that end an open paragraph.
const BLOCKS: [&str; 31] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "ul",
    "form",
    "hr",
    "plaintext",
];
/// Tags a browser carries over a badly closed block.
const FORMATTING: [&str; 14] = [
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];
/// What stops the search for an open tag.
const SCOPE: [&str; 9] = [
    "applet", "caption", "html", "table", "td", "th", "marquee", "object", "template",
];
const ROOT: usize = 0;

fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn is_special(tag: &str) -> bool {
    is_heading(tag)
        || BLOCKS.contains(&tag)
        || SCOPE.contains(&tag)
        || VOID.contains(&tag)
        || matches!(
            tag,
            "li" | "dd"
                | "dt"
                | "tr"
                | "tbody"
                | "thead"
                | "tfoot"
                | "button"
                | "select"
                | "script"
                | "style"
                | "title"
        )
}

fn is_table_part(tag: &str) -> bool {
    matches!(tag, "table" | "tbody" | "thead" | "tfoot" | "tr")
}

#[derive(Default)]
struct Made {
    tag: String,
    attrs: Attrs,
    text: Option<String>,
    parent: usize,
    kids: Vec<usize>,
}

/// The most tags one can stand inside, since everything after this reads the
/// tree by recursion. A browser has a limit too.
const DEEP: usize = 128;
/// The most formatting tags opened again for one message. A few badly nested
/// tags can ask for thousands of copies.
const COPIES: usize = 4096;
/// The most attributes read off one tag.
const ATTRS: usize = 64;

/// How a raw run is being read, until the tag last opened is closed.
#[derive(Clone, Copy, PartialEq)]
enum Raw {
    /// Tags as they stand, with `&amp;` resolved: `<title>`.
    Resolved,
    /// Everything as it stands: `<style>`.
    Verbatim,
    /// Everything as it stands, to the end of the message.
    Plain,
}

/// The tree so far, and the tags still open in it.
pub struct Builder {
    made: Vec<Made>,
    open: Vec<usize>,
    /// Open formatting, `None` where a table cell starts afresh.
    formatting: Vec<Option<usize>>,
    /// The page parser and its reader each hold a state, and they part ways when
    /// Markdown closes the block a `<style>` was left open in. This is the
    /// reader's: tags in a raw run are text.
    raw: Option<Raw>,
    /// A raw run ended part way through what could have been `last`'s closing
    /// tag. The reader forgets it, and what it was in, at Markdown's next text.
    cut: bool,
    /// The line end after a block is still to be written, if anything follows.
    line_due: bool,
    /// This is the parser's: `current` is a `<style>` or the like, which no tag
    /// opens in and any closing tag ends.
    in_text: bool,
    /// The tag last opened, whose closing tag ends `raw`.
    last: String,
    /// An HTML comment one raw run left open.
    in_comment: bool,
    /// A `<pre>`'s first newline is not its content.
    skip_newline: bool,
    /// Whether there is anything but white space yet.
    begun: bool,
    copies: usize,
}

impl Default for Builder {
    fn default() -> Builder {
        Builder {
            made: vec![Made::default()],
            open: vec![ROOT],
            formatting: Vec::new(),
            raw: None,
            cut: false,
            line_due: false,
            in_text: false,
            last: String::new(),
            in_comment: false,
            skip_newline: false,
            begun: false,
            copies: 0,
        }
    }
}

impl Builder {
    /// The finished tree.
    pub fn finish(mut self) -> Vec<Node> {
        self.take(ROOT, 0)
    }

    /// What is in `at`. Past `DEEP` tags are dropped around what they hold.
    fn take(&mut self, at: usize, depth: usize) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        let mut rest = std::mem::take(&mut self.made[at].kids);
        rest.reverse();
        while let Some(kid) = rest.pop() {
            if let Some(text) = self.made[kid].text.take() {
                match out.last_mut() {
                    Some(Node::Text(t)) => t.push_str(&text),
                    _ => out.push(Node::Text(text)),
                }
                continue;
            }
            if depth >= DEEP && !self.made[kid].kids.is_empty() {
                rest.extend(std::mem::take(&mut self.made[kid].kids).into_iter().rev());
                continue;
            }
            let kids = self.take(kid, depth + 1);
            let made = &mut self.made[kid];
            out.push(Node::El(Element {
                tag: std::mem::take(&mut made.tag),
                attrs: std::mem::take(&mut made.attrs),
                kids,
            }));
        }
        out
    }

    fn current(&self) -> usize {
        *self.open.last().unwrap_or(&ROOT)
    }

    fn tag(&self, at: usize) -> &str {
        &self.made[at].tag
    }

    fn attach(&mut self, kid: usize, parent: usize) {
        self.made[kid].parent = parent;
        self.made[parent].kids.push(kid);
    }

    fn detach(&mut self, kid: usize) {
        let parent = self.made[kid].parent;
        let kids = &mut self.made[parent].kids;
        if let Some(i) = kids.iter().rposition(|k| *k == kid) {
            kids.remove(i);
        }
    }

    /// Puts `kid` under `parent`, or ahead of the table where `parent` is a
    /// part of one that can't hold it.
    fn place(&mut self, kid: usize, parent: usize) {
        if !is_table_part(self.tag(parent)) {
            return self.attach(kid, parent);
        }
        let Some(table) = self.open.iter().copied().rfind(|n| self.tag(*n) == "table") else {
            return self.attach(kid, parent);
        };
        let above = self.made[table].parent;
        let at = self.made[above].kids.iter().rposition(|k| *k == table).unwrap_or(0);
        self.made[kid].parent = above;
        self.made[above].kids.insert(at, kid);
    }

    fn make(&mut self, tag: &str, attrs: Attrs) -> usize {
        self.begun |= !tag.is_empty();
        self.made.push(Made {
            tag: tag.into(),
            attrs,
            ..Made::default()
        });
        self.made.len() - 1
    }

    /// A second `node`, empty.
    fn copy(&mut self, node: usize) -> usize {
        self.copies += 1;
        let (tag, attrs) = (self.made[node].tag.clone(), self.made[node].attrs.clone());
        self.make(&tag, attrs)
    }

    /// Adds a tag and opens it. Past `DEEP` it is added and stays shut.
    fn push(&mut self, tag: &str, attrs: Attrs) -> usize {
        let kid = self.make(tag, attrs);
        self.open_in_current(kid);
        kid
    }

    fn open_in_current(&mut self, kid: usize) {
        let current = self.current();
        let tag = self.tag(kid);
        if is_table_part(tag) && tag != "table" || matches!(tag, "td" | "th") {
            self.attach(kid, current);
        } else {
            self.place(kid, current);
        }
        if self.open.len() < DEEP {
            self.open.push(kid);
        }
    }

    /// Notes open formatting, to be opened again where a block cuts it short.
    /// A fourth of the same kind pushes out the first, as in a browser.
    fn note_formatting(&mut self, made: usize) {
        let since = self.formatting.iter().rposition(Option::is_none).map_or(0, |i| i + 1);
        let same = |f: &Option<usize>| {
            f.is_some_and(|n| self.made[n].tag == self.made[made].tag && self.made[n].attrs == self.made[made].attrs)
        };
        let twins: Vec<usize> = (since..self.formatting.len())
            .filter(|i| same(&self.formatting[*i]))
            .collect();
        if twins.len() >= 3 {
            self.formatting.remove(twins[0]);
        }
        if self.formatting.len() < DEEP {
            self.formatting.push(Some(made));
        }
    }

    /// The open `tag` nearest the top, unless a table cell or the like is in the way.
    fn in_scope(&self, tag: &str, also: &[&str]) -> Option<usize> {
        for (i, &n) in self.open.iter().enumerate().rev() {
            let t = self.tag(n);
            if t == tag {
                return Some(i);
            }
            if SCOPE.contains(&t) || also.contains(&t) {
                return None;
            }
        }
        None
    }

    fn close_p(&mut self) {
        if let Some(i) = self.in_scope("p", &["button"]) {
            self.open.truncate(i);
        }
    }

    /// Closes the item a new one of its kind follows.
    fn close_item(&mut self, tags: &[&str]) {
        for i in (1..self.open.len()).rev() {
            let t = self.tag(self.open[i]);
            if tags.contains(&t) {
                self.open.truncate(i);
                break;
            }
            if is_special(t) && !matches!(t, "address" | "div" | "p") {
                break;
            }
        }
        self.close_p();
    }

    /// Shuts everything down to the nearest of `tags`, the root if there is none.
    fn back_to(&mut self, tags: &[&str]) {
        while self.open.len() > 1 && !tags.contains(&self.tag(self.current())) {
            self.open.pop();
        }
    }

    fn has_table(&self) -> bool {
        self.open.iter().any(|n| self.tag(*n) == "table")
    }

    fn drop_formatting_to_marker(&mut self) {
        while let Some(Some(_)) = self.formatting.pop() {}
    }

    /// Opens again the formatting a block's end cut short.
    fn reopen(&mut self) {
        let held = |b: &Builder, f: &Option<usize>| f.is_none_or(|n| b.open.contains(&n));
        let from = self.formatting.iter().rposition(|f| held(self, f)).map_or(0, |i| i + 1);
        for i in from..self.formatting.len() {
            if self.open.len() >= DEEP || self.copies >= COPIES {
                return;
            }
            if let Some(old) = self.formatting[i] {
                let copy = self.copy(old);
                self.open_in_current(copy);
                self.formatting[i] = Some(copy);
            }
        }
    }

    /// Text of Markdown's own, escapes already resolved.
    pub fn text(&mut self, text: &str) {
        if std::mem::take(&mut self.cut) {
            self.raw = None;
        }
        self.write(text);
    }

    fn write(&mut self, text: &str) {
        if std::mem::take(&mut self.line_due) {
            self.write("\n");
        }
        let text = if std::mem::take(&mut self.skip_newline) {
            text.strip_prefix('\n').unwrap_or(text)
        } else {
            text
        };
        if text.is_empty() || self.in_comment {
            return;
        }
        let kid = self.make("", Vec::new());
        self.made[kid].text = Some(text.into());
        if text.trim().is_empty() {
            return self.attach(kid, self.current());
        }
        self.begun = true;
        if !self.in_text {
            self.reopen();
        }
        self.place(kid, self.current());
    }

    /// An opening tag of Markdown's own.
    pub fn start(&mut self, tag: &str, attrs: Attrs) {
        if self.raw == Some(Raw::Plain) {
            return;
        }
        self.write("");
        self.open_tag(tag, attrs);
        self.last = tag.into();
    }

    /// A closing tag of Markdown's own.
    pub fn end(&mut self, tag: &str) {
        if self.raw == Some(Raw::Plain) {
            return;
        }
        let cut_short = self.in_text;
        self.close_tag(tag);
        if BLOCKS.contains(&tag) || is_heading(tag) {
            // The block is still open, and so holds the line end after itself.
            self.line_due = cut_short;
            if std::mem::take(&mut self.cut) {
                self.raw = None;
            }
        }
        if self.last == tag && !self.cut {
            self.raw = None;
        }
    }

    fn open_tag(&mut self, tag: &str, attrs: Attrs) {
        if self.in_text {
            return;
        }
        self.skip_newline = false;
        match tag {
            "html" | "head" | "body" | "frame" | "frameset" | "caption" | "colgroup" | "col" => return,
            "tbody" | "thead" | "tfoot" => {
                if self.has_table() {
                    self.back_to(&["table"]);
                    self.push(tag, attrs);
                }
                return;
            }
            "tr" => {
                if self.has_table() {
                    self.back_to(&["table", "tbody", "thead", "tfoot"]);
                    if self.tag(self.current()) == "table" {
                        self.push("tbody", Vec::new());
                    }
                    self.push(tag, attrs);
                }
                return;
            }
            "td" | "th" => {
                if self.has_table() {
                    self.back_to(&["table", "tbody", "thead", "tfoot", "tr"]);
                    if self.tag(self.current()) != "tr" {
                        self.open_tag("tr", Vec::new());
                    }
                    self.push(tag, attrs);
                    self.formatting.push(None);
                }
                return;
            }
            "li" => self.close_item(&["li"]),
            "dd" | "dt" => self.close_item(&["dd", "dt"]),
            "option" | "optgroup" if self.tag(self.current()) == "option" => {
                self.open.pop();
            }
            "a" => {
                let since = self.formatting.iter().rposition(Option::is_none).map_or(0, |i| i + 1);
                let old = self.formatting[since..]
                    .iter()
                    .flatten()
                    .copied()
                    .find(|n| self.tag(*n) == "a");
                if let Some(old) = old {
                    self.adopt("a");
                    self.formatting.retain(|f| *f != Some(old));
                    self.open.retain(|n| *n != old);
                }
            }
            _ if BLOCKS.contains(&tag) || is_heading(tag) || tag == "xmp" => {
                self.close_p();
                if is_heading(tag) && is_heading(self.tag(self.current())) {
                    self.open.pop();
                }
            }
            _ => {}
        }
        let block = BLOCKS.contains(&tag) || is_heading(tag) || matches!(tag, "li" | "dd" | "dt" | "source");
        if !block && (!RAW_TEXT.contains(&tag) || tag == "xmp") {
            self.reopen();
        }
        let made = self.push(tag, attrs);
        if self.current() == made {
            if VOID.contains(&tag) {
                self.open.pop();
            } else if FORMATTING.contains(&tag) {
                self.note_formatting(made);
            }
            self.in_text = RAW_TEXT.contains(&tag);
        }
        self.skip_newline = matches!(tag, "pre" | "listing" | "textarea");
    }

    fn close_tag(&mut self, tag: &str) {
        self.skip_newline = false;
        if std::mem::take(&mut self.in_text) {
            self.open.pop();
            return;
        }
        match tag {
            "p" => {
                // Before the document's first node a stray one is dropped.
                if !self.begun {
                    return;
                }
                if self.in_scope("p", &["button"]).is_none() {
                    self.push("p", Vec::new());
                }
                self.close_p();
            }
            "br" => self.open_tag("br", Vec::new()),
            "table" | "tbody" | "thead" | "tfoot" | "tr" => {
                if let Some(i) = self.open.iter().rposition(|n| self.tag(*n) == tag) {
                    while self.open.len() > i {
                        let gone = self.open.pop().unwrap_or(ROOT);
                        if matches!(self.tag(gone), "td" | "th") {
                            self.drop_formatting_to_marker();
                        }
                    }
                }
            }
            "td" | "th" => {
                if let Some(i) = self.in_scope_cell(tag) {
                    self.open.truncate(i);
                    self.drop_formatting_to_marker();
                }
            }
            "li" => self.shut(self.in_scope("li", &["ol", "ul"])),
            _ if is_heading(tag) => {
                let open = self.open.iter().rposition(|n| is_heading(self.tag(*n)));
                let within = open.filter(|i| self.in_scope(self.tag(self.open[*i]), &[]) == Some(*i));
                self.shut(within);
            }
            _ if FORMATTING.contains(&tag) => self.adopt(tag),
            _ if BLOCKS.contains(&tag) || matches!(tag, "dd" | "dt") => self.shut(self.in_scope(tag, &[])),
            _ => self.end_other(tag),
        }
    }

    fn in_scope_cell(&self, tag: &str) -> Option<usize> {
        self.open
            .iter()
            .enumerate()
            .rev()
            .take_while(|(_, n)| self.tag(**n) != "table")
            .find(|(_, n)| self.tag(**n) == tag)
            .map(|(i, _)| i)
    }

    fn shut(&mut self, at: Option<usize>) {
        if let Some(i) = at {
            self.open.truncate(i);
        }
    }

    fn end_other(&mut self, tag: &str) {
        for i in (1..self.open.len()).rev() {
            let t = self.tag(self.open[i]);
            if t == tag {
                return self.open.truncate(i);
            }
            if is_special(t) {
                return;
            }
        }
    }

    /// The page parser's "adoption agency": closes formatting that a block
    /// inside it has outlived, so `<b><p>x</b>y</p>` keeps y out of the bold.
    fn adopt(&mut self, tag: &str) {
        let current = self.current();
        if self.tag(current) == tag && !self.formatting.contains(&Some(current)) {
            self.open.pop();
            return;
        }
        for _ in 0..8 {
            let since = self.formatting.iter().rposition(Option::is_none).map_or(0, |i| i + 1);
            let found = (since..self.formatting.len())
                .rev()
                .find(|i| self.formatting[*i].is_some_and(|n| self.tag(n) == tag));
            let Some(mut mark) = found else {
                return self.end_other(tag);
            };
            let Some(old) = self.formatting[mark] else { return };
            let Some(at) = self.open.iter().position(|n| *n == old) else {
                self.formatting.remove(mark);
                return;
            };
            if self.open[at + 1..].iter().any(|n| SCOPE.contains(&self.tag(*n))) {
                return;
            }
            let block_at = (at + 1..self.open.len()).find(|i| is_special(self.tag(self.open[*i])));
            let Some(block_at) = block_at.filter(|_| self.copies < COPIES) else {
                self.open.truncate(at);
                self.formatting.remove(mark);
                return;
            };
            let block = self.open[block_at];
            let above = self.open[at - 1];
            let mut last = block;
            let mut i = block_at;
            let mut steps = 0;
            loop {
                i -= 1;
                steps += 1;
                let node = self.open[i];
                if node == old {
                    break;
                }
                let mut held = self.formatting.iter().position(|f| *f == Some(node));
                if let Some(f) = held.filter(|_| steps > 3) {
                    self.formatting.remove(f);
                    mark -= usize::from(f < mark);
                    held = None;
                }
                let Some(f) = held else {
                    self.open.remove(i);
                    continue;
                };
                let copy = self.copy(node);
                self.formatting[f] = Some(copy);
                self.open[i] = copy;
                if last == block {
                    mark = f + 1;
                }
                self.detach(last);
                self.attach(last, copy);
                last = copy;
            }
            self.detach(last);
            self.place(last, above);
            let copy = self.copy(old);
            for kid in std::mem::take(&mut self.made[block].kids) {
                self.attach(kid, copy);
            }
            self.attach(copy, block);
            if let Some(f) = self.formatting.iter().position(|f| *f == Some(old)) {
                self.formatting.remove(f);
                mark -= usize::from(f < mark);
            }
            self.formatting.insert(mark.min(self.formatting.len()), Some(copy));
            self.open.retain(|n| *n != old);
            let after = self
                .open
                .iter()
                .position(|n| *n == block)
                .map_or(self.open.len(), |i| i + 1);
            self.open.insert(after, copy);
        }
    }

    /// A run of HTML as it was written.
    pub fn raw(&mut self, html: &str) {
        let mut rest = html;
        while !rest.is_empty() {
            if self.in_comment {
                match rest.find("-->") {
                    Some(end) => {
                        self.in_comment = false;
                        rest = &rest[end + 3..];
                    }
                    // A comment ends with the block it was left open in.
                    None => {
                        self.in_comment = false;
                        return;
                    }
                }
                continue;
            }
            if let Some(raw) = self.raw {
                if self.cut {
                    if rest.len() < self.last.len() {
                        return;
                    }
                    self.cut = false;
                    self.write("</");
                }
                let end = match raw {
                    Raw::Plain => End::None,
                    _ => find_end_tag(rest, &self.last),
                };
                let text = match end {
                    End::None => rest,
                    End::Cut(at) | End::At(at) => &rest[..at],
                };
                match raw {
                    Raw::Resolved => self.write(&unescape(text)),
                    _ => self.write(text),
                }
                self.cut = matches!(end, End::Cut(_));
                let End::At(at) = end else { return };
                self.raw = None;
                self.close_tag(&self.last.clone());
                rest = rest[at..].find('>').map_or("", |i| &rest[at + i + 1..]);
                continue;
            }
            let Some(at) = rest.find('<') else {
                return self.write(&unescape(rest));
            };
            if at > 0 {
                self.write(&unescape(&rest[..at]));
                rest = &rest[at..];
            }
            rest = self.markup(rest);
        }
    }

    /// Reads the one tag or comment `rest` starts with, and says what follows it.
    fn markup<'a>(&mut self, rest: &'a str) -> &'a str {
        if let Some(body) = rest.strip_prefix("<!--") {
            if let Some(body) = body.strip_prefix('>').or_else(|| body.strip_prefix("->")) {
                return body;
            }
            self.in_comment = true;
            return body;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            return rest.find('>').map_or("", |i| &rest[i + 1..]);
        }
        let closing = rest.starts_with("</");
        let name = &rest[1 + usize::from(closing)..];
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            if closing {
                return rest.find('>').map_or("", |i| &rest[i + 1..]);
            }
            self.write("<");
            return &rest[1..];
        }
        let end = name
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(name.len());
        let tag = match name[..end].to_ascii_lowercase().as_str() {
            "image" if !closing => "img".to_string(),
            tag => tag.to_string(),
        };
        // A tag its run never closes is dropped, as the browser drops it.
        let Some((attrs, rest)) = read_attrs(&name[end..]) else {
            return "";
        };
        if closing {
            self.close_tag(&tag);
        } else {
            let ignored = self.in_text;
            self.open_tag(&tag, attrs);
            self.raw = match tag.as_str() {
                _ if ignored => None,
                "plaintext" => Some(Raw::Plain),
                "title" | "textarea" if self.in_text => Some(Raw::Resolved),
                _ => self.in_text.then_some(Raw::Verbatim),
            };
            self.last = tag;
        }
        rest
    }
}

/// Where a raw run's text ends.
enum End {
    None,
    /// At something too short to tell from the closing tag.
    Cut(usize),
    At(usize),
}

fn find_end_tag(html: &str, tag: &str) -> End {
    for (i, _) in html.match_indices("</") {
        let name = &html.as_bytes()[i + 2..];
        if name.first().is_some_and(|b| !b.is_ascii_alphabetic()) {
            continue;
        }
        let same = name
            .get(..tag.len())
            .is_some_and(|n| n.eq_ignore_ascii_case(tag.as_bytes()));
        match name.get(tag.len()) {
            None if same || name.len() < tag.len() => return End::Cut(i),
            Some(b) if same && (b.is_ascii_whitespace() || matches!(b, b'/' | b'>')) => return End::At(i),
            _ => {}
        }
    }
    End::None
}

/// The attributes up to a tag's `>`, and what follows it.
fn read_attrs(text: &str) -> Option<(Attrs, &str)> {
    let mut attrs: Attrs = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if let Some(after) = rest.strip_prefix('>') {
            return Some((attrs, after));
        }
        if rest.is_empty() {
            return None;
        }
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let end = rest[first..]
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>' | '='))
            .map_or(rest.len(), |i| i + first);
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            if let Some(quote) = quote {
                let end = after[1..].find(quote)?;
                value = unescape(&after[1..=end]);
                rest = &after[end + 2..];
            } else {
                let end = after.find(|c: char| c.is_ascii_whitespace() || c == '>')?;
                value = unescape(&after[..end]);
                rest = &after[end..];
            }
        }
        if attrs.len() < ATTRS && !attrs.iter().any(|(n, _)| *n == name) {
            attrs.push((name, value));
        }
    }
}

/// `text` with its `&amp;`s resolved, by the Markdown parser's own table.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest[1..]
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '#')
            .map_or(0, |i| i + 1);
        if name > 1 && rest.as_bytes()[name] == b';' {
            for event in Parser::new_inline(&rest[..=name], Options::empty()) {
                if let Event::Text(t) = event {
                    out.push_str(&t);
                }
            }
            rest = &rest[name + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}
