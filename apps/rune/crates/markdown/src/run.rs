//! One paragraph's worth of inline text, gathered node by node and drawn as a
//! single Rune text, so it wraps, selects and copies as one.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use rune::text::{RichLayoutOptions, advance, measure_inline_with, measure_lines_styled};
use rune::{
    Align, Color, El, InlineAlign, InlineBox, Link, LinkPaint, Span, SpanBox, TextDecoration, TextStyle, Tx, rich,
};
use ui_base::App;
use ui_theme::Theme;

/// How the text about to be added is drawn: what CSS would have it inherit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub color: Color,
    pub weight: f32,
    pub size: f32,
    pub mono: bool,
    /// Leaning letters. Geist has no italic of its own, so its upright ones are slanted.
    /// Never code.
    pub slant: bool,
    pub struck: bool,
    pub under: bool,
    pub code: bool,
    /// Points the baseline is raised.
    pub lift: f32,
    /// A URL written out, which breaks wherever the line ends.
    pub breaks: bool,
    /// White space stays as it was typed (`whitespace-pre-wrap`).
    pub keeps: bool,
    pub align: Align,
}

impl Ink {
    /// Plain text in `font`.
    pub fn new(font: TextStyle, color: Color) -> Ink {
        Ink {
            color,
            weight: font.weight,
            size: font.size,
            mono: false,
            slant: false,
            struck: false,
            under: false,
            code: false,
            lift: 0.0,
            breaks: false,
            keeps: false,
            align: Align::Start,
        }
    }
}

impl Hash for Ink {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let c = self.color;
        [c.r, c.g, c.b, c.a, self.weight, self.size, self.lift]
            .map(f32::to_bits)
            .hash(state);
        (self.mono, self.slant, self.struck, self.under).hash(state);
        (self.code, self.breaks, self.keeps).hash(state);
        std::mem::discriminant(&self.align).hash(state);
    }
}

/// A place in the text something other than text stands.
struct Slot {
    at: usize,
    room: InlineBox,
    child: El,
}

/// The gathered text and everything said about ranges of it.
#[derive(Default)]
pub struct Run {
    text: String,
    spans: Vec<Span>,
    boxes: Vec<(Range<usize>, SpanBox)>,
    lines: Vec<TextDecoration>,
    lifts: Vec<(Range<usize>, f32)>,
    links: Vec<Link>,
    /// Drawn in place of what was written, which a copy still gets.
    faces: Vec<(Range<usize>, String)>,
    uncopied: Vec<Range<usize>>,
    slots: Vec<Slot>,
    /// The line ends in something seen, so a space after it counts.
    inked: bool,
    /// What was said about each stretch, hashed.
    said: Vec<(Range<usize>, u64)>,
    /// More of its paragraph stands in a text of its own under it.
    goes_on: bool,
}

const ZERO_WIDTH: char = '\u{200b}';
/// Nothing seen, and no place for a line to end.
pub const JOINER: char = '\u{2060}';
/// A space no line breaks at.
const SPACE: &str = "\u{a0}";

impl Run {
    pub fn is_empty(&self) -> bool {
        self.text.trim_end_matches([' ', ZERO_WIDTH]).is_empty() && self.slots.is_empty()
    }

    /// Where the next text goes.
    pub fn at(&self) -> usize {
        self.text.len()
    }

    /// Adds `text`, its white space collapsed as a page's is unless `ink` keeps it.
    pub fn push(&mut self, text: &str, ink: &Ink) {
        let start = self.at();
        for c in text.chars() {
            if !ink.keeps && matches!(c, ' ' | '\n' | '\t' | '\r' | '\u{c}') {
                if std::mem::take(&mut self.inked) {
                    self.text.push(' ');
                }
                continue;
            }
            self.inked = true;
            self.text.push(c);
            if ink.breaks {
                self.text.push(ZERO_WIDTH);
                self.uncopied
                    .push(self.text.len() - ZERO_WIDTH.len_utf8()..self.text.len());
            }
        }
        self.dress(start..self.at(), ink);
    }

