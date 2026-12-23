//! The transcript's pictures: read off this computer or the web on a thread
//! of their own, shrunk to the size they are drawn at, and held only while
//! the panel is up.

use gpui::{RenderImage, SharedString};
use std::io::{Cursor, Read};
use std::sync::Arc;

/// The box a picture is drawn in, in points: filled and cropped, or fitted whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Fill(u32),
    Fit(u32, u32),
}

/// Loading, read, or not to be read yet.
#[derive(Clone)]
pub enum Picture {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

/// The most a picture on the web may weigh.
const MOST: u64 = 32 << 20;

/// `size` in points on a screen at `scale`. Blocking: never on the UI's thread.
pub fn load(from: &SharedString, size: Size, scale: f32) -> Option<Arc<RenderImage>> {
    let bytes = read(from)?;
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = image::ImageDecoder::orientation(&mut decoder).ok();
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        image.apply_orientation(turned);
    }
    let pixels = |points: u32| (points as f32 * scale).ceil() as u32;
    let small = match size {
        Size::Fill(side) => image.resize_to_fill(pixels(side), pixels(side), image::imageops::FilterType::Triangle),
        // Never made larger here: the screen's own scaling does that for nothing.
        Size::Fit(w, h) if image.width() > pixels(w) || image.height() > pixels(h) => {
            image.resize(pixels(w), pixels(h), image::imageops::FilterType::Triangle)
        }
        Size::Fit(..) => image,
    };
    Some(crate::overlay::render_image(&small.into_rgba8()))
}

/// A picture `w` by `h` fitted whole into the box, small ones grown to it.
pub fn fit(w: f32, h: f32, box_w: f32, box_h: f32) -> (f32, f32) {
    let k = (box_w / w.max(1.)).min(box_h / h.max(1.));
    (w * k, h * k)
}

fn read(from: &str) -> Option<Vec<u8>> {
    if let Some(data) = from.strip_prefix("data:") {
        use base64::Engine;
        let (kind, body) = data.split_once(',')?;
        return kind.ends_with(";base64").then(|| base64::engine::general_purpose::STANDARD.decode(body.trim()).ok()).flatten();
    }
    if from.starts_with("https://") || from.starts_with("http://") {
        return fetch(from);
    }
    let path = std::path::Path::new(from.strip_prefix("file://").unwrap_or(from));
    path.is_absolute().then(|| std::fs::read(path).ok()).flatten()
}

/// Through `curl`, which Windows and nearly every desktop carry, so no HTTP
/// and TLS stack rides in the island for a picture now and then.
fn fetch(url: &str) -> Option<Vec<u8>> {
    let mut curl = std::process::Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        curl.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = curl
        .args(["-fsSLg", "--max-time", "20", "--proto", "=http,https", "--proto-redir", "=http,https", "--", url])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let whole = child.stdout.take()?.take(MOST + 1).read_to_end(&mut bytes).is_ok() && bytes.len() as u64 <= MOST;
    if !whole {
        let _ = child.kill();
    }
    (child.wait().ok()?.success() && whole).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_and_shrunk_to_its_box() {
        let mut png = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(400, 100, image::Rgba([1, 2, 3, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        use base64::Engine;
        let data: SharedString = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.get_ref())).into();
        let size = |s: Size, scale| {
            let image = load(&data, s, scale).unwrap().size(0);
            (image.width.0, image.height.0)
        };
        assert_eq!(size(Size::Fill(44), 2.), (88, 88));
        assert_eq!(size(Size::Fit(200, 120), 1.), (200, 50));
        assert_eq!(size(Size::Fit(500, 500), 1.), (400, 100));
        assert!(load(&"shot.png".into(), Size::Fill(44), 1.).is_none());
        assert!(load(&"data:image/png;base64,AAAA".into(), Size::Fill(44), 1.).is_none());
        assert_eq!(fit(10., 5., 200., 120.), (200., 100.));
    }
}
