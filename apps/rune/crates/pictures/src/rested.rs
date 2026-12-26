//! What stands in for a recording whose player was let go: the frame it was on,
//! at the size it is drawn. A player holds its frame at up to 1,920 px, decoded,
//! for as long as it lives.
//!
//! Kept as a JPEG, since a Retina player's frame is 4 MB even at the size it is
//! drawn, beside a copy small enough to keep decoded: that one is there in the
//! first frame of a scroll back, and the JPEG a moment later.

use std::sync::Arc;

use rune::native_surface::{
    ByteFrame, ColorGamut, Format, Orient, Transfer, gamut_to_linear_srgb, linear, matrix_kr_kb,
};
use rune::{El, Image, Pixels, Player, SurfaceFit, Thumbnails, VideoFrame, el, encode_jpeg_rgb8};
use ui_base::App;

use crate::load::{background, decoder};

/// The longest side of the copy kept decoded, and of a still that needs no other.
const SMALL: u32 = 200;
const QUALITY: u8 = 88;

/// The frame a player was let go on.
#[derive(Clone)]
pub struct Rested {
    small: Pixels,
    file: Option<Arc<[u8]>>,
    whole: Option<Image>,
}

impl Rested {
    /// `e` with it drawn over the whole of it, its corners rounded as `e`'s are. The small copy stays under the
    /// other, which draws nothing till it is on the graphics card.
    pub fn on(&self, e: El, fit: SurfaceFit, corner: f32) -> El {
        let whole = self.whole.as_ref().filter(|image| image.is_ready());
        let layer = |pixels: &Pixels| {
            let over = el().absolute(0.0, 0.0).w_full().h_full().radius(corner);
            over.pixels_fit(pixels, fit)
        };
        e.child(layer(&self.small))
            .children(whole.map(|image| layer(image.pixels())))
    }

    /// Decodes it whole, for one coming back on screen.
    pub fn wake(&mut self, app: &mut App) {
        if self.whole.is_none()
            && let Some(file) = &self.file
        {
            self.whole = Some(decoder(app).load(file.clone()));
        }
    }

    /// Lets go of what [`Rested::wake`] decoded.
    pub fn sleep(&mut self) {
        self.whole = None;
    }

    /// Bytes it holds.
    pub fn bytes(&self) -> usize {
        let (w, h) = self.small.size();
        let whole = self.whole.as_ref().map_or(0, Image::decoded_bytes);
        (w * h * 4) as usize + self.file.as_ref().map_or(0, |f| f.len()) + whole
    }

    /// One of `size` pixels of no recording, for a test that decodes none.
    pub fn blank((w, h): (u32, u32)) -> Rested {
        rested(w, h, &vec![128; (w * h * 3) as usize])
    }
}

/// Whether `player` has a frame to show.
pub fn has_frame(player: &Player) -> bool {
    player.surface().latest_video_frame().is_some()
}

/// Hands `then` the frame `player` is on at `size` pixels, or nothing where it
/// has none that can be read: off the UI's thread, so keep the player till then.
pub fn rest(
    app: &mut App,
    player: &Player,
    size: (u32, u32),
    then: impl FnOnce(&mut App, Option<Rested>) + Send + 'static,
) {
    let work = still_of(player, size);
    background(app, work, move |app, still, _| {
        then(app, still.map(|(w, h, rgb)| rested(w, h, &rgb)));
    });
}

type Rgb = (u32, u32, Vec<u8>);

/// Reads the frame `player` is on at `size` pixels, when called.
pub(crate) fn still_of(player: &Player, size: (u32, u32)) -> impl FnOnce() -> Option<Rgb> + Send + 'static {
    let frame = player.surface().latest_video_frame();
    let (source, at) = (player.source().clone(), player.time());
    move || {
        let frame = frame?;
        if let Some(rgb) = shrink(&frame, size) {
            return Some(rgb);
        }
        // One it played is the graphics card's alone. On Linux Rune reads no other.
        if cfg!(target_os = "linux") {
            return None;
        }
        drop(frame);
        let frames = Thumbnails::request(source).at(at).max_size(size.0.max(size.1)).start();
        frames.wait();
        let frame = frames.frame(0).filter(|f| f.is_ready())?;
        let gamut = frame.gamut();
        frame.pixels().with_rgba(|w, h, rgba| {
            let mut rgb: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            toned(&mut rgb, Transfer::Srgb, gamut);
            (w, h, rgb)
        })
    }
}

pub(crate) fn pixels((w, h, rgb): &Rgb) -> Pixels {
    let rgba = rgb.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]);
    Pixels::from_rgba(*w, *h, rgba.collect())
}

fn rested(w: u32, h: u32, rgb: &[u8]) -> Rested {
    let long = w.max(h);
    if long <= SMALL {
        return Rested {
            small: pixels(&(w, h, rgb.to_vec())),
            file: None,
            whole: None,
        };
    }
    let side = |n: u32| (n * SMALL / long).max(1);
    let (sw, sh) = (side(w), side(h));
    Rested {
        small: pixels(&(sw, sh, boxes(rgb, w as usize * 3, 3, (w, h), (sw, sh)))),
        file: encode_jpeg_rgb8(w, h, rgb, QUALITY).ok().map(Into::into),
        whole: None,
    }
}