    /// Adds `text` exactly, drawn but never copied: a list's marker.
    pub fn mark(&mut self, text: &str, ink: &Ink) {
        let start = self.at();
        self.text.push_str(text);
        self.uncopied.push(start..self.at());
        self.inked = false;
        self.dress(start..self.at(), ink);
    }

    /// A new line, wanted by the author.
    pub fn line_break(&mut self) {
        self.trim();
        self.inked = false;
        self.text.push('\n');
    }

    /// Drops the space at the end, and one line break: a page draws no line
    /// after a `<br>` with nothing behind it.
    fn finish(&mut self) {
        self.trim();
        let end = self.text.len();
        if self.text.ends_with('\n') && end > 1 && self.slots.last().is_none_or(|s| s.at < end) {
            self.text.pop();
        }
    }

    fn trim(&mut self) {
        let kept = self.text.trim_end_matches(' ').len();
        if self.slots.last().is_none_or(|s| s.at <= kept) {
            self.text.truncate(kept);
        }
    }

    fn dress(&mut self, range: Range<usize>, ink: &Ink) {
        if range.is_empty() {
            return;
        }
        self.says(range.clone(), ink);
        let mut span = Span::new(range.start, range.end)
            .weight(ink.weight)
            .size(ink.size)
            .color(ink.color);
        if ink.mono {
            span = span.mono();
        }
        span.italic = ink.slant && !ink.mono;
        self.spans.push(span);
        if ink.lift != 0.0 {
            self.lifts.push((range.clone(), ink.lift));
        }
        if ink.struck {
            self.lines
                .push(TextDecoration::strikethrough(range.clone()).color(ink.color));
        }
        if ink.under {
            self.lines.push(TextDecoration::underline(range).color(ink.color));
        }
    }

    /// Puts `chip` round everything since `start`: inline code's fill.
    pub fn boxed(&mut self, start: usize, chip: SpanBox) {
        if start < self.at() {
            self.says(start..self.at(), ("chip", chip.pad_left().to_bits()));
            self.boxes.push((start..self.at(), chip));
        }
    }

    /// The bare text, for a caller that says its own font and colour.
    pub fn plain(self) -> El {
        let text = rune::text(self.text).wrap_anywhere().selectable(true);
        self.uncopied.into_iter().fold(text, |e, range| e.uncopied(range))
    }

    /// Underlines everything since `start` in `color`.
    pub fn underline(&mut self, start: usize, color: Color) {
        let c = [color.r, color.g, color.b, color.a].map(f32::to_bits);
        self.says(start..self.at(), ("line", c));
        // CSS counts its 2px from the baseline, Rune from the font's own line.
        let line = TextDecoration::underline(start..self.at()).color(color).offset(0.5);
        self.lines.push(line);
    }

    /// Makes everything since `start` pressable, and underlines it as `line` says.
    pub fn link(&mut self, start: usize, id: String, help: Option<String>, line: Underline) {
        let range = start..self.at();
        if range.is_empty() {
            return;
        }
        self.says(
            range.clone(),
            ("link", &id, &help, matches!(line, Underline::OnHover(_))),
        );
        let mut link = Link::new(range.clone(), id);
        if let Some(help) = help {
            link = link.help(help);
        }
        match line {
            Underline::Always(color) => self.underline(start, color),
            Underline::OnHover(color) => link = link.hover(LinkPaint::new().underline(color)),
            Underline::Never => {}
        }
        self.links.push(link);
    }

    /// Draws `face` where the text since `start` stands. A copy gets the text.
    pub fn face(&mut self, start: usize, face: String) {
        if start < self.at() {
            self.says(start..self.at(), ("face", &face));
            self.faces.push((start..self.at(), face));
        }
    }

    /// Stands `child` in the line, `size` points of it.
    pub fn slot(&mut self, size: (f32, f32), align: InlineAlign, child: El) {
        self.slots.push(Slot {
            at: self.at(),
            room: InlineBox::new(size.0, size.1).align(align),
            child: child.w(size.0).h(size.1),
        });
        self.inked = true;
    }

