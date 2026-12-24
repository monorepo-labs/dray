//! A file's diff (`components/chat/DiffView.tsx` over `@pierre/diffs`' `FileDiff`).

use std::rc::Rc;

use rune::{Anim, Cursor, El, Icon, ScrollSource, Span, TextStyle, Tx, col, icon, memo, rich, row, text};
use ui_theme::{radius, type_};

use crate::held::{self, Edit, Key};
use crate::hunks::Change;
use crate::lines::{CodeLine, Lines, OnPress, Press, ch, digits, frame, grouped};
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

/// Lines drawn as one element under a sideways scroll.
const BLOCK: usize = 64;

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

    /// The element, or the coloured lines alone while a long file is worked on.
    pub fn build(self) -> El {
        let Some(edit) = held::edit(self.sides) else {
            return self.stand_in();
        };
        let version = (
            (Key::sides(self.sides), self.opened.version()),
            (self.look.version(), self.layout, rune::text::font_epoch()),
        );
        memo(self.key.clone(), version, || self.draw(&edit))
    }

    fn stand_in(&self) -> El {
        let look = self.look.app;
        let side = |sign: char, side: &str, ink| {
            let lines = side
                .split('\n')
                .fold(String::new(), |all, line| all + "\n" + &sign.to_string() + line);
            text(lines[1..].to_string())
                .key(sign.to_string())
                .font(type_::CODE)
                .color(ink)
                .nowrap()
        };
        let old = self.sides.old.as_deref().map(|old| side('-', old, look.c.destructive));
        let new = side('+', &self.sides.new, look.c.accent_add);
        let lines = col().px(10.0).py(8.0).items_start().children(old).child(new);
        let stand_in = match self.layout {
            Layout::Card => frame(self.look).max_h(384.0),
            Layout::Pane { .. } => col().w_full().h_full().min_h(0.0),
        };
        stand_in.key(self.key.clone()).scroll_xy().child(lines)
    }

    fn draw(&self, edit: &Edit) -> El {
        let key = &self.key;
        let pane = self.layout != Layout::Card;
        let split = self.layout == Layout::Pane { split: true };
        let two = split && edit.diff.change == Change::Edited;
        let (gap, rule) = if pane { (6.0, 1.0) } else { (8.0, 2.0) };
        let drawing = Drawing {
            lines: Lines {
                look: self.look,
                wrap: !split,
                font: FONT,
                ch: ch(FONT),
                digits: digits(edit.diff.total_lines()),
                rule,
                press: self.press.clone(),
            },
            edit,
            opened: self.opened,
            gap,
        };
        let rows = rows(&edit.diff, two, self.opened);
        let outer = if pane {
            col().w_full().instant_changes()
        } else {
            frame(self.look)
        };
        let body = if two {
            let half = |side| {
                let other = if side == Side::Old { Side::New } else { Side::Old };
                // A slash in a key is a step down the tree, and callers key diffs by their path.
                let viewport = |side| format!("{}-{side:?}", key.replace('/', ":"));
                let to = viewport(other);
                drawing
                    .scrolled(&rows, side)
                    .key(viewport(side))
                    .on_scroll_offset_state(move |_: &mut S, at, tx| {
                        if !matches!(at.source, ScrollSource::None | ScrollSource::Programmatic) {
                            tx.scroll_to_x(to.as_str(), at.offset[0]);
                        }
                    })
            };
            let column = |side| {
                let rule = if side == Side::Old { (0.0, 1.0) } else { (1.0, 0.0) };
                drawing.column(&rows, side, half(side)).pl(rule.0).pr(rule.1)
            };
            row()
                .w_full()
                .items_start()
                .child(column(Side::Old))
                .child(column(Side::New))
        } else if split {
            drawing.column(
                &rows,
                Side::One,
                drawing.scrolled(&rows, Side::One).key(format!("{key}-one")),
            )
        } else {
            drawing.wrapped(&rows)
        };
        outer.fill(self.look.bg).child(body)
    }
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

