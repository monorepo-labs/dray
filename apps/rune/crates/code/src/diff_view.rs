//! A file's diff (`components/chat/DiffView.tsx` over `@pierre/diffs`' `FileDiff`).

use std::cell::Cell as Held;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use rune::growth::edge::NO_MASK;
use rune::{Anim, Cursor, El, GrowthSpec, Icon, ScrollSource, Span, Spring, TextStyle, Tx, col, icon, memo, rich, row};
use ui_theme::{ScrollBar, ScrollBarStyle, radius};

use crate::held::{self, Edit, Key};
use crate::hunks::Change;
use crate::lines::{CodeLine, Lines, OnPress, Press, ch, digits, fixed, frame};
use crate::look::{CodeLook, FONT};
use crate::rows::{Cell, FOLD_STEP, Fold, Kind, Line, Opened, Place, Row, Way, rows};
use crate::sides::Sides;

const DOWN: Icon = Icon::svg(
    "diffs-expand",
    r#"<svg viewBox="0 0 16 16" fill="currentColor"><path d="M3.47 5.47a.75.75 0 0 1 1.06 0L8 8.94l3.47-3.47a.75.75 0 1 1 1.06 1.06l-4 4a.75.75 0 0 1-1.06 0l-4-4a.75.75 0 0 1 0-1.06"/></svg>"#,
);
const UP: Icon = Icon::svg(
    "diffs-expand-up",
    r#"<svg viewBox="0 0 16 16" fill="currentColor"><g transform="matrix(1 0 0 -1 0 16)"><path d="M3.47 5.47a.75.75 0 0 1 1.06 0L8 8.94l3.47-3.47a.75.75 0 1 1 1.06 1.06l-4 4a.75.75 0 0 1-1.06 0l-4-4a.75.75 0 0 1 0-1.06"/></g></svg>"#,
);
const BOTH: Icon = Icon::svg(
    "diffs-expand-all",
    r#"<svg viewBox="0 0 16 16" fill="currentColor"><path d="M11.47 9.47a.75.75 0 1 1 1.06 1.06l-4 4a.75.75 0 0 1-1.06 0l-4-4a.75.75 0 1 1 1.06-1.06L8 12.94zM7.526 1.418a.75.75 0 0 1 1.004.052l4 4a.75.75 0 1 1-1.06 1.06L8 3.06 4.53 6.53a.75.75 0 1 1-1.06-1.06l4-4z"/></svg>"#,
);

/// Lines drawn as one element. A whole number of points
/// tall, so stripes that go on in the next one meet without a seam.
const BLOCK: usize = 20;

const FOLD: f32 = 32.0;
/// A fold's arrows, and the background between them and its words.
const ARROWS: f32 = 32.0;
const ARROWS_RULE: f32 = 2.0;
/// `--diffs-gap-inline`.
const INSET: f32 = 8.0;
/// `--diffs-header-font-fallback`: the system's own face, under the names it goes by where there is no `system-ui`.
const FOLD_FONT: TextStyle = TextStyle {
    family: rune::Family::Named(
        "System Font, Segoe UI, Cantarell, Ubuntu, Roboto, DejaVu Sans, Noto Sans, Liberation Sans",
    ),
    ..FONT
};

/// How the diff is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Layout {
    /// One column in a frame, for the transcript.
    Card,
    /// The card without its frame, for a list that frames its own rows.
    Bare,
    /// Edge to edge in a pane whose whole job is this diff.
    Pane { split: bool },
}

/// A diff to draw. Make one with [`diff_view`].
pub struct DiffView<'a, S> {
    key: String,
    look: &'a CodeLook<'a>,
    sides: &'a Sides,
    opened: &'a Opened,
    layout: Layout,
    press: Option<OnPress<S>>,
}

