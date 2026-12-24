//! What is selected, by the cell, as xterm.js's `SelectionModel` and
//! `SelectionService` keep it. Ported from xterm.js (MIT).

use crate::buffer::Buffer;

/// A column and a row, the row counted from the top of the scrollback.
pub type Point = (isize, isize);

/// `wordSeparator`'s default.
const SEPARATORS: &str = " ()[]{}',\"`";
/// How far past an edge a drag scrolls fastest, in points.
const SCROLL_REACH: f32 = 50.0;
const SCROLL_SPEED: f32 = 15.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Word,
    Line,
    Column,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub start: Option<Point>,
    pub end: Option<Point>,
    /// Columns from `start` that stay selected: the word or line first clicked.
    pub len: isize,
    pub all: bool,
    pub mode: Mode,
}

/// A selection settled: `start` up to and not including `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: Point,
    pub end: Point,
    pub column: bool,
}

impl Selection {
    pub fn clear(&mut self) {
        *self = Selection {
            mode: self.mode,
            ..Selection::default()
        };
    }

    fn reversed(&self) -> bool {
        match (self.start, self.end) {
            (Some(s), Some(e)) => (s.1, s.0) > (e.1, e.0),
            _ => false,
        }
    }

    /// Both ends in reading order, or `None` with nothing begun.
    pub fn ends(&self, cols: usize, len: usize) -> Option<(Point, Point)> {
        let cols = cols as isize;
        if self.all {
            return Some(((0, 0), (cols, len as isize - 1)));
        }
        let start = self.start?;
        let reach = start.0 + self.len;
        let wrapped = (reach % cols, start.1 + reach / cols);
        let Some(end) = self.end.filter(|_| !self.reversed()) else {
            let end = match reach > cols {
                true if reach % cols == 0 => (cols, start.1 + reach / cols - 1),
                true => wrapped,
                false => (reach, start.1),
            };
            return Some((self.end.unwrap_or(start), end));
        };
        let end = match self.len != 0 && end.1 == start.1 {
            true if reach > cols => wrapped,
            true => (reach.max(end.0), end.1),
            false => end,
        };
        Some((start, end))
    }

    /// The cells selected, or `None` where that is none.
    pub fn range(&self, cols: usize, len: usize) -> Option<Range> {
        let (start, end) = self.ends(cols, len)?;
        (start != end).then_some(Range {
            start,
            end,
            column: self.mode == Mode::Column,
        })
    }

    /// `amount` rows went from the top of the scrollback.
    pub fn trim(&mut self, amount: isize) {
        for at in [&mut self.start, &mut self.end].into_iter().flatten() {
            at.1 -= amount;
        }
        if self.end.is_some_and(|e| e.1 < 0) {
            self.clear();
        }
        if let Some(start) = &mut self.start {
            start.1 = start.1.max(0);
        }
    }

    /// A first click: the start of a selection, and nothing selected yet.
    pub fn click(&mut self, at: Point, column: bool, buffer: &mut impl Buffer) {
        self.clear();
        self.mode = if column { Mode::Column } else { Mode::Normal };
        self.start = Some(past_half(at, buffer));
    }

    /// A second click: the word there, the whole of a link's `(start, len)`, or a run of blanks.
    pub fn double(&mut self, at: Point, link: Option<(Point, isize)>, buffer: &mut impl Buffer) {
        self.word(at, link, true, buffer);
        self.mode = Mode::Word;
    }

    /// A right click on a Mac: the word there, unless it is blank or selected already.
    pub fn right(&mut self, at: Point, link: Option<(Point, isize)>, buffer: &mut impl Buffer) {
        let inside = self
            .ends(buffer.cols(), buffer.len())
            .is_some_and(|(start, end)| contains(start, end, at));
        if !inside {
            self.word(at, link, false, buffer);
        }
    }

