//! One row of the screen, drawn as xterm.js's WebGL renderer draws it: its
//! colours, its line styles and their places to the pixel. Measures are xterm.js's (MIT).

use crate::glyphs::{self, Cell};
use crate::metrics::{FONT_SIZE, Metrics};
use crate::theme::{Theme, blend};
use rune::{GridRow, Path, Shape, Span, TextStyle};
use terminal::{CellFlags, RenderedCell, Rgb, TerminalRow, UnderlineKind};

const BOLD: f32 = 700.0;
/// The face's descent in ems: a canvas sets text this far above its foot, in whole pixels.
const DESCENT: f32 = 0.295;
const FAINT: f32 = 0.5;
/// How far the selection shows through a cell with a colour of its own.
const VEIL: f32 = 0x80 as f32 / 255.0;

/// What a row is drawn with.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub theme: &'a Theme,
    pub metrics: Metrics,
    pub cols: usize,
    /// The columns selected on it.
    pub selected: Option<(usize, usize)>,
}

/// Flat pieces of colour, side by side ones made one.
#[derive(Default)]
struct Bars(Vec<(f32, f32, f32, f32, Rgb)>);

impl Bars {
    fn push(&mut self, x: f32, to: f32, y: f32, h: f32, color: Rgb) {
        if to <= x {
            return;
        }
        let beside = self
            .0
            .iter_mut()
            .rev()
            .take(3)
            .find(|b| b.1 == x && (b.2, b.3, b.4) == (y, h, color));
        match beside {
            Some(bar) => bar.1 = to,
            None => self.0.push((x, to, y, h, color)),
        }
    }
}

/// Builds `row`.
pub fn build(row: &TerminalRow, look: Look) -> GridRow {
    let Look {
        theme, metrics, cols, ..
    } = look;
    let selected = |col| look.selected.is_some_and(|(a, b)| (a..b).contains(&col));
    let mut own = vec![None; cols];
    for span in &row.bg_spans {
        let (from, to) = (span.start_col as usize, (span.end_col as usize).min(cols));
        for own in own.iter_mut().take(to).skip(from) {
            *own = span.color;
        }
    }
    let shown: Vec<Option<Rgb>> = (0..cols)
        .map(|col| match (selected(col), own[col]) {
            (false, own) => own,
            (true, None) => Some(theme.selection),
            (true, Some(own)) => Some(blend(own, theme.selection, VEIL)),
        })
        .collect();

    let mut text = String::with_capacity(cols);
    let mut spans: Vec<Span> = Vec::new();
    let mut pinned: Vec<(usize, usize, String, TextStyle, Rgb)> = Vec::new();
    let mut shape = Shape::new();
    let mut bars = Bars::default();
    let mut tails = Vec::new();
    for (col, cell) in row.cells.iter().enumerate().take(cols) {
        let flags = cell.flags;
        let has = |flag| flags.contains(flag);
        let at = text.len();
        if cell.grapheme.is_empty() || cell.width == 0 || has(CellFlags::INVISIBLE) {
            text.push(' ');
            continue;
        }
        let one = cell.grapheme.single_char();
        let custom = one.is_some_and(glyphs::is_custom);
        let fg = ink(cell, one, selected(col), shown[col], theme);
        let under = shown[col].unwrap_or(theme.background);
        decorate(
            cell, col, custom, fg, theme, metrics, under, &mut bars, &mut tails, &mut shape,
        );
        match one {
            Some(c) if custom => {
                let cell = Cell {
                    x: col as f32 * metrics.cell_w,
                    w: metrics.cell_w,
                    h: metrics.cell_h,
                    scale: metrics.scale,
                };
                shape = glyphs::draw(shape, c, cell, FONT_SIZE, fg.to_rune());
                text.push(' ');
            }
            Some(c) if c.is_ascii() => {
                text.push(if c.is_ascii_control() { ' ' } else { c });
                if c != ' ' {
                    ink_span(&mut spans, at, fg, has(CellFlags::BOLD));
                }
            }
            _ => {
                text.push(' ');
                let mut style = metrics.single();
                if has(CellFlags::BOLD) {
                    style.weight = BOLD;
                }
                let width = (cell.width as usize).max(1);
                pinned.push((col, width, row.cell_string(cell), style, fg));
            }
        }
    }
    let m = metrics.scale;
    for (x, to, y, h, color) in bars.0 {
        shape = shape.rect([x / m, y / m, (to - x) / m, h / m], color.to_rune());
    }
    for (tail, bounds, under) in &tails {
        let above = |x, y| depth(tail, x).is_some_and(|deep| y <= deep);
        fill(&mut shape, above, *bounds, *under, metrics.scale);
    }
    let mut line = GridRow::new(text, spans, metrics.style())
        .color(theme.foreground.to_rune())
        .wraps(row.wrapped)
        .byte_order(true);
    for (col, width, text, style, color) in pinned {
        line = line.cell(col as u16, width as u16, text, style, color.to_rune());
    }
    let mut from = 0;
    for run in shown.chunk_by(|a, b| a == b) {
        if let Some(color) = run[0] {
            line = line.fill(from as u16, (from + run.len()) as u16, color.to_rune());
        }
        from += run.len();
    }
    match shape.is_empty() {
        true => line,
        false => line.shape(shape),
    }
}