    /// Stands a list's marker at the start, where white space still counts for nothing.
    pub fn bullet(&mut self, size: (f32, f32), child: El) {
        self.slot(size, InlineAlign::Baseline, child);
        // Rune puts a chip's room ahead of a slot at the same byte, which moved the
        // marker of an item that opens with code.
        let start = self.at();
        self.text.push(JOINER);
        self.uncopied.push(start..self.at());
        self.inked = false;
    }

    fn drawn(&self) -> (String, Vec<Span>) {
        // What is measured is what is drawn, so each face goes in for its text.
        let mut text = self.text.clone();
        let mut spans = self.spans.clone();
        for (range, face) in self.faces.iter().rev() {
            text.replace_range(range.clone(), face);
        }
        for span in &mut spans {
            (span.start, span.end) = (
                self.faced(span.start as usize) as u32,
                self.faced(span.end as usize) as u32,
            );
        }
        (text, spans)
    }

    /// Where byte `at` is once every face stands in for its text.
    fn faced(&self, at: usize) -> usize {
        self.faces.iter().rev().fold(at, |at, (range, face)| match at {
            at if at <= range.start => at,
            at if at >= range.end => at - range.len() + face.len(),
            _ => range.start + face.len(),
        })
    }

    /// The byte of the text that [`Run::faced`] takes to `at`. A place inside a
    /// face is where it starts.
    fn unfaced(&self, at: usize) -> usize {
        // How much longer the text drawn so far is than what it stands for.
        let mut grown = 0isize;
        for (range, face) in &self.faces {
            let start = range.start.strict_add_signed(grown);
            if at <= start {
                break;
            }
            if at < start + face.len() {
                return range.start;
            }
            grown += face.len() as isize - range.len() as isize;
        }
        at.strict_add_signed(-grown)
    }

    /// What stands in the line beside its text: the slots, and the room inline code
    /// keeps at its ends, which measuring knows no other way to be told of.
    fn rooms(&self) -> Vec<(usize, InlineBox)> {
        let room = |width: f32| InlineBox::new(width, 1.0).align(InlineAlign::Baseline);
        let chips = self.boxes.iter().flat_map(|(range, chip)| {
            let ends = [(range.start, chip.pad_left()), (range.end, chip.pad_right())];
            ends.map(|(at, pad)| (self.faced(at), room(pad)))
        });
        let slots = self.slots.iter().map(|s| (self.faced(s.at), s.room));
        let mut all: Vec<_> = slots.chain(chips).collect();
        all.sort_by_key(|(at, _)| *at);
        all
    }

    fn says(&mut self, range: Range<usize>, what: impl Hash) {
        let mut hash = DefaultHasher::new();
        what.hash(&mut hash);
        self.said.push((range, hash.finish()));
    }

    /// Everything the text in `range` is drawn from.
    pub fn stamp(&self, range: Range<usize>, hash: &mut impl Hasher) {
        self.text[range.clone()].hash(hash);
        for (said, what) in &self.said {
            if said.start < range.end && range.start < said.end {
                let from = said.start.max(range.start) - range.start;
                (from, said.end.min(range.end) - range.start, what).hash(hash);
            }
        }
    }

    /// Whether it can be set in several texts: nothing but words stands in it.
    pub fn may_cut(&self) -> bool {
        self.slots.is_empty()
    }

    /// `at`, or the start of the character it is inside.
    pub fn floor(&self, at: usize) -> usize {
        self.text.floor_char_boundary(at)
    }

    /// Whether the line before `at` ends there because its author said so.
    pub fn breaks_at(&self, at: usize) -> bool {
        self.text[..at].ends_with('\n')
    }

    /// Whether a new text can start at `at`. A face stands whole; code and a link
    /// come apart only with `anyway`.
    pub fn parts_at(&self, at: usize, anyway: bool) -> bool {
        let inside = |r: &Range<usize>| r.start < at && at < r.end;
        let whole = self.boxes.iter().any(|(r, _)| inside(r))
            || self.links.iter().any(|l| inside(&(l.start as usize..l.end as usize)));
        (anyway || !whole) && !self.faces.iter().any(|(r, _)| inside(r))
    }

