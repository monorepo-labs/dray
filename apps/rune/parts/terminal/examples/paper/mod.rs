//! A plain emulator for snapshots alone, on `vt100`: it draws a screen and takes
//! no keys, so the pane's own states can be seen without the real one.

use std::rc::Rc;

use part_terminal::{Colours, Engine, Say};
use rune::{Color, El, GridRow, KeyEvent, Span, TextStyle, Tx, el, grid};

const SIZE: f32 = 12.0;
/// What xterm draws at 12px and a line height of 1.2.
const CELL: (f32, f32) = (7.0, 19.0);

struct Paper(vt100::Parser);

pub fn make(_: Say) -> Box<dyn Engine> {
    Box::new(Paper(vt100::Parser::new(24, 80, 0)))
}

impl Engine for Paper {
    fn feed(&mut self, data: &str, _: bool, parsed: Box<dyn FnOnce() + Send>) {
        self.0.process(data.as_bytes());
        parsed();
    }

    fn reset(&mut self) {
        let (rows, cols) = self.0.screen().size();
        self.0 = vt100::Parser::new(rows, cols, 0);
    }

    fn fit(&mut self, width: f32, height: f32) -> (u16, u16) {
        let size = ((height / CELL.1) as u16, ((width - 14.0) / CELL.0) as u16);
        self.0.screen_mut().set_size(size.0, size.1);
        size
    }

    fn key(&mut self, _: &KeyEvent, _: &mut Tx) -> bool {
        false
    }

    fn draw(&self, colours: &Colours, _: bool) -> El {
        let screen = self.0.screen();
        let (rows, cols) = screen.size();
        let row = |r| {
            let (mut text, mut spans, mut fills) = (String::new(), Vec::new(), Vec::new());
            for c in 0..cols {
                let Some(cell) = screen.cell(r, c) else { continue };
                let start = text.len();
                text += if cell.has_contents() { cell.contents() } else { " " };
                let mut ink = colour(cell.fgcolor(), colours).unwrap_or(colours.foreground);
                if cell.dim() {
                    ink = ink.alpha(0.5);
                }
                spans.push(Span::new(start, text.len()).color(ink));
                fills.extend(colour(cell.bgcolor(), colours).map(|f| (c, f)));
            }
            let style = TextStyle {
                line_height: CELL.1,
                tracking: -0.2,
                ..TextStyle::new(SIZE, 400.0).mono()
            };
            let line = GridRow::new(text, spans, style);
            Rc::new(
                fills
                    .into_iter()
                    .fold(line, |line, (c, fill)| line.fill(c, c + 1, fill)),
            )
        };
        let (at, col) = screen.cursor_position();
        el().child(
            grid(cols, CELL.0, CELL.1, (0..rows).map(row).collect())
                .grid_caret(col, at)
                .grid_caret_color(colours.cursor),
        )
    }
}

fn colour(c: vt100::Color, colours: &Colours) -> Option<Color> {
    match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(i) => colours.ansi.get(i as usize).copied(),
        vt100::Color::Rgb(r, g, b) => Some(Color::srgb(u32::from_be_bytes([0, r, g, b]))),
    }
}
