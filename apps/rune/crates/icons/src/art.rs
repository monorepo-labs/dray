use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rune::{El, Image, ImageCache, ImageLimits, OwnedIcon, SurfaceFit, el, icon, probe_raster};

use crate::Ink;

/// A picture that came as a `data:` URL: an app's icon, a plugin's mark.
#[derive(Clone, Debug)]
pub enum Art {
    Svg(OwnedIcon),
    Raster(Image),
}

/// Pictures held at once, each no bigger than [`SIDE`]. Past it every one is
/// read and drawn afresh.
const HELD: usize = 256;
/// The longest side kept, in pixels: sharp at the 24px a mark is drawn at most.
const SIDE: f32 = 64.0;
/// The longest side read. A small file can name a huge picture, and all of one
/// is unpacked before it is scaled down.
const LARGEST: u32 = 2048;

type Wake = dyn Fn() + Send + Sync;
static WAKE: OnceLock<Box<Wake>> = OnceLock::new();

thread_local! {
    static READ: RefCell<HashMap<String, Option<Art>>> = RefCell::default();
    static CACHE: ImageCache = ImageCache::new(Arc::new(|| {
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }));
}

/// What to do when a picture is ready to draw: have the window draw again. The
/// app says once, at its start. With none said, a picture is waited for, so a
/// snapshot has it.
pub fn on_picture(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// Reads a `data:` URL, once however often it is drawn. `None` for
/// one that can't be read, and for an address: nothing here fetches.
pub fn art(url: &str) -> Option<Art> {
    READ.with_borrow_mut(|read| {
        if let Some(art) = read.get(url) {
            return art.clone();
        }
        if read.len() >= HELD {
            read.clear();
        }
        let art = decode(url);
        if art.is_none() {
            log::warn!("could not read an icon: {}", url.chars().take(48).collect::<String>());
        }
        read.insert(url.to_string(), art.clone());
        art
    })
}

impl Art {
    /// In its own colours, whole, inside `size` square.
    pub fn el(&self, size: f32) -> El {
        self.fitted(size, SurfaceFit::Fit)
    }

    /// As an `<img>` with no `object-fit` draws it: a picture that isn't square
    /// is stretched to be, an SVG keeps its own shape.
    pub fn stretched(&self, size: f32) -> El {
        self.fitted(size, SurfaceFit::Stretch)
    }

    fn fitted(&self, size: f32, fit: SurfaceFit) -> El {
        let slot = el().size(size, size).shrink_by(0.0);
        match self {
            Art::Svg(svg) => slot.child(icon(svg.clone(), size)),
            Art::Raster(image) => slot.pixels_fit(image.pixels(), fit),
        }
    }

    /// Its shape alone, in `ink`: a CSS mask over `currentColor`.
    pub fn stencil(&self, size: f32, ink: impl Into<Ink>) -> El {
        let ink = ink.into();
        let slot = el().size(size, size).shrink_by(0.0);
        match self {
            Art::Svg(svg) => slot.child(ink.on(icon(svg.clone(), size).icon_one_color())),
            Art::Raster(image) => slot
                .pixels_fit(image.pixels(), SurfaceFit::Fit)
                .pixels_tint(ink.at_rest()),
        }
    }
}

fn decode(url: &str) -> Option<Art> {
    let (kind, data) = url.strip_prefix("data:")?.split_once(',')?;
    let mut kind = kind.split(';');
    let mime = kind.next()?.trim();
    let bytes = if kind.any(|p| p.trim().eq_ignore_ascii_case("base64")) {
        STANDARD.decode(data.trim()).ok()?
    } else {
        percent(data)
    };
    if mime.eq_ignore_ascii_case("image/svg+xml") {
        return svg(std::str::from_utf8(&bytes).ok()?).map(Art::Svg);
    }
    raster(bytes).map(Art::Raster)
}

fn percent(data: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut rest = data.as_bytes();
    while let [byte, tail @ ..] = rest {
        let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
        match (byte, hex(tail.first()), hex(tail.get(1))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                rest = &tail[2..];
            }
            _ => {
                out.push(*byte);
                rest = tail;
            }
        }
    }
    out
}