/// The diff between `sides` as the transcript draws it: one column, wrapped, in
/// a frame. `opened` is what the reader has unfolded, kept by the caller.
pub fn diff_view<'a, S: 'static>(
    key: impl Into<String>,
    look: &'a CodeLook<'a>,
    sides: &'a Sides,
    opened: &'a Opened,
) -> DiffView<'a, S> {
    DiffView {
        key: key.into(),
        look,
        sides,
        opened,
        layout: Layout::Card,
        press: None,
    }
}

impl<S: 'static> DiffView<'_, S> {
    /// Drops the frame and keeps the card's spacing, as the panel's Changes tab
    /// draws it. The line above the code is the caller's.
    #[must_use]
    pub fn bare(mut self) -> Self {
        self.layout = Layout::Bare;
        self
    }

    /// Fills a pane, with no frame: in one wrapped column or, `split`, in two
    /// that scroll sideways together.
    #[must_use]
    pub fn pane(mut self, split: bool) -> Self {
        self.layout = Layout::Pane { split };
        self
    }

    /// `f` gets what was pressed, for [`Opened::press`].
    #[must_use]
    pub fn on_press(mut self, f: impl Fn(&mut S, Press, &mut Tx) + 'static) -> Self {
        self.press = Some(Rc::new(f));
        self
    }

    /// The element. A long file is plain until [`crate::version`] moves.
    ///
    /// It goes in a list that scrolls, which builds the lines on screen alone.
    pub fn build(self) -> El {
        let edit = held::edit(self.sides);
        let key = Key::sides(self.sides);
        let of = key.content();
        let split = self.layout == Layout::Pane { split: true };
        let width = if split { 0.0 } else { self.width() };
        let version = (
            (key, edit.coloured, self.opened.version()),
            (self.look.version(), self.layout, rune::text::font_epoch()),
            width.to_bits(),
        );
        memo(self.key.clone(), version, || self.draw(edit, of, width))
    }

    /// What the column of lines is called. A slash in a key is a step down the
    /// tree, and callers key diffs by their path.
    fn named(&self, part: &str) -> String {
        format!("{}-{part}", self.key.replace('/', ":"))
    }

    /// How wide the lines were last laid out. On a first frame, as wide as the
    /// last diff of this layout: it is most likely in the same place.
    fn width(&self) -> f32 {
        thread_local! {
            static LAST: Held<[f32; 3]> = const { Held::new([0.0; 3]) };
        }
        let at = match self.layout {
            Layout::Card => 0,
            Layout::Bare => 1,
            Layout::Pane { .. } => 2,
        };
        let mut last = LAST.get();
        if let Some(width) = rune::memo::layout_with(&self.named("lines"), |rect| rect[2]) {
            last[at] = width;
            LAST.set(last);
        }
        last[at]
    }

    fn draw(&self, edit: Arc<Edit>, of: u64, width: f32) -> El {
        let split = self.layout == Layout::Pane { split: true };
        let two = split && edit.diff.change == Change::Edited;
        let (gap, rule) = match self.layout {
            Layout::Pane { .. } => (6.0, 1.0),
            Layout::Card | Layout::Bare => (8.0, 2.0),
        };
        let drawing = Rc::new(Drawing {
            lines: Lines {
                look: self.look.inks,
                wrap: !split,
                font: FONT,
                ch: ch(FONT),
                fixed: fixed(FONT),
                digits: digits(edit.diff.total_lines()),
                rule,
                press: self.press.clone(),
                of,
            },
            rows: rows(&edit.diff, two, self.opened),
            edit,
            opened: self.opened.clone(),
            gap,
        });
        let outer = match self.layout {
            Layout::Card => frame(self.look),
            Layout::Bare | Layout::Pane { .. } => col().w_full().instant_changes(),
        };
        // Two sides that read the same draw nothing, as for a file whose mode alone changed.
        if drawing.rows.is_empty() {
            return outer;
        }
        // It lies in the gap under the code, and shows while the pointer is over the diff.
        let bar = ScrollBarStyle::native(self.look.inks.context, self.look.inks.context)
            .webkit_parts(gap, 1.0, 0.0)
            .horizontal()
            .hover_target()
            .inside();
        let body = if two {
            let half = |side| {
                let other = if side == Side::Old { Side::New } else { Side::Old };
                let to = self.named(&format!("{other:?}"));
                drawing
                    .scrolled(side)
                    .key(self.named(&format!("{side:?}")))
                    .on_scroll_offset_state(move |_: &mut S, at, tx| {
                        if !matches!(at.source, ScrollSource::None | ScrollSource::Programmatic) {
                            tx.scroll_to_x(to.as_str(), at.offset[0]);
                        }
                    })
                    .scroll_bar_styled(bar)
            };
            let column = |side| {
                let rule = if side == Side::Old { (0.0, 1.0) } else { (1.0, 0.0) };
                drawing.column(side, half(side)).pl(rule.0).pr(rule.1)
            };
            row()
                .w_full()
                .items_start()
                .child(column(Side::Old))
                .child(column(Side::New))
                .scroll_bar_hover(&self.named("Old"))
                .scroll_bar_hover(&self.named("New"))
        } else if split {
            let one = self.named("one");
            let lines = drawing.scrolled(Side::One).key(one.clone()).scroll_bar_styled(bar);
            drawing.column(Side::One, lines).scroll_bar_hover(&one)
        } else {
            drawing.wrapped(width).key(self.named("lines"))
        };
        outer.fill(self.look.ground()).child(body)
    }
}

