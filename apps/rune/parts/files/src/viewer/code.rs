//! A file's text: numbered, highlighted, one 20px row a line, only the rows
//! in view built.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use rune::text::{Span, ascii_metrics, content_widths};
use rune::{Color, El, GrowthSpec, TextStyle, VirtualDocumentCopyRange, col, rich, row, text};
use rune_kit_core::syntax::SyntaxSession;
use ui_base::store::files::OpenFile;
use ui_base::{App, mix, type_};

use super::{Body, body, body_mut, put};

const ROW: f32 = 20.0;
/// Above and below the lines, inside their own background.
const EDGE: f32 = 8.0;
const TAB: usize = 2;
/// `@pierre/diffs` leaves a longer line plain, and so does this.
const LONG: usize = 1000;
/// As much of one line as is shaped, which is where Rune's own views stop.
const SHAPED: usize = 4096;
/// Colouring less than this costs less than a frame.
const AT_ONCE: usize = 64 * 1024;

const FONT: TextStyle = TextStyle {
    size: 13.0,
    line_height: ROW,
    ..type_::CODE
};

pub struct Code {
    text: Arc<str>,
    lines: Rc<Vec<Line>>,
    /// The widest line, without what stands beside it.
    width: f32,
    ch: f32,
    colours: Option<RefCell<SyntaxSession>>,
}

/// One line as it is drawn. Rune fixes a tab at four columns, so a tab is
/// spaces here and goes back to being one when copied.
struct Line {
    shown: String,
    /// Each tab: where its spaces start, and how many there are.
    tabs: Vec<(usize, usize)>,
}

impl Line {
    fn new(raw: &str) -> Line {
        let raw = &raw[..raw.floor_char_boundary(SHAPED)];
        if !raw.contains('\t') {
            let (shown, tabs) = (raw.into(), Vec::new());
            return Line { shown, tabs };
        }
        let (mut shown, mut tabs, mut column) = (String::new(), Vec::new(), 0);
        for c in raw.chars() {
            if c == '\t' {
                let wide = TAB - column % TAB;
                tabs.push((shown.len(), wide));
                shown.extend(std::iter::repeat_n(' ', wide));
                column += wide;
            } else {
                shown.push(c);
                column += 1;
            }
        }
        Line { shown, tabs }
    }

    /// Where a byte of the file's own line landed.
    fn drawn(&self, at: usize) -> usize {
        let mut out = at;
        for (start, wide) in &self.tabs {
            if out <= *start {
                break;
            }
            out += wide - 1;
        }
        out.min(self.shown.len())
    }

    /// The file's own characters between two drawn places.
    fn copy(&self, from: usize, to: usize) -> Option<String> {
        let (mut out, mut at) = (String::new(), from);
        for (start, wide) in &self.tabs {
            let end = start + wide;
            if end <= at || *start >= to {
                continue;
            }
            out.push_str(self.shown.get(at..(*start).max(at))?);
            out.push('\t');
            at = end;
        }
        out.push_str(self.shown.get(at.min(to)..to)?);
        Some(out)
    }
}

impl Code {
    fn new(text: Arc<str>) -> Code {
        let raw = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
        let lines: Vec<Line> = raw.map(Line::new).collect();
        let metrics = ascii_metrics(FONT);
        let ch = metrics.map_or(7.8, |(advance, ..)| advance[usize::from(b'0' - b' ')]);
        let fixed = metrics.is_some_and(|(.., fixed)| fixed);
        let wide = |line: &Line| {
            if fixed && line.shown.is_ascii() {
                line.shown.len() as f32 * ch
            } else {
                content_widths(&line.shown, &[], FONT).1
            }
        };
        let width = lines.iter().map(wide).fold(0.0, f32::max);
        Code {
            text,
            lines: Rc::new(lines),
            width,
            ch,
            colours: None,
        }
    }

