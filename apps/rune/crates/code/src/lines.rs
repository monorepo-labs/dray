//! One line of code as `@pierre/diffs` draws it: a number column, then the code
//! in its colours. The diff and the read view are both stacks of these.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use rune::text::{RichLayoutOptions, measure_inline_with, measure_with};
use rune::{
    Anim, Color, Cursor, El, Icon, InlineAlign, InlineBox, Shape, Span, TextStyle, Tx, col, el, icon, rich, row, text,
};
use ui_theme::radius;

use crate::highlight::{MAX_LINE, Paint};
use crate::hunks::Text;
use crate::look::{CodeLook, Inks};
use crate::rows::{Kind, Line, Way};

/// The coloured bar at the edge of a changed line.
const BAR: f32 = 4.0;
/// `tab-size`.
const TAB: usize = 2;

const ELLIPSIS: Icon = Icon::svg(
    "diffs-ellipsis",
    r#"<svg viewBox="0 0 16 16" fill="currentColor"><path d="M4 8a2 2 0 1 1-4 0 2 2 0 0 1 4 0M10 8a2 2 0 1 1-4 0 2 2 0 0 1 4 0M16 8a2 2 0 1 1-4 0 2 2 0 0 1 4 0"/></svg>"#,
);

const NO_NEWLINE: &str = "No newline at end of file";

/// Something pressed in a diff or a read view. Give it to [`crate::Opened::press`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A fold's arrow or its words, by the fold's index.
    Fold(usize, Way),
    /// The button at the end of a line too long to draw whole, and which text
    /// that is: once it changes, its lines are cut again.
    Line(Line, u64),
}

pub(crate) type OnPress<S> = Rc<dyn Fn(&mut S, Press, &mut Tx)>;

/// The width of a digit, CSS's `ch`.
pub(crate) fn ch(font: TextStyle) -> f32 {
    rune::text::measure("0000000000", &[], font, None).0 / 10.0
}

/// Whether the face gives every plain character the same room.
pub(crate) fn fixed(font: TextStyle) -> bool {
    rune::text::ascii_metrics(font).is_some_and(|(.., fixed)| fixed)
}

pub(crate) fn digits(n: usize) -> usize {
    n.max(1).ilog10() as usize + 1
}

/// What every line of one view shares.
pub(crate) struct Lines<S> {
    pub look: Inks,
    /// Lines break at the edge, or run on under a scroll.
    pub wrap: bool,
    pub font: TextStyle,
    /// Its [`ch`].
    pub ch: f32,
    /// Whether every plain character is one [`ch`] wide.
    pub fixed: bool,
    /// Digits the number column has room for.
    pub digits: usize,
    /// Background between the numbers and the code.
    pub rule: f32,
    pub press: Option<OnPress<S>>,
    /// The text drawn, by its content.
    pub of: u64,
}

/// One line to draw.
pub(crate) struct CodeLine<'a> {
    pub text: &'a Text,
    pub paint: &'a Paint,
    /// Its place in `text`.
    pub at: usize,
    pub line: Line,
    /// Where the numbers start: a ranged read's do not start at 1.
    pub from: i64,
    /// The words that changed.
    pub marks: &'a [Range<usize>],
    /// The reader asked for all of a long one.
    pub whole: bool,
}

impl CodeLine<'_> {
    fn number(&self) -> i64 {
        self.at as i64 + self.from
    }
}