/// How many cells wide the cursor is on the character it is over.
pub fn cursor_width(row: Option<&TerminalRow>, col: usize) -> usize {
    let cell = row.and_then(|r| r.cells.get(col));
    cell.map_or(1, |c| c.width.max(1)) as usize
}

/// The block cursor's cell: its character in the page's colour on the text's, and no more of it.
pub fn cursor(row: Option<&TerminalRow>, col: usize, theme: &Theme, fill: Rgb, metrics: Metrics) -> GridRow {
    let cell = row.and_then(|r| Some((r, r.cells.get(col)?)));
    let width = cursor_width(row, col);
    let ink = theme.background.to_rune();
    let hidden = cell.is_some_and(|(_, c)| c.flags.contains(CellFlags::WIDE_SPACER_TAIL));
    let line = GridRow::new(" ".repeat(width), Vec::new(), metrics.style()).fill(0, width as u16, fill.to_rune());
    let Some((row, cell)) = cell.filter(|(_, c)| !c.grapheme.is_empty() && !hidden) else {
        return line;
    };
    match cell.grapheme.single_char() {
        Some(' ') => line,
        Some(c) if glyphs::is_custom(c) => {
            let at = Cell {
                x: 0.0,
                w: metrics.cell_w,
                h: metrics.cell_h,
                scale: metrics.scale,
            };
            line.shape(glyphs::draw(Shape::new(), c, at, FONT_SIZE, ink))
        }
        _ => line.cell(0, width as u16, row.cell_string(cell), metrics.single(), ink),
    }
}

fn ink(cell: &RenderedCell, one: Option<char>, selected: bool, under: Option<Rgb>, theme: &Theme) -> Rgb {
    let has = |flag| cell.flags.contains(flag);
    if selected && one.is_some_and(glyphs::is_background) {
        return match has(CellFlags::INVERSE) && cell.fg == theme.background {
            true => theme.selection,
            false => blend(cell.fg, theme.selection, VEIL),
        };
    }
    let fg = match has(CellFlags::BOLD) {
        true => theme.bright(cell.fg),
        false => cell.fg,
    };
    // A selected cell loses its dimness.
    match has(CellFlags::FAINT) && !selected {
        true => blend(under.unwrap_or(theme.background), fg, FAINT),
        false => fg,
    }
}

/// An underline's shape, the box it is cut to, and its colour.
type Tail = (Vec<[f32; 2]>, [f32; 4], Rgb);