    pub fn text(&self) -> &Arc<str> {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// The numbers' column: two characters before, one after and a 2px gap.
    fn gutter(&self) -> f32 {
        (self.len().to_string().len() + 3) as f32 * self.ch + 2.0
    }
}

fn colour(path: &str, text: &str) -> SyntaxSession {
    let mut session = SyntaxSession::for_path(path, text);
    session.flush();
    session
}

/// Lays a file out, and colours it: at once where that is quick, else on
/// another thread while it is up plain.
pub fn make(app: &mut App, key: &str, path: &str, text: Arc<str>) {
    let mut code = Code::new(text.clone());
    let Some(handle) = app.handle().filter(|_| text.len() > AT_ONCE) else {
        code.colours = Some(RefCell::new(colour(path, &text)));
        return put(app, key, path, Body::Code(code));
    };
    put(app, key, path, Body::Code(code));
    let (key, path) = (key.to_string(), path.to_string());
    std::thread::spawn(move || {
        let colours = colour(&path, &text);
        handle.update(move |app, _| {
            // It may have been read again, or closed, since.
            if let Some(Body::Code(code)) = body_mut(app, &key, &path)
                && Arc::ptr_eq(&code.text, &text)
            {
                code.colours = Some(RefCell::new(colours));
            }
        });
    });
}

pub fn row_key(line: usize) -> String {
    format!("line-{line}")
}

/// What a line's row reads besides the file, worked out once a frame.
#[derive(Clone)]
struct Paint {
    key: Rc<str>,
    path: Rc<str>,
    bg: Color,
    marked: Color,
    ink: Color,
    number: Color,
    gutter: f32,
    ch: f32,
    width: f32,
    target: Option<usize>,
}

/// Every line, in a list the pane scrolls both ways.
pub fn rows(app: &App, key: &str, file: &OpenFile, code: &Code, pane: f32) -> El {
    let look = app.look();
    let ink = ui_code::plain(look);
    let bg = ui_code::ground(look);
    let gutter = code.gutter();
    let width = (gutter + code.width + 2.0 * code.ch).max(pane);
    let target = file.line.and_then(|l| (l as usize).checked_sub(1));
    let paint = Paint {
        key: key.into(),
        path: file.path.as_str().into(),
        bg,
        marked: mix(look.c.primary, 0.18, bg),
        ink,
        number: mix(ink, 0.65, bg),
        gutter,
        ch: code.ch,
        width,
        target,
    };
    let copied = code.lines.clone();
    let rev = Arc::as_ptr(&code.text).cast::<u8>() as u64;
    let version = (rev, look.version(), target, width.to_bits(), code.colours.is_some());
    col()
        .key("lines")
        .role("list")
        .min_w(width)
        .py(EDGE)
        .fill(bg)
        .growth(GrowthSpec::default())
        .selection_group(true)
        .virtual_rows_version(version)
        .virtual_rows(
            code.len(),
            ROW,
            |_: &App, i| row_key(i).into(),
            move |app: &App, i| line(app, i, &paint),
        )
        .virtual_document_copy(rev, move |range| copy(&copied, range))
}

fn line(app: &App, i: usize, paint: &Paint) -> El {
    let marked = paint.target == Some(i);
    let fill = if marked { paint.marked } else { paint.bg };
    let number = text((i + 1).to_string())
        .font(FONT)
        .color(paint.number)
        .selectable(false);
    let gutter = row().sticky_left(0.0).w(paint.gutter).h(ROW).fill(paint.bg).child(
        row()
            .w(paint.gutter - 2.0)
            .h(ROW)
            .justify_end()
            .pr(paint.ch)
            .fill(fill)
            .child(number),
    );
    let Some(Body::Code(code)) = body(app, &paint.key, &paint.path) else {
        return row().h(ROW);
    };
    let Some(it) = code.lines.get(i) else {
        return row().h(ROW);
    };
    let spans = spans(app, code, it, i);
    let shown = if spans.is_empty() {
        text(it.shown.clone())
    } else {
        rich(it.shown.clone(), spans)
    };
    row()
        .w(paint.width)
        .h(ROW)
        .fill(fill)
        .child(
            row()
                .absolute(paint.gutter, 0.0)
                .h(ROW)
                .px(paint.ch)
                .child(shown.font(FONT).color(paint.ink).nowrap().selectable(true)),
        )
        .child(gutter)
}

fn spans(app: &App, code: &Code, line: &Line, i: usize) -> Vec<Span> {
    let Some(colours) = code.colours.as_ref().filter(|_| line.shown.len() <= LONG) else {
        return Vec::new();
    };
    let theme = ui_code::syntax(app.look());
    let Some((_, mut spans)) = colours.borrow_mut().line_spans(i, &theme, 0) else {
        return Vec::new();
    };
    if !line.tabs.is_empty() {
        for span in &mut spans {
            span.start = line.drawn(span.start as usize) as u32;
            span.end = line.drawn(span.end as usize) as u32;
        }
    }
    spans.retain(|s| s.start < s.end);
    spans
}

fn copy(lines: &[Line], range: &VirtualDocumentCopyRange) -> Option<String> {
    let (from, to) = (range.start(), range.end());
    copy_lines(
        lines,
        (from.row_index(), from.byte_offset()),
        (to.row_index(), to.byte_offset()),
    )
}

fn copy_lines(lines: &[Line], from: (usize, usize), to: (usize, usize)) -> Option<String> {
    let last = lines.get(to.0)?;
    if from.0 == to.0 {
        return last.copy(from.1, to.1);
    }
    let first = lines.get(from.0)?;
    let mut out = first.copy(from.1, first.shown.len())?;
    for line in lines.get(from.0 + 1..to.0)? {
        out.push('\n');
        out.push_str(&line.copy(0, line.shown.len())?);
    }
    out.push('\n');
    out.push_str(&last.copy(0, to.1)?);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_stops_every_two_columns_and_copies_as_a_tab() {
        let line = Line::new("\ta\tb\t");
        assert_eq!(line.shown, "  a b ");
        assert_eq!(line.drawn(0), 0);
        assert_eq!(line.drawn(1), 2);
        assert_eq!(line.drawn(3), 4);
        assert_eq!(line.drawn(5), 6);
        assert_eq!(line.copy(0, 6).unwrap(), "\ta\tb\t");
        assert_eq!(line.copy(2, 5).unwrap(), "a\tb");
        assert_eq!(line.copy(3, 3).unwrap(), "");
    }

    #[test]
    fn a_selection_over_lines_copies_the_files_own_text() {
        let code = Code::new("one\r\n\ttwo\nthree\n".into());
        assert_eq!(code.len(), 4);
        let all = copy_lines(&code.lines, (0, 0), (3, 0)).unwrap();
        assert_eq!(all, "one\n\ttwo\nthree\n");
        assert_eq!(copy_lines(&code.lines, (1, 2), (2, 2)).unwrap(), "two\nth");
        assert_eq!(copy_lines(&code.lines, (2, 1), (2, 3)).unwrap(), "hr");
    }

    #[test]
    fn an_empty_file_is_one_line() {
        assert_eq!(Code::new("".into()).len(), 1);
    }

    #[test]
    fn a_huge_line_is_cut_on_a_character() {
        let line = Line::new(&"é".repeat(SHAPED));
        assert_eq!(line.shown.len(), SHAPED);
    }
}
