//! The cell, measured as xterm.js's WebGL renderer measures it: in whole device
//! pixels, so glyphs land on the pixel grid.

use std::sync::atomic::{AtomicU32, Ordering};

use rune::{Family, TextStyle};

pub const FONT_SIZE: f32 = 12.0;
/// By name and not `Family::Mono`, which would centre a stranger's glyph in its
/// cells: a canvas starts it at the left.
const FACES: Family = Family::Named("\"Geist Mono\", ui-monospace, monospace");
const LINE_HEIGHT: f32 = 1.2;
/// The width a canvas gives a character of Geist Mono at 12px, and its ascent and descent.
const CHAR: (f32, f32) = (7.2, 16.0);
/// `FitAddon` leaves the scrollbar this much.
pub const SCROLLBAR: f32 = 14.0;

static SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

/// Tells every terminal how many device pixels a point is, before one is fitted.
pub fn set_scale(scale: f32) {
    SCALE.store(scale.to_bits(), Ordering::Relaxed);
}

pub(crate) fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// A cell in device pixels at `scale` of them a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub scale: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    /// The face's own height, less than the cell's.
    pub char_h: f32,
}

/// Rows and columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
}

impl Metrics {
    pub fn new(scale: f32) -> Metrics {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let char_h = (CHAR.1 * scale).ceil();
        Metrics {
            scale,
            cell_w: (CHAR.0 * scale).floor().max(1.0),
            cell_h: (char_h * LINE_HEIGHT).floor(),
            char_h,
        }
    }

    /// Above the face in its cell.
    pub fn char_top(&self) -> f32 {
        ((self.cell_h - self.char_h) / 2.0).round()
    }

    /// A cell's width in points.
    pub fn w(&self) -> f32 {
        self.cell_w / self.scale
    }

    /// A cell's height in points.
    pub fn h(&self) -> f32 {
        self.cell_h / self.scale
    }

    /// The grid a box this size holds, or `None` for a box with no size.
    pub fn fit(&self, width: f32, height: f32) -> Option<Size> {
        if width < 1.0 || height < 1.0 {
            return None;
        }
        let cols = ((width.floor() - SCROLLBAR) / self.w()).floor().max(2.0);
        let rows = (height.floor() / self.h()).floor().max(1.0);
        Some(Size {
            rows: rows as u16,
            cols: cols as u16,
        })
    }

    /// The type a run of cells is set in, its letters one cell apart.
    pub fn style(&self) -> TextStyle {
        TextStyle {
            tracking: self.w() - CHAR.0,
            family: Family::Mono,
            ..self.single()
        }
    }

    /// The type of a character set in a cell of its own.
    pub fn single(&self) -> TextStyle {
        let mut style = TextStyle::new(FONT_SIZE, 400.0).lh(self.h());
        style.family = FACES;
        style.features = "'calt' 0, 'liga' 0";
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_whole_pixels() {
        let at = |scale| {
            let m = Metrics::new(scale);
            (m.cell_w, m.cell_h, m.char_h, m.char_top())
        };
        assert_eq!(at(1.0), (7.0, 19.0, 16.0, 2.0));
        assert_eq!(at(2.0), (14.0, 38.0, 32.0, 3.0));
        assert_eq!(at(1.5), (10.0, 28.0, 24.0, 2.0));
        assert_eq!(at(0.0), at(1.0));
    }

    #[test]
    fn the_grid_fills_its_box_less_the_scrollbar() {
        let m = Metrics::new(1.0);
        assert_eq!(m.fit(574.9, 456.0), Some(Size { rows: 24, cols: 80 }));
        assert_eq!(m.fit(573.0, 455.9), Some(Size { rows: 23, cols: 79 }));
        assert_eq!(m.fit(5.0, 5.0), Some(Size { rows: 1, cols: 2 }));
        assert_eq!(m.fit(0.0, 400.0), None);
        assert_eq!(m.fit(400.0, 0.0), None);
    }
}