/// A column of `heights.len()` rows, of which only those near the screen are
/// built. The heights are exact, so nothing moves as rows come and go and a
/// remembered offset finds the same line. An opened fold grows downward: Rune
/// would hold the first row on screen that is still there, the code after it.
fn tall<S: 'static>(
    heights: Vec<f32>,
    key: impl Fn(usize) -> String + 'static,
    build: impl Fn(usize) -> El + 'static,
) -> El {
    let growth = GrowthSpec {
        spring: Spring::NONE,
        edge: NO_MASK,
    };
    let mut hasher = DefaultHasher::new();
    heights.iter().for_each(|height| height.to_bits().hash(&mut hasher));
    let version = hasher.finish();
    let last = heights.len();
    col()
        .growth(growth)
        .exact_rows()
        .no_scroll_anchor()
        .virtual_rows(
            last + 1,
            FONT.line_height,
            // An empty last row named by the heights. While every name is the same,
            // a long list takes new heights a few rows a frame and stops once
            // nothing moves, so after a resize it would stay the wrong length.
            move |_: &S, at| if at < last { key(at) } else { format!("end-{version}") }.into(),
            move |_: &S, at| if at < last { build(at) } else { rune::el() },
        )
        .virtual_row_heights(move |_: &S, at| heights.get(at).copied().unwrap_or(0.0))
        .virtual_row_heights_version(version)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Both in one column.
    One,
    Old,
    New,
}

impl Side {
    fn cell(self, row: &Row) -> Option<Cell> {
        match (self, row) {
            (_, Row::Fold(_)) => None,
            (_, Row::One(cell)) | (Side::New, Row::Two(_, cell)) | (_, Row::Two(cell, _)) => Some(*cell),
        }
    }
}

/// Names a row by its line, so it is the same row once a fold above it opens.
fn row_key(row: &Row) -> String {
    let line = |line: &Line| match (line.new, line.old) {
        (Some(new), _) => format!("n{new}"),
        (_, old) => format!("o{}", old.unwrap_or(0)),
    };
    match row {
        Row::Fold(fold) => format!("f{}", fold.index),
        Row::One(Cell::Line(at)) | Row::Two(_, Cell::Line(at)) | Row::Two(Cell::Line(at), _) => line(at),
        Row::One(Cell::Open(kind)) => format!("open-{kind:?}"),
        _ => "open".into(),
    }
}

/// Rows a side draws as one: a fold's room, or some of the lines between two folds.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Fold(Fold),
    Lines(Range<usize>),
}