    fn word(&mut self, at: Point, link: Option<(Point, isize)>, blanks: bool, buffer: &mut impl Buffer) {
        let found = link.or_else(|| {
            let word = word_at(at, blanks, true, true, buffer)?;
            let (start, up) = unwrap(word.start, buffer.cols());
            Some(((start, at.1 - up), word.len))
        });
        if let Some((start, len)) = found {
            self.start = Some(start);
            self.len = len;
        }
        self.end = None;
    }

    /// A third click: the line there, however many rows it wraps over.
    pub fn triple(&mut self, at: Point, buffer: &mut impl Buffer) {
        let (first, last) = buffer.wrapped_range(at.1);
        self.mode = Mode::Line;
        self.start = Some((0, first));
        self.end = None;
        self.len = buffer.cols() as isize * (last - first + 1);
    }

    /// A Shift+click: the selection reaches here from where it began.
    pub fn extend(&mut self, at: Point) {
        if self.start.is_some() {
            self.end = Some(at);
        }
    }

    /// The pointer moved with the button down. `past` is [`scroll_speed`]'s answer.
    pub fn drag(&mut self, at: Point, past: isize, buffer: &mut impl Buffer) {
        let Some(start) = self.start else {
            return;
        };
        let cols = buffer.cols() as isize;
        let mut end = at;
        self.end = Some(end);
        match self.mode {
            Mode::Line => end.0 = if end.1 < start.1 { 0 } else { cols },
            Mode::Word => {
                if let Some(mut word) = word_at(at, true, true, true, buffer) {
                    let (start, up) = unwrap(word.start, buffer.cols());
                    let mut row = at.1 - up;
                    end = match self.reversed() {
                        true => (start, row),
                        false => {
                            while start + word.len > cols {
                                word.len -= cols;
                                row += 1;
                            }
                            (start + word.len, row)
                        }
                    };
                }
            }
            _ => {}
        }
        end.0 = self.edge(past, cols).unwrap_or(end.0);
        self.end = Some(past_half(end, buffer));
    }

    /// The view scrolled under a held drag, `top` its first row now.
    pub fn scrolled(&mut self, past: isize, top: isize, buffer: &impl Buffer) {
        let edge = self.edge(past, buffer.cols() as isize);
        if let (Some(_), Some(end)) = (self.start, &mut self.end) {
            end.0 = edge.unwrap_or(end.0);
            end.1 = match past > 0 {
                true => (top + buffer.rows() as isize).min(buffer.len() as isize - 1),
                false => top,
            };
        }
    }

    fn edge(&self, past: isize, cols: isize) -> Option<isize> {
        match past {
            _ if self.mode == Mode::Column => None,
            0 => None,
            1.. => Some(cols),
            _ => Some(0),
        }
    }
}

impl Range {
    /// The columns selected on `row`, from the first up to the last.
    pub fn on(&self, row: isize, cols: usize) -> Option<(usize, usize)> {
        if row < self.start.1 || row > self.end.1 {
            return None;
        }
        let (from, to) = match self.column {
            true => (self.start.0.min(self.end.0), self.start.0.max(self.end.0)),
            false => (
                if row == self.start.1 { self.start.0 } else { 0 },
                if row == self.end.1 { self.end.0 } else { cols as isize },
            ),
        };
        let clamp = |v: isize| v.clamp(0, cols as isize) as usize;
        (clamp(from) < clamp(to)).then(|| (clamp(from), clamp(to)))
    }

    /// The rows it is on, of `len`.
    pub fn rows(&self, len: usize) -> std::ops::Range<usize> {
        let at = |v: isize| (v.max(0) as usize).min(len);
        at(self.start.1)..at(self.end.1 + 1)
    }

    /// The text selected, a wrapped line in one piece.
    pub fn text(&self, buffer: &mut impl Buffer) -> String {
        let cols = buffer.cols();
        if self.column && self.start.0 == self.end.0 {
            return String::new();
        }
        let mut lines: Vec<String> = Vec::new();
        for y in self.start.1..=self.end.1 {
            let (from, to) = self.on(y, cols).unwrap_or((0, 0));
            let line = buffer.line(y);
            let text = line.as_ref().map_or(String::new(), |l| l.slice(true, from, to));
            let joins = !self.column && y > self.start.1 && line.is_some_and(|l| l.wrapped);
            match lines.last_mut().filter(|_| joins) {
                Some(last) => last.push_str(&text),
                None => lines.push(text),
            }
        }
        let end = if cfg!(windows) { "\r\n" } else { "\n" };
        lines.join(end).replace('\u{a0}', " ")
    }
}