struct Drawing<'a, S> {
    lines: Lines<'a, S>,
    edit: &'a Edit,
    opened: &'a Opened,
    /// Above and below the code, and round each fold.
    gap: f32,
}

impl<S: 'static> Drawing<'_, S> {
    fn cell(&self, cell: Cell, side: Side) -> El {
        match cell {
            Cell::Line(line) => self.lines.line(&self.line(line, side)),
            Cell::Blank(_) => self.lines.blank(1),
            Cell::Open(kind) => self.lines.no_newline(kind),
        }
    }

    /// `line` as `side` has it: an unchanged one may differ in its blanks.
    fn line(&self, line: Line, side: Side) -> CodeLine<'_> {
        let edit = self.edit;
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
            whole: self.opened.shows(line),
        }
    }

    /// One column whose lines break at its edge, folds between them.
    fn wrapped(&self, rows: &[Row]) -> El {
        let children = rows.iter().enumerate().map(|(at, row)| {
            let drawn = match row {
                Row::Fold(fold) => {
                    let (above, below) = self.margins(fold);
                    col()
                        .w_full()
                        .pt(above)
                        .pb(below)
                        .px(INSET)
                        .child(self.fold(fold, Side::One))
                }
                row => Side::One
                    .cell(row)
                    .map_or_else(rune::el, |cell| self.cell(cell, Side::One)),
            };
            drawn.key(at.to_string())
        });
        col()
            .key("lines")
            .w_full()
            .py(self.gap)
            .selection_group(true)
            .children(grouped(children.collect()).map(|group| group.w_full()))
    }

    /// The lines of one side under a sideways scroll, with room left for the folds.
    fn scrolled(&self, rows: &[Row], side: Side) -> El {
        let mut children = Vec::new();
        let mut at = 0;
        while let Some(row) = rows.get(at) {
            let first = at;
            at += 1;
            let drawn = match (row, side.cell(row)) {
                (Row::Fold(fold), _) => {
                    let (above, below) = self.margins(fold);
                    rune::el().h(above + FOLD + below)
                }
                (_, Some(Cell::Blank(_))) => {
                    let blank = |row| matches!(side.cell(row), Some(Cell::Blank(_)));
                    at += rows[at..].iter().take_while(|row| blank(row)).count();
                    self.lines.blank(at - first)
                }
                (_, Some(Cell::Line(line))) => {
                    let line_of = |row| match side.cell(row) {
                        Some(Cell::Line(line)) => Some(self.line(line, side)),
                        _ => None,
                    };
                    let mut lines = vec![self.line(line, side)];
                    lines.extend(rows[at..].iter().map_while(line_of).take(BLOCK - 1));
                    at = first + lines.len();
                    self.lines.block(&lines)
                }
                (_, Some(cell)) => self.cell(cell, side),
                (_, None) => continue,
            };
            children.push(drawn.key(first.to_string()));
        }
        let lines = col()
            .key("lines")
            .min_w_frac(1.0)
            .py(self.gap)
            .selection_group(true)
            .children(children);
        row().w_full().scroll_x().child(lines)
    }

    /// `lines` with the folds over the room left for them, where a scroll cannot move them.
    fn column(&self, rows: &[Row], side: Side, lines: El) -> El {
        let mut y = self.gap;
        let mut folds = Vec::new();
        for row in rows {
            let Row::Fold(fold) = row else {
                y += FONT.line_height;
                continue;
            };
            let (above, below) = self.margins(fold);
            y += above;
            let (left, right) = match side {
                Side::One => (INSET, INSET),
                Side::Old => (INSET, 0.0),
                Side::New => (0.0, INSET),
            };
            folds.push(
                self.fold(fold, side)
                    .key(fold.index.to_string())
                    .pin(Some(left), Some(y), Some(right), None),
            );
            y += FOLD + below;
        }
        let stack = col().key("stack").w_full().child(lines).children(folds);
        col().key(format!("{side:?}")).grow(1.0).min_w(0.0).child(stack)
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
            rich(count.clone(), spans).font(FOLD_FONT).color(look.number).nowrap()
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