/// Italic stays upright, as React's does: Geist Mono has no italic, and the
/// page's `font-synthesis: none` reaches xterm's canvas.
fn ink_span(spans: &mut Vec<Span>, at: usize, color: Rgb, bold: bool) {
    let (color, weight) = (Some(color.to_rune()), bold.then_some(BOLD));
    match spans.last_mut() {
        // Blanks between take no ink, so a run carries on over them.
        Some(s) if (s.color, s.weight) == (color, weight) => {
            s.end = at as u32 + 1;
        }
        _ => {
            let mut span = Span::new(at, at + 1);
            (span.color, span.weight) = (color, weight);
            spans.push(span);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn decorate(
    cell: &RenderedCell,
    col: usize,
    custom: bool,
    fg: Rgb,
    theme: &Theme,
    m: Metrics,
    under: Rgb,
    bars: &mut Bars,
    tails: &mut Vec<Tail>,
    shape: &mut Shape,
) {
    let has = |flag| cell.flags.contains(flag);
    // A program's own link is dashed, whatever line it asked for.
    let style = match has(CellFlags::HYPERLINK) {
        true => UnderlineKind::Dashed,
        false => cell.underline,
    };
    let struck = has(CellFlags::STRIKETHROUGH);
    if style == UnderlineKind::None && !struck && !has(CellFlags::OVERLINE) {
        return;
    }
    let top = if custom { 0.0 } else { m.char_top() };
    let left = col as f32 * m.cell_w;
    let right = left + cell.width as f32 * m.cell_w;
    let line = (FONT_SIZE * m.scale / 15.0).floor().max(1.0);
    if style != UnderlineKind::None {
        let color = match cell.underline_color {
            Some(c) if has(CellFlags::BOLD) => theme.bright(c),
            Some(c) => c,
            None => fg,
        };
        let odd = if line % 2.0 == 1.0 { 0.5 } else { 0.0 };
        // Its middle; the lines below are each a line's width further.
        let y = top + m.char_h - odd;
        underline(style, (left, right), y, line, color, m, bars, shape);
        if let Some(c) = cell.grapheme.single_char().filter(|_| !custom) {
            let bounds = [left, y - line / 2.0, right - left, 2.5 * line];
            let baseline = top + m.char_h - (DESCENT * FONT_SIZE * m.scale).round();
            let tail = tail(c, has(CellFlags::BOLD), left, baseline, m);
            if !tail.is_empty() {
                tails.push((tail, bounds, under));
            }
        }
    }
    if has(CellFlags::OVERLINE) {
        bars.push(left, right, top, line, fg);
    }
    if struck {
        let thick = (FONT_SIZE * m.scale / 10.0).floor().max(1.0);
        let y = top + (m.char_h / 2.0).floor() - 0.5 - thick / 2.0;
        bars.push(left, right, y, thick, fg);
    }
}

/// A cell's underline. `y` is the middle of its first line.
#[allow(clippy::too_many_arguments)]
fn underline(
    style: UnderlineKind,
    (left, right): (f32, f32),
    y: f32,
    line: f32,
    color: Rgb,
    m: Metrics,
    bars: &mut Bars,
    shape: &mut Shape,
) {
    let (top, width) = (y - line / 2.0, m.cell_w);
    let mut bar = |a: f32, b: f32, y: f32| bars.push(a.max(left), b.min(right), y, line, color);
    match style {
        UnderlineKind::None => {}
        UnderlineKind::Single => bar(left, right, top),
        UnderlineKind::Double => {
            bar(left, right, top);
            bar(left, right, top + 2.0 * line);
        }
        UnderlineKind::Dotted => {
            // Counted from the row's start, so the dots run on from cell to cell.
            let mut x = (left / (2.0 * line)).floor() * 2.0 * line;
            while x < right {
                bar(x, x + line, top);
                x += 2.0 * line;
            }
        }
        UnderlineKind::Dashed => {
            let (dash, gap) = ((0.6 * width).floor(), (0.3 * width).floor());
            let mut cell = left;
            while cell < right {
                bar(cell, cell + dash, top);
                bar(cell + dash + gap, cell + width, top);
                cell += width;
            }
        }
        UnderlineKind::Curly => {
            let mut cell = left;
            while cell < right {
                let bounds = [cell, y, width, 2.0 * line];
                let wave = wave(cell, width, y, line, m);
                let near = |x, y| wave.windows(2).any(|s| distance([x, y], s) <= line / 2.0);
                fill(shape, near, bounds, color, m.scale);
                cell += width;
            }
        }
    }
}

/// Colours where `inside` says, within `bounds`, all in device pixels. A pixel
/// partly covered takes that much of the colour, as in a canvas: these are too
/// thin for the edges a shape is given.
fn fill(shape: &mut Shape, inside: impl Fn(f32, f32) -> bool, [x, y, w, h]: [f32; 4], color: Rgb, scale: f32) {
    const STEPS: usize = 8;
    let step = |i: usize| (i as f32 + 0.5) / STEPS as f32;
    for row in y.floor() as i32..(y + h).ceil() as i32 {
        let top = row as f32;
        // A canvas clips by coverage too, on top of the shape's own.
        let shown = (top + 1.0).min(y + h) - top.max(y);
        for col in x.floor() as i32..(x + w).ceil() as i32 {
            let left = col as f32;
            let hits = (0..STEPS * STEPS)
                .filter(|i| inside(left + step(i % STEPS), top + step(i / STEPS)))
                .count();
            let covered = shown * hits as f32 / (STEPS * STEPS) as f32;
            if covered > 0.0 {
                let at = [left, top, 1.0, 1.0].map(|v| v / scale);
                *shape = std::mem::take(shape).rect(at, color.to_rune().alpha(covered));
            }
        }
    }
}

/// How far down the tail of `c` clears a line under it, left to right.
fn tail(c: char, bold: bool, left: f32, baseline: f32, m: Metrics) -> Vec<[f32; 2]> {
    let reach = crate::tails::of(c, bold).iter();
    reach
        .map(|(x, y)| [left + x * m.scale, baseline + y * m.scale])
        .collect()
}

fn depth(tail: &[[f32; 2]], x: f32) -> Option<f32> {
    let on = tail.windows(2).find(|s| (s[0][0]..=s[1][0]).contains(&x))?;
    let t = (x - on[0][0]) / (on[1][0] - on[0][0]);
    Some(on[0][1] + (on[1][1] - on[0][1]) * t)
}

/// The middle of a curly line under one cell, begun and ended half a cell outside it.
fn wave(left: f32, width: f32, y: f32, line: f32, m: Metrics) -> Vec<[f32; 2]> {
    let (middle, half) = (y + line, width / 2.0);
    let (high, low) = match line <= 1.0 {
        true => (y, y + 2.0 * line),
        false => {
            let odd = if line % 2.0 == 1.0 { 0.5 } else { 0.0 };
            let foot = m.char_top() + m.char_h;
            ((foot + line / 2.0).ceil() - odd, (foot - line / 2.0).ceil() - odd)
        }
    };
    let mut path = Path::new().move_to([left - half, middle]);
    for (i, peak) in [high, low, high, low].into_iter().enumerate() {
        let x = left + (i as f32 - 1.0) * half;
        path = path.cubic_to([x, peak], [x + half, peak], [x + half, middle]);
    }
    path.subpaths[0].points.clone()
}

fn distance([x, y]: [f32; 2], ends: &[[f32; 2]]) -> f32 {
    let ([ax, ay], [bx, by]) = (ends[0], ends[1]);
    let (dx, dy) = (bx - ax, by - ay);
    let along = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
    let t = along.clamp(0.0, 1.0);
    (x - ax - t * dx).hypot(y - ay - t * dy)
}