fn contains(start: Point, end: Point, at: Point) -> bool {
    (at.1, at.0) >= (start.1, start.0) && (at.1, at.0) < (end.1, end.0)
}

/// Over a wide character's second half, the column after it.
fn past_half(at: Point, buffer: &mut impl Buffer) -> Point {
    let half = at.0 < buffer.cols() as isize && buffer.line(at.1).is_some_and(|l| l.width(at.0.max(0) as usize) == 0);
    (at.0 + half as isize, at.1)
}

/// A start before its row, as a column and how many rows up it is.
fn unwrap(start: isize, cols: usize) -> (isize, isize) {
    let cols = cols as isize;
    (start.rem_euclid(cols), -start.div_euclid(cols))
}

struct Word {
    /// Below zero where it begins on a row above.
    start: isize,
    len: isize,
}

fn word_at(at: Point, blanks: bool, above: bool, below: bool, buffer: &mut impl Buffer) -> Option<Word> {
    let cols = buffer.cols();
    let line = buffer.line(at.1)?;
    let col = usize::try_from(at.0).ok().filter(|&c| c < cols)?;
    let blank = |i: usize| line.width(i) != 0 && matches!(line.cell(i), "" | " ");
    let stops = |i: usize| line.width(i) != 0 && SEPARATORS.contains(line.cell(i));
    let ends = |i: usize| if blank(col) { !blank(i) } else { stops(i) };
    let (mut from, mut to) = (col, col + 1);
    if line.width(col) == 0 {
        from = col.saturating_sub(1);
    }
    if line.width(col) == 2 {
        to += 1;
    }
    while from > 0 && !ends(from - 1) {
        from -= 1 + (line.width(from - 1) == 0 && from > 1) as usize;
    }
    while to < cols && !ends(to) {
        to += line.width(to).max(1);
    }
    let to = to.min(cols);
    if !blanks && (from..to).all(|i| line.cell(i).trim().is_empty()) {
        return None;
    }
    let mut word = Word {
        start: from as isize,
        len: (to - from) as isize,
    };
    if above && from == 0 && line.cell(0) != " " && line.wrapped {
        let y = at.1 - 1;
        if buffer.line(y).is_some_and(|l| l.cell(cols - 1) != " ")
            && let Some(up) = word_at((cols as isize - 1, y), false, true, false, buffer)
        {
            let more = cols as isize - up.start;
            word.start -= more;
            word.len += more;
        }
    }
    if below && word.start + word.len == cols as isize && line.cell(cols - 1) != " " {
        let y = at.1 + 1;
        if buffer.line(y).is_some_and(|l| l.wrapped && l.cell(0) != " ")
            && let Some(down) = word_at((0, y), false, false, true, buffer)
        {
            word.len += down.len;
        }
    }
    Some(word)
}

/// Rows a drag at `y` scrolls each time, on a grid `height` tall: none inside it, more further out.
pub fn scroll_speed(y: f32, height: f32) -> isize {
    let past = match y {
        y if y < 0.0 => y,
        y if y > height => y - height,
        _ => return 0,
    };
    let past = past.clamp(-SCROLL_REACH, SCROLL_REACH) / SCROLL_REACH;
    // Halves go up, as JavaScript rounds them.
    past.signum() as isize + (past * (SCROLL_SPEED - 1.0) + 0.5).floor() as isize
}