    /// Where each line of the text in `range` starts, wrapped at `width`.
    pub fn lines(&self, range: Range<usize>, font: TextStyle, width: f32) -> Vec<usize> {
        // Code keeps room at its ends that lines aren't measured with, so a space
        // as wide stands for it, which no line breaks at.
        let space = advance(SPACE, TextStyle { size: 100.0, ..font }) / 100.0;
        let mut marks: Vec<(usize, usize, Option<&str>, f32)> = Vec::new();
        for (r, chip) in &self.boxes {
            marks.push((r.start, r.start, None, chip.pad_left()));
            marks.push((r.end, r.end, None, chip.pad_right()));
        }
        marks.extend(
            self.faces
                .iter()
                .map(|(r, face)| (r.start, r.end, Some(face.as_str()), 0.0)),
        );
        marks.retain(|(from, to, ..)| range.start <= *from && *to <= range.end);
        marks.sort_by_key(|m| (m.0, m.1));

        let (mut text, mut spans) = (String::new(), Vec::new());
        // Where each stretch of the text measured starts, there and here.
        let mut from: Vec<(usize, usize, bool)> = Vec::new();
        let mut at = range.start;
        let mut words = |text: &mut String, spans: &mut Vec<Span>, at: usize, to: usize| {
            if at >= to {
                return;
            }
            let (start, end) = (text.len(), text.len() + to - at);
            from.push((start, at, true));
            text.push_str(&self.text[at..to]);
            let first = self.spans.partition_point(|s| s.end as usize <= at);
            for s in self.spans[first..].iter().take_while(|s| (s.start as usize) < to) {
                spans.push(Span {
                    start: ((s.start as usize).max(at) - at + start) as u32,
                    end: ((s.end as usize).min(to) - at + start).min(end) as u32,
                    ..*s
                });
            }
        };
        let mut stood = Vec::new();
        for (start, end, face, pad) in marks {
            if start < at {
                continue;
            }
            words(&mut text, &mut spans, at, start);
            at = end;
            let here = text.len();
            stood.push((here, start, false));
            match face {
                Some(face) => {
                    text.push_str(face);
                    let ink = self
                        .spans
                        .iter()
                        .find(|s| s.start as usize <= start && start < s.end as usize);
                    spans.extend(ink.map(|s| Span {
                        start: here as u32,
                        end: text.len() as u32,
                        ..*s
                    }));
                }
                None if space > 0.0 && pad > 0.0 => {
                    text.push_str(SPACE);
                    spans.push(Span::new(here, text.len()).size(pad / space));
                }
                None => {}
            }
        }
        words(&mut text, &mut spans, at, range.end);
        from.extend(stood);
        from.sort_by_key(|f| (f.0, f.1));

        let options = RichLayoutOptions::default().wrap_anywhere();
        let lines = measure_lines_styled(&text, &spans, font, Some(width), options);
        let back = |line: usize| {
            let (there, here, words) = from[from.partition_point(|f| f.0 <= line).max(1) - 1];
            if words { here + line - there } else { here }
        };
        lines
            .into_iter()
            .filter(|_| !from.is_empty())
            .map(|(r, _)| back(r.start))
            .collect()
    }

    /// The run in as many texts as `cuts` part it into, in order, and whether each
    /// ends where its author wanted a new line.
    pub fn cut(mut self, cuts: &[usize]) -> Vec<(Run, bool)> {
        let mut out = Vec::with_capacity(cuts.len() + 1);
        for (i, at) in cuts.iter().enumerate().rev() {
            let mut rest = self.split_off(*at);
            rest.goes_on = i + 1 < cuts.len();
            let ends = rest.goes_on && rest.breaks_off();
            out.push((rest, ends));
        }
        self.goes_on = !cuts.is_empty();
        let ends = self.goes_on && self.breaks_off();
        out.push((self, ends));
        out.reverse();
        out
    }