impl<S: 'static> Lines<S> {
    /// How wide the number column is.
    pub fn gutter_width(&self) -> f32 {
        (self.digits as f32 + 3.0) * self.ch + self.rule
    }

    /// The number column: `fill` up to the rule, which is the background.
    pub fn gutter(&self, fill: Color) -> El {
        let gutter = row()
            .key("gutter")
            .w(self.gutter_width())
            .shrink_by(0.0)
            .fill(fill)
            .border_sides([0.0, self.rule, 0.0, 0.0], self.look.bg)
            .justify_end()
            .items_start()
            .pr(self.ch + self.rule)
            .a11y_hidden();
        if self.wrap { gutter } else { gutter.sticky_left(0.0) }
    }

    fn numbered(&self, kind: Kind, number: Option<i64>) -> El {
        let tint = self.look.tint(kind);
        let gutter = self.gutter(tint.map_or(self.look.bg, |tint| tint.gutter));
        let Some(number) = number else { return gutter };
        let ink = tint.map_or(self.look.number, |tint| tint.hue);
        let gutter = gutter.child(text(number.to_string()).font(self.font).color(ink).nowrap());
        self.barred(gutter, kind)
    }

    /// The coloured bar down the left of a changed line.
    fn barred(&self, gutter: El, kind: Kind) -> El {
        let Some(tint) = self.look.tint(kind) else {
            return gutter;
        };
        let (hue, under, line) = (tint.hue, tint.line, self.font.line_height);
        gutter.shape_with(move |[_, h], _| match kind {
            Kind::Removed => dashes(h, line, hue, under),
            _ => Shape::new().rect([0.0, 0.0, BAR, h], hue),
        })
    }

    /// The room code has in a view `width` across.
    pub fn room(&self, width: f32) -> f32 {
        width - self.gutter_width() - 2.0 * self.ch
    }

    /// How tall [`Lines::line`] draws it where its code has `room`.
    pub fn height(&self, line: &CodeLine, room: f32) -> f32 {
        self.measured(line, Some(room)).1.max(self.font.line_height)
    }

    /// How wide its code is where it does not wrap.
    pub fn width(&self, line: &CodeLine) -> f32 {
        self.measured(line, None).0
    }

    /// The size of a line's code. Only what might wrap or has odd characters is
    /// laid out: a long file has thousands of the rest.
    fn measured(&self, line: &CodeLine, room: Option<f32>) -> (f32, f32) {
        let full = line.text.line(line.at).1;
        let shown = if line.whole { full } else { cut(full) };
        let cut = shown.len() < full.len() && self.press.is_some();
        let tabs = Tabs::of(shown);
        let wide = tabs.text.len() as f32 * self.ch;
        if self.fixed && !cut && tabs.text.is_ascii() && room.is_none_or(|room| wide < room) {
            return (wide, self.font.line_height);
        }
        let slot = cut.then(|| (tabs.text.len(), self.slot()));
        let options = RichLayoutOptions::default().wrap_anywhere();
        measure_inline_with(&tabs.text, &[], slot.as_slice(), self.font, room, options)
    }

    /// A line beside its number.
    pub fn line(&self, line: &CodeLine) -> El {
        let code = self.code(std::slice::from_ref(line));
        let code = if self.wrap { code.wrap_anywhere() } else { code.nowrap() };
        self.beside(self.numbered(line.line.kind, Some(line.number())), line.line.kind, code)
    }

    /// Lines that never wrap as one element, since a long file has thousands of
    /// them. Each is [`Lines::font`]'s line height, so the colours of the changed
    /// ones are laid under the text by their place in it.
    pub fn block(&self, lines: &[CodeLine]) -> El {
        let line_height = self.font.line_height;
        let mut under = Vec::new();
        let mut bars = Vec::new();
        let mut at = 0;
        for run in lines.chunk_by(|a, b| a.line.kind == b.line.kind) {
            let (top, height) = (at as f32 * line_height, run.len() as f32 * line_height);
            at += run.len();
            let Some(tint) = self.look.tint(run[0].line.kind) else {
                continue;
            };
            let run_of = |fill, right| {
                el().key(at.to_string())
                    .pin(Some(0.0), Some(top), Some(right), None)
                    .h(height)
                    .fill(fill)
            };
            under.push(run_of(tint.line, 0.0));
            bars.push(self.barred(run_of(tint.gutter, self.rule), run[0].line.kind));
        }
        let mut numbers = String::new();
        let mut inks = Vec::new();
        for line in lines {
            let start = numbers.len();
            numbers += &format!("{:>width$}\n", line.number(), width = self.digits);
            if let Some(tint) = self.look.tint(line.line.kind) {
                inks.push(Span::new(start, numbers.len() - 1).color(tint.hue));
            }
        }
        numbers.pop();
        let numbers = rich(numbers, inks)
            .key("numbers")
            .font(self.font)
            .color(self.look.number)
            .nowrap();
        let code = col()
            .key("line")
            .grow(1.0)
            .items_start()
            .px(self.ch)
            .children(under)
            .child(self.code(lines).key("code").nowrap());
        row()
            .w_full()
            .h(lines.len() as f32 * line_height)
            .items_stretch()
            .child(self.gutter(self.look.bg).children(bars).child(numbers))
            .child(code)
    }

    fn code(&self, lines: &[CodeLine]) -> El {
        let look = self.look;
        let mut drawn = String::new();
        let (mut spans, mut marks, mut pads, mut buttons) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (n, line) in lines.iter().enumerate() {
            if n > 0 {
                drawn.push('\n');
            }
            let base = drawn.len();
            let shifted = |range: Range<usize>| range.start + base..range.end + base;
            let (start, full) = line.text.line(line.at);
            let shown = if line.whole { full } else { cut(full) };
            let tabs = Tabs::of(shown);
            let runs = line.paint.on(start..start + shown.len());
            spans.extend(runs.map(|(run, ink)| look.paint(shifted(tabs.moved(run)), ink)));
            let shown_marks = line.marks.iter().filter(|mark| mark.start < shown.len());
            marks.extend(shown_marks.map(|mark| {
                let mark = mark.start..mark.end.min(shown.len());
                look.mark(line.line.kind, shifted(tabs.moved(mark)))
            }));
            drawn += &tabs.text;
            pads.extend(tabs.pads.into_iter().map(shifted));
            if shown.len() < full.len()
                && let Some(press) = self.press.clone()
            {
                buttons.push((drawn.len(), self.show_whole(line.line, press).key(line.at.to_string())));
            }
        }
        let mut code = rich(drawn, spans)
            .font(self.font)
            .color(look.fg)
            .text_highlights(marks)
            .selectable(true);
        for pad in pads {
            code = code.uncopied(pad);
        }
        for (at, button) in buttons {
            code = code.inline(at, self.slot(), button);
        }
        code
    }

    /// The place [`Lines::show_whole`] takes in its line.
    fn slot(&self) -> InlineBox {
        InlineBox::new(1.1 * self.font.line_height + self.ch, 0.6 * self.font.line_height)
            .align(InlineAlign::TextCenter)
    }

    /// How tall [`Lines::no_newline`] is where its words have `room`.
    pub fn no_newline_height(&self, room: f32) -> f32 {
        let options = RichLayoutOptions::default().wrap_anywhere();
        measure_with(NO_NEWLINE, &[], self.font, Some(room), options).1
    }

    /// How wide they are where they do not wrap.
    pub fn no_newline_width(&self) -> f32 {
        measure_with(NO_NEWLINE, &[], self.font, None, RichLayoutOptions::default()).0
    }

    /// "No newline at end of file", in the colours of the line above it.
    pub fn no_newline(&self, kind: Kind) -> El {
        let words = text(NO_NEWLINE)
            .font(self.font)
            .color(ui_theme::fade(self.look.fg, 0.6));
        let words = if self.wrap {
            words.wrap_anywhere()
        } else {
            words.nowrap()
        };
        self.beside(self.numbered(kind, None), kind, words)
    }

    fn beside(&self, gutter: El, kind: Kind, code: El) -> El {
        let fill = self.look.tint(kind).map_or(self.look.bg, |tint| tint.line);
        let code = code.key("line").grow(1.0).min_w(0.0).px(self.ch).fill(fill);
        row()
            .w_full()
            .min_h(self.font.line_height)
            .items_stretch()
            .child(gutter)
            .child(code)
    }

    /// `n` lines the other side has and this one does not, `over` more of them above.
    pub fn blank(&self, n: usize, over: usize) -> El {
        let line_height = self.font.line_height;
        let (stripe, height, above) = (self.look.stripe, n as f32 * line_height, over as f32 * line_height);
        let stripes = el()
            .key("line")
            .grow(1.0)
            .clip_rounded(0.0)
            .shape_with(move |[w, h], _| stripes(w, h, above, stripe));
        row()
            .w_full()
            .h(height)
            .items_stretch()
            .a11y_hidden()
            .child(self.gutter(self.look.stripe_gutter))
            .child(stripes)
    }

    /// `data-expand-line`: shows the rest of a line cut at [`MAX_LINE`].
    fn show_whole(&self, line: Line, press: OnPress<S>) -> El {
        let of = self.of;
        let button = row()
            .key("whole")
            .size(1.1 * self.font.line_height, 0.6 * self.font.line_height)
            .center()
            .radius(radius::SM)
            .fill(self.look.fg)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Show full line")
            .hover_group()
            .hover_motion(Anim::INSTANT, Anim::INSTANT)
            .group_opacity(0.75, 1.0)
            .on_press(move |s: &mut S, tx: &mut Tx| press(s, Press::Line(line, of), tx))
            .child(icon(&ELLIPSIS, 0.5 * self.font.line_height).color(self.look.bg));
        row().center().child(button)
    }
}