/// The arrow keys that walk a program's cursor from `from` to `to`, both on
/// screen: xterm.js's `moveToCellSequence` line for line, its odd answers kept.
/// `top` is the screen's first row, `alt` a screen with no scrollback.
pub fn walk(from: Point, to: Point, alt: bool, app_cursor: bool, top: isize, buffer: &mut impl Buffer) -> String {
    let arrow = |end: char, times: isize| {
        let lead = if app_cursor { "\x1bO" } else { "\x1b[" };
        format!("{lead}{end}").repeat(times.max(0) as usize)
    };
    let sideways = |right| if right { 'C' } else { 'D' };
    let cols = buffer.cols() as isize;
    if !alt {
        let cells = (to.1 - from.1) * cols + to.0 - from.0;
        return arrow(sideways(cells > 0), cells.abs());
    }
    let mut walk = Walk { top, buffer };
    let (first, last) = (from.1 - walk.above(from.1), to.1 - walk.above(to.1));
    let lines = walk.lines(from.1, to.1);
    let mut out = String::new();
    if lines > 0 {
        out += &arrow('D', walk.chars(from, (from.0, first), false));
        out += &arrow(if from.1 > to.1 { 'A' } else { 'B' }, lines);
    }
    // It asks this of the target's column where it means the cursor's row.
    let row = if walk.lines(to.0, to.1) > 0 { last } else { from.1 };
    let right = if from.0 < to.0 { row <= to.1 } else { row < to.1 };
    let row = if lines > 0 { last } else { from.1 };
    out + &arrow(sideways(right), walk.chars((from.0, row), to, right))
}

struct Walk<'a, B> {
    top: isize,
    buffer: &'a mut B,
}

impl<B: Buffer> Walk<'_, B> {
    fn wraps(&mut self, y: isize) -> bool {
        self.buffer.wrapped(self.top + y)
    }

    /// Rows above `y` that its line began on.
    fn above(&mut self, y: isize) -> isize {
        let mut n = 0;
        while (0..self.buffer.rows() as isize).contains(&(y - n)) && self.wraps(y - n) {
            n += 1;
        }
        n
    }

    /// Whole lines between two rows.
    fn lines(&mut self, from: isize, to: isize) -> isize {
        let (first, last) = (from - self.above(from), to - self.above(to));
        let step = if from > to { -1 } else { 1 };
        let rows = (first - last).abs();
        rows - (0..rows).filter(|i| self.wraps(first + step * i)).count() as isize
    }

    /// Characters passed going from one cell to the other. None going left within a row.
    fn chars(&mut self, from: Point, to: Point, right: bool) -> isize {
        let cols = self.buffer.cols() as isize;
        let (mut start, mut at) = (from.0, from);
        let mut passed = 0;
        while at != to && (0..self.buffer.len() as isize).contains(&at.1) {
            at.0 += if right { 1 } else { -1 };
            if right && at.0 > cols - 1 {
                passed += self.between(at.1, start, at.0);
                (start, at) = (0, (0, at.1 + 1));
            } else if !right && at.0 < 0 {
                passed += self.between(at.1, 0, start + 1);
                (start, at) = (cols - 1, (cols - 1, at.1 - 1));
            }
        }
        passed + self.between(at.1, start, at.0)
    }

    fn between(&mut self, y: isize, from: isize, to: isize) -> isize {
        let text = self.buffer.line(self.top + y).map_or(String::new(), |l| {
            l.slice(false, from.max(0) as usize, to.max(0) as usize)
        });
        text.encode_utf16().count() as isize
    }
}