/// `alone` says a row is not one line tall, by its place.
fn parts(rows: &[Row], alone: impl Fn(usize) -> bool) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(row) = rows.get(at) {
        if let Row::Fold(fold) = row {
            parts.push(Part::Fold(*fold));
            at += 1;
            continue;
        }
        let near = &rows[at..rows.len().min(at + BLOCK)];
        let joins = |(n, row): &(usize, &Row)| !matches!(row, Row::Fold(_)) && !alone(at + n);
        let n = near.iter().enumerate().take_while(joins).count().max(1);
        parts.push(Part::Lines(at..at + n));
        at += n;
    }
    parts
}

struct Drawing<S> {
    lines: Lines<S>,
    edit: Arc<Edit>,
    rows: Vec<Row>,
    opened: Opened,
    /// Above and below the code, and round each fold.
    gap: f32,
}

impl<S: 'static> Drawing<S> {
    fn cell(&self, cell: Cell, side: Side) -> El {
        match cell {
            Cell::Line(line) => self.lines.line(&self.line(line, side)),
            Cell::Blank(over) => self.lines.blank(1, over),
            Cell::Open(kind) => self.lines.no_newline(kind),
        }
    }

    /// `line` as `side` has it: an unchanged one may differ in its blanks.
    fn line(&self, line: Line, side: Side) -> CodeLine<'_> {
        let edit = &*self.edit;
        let old = line.kind == Kind::Removed || side == Side::Old;
        let (text, paint, at) = if old {
            (&edit.diff.old, &edit.old, line.old)
        } else {
            (&edit.diff.new, &edit.new, line.new)
        };
        CodeLine {
            text,
            paint,
            at: at.unwrap_or(0),
            line,
            from: 1,
            marks: match (line.kind, line.new, line.partner) {
                (Kind::Added, Some(new), Some(_)) => edit.words(new).map_or(&[], |(_, new)| new),
                (Kind::Removed, _, Some(new)) => edit.words(new).map_or(&[], |(old, _)| old),
                _ => &[],
            },
            whole: self.opened.shows(line, self.lines.of),
        }
    }

    /// One column whose lines break at its edge, `width` across, folds between them.
    fn wrapped(self: &Rc<Self>, width: f32) -> El {
        let room = self.lines.room(width);
        let height = |row: &Row| match (row, Side::One.cell(row)) {
            (Row::Fold(fold), _) => self.fold_height(fold),
            // Not laid out yet, so nothing is known to wrap.
            _ if room <= 0.0 => self.lines.font.line_height,
            (_, Some(Cell::Line(line))) => self.lines.height(&self.line(line, Side::One), room),
            (_, Some(Cell::Open(_))) => self.lines.no_newline_height(room),
            _ => self.lines.font.line_height,
        };
        let tall_rows: Vec<f32> = self.rows.iter().map(height).collect();
        let line_height = self.lines.font.line_height;
        let parts = parts(&self.rows, |at| room <= 0.0 || tall_rows[at] > line_height);
        let heights = parts.iter().map(|part| match part {
            Part::Fold(fold) => self.fold_height(fold),
            Part::Lines(rows) => tall_rows[rows.clone()].iter().sum(),
        });
        let heights = heights.collect();
        let keys: Vec<_> = parts.iter().map(|part| self.part_key(part)).collect();
        let drawn = self.clone();
        let row = move |at: usize| match &parts[at] {
            Part::Fold(fold) => {
                let (above, below) = drawn.margins(fold);
                col()
                    .w_full()
                    .pt(above)
                    .pb(below)
                    .px(INSET)
                    .child(drawn.fold(fold, Side::One))
            }
            Part::Lines(rows) if rows.len() == 1 => match Side::One.cell(&drawn.rows[rows.start]) {
                Some(cell) => drawn.cell(cell, Side::One),
                None => rune::el(),
            },
            Part::Lines(rows) => drawn.block(&drawn.rows[rows.clone()], Side::One),
        };
        tall::<S>(heights, move |at| keys[at].clone(), row)
            .w_full()
            .py(self.gap)
            .selection_group(true)
    }

    /// The lines of one side under a sideways scroll, with room left for the folds.
    fn scrolled(self: &Rc<Self>, side: Side) -> El {
        let parts = parts(&self.rows, |_| false);
        let heights = parts.iter().map(|part| self.part_height(part)).collect();
        let starts: Vec<_> = parts.iter().map(|part| self.part_key(part)).collect();
        let drawn = self.clone();
        let lines = tall::<S>(
            heights,
            move |at| starts[at].clone(),
            move |at| match &parts[at] {
                Part::Fold(fold) => rune::el().h(drawn.fold_height(fold)),
                Part::Lines(rows) => drawn.block(&drawn.rows[rows.clone()], side),
            },
        );
        let widest = self.rows.iter().filter_map(|row| match side.cell(row)? {
            Cell::Line(line) => Some(self.lines.width(&self.line(line, side))),
            Cell::Open(_) => Some(self.lines.no_newline_width()),
            Cell::Blank(_) => None,
        });
        let widest = self.lines.gutter_width() + 2.0 * self.lines.ch + widest.fold(0.0, f32::max);
        // Holds the width of the lines not built.
        let held = col()
            .min_w_frac(1.0)
            .child(rune::el().w(widest).h(0.0))
            .child(lines.key("lines").w_full().py(self.gap).selection_group(true));
        row().w_full().scroll_x().child(held)
    }

    /// Some rows of one side, none of them a fold.
    fn block(&self, rows: &[Row], side: Side) -> El {
        let mut children = Vec::new();
        let mut at = 0;
        while let Some(cell) = rows.get(at).and_then(|row| side.cell(row)) {
            let first = at;
            at += 1;
            let drawn = match cell {
                Cell::Blank(over) => {
                    let blank = |row| matches!(side.cell(row), Some(Cell::Blank(_)));
                    at += rows[at..].iter().take_while(|row| blank(row)).count();
                    self.lines.blank(at - first, over)
                }
                Cell::Line(line) => {
                    let line_of = |row| match side.cell(row) {
                        Some(Cell::Line(line)) => Some(self.line(line, side)),
                        _ => None,
                    };
                    let mut lines = vec![self.line(line, side)];
                    lines.extend(rows[at..].iter().map_while(line_of));
                    at = first + lines.len();
                    self.lines.block(&lines)
                }
                cell => self.cell(cell, side),
            };
            children.push(drawn.key(first.to_string()));
        }
        col().w_full().children(children)
    }

    fn part_height(&self, part: &Part) -> f32 {
        match part {
            Part::Fold(fold) => self.fold_height(fold),
            Part::Lines(rows) => rows.len() as f32 * self.lines.font.line_height,
        }
    }

    fn part_key(&self, part: &Part) -> String {
        match part {
            Part::Fold(fold) => format!("f{}", fold.index),
            Part::Lines(rows) => row_key(&self.rows[rows.start]),
        }
    }

    /// `lines` with the folds over the room left for them, where a scroll cannot move them.
    fn column(self: &Rc<Self>, side: Side, lines: El) -> El {
        let (mut above, mut heights, mut folds) = (self.gap, Vec::new(), Vec::new());
        for part in parts(&self.rows, |_| false) {
            match part {
                Part::Fold(fold) => {
                    above += self.margins(&fold).0;
                    heights.push(above + FOLD);
                    folds.push((above, fold));
                    above = self.margins(&fold).1;
                }
                lines => above += self.part_height(&lines),
            }
        }
        let (left, right) = match side {
            Side::One => (INSET, INSET),
            Side::Old => (INSET, 0.0),
            Side::New => (0.0, INSET),
        };
        let (named, drawn) = (folds.clone(), self.clone());
        let folds = tall::<S>(
            heights,
            move |at| named[at].1.index.to_string(),
            move |at| {
                let (above, fold) = &folds[at];
                col()
                    .w_full()
                    .pt(*above)
                    .pl(left)
                    .pr(right)
                    .child(drawn.fold(fold, side))
            },
        );
        let folds = folds.key("folds").pin(Some(0.0), Some(0.0), Some(0.0), None);
        let stack = col().key("stack").w_full().child(lines).child(folds);
        col().key(format!("{side:?}")).grow(1.0).min_w(0.0).child(stack)
    }

    fn fold_height(&self, fold: &Fold) -> f32 {
        let (above, below) = self.margins(fold);
        above + FOLD + below
    }

    fn margins(&self, fold: &Fold) -> (f32, f32) {
        match fold.place {
            Place::First => (0.0, self.gap),
            Place::Middle => (self.gap, self.gap),
            Place::Last => (self.gap, 0.0),
        }
    }

    /// `line-info`: how many lines are hidden, and the arrows that show them.
    fn fold(&self, fold: &Fold, side: Side) -> El {
        let look = self.lines.look;
        let round = radius::SM;
        if side == Side::New {
            return rune::el().h(FOLD).fill(look.fold).corners([0.0, round, round, 0.0]);
        }
        let (index, chunked) = (fold.index, fold.range > FOLD_STEP);
        let ways: &[Way] = match fold.place {
            Place::First => &[Way::Down],
            Place::Last => &[Way::Up],
            Place::Middle if chunked => &[Way::Up, Way::Down],
            Place::Middle => &[Way::Both],
        };
        let press = |e: El, way: Way| match self.lines.press.clone() {
            None => e,
            Some(press) => e
                .cursor(Cursor::Pointer)
                .role("button")
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    let way = if tx.mods().shift { Way::All } else { way };
                    press(s, Press::Fold(index, way), tx);
                }),
        };
        let instant = |e: El| e.hover_group().hover_motion(Anim::INSTANT, Anim::INSTANT);
        let arrows = ways.iter().enumerate().map(|(at, way)| {
            let (glyph, label) = match way {
                Way::Up => (&DOWN, "Expand up"),
                Way::Down => (&UP, "Expand down"),
                Way::Both | Way::All => (&BOTH, "Expand both"),
            };
            let (top, bottom) = (at == 0, at + 1 == ways.len());
            let corner = |on| if on { round } else { 0.0 };
            let arrow = instant(row().key(label).w(ARROWS).grow(1.0).min_h(0.0).center())
                .fill(look.fold)
                .corners([corner(top), 0.0, 0.0, corner(bottom)])
                .label(label)
                .child(icon(glyph, 16.0).color(look.number).group_color(look.fg));
            press(arrow, *way)
        });
        let arrows = col().key("arrows").w(ARROWS).h(FOLD).gap(2.0).children(arrows);

        let count = match fold.hidden {
            1 => "1 unmodified line".into(),
            n => format!("{n} unmodified lines"),
        };
        let drawn = |underlined: bool| {
            let span = Span::new(0, count.len());
            let spans = if underlined {
                vec![span.underline(look.number)]
            } else {
                Vec::new()
            };
            rich(count.clone(), spans).font(FOLD_FONT).color(look.number).truncate()
        };
        let words = press(col().key("words").min_w(0.0), Way::Both)
            .child(drawn(false).key("count").group_opacity(1.0, 0.0))
            .child(
                drawn(true)
                    .key("under")
                    .group_opacity(0.0, 1.0)
                    .a11y_hidden()
                    .absolute(0.0, 0.0),
            );
        let right = if side == Side::One { round } else { 0.0 };
        let content = instant(
            row()
                .key("content")
                .grow(1.0)
                .min_w(0.0)
                .h(FOLD)
                .items_center()
                .clip_x(),
        )
        .px(rune::text::measure("0", &[], FOLD_FONT, None).0)
        .fill(look.fold)
        .corners([0.0, right, right, 0.0])
        .cursor(Cursor::Pointer)
        .child(words);
        row()
            .h(FOLD)
            .gap(ARROWS_RULE)
            .fill(look.bg)
            .child(arrows)
            .child(content)
    }
}
