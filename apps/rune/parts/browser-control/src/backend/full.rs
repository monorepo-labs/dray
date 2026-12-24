//! A picture of the whole page, taken a screenful at a time.
//!
//! Chromium's own (`captureBeyondViewport`) needs a surface that can grow. A page
//! with no window has its frame's size and no more, and answers the first
//! screenful over and over. Laying it out as tall as it is would do, but anything
//! sized by the screen, a hero at `100vh` say, would grow with it.

use std::io::Cursor;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::{automation, post};
use ui_base::pages::Reply;

/// As tall as Chromium's own goes before it repeats itself.
const TALLEST: f64 = 16_384.0;
const ONE_SHOT: Duration = Duration::from_secs(10);

/// Moves the page itself rather than scrolling it, so a fixed header is in the
/// picture once. The scrollbar stays, or the last screenful is laid out wider.
const OPEN: &str = "(() => {
  const e = document.documentElement, was = { style: e.getAttribute('style'), x: scrollX, y: scrollY };
  const set = (k, v) => e.style.setProperty(k, v, 'important');
  if (innerWidth > e.clientWidth) set('overflow-y', 'scroll');
  set('scroll-behavior', 'auto'); set('transition', 'none'); set('transform', 'translateY(0px)');
  scrollTo(0, 0);
  return was;
})()";

const SIZE: &str = "(() => {
  const e = document.documentElement;
  return { width: e.scrollWidth, height: e.scrollHeight, view: innerHeight };
})()";

/// Resolves once the page has painted there, or could not in a while.
fn move_to(y: f64) -> String {
    format!(
        "new Promise((done) => {{
          document.documentElement.style.setProperty('transform', 'translateY(-{y}px)', 'important');
          requestAnimationFrame(() => requestAnimationFrame(() => done(true)));
          setTimeout(() => done(true), 200);
        }})"
    )
}

/// Leaves alone a page that has navigated since.
fn close(was: &Value) -> String {
    format!(
        "((was) => {{
          const e = document.documentElement;
          if (e.style.getPropertyPriority('transform') !== 'important') return;
          was.style === null ? e.removeAttribute('style') : e.setAttribute('style', was.style);
          scrollTo({{ left: was.x, top: was.y, behavior: 'instant' }});
        }})({was})"
    )
}

pub async fn capture(id: i32) -> Reply {
    let was = automation::eval(id, OPEN).await?;
    let taken = strips(id).await;
    let _ = automation::eval(id, &close(&was)).await;
    let taken = taken?;
    let png = tokio::task::spawn_blocking(move || join(&taken))
        .await
        .map_err(|e| e.to_string())??;
    Ok(json!({ "data": STANDARD.encode(png) }))
}

/// Each screenful's PNG and where on the page it starts, with the page's size
/// and the screen's height. All in the page's own pixels, which zoom makes
/// larger than the picture's.
struct Strips {
    width: f64,
    height: f64,
    view: f64,
    strips: Vec<(f64, Vec<u8>)>,
}

async fn strips(id: i32) -> Result<Strips, String> {
    // A page just laid out at a new size says the old one until it has painted.
    shoot(id).await?;
    let size = automation::eval(id, SIZE).await?;
    let side = |name: &str| size[name].as_f64().filter(|n| *n >= 1.0).ok_or("the page has no size");
    let (width, height, view) = (side("width")?, side("height")?.min(TALLEST), side("view")?);
    let mut strips = Vec::new();
    for y in starts(height, view) {
        automation::eval(id, &move_to(y)).await?;
        strips.push((y, shoot(id).await?));
    }
    Ok(Strips {
        width,
        height,
        view,
        strips,
    })
}

/// What the page shows now, as a PNG.
async fn shoot(id: i32) -> Result<Vec<u8>, String> {
    let (tx, rx) = oneshot::channel();
    let params = json!({ "format": "png" });
    post(move |pages| {
        pages.cdp(
            id,
            "Page.captureScreenshot",
            params,
            Box::new(|reply| drop(tx.send(reply))),
        )
    });
    let shot = match tokio::time::timeout(ONE_SHOT, rx).await {
        Ok(Ok(reply)) => reply?,
        Ok(Err(_)) => return Err("the tab closed before answering".into()),
        Err(_) => return Err("the page did not paint".into()),
    };
    let data = shot["data"].as_str().ok_or("no image came back")?;
    STANDARD.decode(data).map_err(|e| format!("bad image data: {e}"))
}