/// `frame` at `size` pixels, never larger than it is. `None` for one whose bytes
/// are the graphics card's, that lies on its side, or that is no plain 8 bit.
fn shrink(frame: &VideoFrame, size: (u32, u32)) -> Option<Rgb> {
    let view = frame.as_strided_bytes()?;
    let of @ ByteFrame {
        width,
        height,
        format,
        color,
        planes,
    } = view.frame;
    if frame.orient() != Orient::UP || matches!(color.transfer, Transfer::Pq | Transfer::Hlg) {
        return None;
    }
    let from = (*width, *height);
    let to = (size.0.clamp(1, from.0), size.1.clamp(1, from.1));
    let first = |channels| boxes(&planes[0], view.stride_bytes, channels, from, to);
    let mut rgb = match format {
        Format::Bgra | Format::Bgrx => packed(&first(4), [2, 1, 0]),
        Format::Rgbx => packed(&first(4), [0, 1, 2]),
        Format::Nv12Video | Format::Nv12Full => {
            let half = (from.0.div_ceil(2), from.1.div_ceil(2));
            let tint = boxes(&planes[1], half.0 as usize * 2, 2, half, to);
            unmixed(&first(1), &tint, of)
        }
        _ => return None,
    };
    toned(&mut rgb, color.transfer, color.gamut);
    Some((to.0, to.1, rgb))
}

/// Averages `src`, of `from` pixels and `stride` bytes a row, down to `to`.
/// Where `to` is the larger way across, a pixel stands for its neighbours.
fn boxes(src: &[u8], stride: usize, channels: usize, from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let span = |i: usize, from: u32, to: u32| {
        let at = |i: usize| i * from as usize / to as usize;
        at(i)..at(i + 1).max(at(i) + 1)
    };
    let columns: Vec<_> = (0..to.0 as usize).map(|x| span(x, from.0, to.0)).collect();
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * channels);
    let mut sums = vec![0u32; to.0 as usize * channels];
    for y in 0..to.1 as usize {
        sums.fill(0);
        let rows = span(y, from.1, to.1);
        for row in rows.clone() {
            let row = src.get(row * stride..).unwrap_or_default();
            for (sums, column) in sums.chunks_exact_mut(channels).zip(&columns) {
                let run = row.get(column.start * channels..column.end * channels);
                for pixel in run.unwrap_or_default().chunks_exact(channels) {
                    for (sum, value) in sums.iter_mut().zip(pixel) {
                        *sum += u32::from(*value);
                    }
                }
            }
        }
        for (sums, column) in sums.chunks_exact(channels).zip(&columns) {
            let count = (rows.len() * column.len()) as u32;
            out.extend(sums.iter().map(|sum| ((sum + count / 2) / count) as u8));
        }
    }
    out
}

fn packed(src: &[u8], order: [usize; 3]) -> Vec<u8> {
    src.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| order.map(|i| p[i]))
        .collect()
}

/// Brightness and tint back to colours, as the shader that draws the player does.
fn unmixed(bright: &[u8], tint: &[u8], of: &ByteFrame) -> Vec<u8> {
    let (kr, kb) = matrix_kr_kb(of.color.matrix);
    let (black, white, swing) = match of.format {
        Format::Nv12Video => (16.0, 219.0, 224.0),
        _ => (0.0, 255.0, 255.0),
    };
    let pixels = bright.iter().zip(tint.as_chunks::<2>().0);
    let colours = pixels.flat_map(|(y, [u, v])| {
        let y = (f32::from(*y) - black) / white;
        let (u, v) = ((f32::from(*u) - 128.0) / swing, (f32::from(*v) - 128.0) / swing);
        let (r, b) = (y + 2.0 * (1.0 - kr) * v, y + 2.0 * (1.0 - kb) * u);
        let g = (y - kr * r - kb * b) / (1.0 - kr - kb);
        [r, g, b].map(|c| (c * 255.0).round() as u8)
    });
    colours.collect()
}

/// To sRGB, which is what a JPEG with no profile is, or a still would be of
/// another shade than the player that follows it.
fn toned(rgb: &mut [u8], transfer: Transfer, gamut: ColorGamut) {
    let encoded = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        let x = if x <= 0.003_130_8 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (x * 255.0).round() as u8
    };
    if gamut == ColorGamut::Srgb {
        if transfer != Transfer::Srgb {
            let table: [u8; 256] = std::array::from_fn(|i| encoded(linear(i as f32 / 255.0, transfer)));
            rgb.iter_mut().for_each(|c| *c = table[usize::from(*c)]);
        }
        return;
    }
    let table: [f32; 256] = std::array::from_fn(|i| linear(i as f32 / 255.0, transfer));
    for pixel in rgb.as_chunks_mut::<3>().0 {
        *pixel = gamut_to_linear_srgb(pixel.map(|c| table[usize::from(c)]), gamut).map(encoded);
    }
}

#[cfg(test)]
#[path = "tests/rested.rs"]
mod tests;
