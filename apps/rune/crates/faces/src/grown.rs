//! A body as it breathes, in a picture of its own that is drawn again for each step.
//!
//! Scaling the element would do, but Rune goes over every element in the window for each
//! frame of that. A picture of the same size it swaps alone. The body is drawn as Rune
//! would have: a bilinear sample of the same raster, in the same colour space.

use std::cell::{Cell, RefCell};

use rune::Pixels;

/// The furthest an edge may be from where it belongs, in device pixels. No 8-bit colour
/// changes by more than one for it.
const NEAR: f32 = 1.0 / 256.0;

/// The room kept on each side to grow into, of the body's own width: some bodies fill
/// theirs, and the deepest breath takes one 5.25% past it.
const ROOM: f32 = 0.0525;

pub(crate) struct Grown {
    /// The body's own picture, and what it is made of: colours times their alpha.
    body: Pixels,
    texels: Vec<[f32; 4]>,
    px: usize,
    /// Its room on each side, in pixels.
    room: usize,
    shown: Pixels,
    scale: Cell<f32>,
    /// The bytes shown before, to be written over.
    spare: RefCell<Vec<u8>>,
}

impl Grown {
    /// `body`, a square one. None while it holds nothing.
    pub fn new(body: &Pixels) -> Option<Grown> {
        let (w, h, bytes) = body.to_rgba()?;
        if w == 0 || w != h {
            return None;
        }
        let own = w as usize;
        // One more for what a sample at the very edge takes in.
        let room = (own as f32 * ROOM).ceil() as usize + 1;
        let px = own + 2 * room;
        let (mut texels, mut shown) = (vec![[0.0; 4]; px * px], vec![0; px * px * 4]);
        for (y, line) in bytes.chunks_exact(own * 4).enumerate() {
            let at = (y + room) * px + room;
            shown[at * 4..][..own * 4].copy_from_slice(line);
            for (to, t) in texels[at..].iter_mut().zip(line.as_chunks::<4>().0) {
                let [r, g, b, a] = [0, 1, 2, 3].map(|i| f32::from(t[i]));
                *to = [r * a / 255.0, g * a / 255.0, b * a / 255.0, a];
            }
        }
        Some(Grown {
            body: body.clone(),
            texels,
            px,
            room,
            shown: Pixels::from_rgba(px as u32, px as u32, shown),
            scale: Cell::new(1.0),
            spare: RefCell::default(),
        })
    }

    pub fn is_of(&self, body: &Pixels) -> bool {
        self.body.signature() == body.signature()
    }

    /// The picture, and how far past the body it reaches on each side, in body widths.
    pub fn picture(&self) -> (&Pixels, f32) {
        (&self.shown, self.room as f32 / (self.px - 2 * self.room) as f32)
    }

    /// Draws it `scale` times its size about its middle.
    pub fn grow(&self, scale: f32) {
        let off = (scale - self.scale.get()).abs() * self.px as f32 / 2.0;
        if off == 0.0 || (off < NEAR && scale != 1.0) {
            return;
        }
        self.scale.set(scale);
        let mut out = self.spare.take();
        self.sample(scale, &mut out);
        let side = self.px as u32;
        self.spare.replace(self.shown.replace(side, side, out));
    }

    fn sample(&self, scale: f32, out: &mut Vec<u8>) {
        let (n, last) = (self.px, self.px as f32 - 1.0);
        let middle = n as f32 / 2.0;
        // Both ways alike: which two texels each pixel falls between, and how far along.
        let steps: Vec<(usize, usize, f32)> = (0..n)
            .map(|i| {
                let at = ((i as f32 + 0.5 - middle) / scale + middle - 0.5).clamp(0.0, last);
                let low = at as usize;
                (low, (low + 1).min(n - 1), at - low as f32)
            })
            .collect();
        let mix = |a: [f32; 4], b: [f32; 4], t: f32| -> [f32; 4] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
        let mut row = vec![[0.0; 4]; n];
        out.clear();
        out.reserve(n * n * 4);
        for &(above, below, down) in &steps {
            let (above, below) = (&self.texels[above * n..][..n], &self.texels[below * n..][..n]);
            for ((to, a), b) in row.iter_mut().zip(above).zip(below) {
                *to = mix(*a, *b, down);
            }
            for &(left, right, along) in &steps {
                let [r, g, b, a] = mix(row[left], row[right], along);
                let whole = if a > 0.0 { 255.0 / a } else { 0.0 };
                out.extend([r * whole, g * whole, b * whole, a].map(|v| (v + 0.5) as u8));
            }
        }
    }
}

#[cfg(test)]
#[path = "grown_tests.rs"]
mod tests;