/// `line` up to the length it is drawn at, without splitting a character.
fn cut(line: &str) -> &str {
    if line.len() <= MAX_LINE {
        return line;
    }
    let mut units = 0;
    let end = line.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > MAX_LINE
    });
    end.map_or(line, |(at, _)| &line[..at])
}

/// Characters text breaks a line at and a browser does not.
const BREAKS: [char; 3] = ['\r', '\u{2028}', '\u{2029}'];

/// A line with room after each tab, since text draws one as a single blank, and
/// with its stray [`BREAKS`] made blanks of the same length.
struct Tabs<'a> {
    text: Cow<'a, str>,
    /// Drawn, never copied.
    pads: Vec<Range<usize>>,
}

impl Tabs<'_> {
    fn of(line: &str) -> Tabs<'_> {
        if !line.contains('\t') && !line.contains(BREAKS) {
            return Tabs {
                text: line.into(),
                pads: Vec::new(),
            };
        }
        let (mut text, mut pads, mut column) = (String::with_capacity(line.len() * 2), Vec::new(), 0);
        for c in line.chars() {
            text.push(match c {
                '\r' => ' ',
                '\u{2028}' | '\u{2029}' => '\u{200b}',
                c => c,
            });
            column += 1;
            if c == '\t' {
                let start = text.len();
                while column % TAB != 0 {
                    text.push(' ');
                    column += 1;
                }
                if text.len() > start {
                    pads.push(start..text.len());
                }
            }
        }
        Tabs {
            text: text.into(),
            pads,
        }
    }

    /// `range` of the line, in the text as drawn. A tab at its end takes its room along.
    fn moved(&self, range: Range<usize>) -> Range<usize> {
        let shift = |at: usize| {
            let mut to = at;
            for pad in &self.pads {
                if pad.start > to {
                    break;
                }
                to += pad.len();
            }
            to
        };
        shift(range.start)..shift(range.end)
    }
}