/// The cases of xterm.js's `SelectionModel.test.ts` and `SelectionService.test.ts`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::fake::Fake;

    fn picked(selection: &Selection, buffer: &mut Fake) -> String {
        selection
            .range(buffer.cols, buffer.lines.len())
            .map_or(String::new(), |r| r.text(buffer))
    }

    fn word(buffer: &mut Fake, x: isize, y: isize) -> String {
        let mut s = Selection::default();
        s.double((x, y), None, buffer);
        picked(&s, buffer)
    }

    fn selection(start: Point, end: Option<Point>, len: isize) -> Selection {
        Selection {
            start: Some(start),
            end,
            len,
            ..Selection::default()
        }
    }

    #[test]
    fn ends_come_in_reading_order() {
        let ends = |s: &Selection| s.ends(80, 2).unwrap();
        assert_eq!(ends(&selection((2, 2), None, 0)).0, (2, 2));
        assert_eq!(ends(&selection((2, 2), Some((3, 2)), 0)), ((2, 2), (3, 2)));
        assert_eq!(ends(&selection((2, 2), Some((1, 2)), 0)), ((1, 2), (2, 2)));
        assert_eq!(ends(&selection((2, 2), Some((3, 1)), 0)), ((3, 1), (2, 2)));
        assert_eq!(Selection::default().ends(80, 2), None);
        let all = Selection {
            all: true,
            ..Selection::default()
        };
        assert_eq!(ends(&all), ((0, 0), (80, 1)));
    }

    #[test]
    fn a_length_holds_the_first_word_or_line() {
        let end = |s: &Selection| s.ends(80, 9).unwrap().1;
        assert_eq!(end(&selection((2, 2), None, 5)), (7, 2));
        assert_eq!(end(&selection((78, 2), None, 5)), (3, 3));
        assert_eq!(end(&selection((0, 2), None, 80)), (80, 2));
        assert_eq!(end(&selection((0, 2), None, 160)), (80, 3));
        assert_eq!(end(&selection((2, 2), Some((1, 2)), 5)), (7, 2));
        assert_eq!(end(&selection((2, 2), Some((4, 2)), 5)), (7, 2));
        assert_eq!(end(&selection((2, 2), Some((9, 2)), 5)), (9, 2));
        assert_eq!(end(&selection((2, 2), Some((1, 3)), 5)), (1, 3));
        assert_eq!(end(&selection((78, 2), Some((79, 2)), 5)), (3, 3));
    }

    #[test]
    fn trimming_moves_it_up_until_it_is_gone() {
        let mut s = selection((5, 2), Some((3, 4)), 0);
        s.trim(1);
        assert_eq!((s.start, s.end), (Some((5, 1)), Some((3, 3))));
        s.trim(3);
        assert_eq!((s.start, s.end), (Some((5, 0)), Some((3, 0))));
        s.trim(1);
        assert_eq!((s.start, s.end), (None, None));
    }

    #[test]
    fn a_word_ends_at_a_separator() {
        let mut b = Fake::new(10, 1, &["foo bar"]);
        for (x, want) in [(0, "foo"), (2, "foo"), (3, " "), (4, "bar"), (6, "bar")] {
            assert_eq!(word(&mut b, x, 0), want, "{x}");
        }
        let mut b = Fake::new(20, 1, &["(cd)[ef]{gh}'ij\","]);
        for (x, want) in [(1, "cd"), (5, "ef"), (9, "gh"), (13, "ij")] {
            assert_eq!(word(&mut b, x, 0), want, "{x}");
        }
        // On a separator itself, the words beside it come too.
        assert_eq!(word(&mut b, 0, 0), "(cd");
    }

    #[test]
    fn a_run_of_blanks_is_a_word() {
        let mut b = Fake::new(12, 1, &["a   b"]);
        assert_eq!(word(&mut b, 2, 0), "   ");
        let mut s = Selection::default();
        s.double((8, 0), None, &mut b);
        assert_eq!((s.start, s.len), (Some((5, 0)), 7));
        s.right((2, 0), None, &mut b);
        assert_eq!(s.end, None);
    }

    #[test]
    fn wide_characters_come_whole() {
        let mut b = Fake::new(20, 1, &["中文 中文 foo"]);
        for (x, want) in [
            (0, "中文"),
            (1, "中文"),
            (3, "中文"),
            (4, " "),
            (5, "中文"),
            (8, "中文"),
        ] {
            assert_eq!(word(&mut b, x, 0), want, "{x}");
        }
        let mut s = Selection::default();
        s.click((1, 0), false, &mut b);
        assert_eq!(s.start, Some((2, 0)));
        s.drag((3, 0), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "文");
    }

    #[test]
    fn a_wrapped_word_comes_whole() {
        let mut b = Fake::new(4, 3, &["  fo", "↳obar", "↳baz x"]);
        for (x, y) in [(2, 0), (3, 0), (0, 1), (3, 1), (0, 2), (2, 2)] {
            assert_eq!(word(&mut b, x, y), "foobarbaz", "{x},{y}");
        }
        let mut b = Fake::new(4, 3, &["  fo", "obar", "baz"]);
        assert_eq!(word(&mut b, 0, 1), "obar");
    }

    #[test]
    fn a_line_comes_with_its_wrapped_rows() {
        let mut b = Fake::new(4, 3, &["ab c", "↳de", "fg"]);
        let mut s = Selection::default();
        s.triple((1, 1), &mut b);
        assert_eq!(picked(&s, &mut b), "ab cde");
        s.drag((1, 2), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "ab cde\nfg");
        s.triple((1, 2), &mut b);
        s.drag((1, 0), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "ab cde\nfg");
    }

    #[test]
    fn a_word_drag_goes_by_the_word() {
        let mut b = Fake::new(20, 1, &["one two three"]);
        let mut s = Selection::default();
        s.double((5, 0), None, &mut b);
        s.drag((9, 0), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "two three");
        s.drag((1, 0), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "one two");
    }

    #[test]
    fn a_column_takes_the_same_cells_of_each_row() {
        let mut b = Fake::new(8, 3, &["abcdef", "ghijkl", "mn"]);
        let mut s = Selection::default();
        s.click((3, 0), true, &mut b);
        s.drag((1, 2), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "bc\nhi\nn");
        s.drag((3, 2), 0, &mut b);
        assert_eq!(picked(&s, &mut b), "");
    }

    #[test]
    fn copied_text_keeps_written_blanks_and_drops_the_rest() {
        let mut b = Fake::new(8, 3, &["ab  ", "", "c\u{a0}d"]);
        let s = Selection {
            all: true,
            ..Default::default()
        };
        assert_eq!(picked(&s, &mut b), "ab  \n\nc d");
    }

    #[test]
    fn past_an_edge_the_drag_scrolls_faster_further_out() {
        assert_eq!(scroll_speed(10.0, 100.0), 0);
        assert_eq!(scroll_speed(100.0, 100.0), 0);
        assert_eq!(scroll_speed(101.0, 100.0), 1);
        assert_eq!(scroll_speed(150.0, 100.0), 15);
        assert_eq!(scroll_speed(900.0, 100.0), 15);
        assert_eq!(scroll_speed(-900.0, 100.0), -15);
        let mut b = Fake::new(8, 2, &["ab", "cd", "ef", "gh"]);
        let mut s = Selection::default();
        s.click((1, 0), false, &mut b);
        s.drag((1, 1), 1, &mut b);
        assert_eq!(s.end, Some((8, 1)));
        s.scrolled(1, 1, &b);
        assert_eq!(s.end, Some((8, 3)));
        s.scrolled(-1, 0, &b);
        assert_eq!(s.end, Some((0, 0)));
    }

    /// 400 random screens, answered by xterm.js's own `moveToCellSequence`.
    #[test]
    fn walks_as_xterm_does() {
        for case in include_str!("../fixtures/walks.txt").lines() {
            let parts: Vec<&str> = case.split(';').collect();
            let [lines, from, to, screen, want] = parts[..] else {
                panic!("{case}");
            };
            let point = |s: &str| {
                let (x, y) = s.split_once(',').unwrap();
                (x.parse().unwrap(), y.parse().unwrap())
            };
            let lines: Vec<&str> = lines.split('|').collect();
            let mut b = Fake::new(6, lines.len(), &lines);
            let sent = walk(point(from), point(to), screen == "alt", false, 0, &mut b);
            let mut short = String::new();
            for key in sent.replace("\x1b[", "").as_bytes().chunk_by(|a, b| a == b) {
                short += &format!("{}{}", key[0] as char, key.len());
            }
            assert_eq!(short, want, "{case}");
        }
    }
}