    /// Drops the new line it ends in, which its own text ending says, and leaves
    /// a mark of it for a copy.
    fn breaks_off(&mut self) -> bool {
        let ends = self.text.ends_with('\n');
        if ends {
            // Not `pop`: what was said about the new line would reach into the mark.
            let end = self.at() - 1;
            self.split_off(end);
            self.text.push(JOINER);
            self.uncopied.push(end..self.at());
        }
        ends
    }

    fn split_off(&mut self, at: usize) -> Run {
        fn part<T: Clone>(
            all: &mut Vec<T>,
            at: usize,
            range: impl Fn(&mut T) -> (usize, usize),
            put: impl Fn(&mut T, usize, usize),
        ) -> Vec<T> {
            let mut rest = Vec::new();
            all.retain_mut(|one| {
                let (start, end) = range(one);
                if end > at {
                    let mut over = one.clone();
                    put(&mut over, start.max(at) - at, end - at);
                    rest.push(over);
                    put(one, start, at.max(start));
                }
                start < at
            });
            rest
        }
        let ranged = |r: &Range<usize>| (r.start, r.end);
        Run {
            text: self.text.split_off(at),
            spans: part(
                &mut self.spans,
                at,
                |s| (s.start as usize, s.end as usize),
                |s, a, b| {
                    (s.start, s.end) = (a as u32, b as u32);
                },
            ),
            boxes: part(&mut self.boxes, at, |b| ranged(&b.0), |x, a, b| x.0 = a..b),
            lines: part(
                &mut self.lines,
                at,
                |l| ranged(&l.range()),
                |l, a, b| *l = l.with_range(a..b),
            ),
            lifts: part(&mut self.lifts, at, |l| ranged(&l.0), |x, a, b| x.0 = a..b),
            links: part(
                &mut self.links,
                at,
                |l| (l.start as usize, l.end as usize),
                |l, a, b| {
                    (l.start, l.end) = (a as u32, b as u32);
                },
            ),
            faces: part(&mut self.faces, at, |f| ranged(&f.0), |x, a, b| x.0 = a..b),
            uncopied: part(&mut self.uncopied, at, |r| ranged(r), |r, a, b| *r = a..b),
            said: part(&mut self.said, at, |s| ranged(&s.0), |x, a, b| x.0 = a..b),
            inked: self.inked,
            ..Run::default()
        }
    }

    /// The width its longest line would take unwrapped.
    pub fn natural_width(&self, font: TextStyle) -> f32 {
        let (text, spans) = self.drawn();
        measure_inline_with(&text, &spans, &self.rooms(), font, None, RichLayoutOptions::default()).0
    }

    /// How tall it is, wrapped at `width`.
    pub fn height(&self, font: TextStyle, width: f32) -> f32 {
        let (text, spans) = self.drawn();
        let options = RichLayoutOptions::default().wrap_anywhere();
        measure_inline_with(&text, &spans, &self.rooms(), font, Some(width), options).1
    }

    /// The text cut to `lines` lines at `width`, as CSS's `line-clamp` cuts it:
    /// "…" after all of the last line, and not where the next word would run out
    /// of room, which is where Rune puts its own. A copy still gets every word.
    pub fn build_clamped(mut self, font: TextStyle, color: Color, (lines, width): (usize, f32), look: &Theme) -> El {
        self.finish();
        if let Some(at) = self.clamp_at(font, lines, width) {
            self.hide(at);
        }
        self.build(font, color, Align::Start, look).max_lines(lines)
    }