/// The bar of a deleted line: 2px dashes, stretched to fit the line whole times.
fn dashes(height: f32, line: f32, hue: Color, under: Color) -> Shape {
    let step = line / (line / 2.0).round();
    let count = (height / step).round() as usize;
    (0..count).fold(Shape::new().rect([0.0, 0.0, BAR, height], under), |shape, n| {
        shape.rect([0.0, n as f32 * step, BAR, step / 2.0], hue)
    })
}

/// `repeating-linear-gradient(-45deg, …)` in 8px tiles set 5px in: a 2px stripe
/// of every 8, measured along either edge. `above` is how much of it is already drawn over this.
fn stripes(width: f32, height: f32, above: f32, ink: Color) -> Shape {
    let mut shape = Shape::new();
    let mut at = (6.0 - above).rem_euclid(8.0);
    if at > 7.0 {
        at -= 8.0;
    }
    while at < width + height + 2.0 {
        shape = shape.line(
            [at, 0.0],
            [at - height, height],
            2.0 / 2f32.sqrt(),
            rune::LineCap::Butt,
            ink,
        );
        at += 8.0;
    }
    shape
}

/// Rows in groups, so those off screen are passed over a group at a time.
pub(crate) fn grouped(rows: Vec<El>) -> impl Iterator<Item = El> {
    const GROUP: usize = 64;
    let mut rows = rows.into_iter().peekable();
    let mut at = 0;
    std::iter::from_fn(move || {
        rows.peek()?;
        at += 1;
        Some(col().key(format!("rows-{at}")).children(rows.by_ref().take(GROUP)))
    })
}

/// A frame round code: `overflow-hidden rounded-md border border-border/60`.
pub(crate) fn frame(look: &CodeLook) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .radius(radius::MD)
        .clip_rounded(radius::MD)
        .border(1.0, ui_theme::fade(look.app.c.border, 0.6))
        .padding(1.0)
        .instant_changes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_reaches_the_next_even_column() {
        let tabs = Tabs::of("\ta\tbc\td");
        assert_eq!(tabs.text, "\t a\tbc\t d");
        assert_eq!(tabs.pads, [1..2, 7..8]);
        assert_eq!(tabs.moved(1..2), 2..3);
        assert_eq!(tabs.moved(3..6), 4..8);
        assert_eq!(Tabs::of("ab").text, "ab");
    }

    #[test]
    fn a_stray_line_break_starts_no_line() {
        let line = "a\rb\u{2028}c\u{2029}\r";
        let drawn = Tabs::of(line).text;
        assert_eq!(drawn, "a b\u{200b}c\u{200b} ");
        assert_eq!(drawn.len(), line.len(), "its colours keep their places");
    }

    #[test]
    fn a_long_line_is_cut_between_characters() {
        assert_eq!(cut("short"), "short");
        assert_eq!(cut(&"é".repeat(MAX_LINE)).chars().count(), MAX_LINE);
        let pairs = format!("a{}", "😀".repeat(MAX_LINE));
        assert_eq!(cut(&pairs).encode_utf16().count(), MAX_LINE - 1);
    }

    #[test]
    fn digits_of_a_number() {
        assert_eq!([0, 9, 10, 420].map(digits), [1, 1, 2, 3]);
    }
}