/// An SVG file as an icon Rune draws in full.
fn svg(file: &str) -> Option<OwnedIcon> {
    let start = file.find("<svg")?;
    let (head, body) = file.split_at(start);
    // Illustrator names its namespaces in the DOCTYPE and writes `xmlns="&ns_svg;"`.
    let doctype = head.find("<!DOCTYPE").map_or("", |at| &head[at..]).trim_end();
    let (attributes, end) = tag(body)?;
    let of = |name: &str| attributes.iter().find(|(n, _)| *n == name).map(|(_, value)| *value);
    let mut root = body[..end].trim_end_matches('/').to_string();
    if of("viewBox").is_none() {
        let (w, h) = (length(of("width")?)?, length(of("height")?)?);
        root.push_str(&format!(" viewBox=\"0 0 {w} {h}\""));
    }
    let rest = &body[end..];
    // Rune draws an icon in colour only where it reads a hex fill, and black is
    // SVG's own default. On the root it changes nothing that names another.
    if of("fill").is_none() {
        root.push_str(" fill=\"#000\"");
    } else if !(root.contains("fill=\"#") || rest.contains("fill=\"#")) {
        root = format!("{root}><g fill=\"#000\"></g");
    }
    // An `<img>` has no text colour to take.
    let whole = format!("{doctype}{root}{rest}").replace("currentColor", "#000000");
    let icon = OwnedIcon::svg("art", whole);
    icon.view_box().map(|_| icon)
}

/// What an opening tag's attributes say, and where the `>` closing it is. One
/// inside quotes closes nothing.
fn tag(text: &str) -> Option<(Vec<(&str, &str)>, usize)> {
    let mut found = Vec::new();
    let mut rest = text.trim_start_matches(|c: char| !c.is_whitespace() && c != '>');
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.starts_with('>') {
            return Some((found, text.len() - rest.len()));
        }
        let (name, value) = rest.split_once('=')?;
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, after) = value[1..].split_once(quote)?;
        found.push((name.trim_end(), value));
        rest = after;
    }
}

/// A CSS length in pixels. `None` for a percentage, which is of nothing here.
fn length(value: &str) -> Option<f32> {
    let value = value.trim();
    let unit = value.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+'));
    let number: f32 = value[..value.len() - unit.len()].parse().ok()?;
    let pixels = match unit {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" | "em" | "rem" => 16.0,
        "ex" => 8.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        _ => return None,
    };
    Some(number * pixels)
}