/// Where each screenful starts. The last ends with the page, over the one before.
fn starts(height: f64, view: f64) -> Vec<f64> {
    let view = view.max(1.0);
    let count = (height / view).ceil().max(1.0) as u32;
    (0..count)
        .map(|i| (f64::from(i) * view).min((height - view).max(0.0)))
        .collect()
}

fn join(taken: &Strips) -> Result<Vec<u8>, String> {
    let mut whole: Option<(png::ColorType, usize, usize, usize, Vec<u8>)> = None;
    for (y, strip) in &taken.strips {
        let mut decoder = png::Decoder::new(Cursor::new(strip));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut pixels = vec![0; reader.output_buffer_size().ok_or("the picture is too large")?];
        let frame = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
        let scale = f64::from(frame.height) / taken.view;
        let (color, out_w, out_h, row, out) = whole.get_or_insert_with(|| {
            let w = ((taken.width * scale).round() as usize).clamp(1, frame.width as usize);
            let h = ((taken.height * scale).round() as usize).max(1);
            let row = w * frame.color_type.samples();
            (frame.color_type, w, h, row, vec![0; row * h])
        });
        if *color != frame.color_type || *out_w > frame.width as usize {
            return Err("the page changed size mid-capture".into());
        }
        let top = (y * scale).round() as usize;
        let rows = pixels.chunks_exact(frame.line_size).take(out_h.saturating_sub(top));
        for (i, line) in rows.enumerate() {
            let at = (top + i) * *row;
            out[at..at + *row].copy_from_slice(&line[..*row]);
        }
    }
    let (color, w, h, _, out) = whole.ok_or("no image came back")?;
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&out).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `rows` of grey, one number each, `w` wide.
    fn strip(w: usize, rows: &[u8]) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, w as u32, rows.len() as u32);
        encoder.set_color(png::ColorType::Rgb);
        let pixels: Vec<u8> = rows.iter().flat_map(|r| vec![*r; w * 3]).collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        png
    }

    fn rows(png: &[u8]) -> (u32, Vec<u8>) {
        let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        (
            frame.width,
            pixels.chunks_exact(frame.line_size).map(|r| r[0]).collect(),
        )
    }

    #[test]
    fn the_last_screenful_ends_with_the_page() {
        assert_eq!(starts(2364.0, 852.0), [0.0, 852.0, 1512.0]);
        assert_eq!(starts(852.0, 852.0), [0.0]);
        assert_eq!(starts(100.0, 852.0), [0.0]);
    }

    /// Joins strips of a screen `view` tall into a page of `width` and `height`.
    fn joined(strips: Vec<(f64, Vec<u8>)>, view: f64, width: f64, height: f64) -> (u32, Vec<u8>) {
        rows(
            &join(&Strips {
                width,
                height,
                view,
                strips,
            })
            .unwrap(),
        )
    }

    #[test]
    fn screenfuls_join_into_one_page_without_its_scrollbar() {
        let strips = vec![(0.0, strip(5, &[1, 2, 3])), (2.0, strip(5, &[3, 4, 5]))];
        assert_eq!(joined(strips, 3.0, 4.0, 5.0), (4, vec![1, 2, 3, 4, 5]));
    }

    #[test]
    fn a_zoomed_page_is_joined_at_the_pictures_own_pixels() {
        let strips = vec![(0.0, strip(4, &[1, 2, 3, 4])), (1.0, strip(4, &[3, 4, 5, 6]))];
        assert_eq!(joined(strips, 2.0, 2.0, 3.0), (4, vec![1, 2, 3, 4, 5, 6]));
    }

    #[test]
    fn a_page_shorter_than_the_screen_is_cut_to_itself() {
        assert_eq!(
            joined(vec![(0.0, strip(2, &[1, 2, 3]))], 3.0, 2.0, 2.0),
            (2, vec![1, 2])
        );
    }
}