    /// Where the words past the last line start. `None` where they all fit, and
    /// past a slot or a chip, whose room a line is not measured with.
    fn clamp_at(&self, font: TextStyle, lines: usize, width: f32) -> Option<usize> {
        let (text, spans) = self.drawn();
        let options = RichLayoutOptions::default().wrap_anywhere();
        let all = measure_lines_styled(&text, &spans, font, Some(width), options);
        let last = all.get(..lines).filter(|_| all.len() > lines)?.last()?.0.clone();
        if self.rooms().first().is_some_and(|(at, _)| *at <= last.end) {
            return None;
        }
        let mut end = last.end;
        let fits = |end: usize| {
            let line = format!("{}…", &text[last.start..end]);
            let here = spans
                .iter()
                .filter(|s| (s.start as usize) < end && s.end as usize > last.start);
            let here = here.map(|s| Span {
                start: (s.start as usize).saturating_sub(last.start) as u32,
                end: (s.end as usize).min(end) as u32 - last.start as u32,
                ..*s
            });
            let here: Vec<_> = here.collect();
            measure_inline_with(&line, &here, &[], font, None, options).0 <= width
        };
        while end > last.start && !fits(end) {
            end = text[..end].char_indices().last()?.0;
        }
        Some(self.unfaced(end))
    }

    /// Draws "…" for everything from `at` on, in the text's own colour.
    fn hide(&mut self, at: usize) {
        let end = self.text.len();
        self.spans.retain_mut(|s| {
            s.end = s.end.min(at as u32);
            s.start < s.end
        });
        self.links.retain_mut(|l| {
            l.end = l.end.min(at as u32);
            l.start < l.end
        });
        self.lines.retain(|l| l.range().start < at);
        for line in &mut self.lines {
            let range = line.range();
            *line = line.with_range(range.start..range.end.min(at));
        }
        self.lifts.retain(|(range, _)| range.end <= at);
        self.boxes.retain(|(range, _)| range.end <= at);
        self.slots.retain(|s| s.at < at);
        self.faces.retain(|(range, _)| range.end <= at);
        self.faces.push((at..end, "…".into()));
    }

    /// How a selection shows over words in `ink`, on a bubble that has a colour of
    /// its own, where the page's is lost.
    pub fn selected_on(ink: Color) -> Color {
        ink.alpha(0.3)
    }

    /// The text as an element, with whatever its links do still to be said.
    pub fn build(mut self, font: TextStyle, color: Color, align: Align, look: &Theme) -> El {
        if !self.goes_on {
            self.finish();
        }
        let end = self.text.len();
        self.spans.retain_mut(|s| {
            s.end = s.end.min(end as u32);
            s.start < s.end
        });
        let cut = |r: &Range<usize>| r.start..r.end.min(end);
        let chips = self
            .boxes
            .iter()
            .map(|(r, _)| self.faced(r.start)..self.faced(r.end.min(end)));
        let chips: Vec<_> = chips.collect();
        let mut e = rich(self.text, self.spans)
            .font(font)
            .color(color)
            .align(align)
            .wrap_anywhere()
            .selectable(true)
            .link_menu(false)
            .selection_color(look.c.primary.alpha(0.25))
            .span_boxes(self.boxes.iter().map(|(r, b)| (cut(r), *b)))
            .span_baseline_offsets(self.lifts.iter().map(|(r, l)| (cut(r), *l)))
            .text_decorations(self.lines.into_iter().map(|l| {
                let range = l.range();
                l.with_range(cut(&range))
            }));
        for range in self.uncopied {
            e = e.uncopied(cut(&range));
        }
        for (range, face) in self.faces {
            e = e.replace_range(range, face);
        }
        for mut link in self.links {
            link.end = link.end.min(end as u32);
            if link.start < link.end {
                e = e.link(link);
            }
        }
        for slot in self.slots {
            e = e.inline(slot.at.min(end), slot.room, slot.child);
        }
        if chips.is_empty() {
            return e;
        }
        e.on_double_press(move |_: &mut App, tx: &mut Tx| select_chip(&chips, tx))
    }
}

/// A double click in inline code takes all of it, since a path or a command cut
/// at its first mark is never what was wanted.
fn select_chip(chips: &[Range<usize>], tx: &mut Tx) {
    let Some([word]) = tx.text_selection().map(|s| s.texts()) else {
        return;
    };
    let (path, range) = (word.path().to_string(), word.range());
    if let Some(chip) = chips.iter().find(|c| c.start <= range.start && range.start < c.end) {
        tx.select_text(path, chip.clone());
    }
}

/// When a link shows its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Underline {
    Always(Color),
    OnHover(Color),
    Never,
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