/// Any picture Rune's own decoder reads: PNG, JPEG, WebP, GIF. Only its header
/// is read here; the rest is decoded, and scaled down, on a thread of the cache's.
fn raster(bytes: Vec<u8>) -> Option<Image> {
    let limits = ImageLimits::new().with_max_source_side(LARGEST);
    probe_raster(&bytes, limits).ok()?;
    let image = CACHE.with(|cache| cache.load_scaled_with_limits(bytes, SIDE, 1.0, limits));
    if WAKE.get().is_none() {
        image.wait().ok()?;
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg_url(svg: &str) -> String {
        format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
    }

    fn body(url: &str) -> String {
        match art(url) {
            Some(Art::Svg(icon)) => icon.body().to_string(),
            other => panic!("not an SVG: {other:?}"),
        }
    }

    /// 4 by 2, as `ffmpeg` writes each.
    const JPEG: &str = "data:image/jpeg;base64,/9j/4AAQSkZJRgABAgAAAQABAAD//gAQTGF2YzYwLjMxLjEwMgD/2wBDAAgEBAQEBAUFBQUFBQYGBgYGBgYGBgYGBgYHBwcICAgHBwcGBgcHCAgICAkJCQgICAgJCQoKCgwMCwsODg4RERT/xABMAAEBAAAAAAAAAAAAAAAAAAAABgEBAQAAAAAAAAAAAAAAAAAABgcQAQAAAAAAAAAAAAAAAAAAAAARAQAAAAAAAAAAAAAAAAAAAAD/wAARCAACAAQDASIAAhEAAxEA/9oADAMBAAIRAxEAPwCLAFF/f//Z";
    const WEBP: &str = "data:image/webp;base64,UklGRjwAAABXRUJQVlA4IDAAAADQAQCdASoEAAIAAgA0JaACdLoB+AADsAD+8Oj3/yC5YXXI1/8gP+QH/ID/+PIAAAA=";
    const GIF: &str = "data:image/gif;base64,R0lGODlhBAACAPcfMQAAACQAAEgAAGwAAJAAALQAANgAAPwAAAAkACQkAEgkAGwkAJAkALQkANgkAPwkAABIACRIAEhIAGxIAJBIALRIANhIAPxIAABsACRsAEhsAGxsAJBsALRsANhsAPxsAACQACSQAEiQAGyQAJCQALSQANiQAPyQAAC0ACS0AEi0AGy0AJC0ALS0ANi0APy0AADYACTYAEjYAGzYAJDYALTYANjYAPzYAAD8ACT8AEj8AGz8AJD8ALT8ANj8APz8AAAAVSQAVUgAVWwAVZAAVbQAVdgAVfwAVQAkVSQkVUgkVWwkVZAkVbQkVdgkVfwkVQBIVSRIVUhIVWxIVZBIVbRIVdhIVfxIVQBsVSRsVUhsVWxsVZBsVbRsVdhsVfxsVQCQVSSQVUiQVWyQVZCQVbSQVdiQVfyQVQC0VSS0VUi0VWy0VZC0VbS0Vdi0Vfy0VQDYVSTYVUjYVWzYVZDYVbTYVdjYVfzYVQD8VST8VUj8VWz8VZD8VbT8Vdj8Vfz8VQAAqiQAqkgAqmwAqpAAqrQAqtgAqvwAqgAkqiQkqkgkqmwkqpAkqrQkqtgkqvwkqgBIqiRIqkhIqmxIqpBIqrRIqthIqvxIqgBsqiRsqkhsqmxsqpBsqrRsqthsqvxsqgCQqiSQqkiQqmyQqpCQqrSQqtiQqvyQqgC0qiS0qki0qmy0qpC0qrS0qti0qvy0qgDYqiTYqkjYqmzYqpDYqrTYqtjYqvzYqgD8qiT8qkj8qmz8qpD8qrT8qtj8qvz8qgAA/yQA/0gA/2wA/5AA/7QA/9gA//wA/wAk/yQk/0gk/2wk/5Ak/7Qk/9gk//wk/wBI/yRI/0hI/2xI/5BI/7RI/9hI//xI/wBs/yRs/0hs/2xs/5Bs/7Rs/9hs//xs/wCQ/ySQ/0iQ/2yQ/5CQ/7SQ/9iQ//yQ/wC0/yS0/0i0/2y0/5C0/7S0/9i0//y0/wDY/yTY/0jY/2zY/5DY/7TY/9jY//zY/wD8/yT8/0j8/2z8/5D8/7T8/9j8//z8/yH/C05FVFNDQVBFMi4wAwEAAAAh+QQEBAAfACwAAAAABAACAAAIBwAPCBwoMCAAOw==";

    #[test]
    fn every_kind_of_picture_an_img_shows_is_read() {
        for url in [JPEG, WEBP, GIF] {
            let Some(Art::Raster(image)) = art(url) else {
                panic!("{url}")
            };
            assert_eq!(image.size(), Some([4, 2]), "{url}");
        }
    }

    fn png((width, height): (u32, u32), color: png::ColorType, data: &[u8]) -> String {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.write_header().unwrap().write_image_data(data).unwrap();
        format!("data:image/png;base64,{}", STANDARD.encode(bytes))
    }

    #[test]
    fn an_svg_keeps_its_drawing_and_is_read_once() {
        let url = svg_url(r##"<?xml version="1.0"?><svg viewBox="0 0 8 8"><path fill="#f00" d="M0 0h8v8z"/></svg>"##);
        assert!(body(&url).starts_with("<svg viewBox=\"0 0 8 8\""));
        let (Some(Art::Svg(a)), Some(Art::Svg(b))) = (art(&url), art(&url)) else {
            panic!()
        };
        // Rune keeps a drawing by this id, so a new one each frame would be drawn afresh each frame.
        assert_eq!(a.id(), b.id());
    }

    #[test]
    fn an_svg_with_no_box_takes_its_size_for_one() {
        let url = svg_url(r#"<svg width="24px" height="12"><path d="M0 0h8v8z"/></svg>"#);
        assert!(body(&url).contains(r#"viewBox="0 0 24 12""#));
        let quoted = svg_url("<svg stroke-width='2' width='18pt' height = '1in'><path d='M0 0h8v8z'/></svg>");
        assert!(body(&quoted).contains(r#"viewBox="0 0 24 96""#));
        assert!(art(&svg_url("<svg width='100%' height='100%'><path d='M0 0h8v8z'/></svg>")).is_none());
        assert!(art(&svg_url("<svg><path d=\"M0 0h8v8z\"/></svg>")).is_none());
    }

    #[test]
    fn a_text_coloured_svg_is_black_as_an_img_paints_it() {
        let drawn = body(&svg_url(
            r#"<svg viewBox="0 0 8 8" fill="currentColor"><path d="M0 0h8v8z"/></svg>"#,
        ));
        assert!(!drawn.contains("currentColor") && drawn.contains("fill=\"#"));
        let none = body(&svg_url(
            r#"<svg viewBox="0 0 8 8" fill="none"><path d="M0 0h8v8z" stroke="red"/></svg>"#,
        ));
        assert!(none.contains("fill=\"none\"") && none.contains("fill=\"#"));
    }

    #[test]
    fn an_illustrator_file_keeps_the_names_it_declares() {
        let drawn = body(&svg_url(
            r#"<?xml version="1.0"?><!-- by hand --><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "svg11.dtd" [<!ENTITY ns_svg "http://www.w3.org/2000/svg">]>
            <svg xmlns="&ns_svg;" viewBox="0 0 8 8"><path d="M0 0h8v8z"/></svg>"#,
        ));
        assert!(drawn.starts_with("<!DOCTYPE") && drawn.contains("<!ENTITY ns_svg"));
    }

    #[test]
    fn a_bracket_in_quotes_does_not_end_the_tag() {
        let drawn = body(&svg_url(
            r##"<svg aria-label="a > b, width='3'" width="24" height="12"><path fill="#abc" d="M0 0h8v8z"/></svg>"##,
        ));
        assert!(drawn.contains(r#"a > b, width='3'""#) && drawn.contains(r#"viewBox="0 0 24 12""#));
    }

    #[test]
    fn a_large_picture_is_kept_small_and_a_huge_one_is_not_read() {
        let blank = |side: u32| {
            let data = vec![0; (side * side) as usize];
            art(&png((side, side), png::ColorType::Grayscale, &data))
        };
        let Some(Art::Raster(image)) = blank(2048) else {
            panic!()
        };
        assert_eq!(image.size(), Some([64, 64]));
        assert!(blank(2049).is_none());
    }

    #[test]
    fn an_unescaped_svg_url_is_read_too() {
        let drawn =
            body("data:image/svg+xml,%3Csvg viewBox='0 0 4 4'%3E%3Cpath fill=%22%23abc%22 d='M0 0h4v4z'/%3E%3C/svg%3E");
        assert!(drawn.contains("fill=\"#abc\""), "{drawn}");
    }

    #[test]
    fn a_png_is_read_whatever_its_colours() {
        for (color, data) in [
            (png::ColorType::Rgba, &[1, 2, 3, 4, 5, 6, 7, 8][..]),
            (png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]),
            (png::ColorType::Grayscale, &[1, 2]),
        ] {
            let Some(Art::Raster(image)) = art(&png((2, 1), color, data)) else {
                panic!("{color:?}")
            };
            assert_eq!(image.size(), Some([2, 1]));
        }
    }

    #[test]
    fn what_cannot_be_read_is_nothing() {
        for url in [
            "",
            "https://example.com/a.png",
            "data:image/png;base64,!!",
            "data:image/png;base64,AAAA",
            "data:image/svg+xml;base64,AAAA",
        ] {
            assert!(art(url).is_none(), "{url}");
        }
    }
}
