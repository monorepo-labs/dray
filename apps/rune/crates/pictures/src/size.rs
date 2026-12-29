//! The size of every chat picture ever seen, so one not drawn yet still takes
//! its real place (`lib/pictureSize.ts`).
//!
//! A placeholder of the wrong height moves everything below it when the picture
//! comes. So sizes are kept across launches, and a picture whose size is unknown
//! is asked for it at idle, one at a time, nearest first ([`crate::load`]).

use std::collections::{HashMap, HashSet};

use ui_base::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}

impl Size {
    /// `None` for a size nothing real has.
    pub(crate) fn new(w: u32, h: u32) -> Option<Size> {
        let ok = |n: u32| n > 0 && n < 1_000_000;
        (ok(w) && ok(h)).then_some(Size { w, h })
    }

    /// This size, `scale` as large.
    pub(crate) fn scaled(self, scale: f32) -> Size {
        let px = |n: u32| ((n as f32 * scale).round() as u32).max(1);
        Size {
            w: px(self.w),
            h: px(self.h),
        }
    }

    /// Bytes its pixels take once decoded.
    pub(crate) fn pixels(self) -> usize {
        self.w as usize * self.h as usize * 4
    }
}

/// The room a copy is drawn in, in points: how many of its pixels it needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room {
    /// Every one, for a caller that can't say.
    Whole,
    /// Scaled down to fit this width and height.
    Within(f32, f32),
    /// Cropped to fill a square this wide.
    Square(f32),
    /// Scaled down to fit this much of the window, as a viewer does.
    Window(f32),
}

/// What the window draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    /// Its pixels to a point, the reader's zoom included.
    pub density: f32,
    pub window: (f32, f32),
}

/// Pixels held for each one drawn. A picture seldom starts at a whole pixel, and
/// one with no more than it is drawn at goes soft for it.
const AMPLE: f32 = 1.5;

impl Room {
    /// The part of `size` it needs, 1 at most.
    pub(crate) fn scale(self, size: Size, seen: Seen) -> f32 {
        let (w, h) = (size.w as f32, size.h as f32);
        let within = |max_w: f32, max_h: f32| (max_w / w).min(max_h / h);
        let points = match self {
            Room::Whole => return 1.0,
            Room::Within(max_w, max_h) => within(max_w, max_h),
            Room::Square(side) => side / w.min(h),
            Room::Window(share) => within(seen.window.0 * share, seen.window.1 * share),
        };
        match points * seen.density * AMPLE {
            scale if scale > 0.0 => scale.min(1.0),
            _ => 1.0,
        }
    }
}

/// The key sizes are kept under, the React app's.
pub(crate) const STORE_KEY: &str = "dray.pictureSizes";
/// Pictures remembered. A row is a path and two numbers, so a few thousand is
/// well under 200KB.
const SIZES_CAP: usize = 3000;

/// Every size known, and the pictures waiting to be asked for theirs.
#[derive(Default)]
pub struct Sizes {
    /// With when each was last noted, which is what the cap drops by.
    known: HashMap<String, (Size, u64)>,
    clock: u64,
    /// Pictures of no known size, with how far each is from the view.
    jobs: HashMap<String, f32>,
    /// Asked once this launch and answered nothing, so a broken file is asked once.
    unanswered: HashSet<String>,
}

impl Sizes {
    /// What an earlier launch saved. A row it cannot read is skipped.
    pub fn load(saved: Option<&Value>) -> Sizes {
        let mut sizes = Sizes::default();
        for row in saved.and_then(Value::as_array).into_iter().flatten() {
            let n = |i: usize| row[i].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
            if let Some(key) = row[0].as_str() {
                sizes.note(key, n(1), n(2));
            }
        }
        sizes
    }

    /// Oldest first, for the next launch.
    pub fn save(&self) -> Value {
        let mut rows: Vec<_> = self.known.iter().collect();
        rows.sort_by_key(|(_, (_, at))| *at);
        json!(rows.iter().map(|(k, (s, _))| json!([k, s.w, s.h])).collect::<Vec<_>>())
    }

    /// The size `key` last drew at.
    pub fn known(&self, key: &str) -> Option<Size> {
        self.known.get(key).map(|(size, _)| *size)
    }

    /// Records `key`'s size. True where that is news.
    pub fn note(&mut self, key: &str, w: u32, h: u32) -> bool {
        let Some(size) = Size::new(w, h) else { return false };
        self.clock += 1;
        self.jobs.remove(key);
        let old = self.known.insert(key.into(), (size, self.clock));
        if self.known.len() > SIZES_CAP {
            let oldest = self.known.iter().min_by_key(|(_, (_, at))| *at);
            if let Some(oldest) = oldest.map(|(key, _)| key.clone()) {
                self.known.remove(&oldest);
            }
        }
        old.is_none_or(|(old, _)| old != size)
    }

    /// Queues `key` to be asked its size, or moves it in the queue: `distance`
    /// is how far it is from the view.
    pub fn learn(&mut self, key: &str, distance: f32) {
        if self.known(key).is_none() && !self.unanswered.contains(key) {
            self.jobs.insert(key.into(), distance);
        }
    }

    /// Nothing shows `key` any more, so its size can wait.
    pub fn cancel(&mut self, key: &str) {
        self.jobs.remove(key);
    }

    /// Every waiting picture's distance as it is now.
    pub fn measure(&mut self, distance: impl Fn(&str) -> f32) {
        for (key, at) in &mut self.jobs {
            *at = distance(key);
        }
    }

    /// Takes the nearest picture waiting.
    pub fn next(&mut self) -> Option<String> {
        let nearest = self.jobs.iter().min_by(|a, b| a.1.total_cmp(b.1).then(a.0.cmp(b.0)));
        let key = nearest?.0.clone();
        self.jobs.remove(&key);
        Some(key)
    }

    /// `key` was asked and nothing could say.
    pub fn no_answer(&mut self, key: &str) {
        self.unanswered.insert(key.into());
    }
}

/// Width and height from the start of a PNG, JPEG, GIF or WebP file, or `None`
/// where the bytes are none of those or end before the size does.
pub fn header_size(b: &[u8]) -> Option<Size> {
    let be16 = |i: usize| u32::from(u16::from_be_bytes([b[i], b[i + 1]]));
    let be32 = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let le16 = |i: usize| u32::from(u16::from_le_bytes([b[i], b[i + 1]]));
    let le24 = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], 0]);

    if b.len() >= 24 && b.starts_with(b"\x89PNG") && &b[12..16] == b"IHDR" {
        return Size::new(be32(16), be32(20));
    }
    if b.len() >= 10 && (b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return Size::new(le16(6), le16(8));
    }
    if b.len() >= 30 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        return match &b[12..16] {
            b"VP8 " => Size::new(le16(26) & 0x3fff, le16(28) & 0x3fff),
            b"VP8L" => {
                let bits = u32::from_le_bytes([b[21], b[22], b[23], b[24]]);
                Size::new((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
            }
            b"VP8X" => Size::new(le24(24) + 1, le24(27) + 1),
            _ => None,
        };
    }
    if b.len() >= 4 && b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xff {
                return None;
            }
            let marker = b[i + 1];
            if marker == 0xff {
                i += 1;
                continue;
            }
            // SOF0–SOF15 carry the frame size; C4, C8 and CC are other tables.
            if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                return Size::new(be16(i + 7), be16(i + 5));
            }
            i += 2 + be16(i + 2) as usize;
        }
    }
    None
}

#[cfg(test)]
#[path = "tests/size.rs"]
mod tests;
