//! Links in the output: a program's own (OSC 8), and web addresses found in the
//! text as xterm.js's web links addon finds them. Ported from xterm.js (MIT).

use crate::buffer::Buffer;
use crate::select::Point;

/// The most text read each way along a wrapped line.
const REACH: usize = 2048;

/// A link from `start` up to and not including `end`, on one row or over several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub start: Point,
    pub end: Point,
    pub url: String,
}

impl Link {
    /// The pointer over `at` is over the link.
    pub fn contains(&self, at: Point) -> bool {
        let key = |p: Point| (p.1, p.0);
        key(at) >= key(self.start) && key(at) < key(self.end)
    }

    /// Cells from one end to the other.
    pub fn len(&self, cols: usize) -> isize {
        (self.end.1 - self.start.1) * cols as isize + self.end.0 - self.start.0
    }

    /// The columns it covers on `row`.
    pub fn on(&self, row: isize, cols: usize) -> Option<(usize, usize)> {
        if row < self.start.1 || row > self.end.1 {
            return None;
        }
        let from = if row == self.start.1 { self.start.0 } else { 0 };
        let to = if row == self.end.1 { self.end.0 } else { cols as isize };
        (from < to).then_some((from as usize, to as usize))
    }
}

/// A program's own link may be opened: xterm asks for nothing but the web.
pub fn opens(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

/// The web addresses on the line `row` is part of.
pub fn find(row: isize, buffer: &mut impl Buffer) -> Vec<Link> {
    let mut text = String::new();
    // Where each character of `text` begins, its cell and its width.
    let mut cells: Vec<(usize, Point, isize)> = Vec::new();
    for y in window(row, buffer) {
        let Some(line) = buffer.line(y) else {
            continue;
        };
        line.each(true, 0, line.cols(), |col, cell| {
            cells.push((text.len(), (col as isize, y), line.width(col).max(1) as isize));
            text.push_str(cell);
        });
    }
    let cell = |at: usize| cells[cells.partition_point(|c| c.0 <= at) - 1];
    urls(&text)
        .into_iter()
        .map(|(from, to)| {
            let (_, last, width) = cell(to - 1);
            Link {
                start: cell(from).1,
                end: (last.0 + width, last.1),
                url: text[from..to].to_string(),
            }
        })
        .collect()
}

/// The rows of `row`'s wrapped line worth reading: up and down to one with a space in it.
fn window(row: isize, buffer: &mut impl Buffer) -> Vec<isize> {
    let mut read = |y: isize| buffer.line(y).map(|l| (l.slice(true, 0, l.cols()), l.wrapped));
    let Some((current, wrapped)) = read(row) else {
        return Vec::new();
    };
    let mut rows = vec![row];
    if wrapped && !current.starts_with(' ') {
        let mut length = 0;
        let mut y = row - 1;
        while length < REACH
            && let Some((text, wrapped)) = read(y)
        {
            length += text.len();
            rows.insert(0, y);
            if !wrapped || text.contains(' ') {
                break;
            }
            y -= 1;
        }
    }
    let mut length = 0;
    let mut y = row + 1;
    while length < REACH
        && let Some((text, true)) = read(y)
    {
        length += text.len();
        rows.push(y);
        if text.contains(' ') {
            break;
        }
        y += 1;
    }
    rows
}

/// The byte ranges of `text` the addon's pattern matches and a browser would read back the same.
fn urls(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(next) = text[from..].find(['h', 'H']) {
        let start = from + next;
        from = start + 1;
        let Some(scheme) = ["https://", "http://", "HTTPS://", "HTTP://"]
            .into_iter()
            .find(|s| text[start..].starts_with(s))
        else {
            continue;
        };
        let body = &text[start + scheme.len()..];
        let run = body.find(|c| !in_url(c)).unwrap_or(body.len());
        let len = match body[run..].chars().next() {
            // The one character the pattern takes last and nowhere before.
            Some('*') => run + 1,
            _ => match body[..run].char_indices().rev().find(|(_, c)| ends_url(*c)) {
                Some((i, c)) => i + c.len_utf8(),
                None => continue,
            },
        };
        let end = start + scheme.len() + len;
        if is_url(&text[start..end]) {
            found.push((start, end));
        }
        from = end;
    }
    found
}

fn space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn in_url(c: char) -> bool {
    !space(c) && !"\"'!*(){}|\\^<>`".contains(c)
}

fn ends_url(c: char) -> bool {
    !space(c) && !"\"':,.!?{}|\\^~[]`()<>".contains(c)
}

fn is_url(text: &str) -> bool {
    let Ok(url) = url::Url::parse(text) else {
        return false;
    };
    let user = match (url.username(), url.password()) {
        ("", _) => String::new(),
        (user, Some(password)) if !password.is_empty() => format!("{user}:{password}@"),
        (user, _) => format!("{user}@"),
    };
    let port = url.port().map_or(String::new(), |p| format!(":{p}"));
    let host = url.host_str().unwrap_or_default();
    let base = format!("{}://{user}{host}{port}", url.scheme());
    text.to_lowercase().starts_with(&base.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::fake::Fake;

    fn all(text: &str) -> Vec<&str> {
        urls(text).into_iter().map(|(a, b)| &text[a..b]).collect()
    }

    /// The addresses of the addon's own test page, each as it is found amid text.
    #[test]
    fn finds_what_the_addon_finds() {
        for host in ["foo.com", "foo.com:8080", "127.0.0.1", "localhost:3000", "[::1]:80"] {
            for scheme in ["http://", "https://", "HTTP://", "HTTPS://"] {
                for tail in ["", "/", "/a/b/c", "/?a=1&b=2", "/foo#bar", "/a-b_c%20d"] {
                    let url = format!("{scheme}{host}{tail}");
                    for around in [("", ""), ("  ", "  "), ("(", ")"), ("\"", "\"."), ("<", ">,")] {
                        let text = format!("{}{url}{}", around.0, around.1);
                        assert_eq!(all(&text), [url.as_str()], "{text}");
                    }
                }
            }
        }
    }

    #[test]
    fn leaves_the_punctuation_after() {
        assert_eq!(all("see https://a.b/c."), ["https://a.b/c"]);
        assert_eq!(all("https://a.b/c?!"), ["https://a.b/c"]);
        assert_eq!(all("https://a.b/c:"), ["https://a.b/c"]);
        assert_eq!(all("https://a.b/x* y"), ["https://a.b/x*"]);
        assert_eq!(all("http://a.b http://c.d"), ["http://a.b", "http://c.d"]);
    }

    #[test]
    fn refuses_what_is_no_address() {
        for text in [
            "http://",
            "https:///",
            "http://:80",
            "ftp://a.b",
            "Http://a.b",
            "http://a.b:99999/",
        ] {
            assert!(all(text).is_empty(), "{text}");
        }
        assert_eq!(all("http://u:p@a.b/"), ["http://u:p@a.b/"]);
        assert!(all("http://exämple.com").is_empty());
    }

    #[test]
    fn a_wrapped_address_is_one_link() {
        let mut b = Fake::new(10, 4, &["see http:/", "↳/a.b/cdefg", "↳hij end", "x"]);
        for row in 0..3 {
            let links = find(row, &mut b);
            assert_eq!(links.len(), 1, "{row}");
            assert_eq!(links[0].url, "http://a.b/cdefghij");
            assert_eq!((links[0].start, links[0].end), ((4, 0), (3, 2)));
        }
        assert!(find(3, &mut b).is_empty());
        let link = &find(1, &mut b)[0];
        assert_eq!(link.on(0, 10), Some((4, 10)));
        assert_eq!(link.on(1, 10), Some((0, 10)));
        assert_eq!(link.on(2, 10), Some((0, 3)));
        assert!(link.contains((9, 0)) && !link.contains((3, 0)) && !link.contains((3, 2)));
        assert_eq!(link.len(10), 19);
    }

    #[test]
    fn wide_characters_take_two_columns() {
        let mut b = Fake::new(30, 1, &["中文 http://a.b/中 x"]);
        let link = &find(0, &mut b)[0];
        assert_eq!((link.start, link.end), ((5, 0), (18, 0)));
    }

    #[test]
    fn only_the_web_opens() {
        assert!(opens("https://a.b") && opens("http://localhost:1"));
        assert!(!opens("file:///etc/passwd") && !opens("javascript:1") && !opens("x"));
    }
}
