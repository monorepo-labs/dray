//! A picture of the whole page, taken a screenful at a time.
//!
//! Chromium's own (`captureBeyondViewport`) needs a surface that can grow. A page
//! with no window has its frame's size and no more, and answers the first
//! screenful over and over. Laying it out as tall as it is would do, but anything
//! sized by the screen, a hero at `100vh` say, would grow with it.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use tokio::sync::oneshot;
use ui_base::pages::Reply;

use super::{automation, held, post};

/// What the joined picture may hold, or a page both long and wide takes gigabytes.
const MOST_PIXELS: f64 = 100_000_000.0;
const ONE_SHOT: Duration = Duration::from_secs(10);
/// Of the 30s `automation.rs` waits: the rest is to put the page back and join
/// the picture.
const LIMIT: Duration = Duration::from_secs(20);
const NAVIGATED: &str = "the page navigated mid-capture";

type Out = (u64, oneshot::Sender<()>);

/// The capture out on each tab, by its number.
static STOPS: LazyLock<Mutex<HashMap<i32, Out>>> = LazyLock::new(Default::default);

/// The page, the part of it a screenful shows, and the screen with its
/// scrollbars. Asked before the page is moved: that lays fixed elements out
/// against it, and a closed drawer beside the screen would count as page.
const SIZE: &str = "(() => {
  const e = document.documentElement, view = document.scrollingElement ?? e;
  return {
    width: e.scrollWidth, height: e.scrollHeight, screen: innerHeight,
    across: Math.min(view.clientWidth, innerWidth), down: Math.min(view.clientHeight, innerHeight),
  };
})()";

/// Moves the page itself rather than scrolling it, so a fixed header is in the
/// picture once. The scrollbars stay as they were: one going lays the
/// last screenful out wider, and a drawer beside the page would bring one.
///
/// The way back is kept on the document: a new one has none and is never
/// touched, and one kept for Back has undone itself on its way out. It is by
/// property, and only those still as set here: a page may change its own style
/// meanwhile, and may forbid the `style` attribute.
const OPEN: &str = "((id) => {
  const e = document.documentElement, key = Symbol.for('dray.full');
  e[key]?.close();
  const bare = [e, document.body].filter((on) => on?.getAttribute('style') === null), x = scrollX, y = scrollY;
  const view = document.scrollingElement ?? e, was = [];
  const wide = innerWidth > view.clientWidth, tall = innerHeight > view.clientHeight;
  const set = (on, k, v) => {
    let kept = was.find((w) => w.on === on && w.k === k);
    if (!kept) was.push(kept = { on, k, v: on.style.getPropertyValue(k), p: on.style.getPropertyPriority(k) });
    on.style.setProperty(k, v, 'important');
    kept.set = on.style.getPropertyValue(k);
  };
  // The window scrolls as the body says where the root says nothing. Said on the
  // root, the body would become a scroller of its own.
  const says = (on) => on && getComputedStyle(on).overflow !== 'visible';
  const bars = !says(e) && says(document.body) ? document.body : e;
  set(bars, 'overflow-y', wide ? 'scroll' : 'hidden');
  set(bars, 'overflow-x', tall ? 'scroll' : 'hidden');
  set(e, 'scroll-behavior', 'auto'); set(e, 'transition-property', 'none');
  // How far a right-to-left page runs off to the left.
  scrollTo(-1e6, 0);
  const left = scrollX;
  scrollTo(0, 0);
  const close = () => {
    delete e[key];
    removeEventListener('pagehide', close);
    for (const { on, k, v, p, set } of was) {
      if (on.style.getPropertyValue(k) !== set || on.style.getPropertyPriority(k) !== 'important') continue;
      v ? on.style.setProperty(k, v, p) : on.style.removeProperty(k);
    }
    // Read first, or Chromium leaves an empty attribute behind.
    for (const on of bare) if (on.getAttribute('style') === '') on.removeAttribute('style');
    scrollTo({ left: x, top: y, behavior: 'instant' });
  };
  e[key] = { id, close, move: (x, y) => set(e, 'transform', `translate(${-left - x}px, ${-y}px)`) };
  addEventListener('pagehide', close);
  return true;
})";

/// Puts the page back, and answers whether it was still the one opened.
const CLOSE: &str = "((id) => {
  const mark = document.documentElement[Symbol.for('dray.full')];
  if (mark?.id !== id) return false;
  mark.close();
  return true;
})";

/// Resolves once the page has painted there, or could not in a while. `false`
/// on a page that is not the one opened, left as it is.
const MOVE: &str = "((id, x, y) => new Promise((done) => {
  const mark = document.documentElement[Symbol.for('dray.full')];
  if (mark?.id !== id) return done(false);
  mark.move(x, y);
  requestAnimationFrame(() => requestAnimationFrame(() => done(true)));
  setTimeout(() => done(true), 200);
}))";

/// One capture, stopped when whoever asked for it has been answered.
pub struct Shot {
    tab: i32,
    id: u64,
    stopped: oneshot::Receiver<()>,
}

/// Starts one. Before the task that runs it, or a navigation in between would
/// find nothing to [`stop`].
pub fn begin(tab: i32) -> Shot {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (stop, stopped) = oneshot::channel();
    held(&STOPS).insert(tab, (id, stop));
    Shot { tab, id, stopped }
}

/// Ends the capture out on `tab`.
pub fn stop(tab: i32) {
    held(&STOPS).remove(&tab);
}

pub async fn capture(shot: Shot) -> Reply {
    let Shot { tab, id, stopped } = shot;
    let taken = tokio::select! {
        biased;
        _ = stopped => Err(NAVIGATED.into()),
        taken = strips(tab, id) => taken,
        _ = tokio::time::sleep(LIMIT) => Err("the page took too long to picture whole".into()),
    };
    // However it ended, and before it is answered.
    let same = automation::eval(tab, &format!("{CLOSE}({id})")).await;
    {
        let mut stops = held(&STOPS);
        if stops.get(&tab).is_some_and(|(latest, _)| *latest == id) {
            stops.remove(&tab);
        }
    }
    let taken = taken?;
    if same? != true {
        return Err(NAVIGATED.into());
    }
    let png = tokio::task::spawn_blocking(move || join(&taken))
        .await
        .map_err(|e| e.to_string())??;
    Ok(json!({ "data": STANDARD.encode(png) }))
}

/// Each screenful's PNG and where on the page it starts, all in the page's own
/// pixels, which zoom makes larger than the picture's.
struct Strips {
    /// The page, across and down.
    page: (f64, f64),
    /// What one screenful shows of it, its scrollbars left out.
    view: (f64, f64),
    /// How tall the screen is with them, which is what a PNG is of.
    screen: f64,
    strips: Vec<((f64, f64), Vec<u8>)>,
}

async fn strips(tab: i32, id: u64) -> Result<Strips, String> {
    // A page just laid out at a new size says the old one until it has painted.
    let first = shoot(tab).await?;
    let size = automation::eval(tab, SIZE).await?;
    let side = |name: &str| size[name].as_f64().filter(|n| *n >= 1.0).ok_or("the page has no size");
    let page = (side("width")?, side("height")?);
    let view = (side("across")?, side("down")?);
    let screen = side("screen")?;
    let scale = frame_height(&first)? / screen;
    fits(page, scale)?;
    automation::eval(tab, &format!("{OPEN}({id})")).await?;
    let mut strips = Vec::new();
    for y in starts(page.1, view.1) {
        for x in starts(page.0, view.0) {
            if automation::eval(tab, &format!("{MOVE}({id}, {x}, {y})")).await? != true {
                return Err(NAVIGATED.into());
            }
            strips.push(((x, y), shoot(tab).await?));
        }
    }
    Ok(Strips {
        page,
        view,
        screen,
        strips,
    })
}

/// Refuses a page too big to join, rather than hand back a part of it as the whole.
fn fits((width, height): (f64, f64), scale: f64) -> Result<(), String> {
    if width * height * scale * scale > MOST_PIXELS {
        return Err(format!("{width}×{height} is too large to picture whole"));
    }
    Ok(())
}

/// What the page shows now, as a PNG.
async fn shoot(tab: i32) -> Result<Vec<u8>, String> {
    let (tx, rx) = oneshot::channel();
    let params = json!({ "format": "png" });
    post(move |pages| {
        pages.cdp(
            tab,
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

/// How tall a PNG is, in its own pixels.
fn frame_height(png: &[u8]) -> Result<f64, String> {
    let reader = png::Decoder::new(Cursor::new(png))
        .read_info()
        .map_err(|e| e.to_string())?;
    Ok(f64::from(reader.info().height))
}

/// Where each screenful starts, along one side. The last ends with the page,
/// over the one before.
fn starts(page: f64, view: f64) -> Vec<f64> {
    let view = view.max(1.0);
    let count = (page / view).ceil().max(1.0) as u32;
    (0..count)
        .map(|i| (f64::from(i) * view).min((page - view).max(0.0)))
        .collect()
}

/// A picture being filled in.
struct Canvas {
    color: png::ColorType,
    /// Of each PNG that goes into it.
    frame: (u32, u32),
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

fn join(taken: &Strips) -> Result<Vec<u8>, String> {
    let mut whole: Option<Canvas> = None;
    for ((x, y), strip) in &taken.strips {
        let mut decoder = png::Decoder::new(Cursor::new(strip));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut pixels = vec![0; reader.output_buffer_size().ok_or("the picture is too large")?];
        let frame = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
        let scale = f64::from(frame.height) / taken.screen;
        let px = |n: f64| (n * scale).round() as usize;
        let size = (frame.width, frame.height);
        let bytes = frame.color_type.samples();
        let out = whole.get_or_insert_with(|| {
            let (width, height) = (px(taken.page.0).max(1), px(taken.page.1).max(1));
            Canvas {
                color: frame.color_type,
                frame: size,
                width,
                height,
                pixels: vec![0; width * height * bytes],
            }
        });
        if (out.color, out.frame) != (frame.color_type, size) {
            return Err("the page changed size mid-capture".into());
        }
        let (left, top) = (px(*x), px(*y));
        // To where the next one starts, which rounding a length alone can miss.
        let across = (px(x + taken.view.0) - left)
            .min(frame.width as usize)
            .min(out.width.saturating_sub(left));
        let down = (px(y + taken.view.1) - top).min(out.height.saturating_sub(top));
        for (i, line) in pixels.chunks_exact(frame.line_size).take(down).enumerate() {
            let at = ((top + i) * out.width + left) * bytes;
            out.pixels[at..at + across * bytes].copy_from_slice(&line[..across * bytes]);
        }
    }
    let whole = whole.ok_or("no image came back")?;
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, whole.width as u32, whole.height as u32);
    encoder.set_color(whole.color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&whole.pixels).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey PNG, one number a pixel.
    fn grid(rows: &[&[u8]]) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, rows[0].len() as u32, rows.len() as u32);
        encoder.set_color(png::ColorType::Rgb);
        let pixels: Vec<u8> = rows.iter().flat_map(|r| r.iter().flat_map(|p| [*p; 3])).collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        png
    }

    #[test]
    fn a_long_page_is_pictured_whole_and_a_huge_one_refused() {
        assert!(fits((1440.0, 30_000.0), 1.0).is_ok());
        assert_eq!(starts(30_000.0, 900.0).last(), Some(&29_100.0));
        let why = fits((1440.0, 30_000.0), 2.0).unwrap_err();
        assert_eq!(why, "1440×30000 is too large to picture whole");
    }

    fn joined(
        strips: Vec<((f64, f64), Vec<u8>)>,
        page: (f64, f64),
        view: (f64, f64),
        screen: f64,
    ) -> Result<Vec<Vec<u8>>, String> {
        let png = join(&Strips {
            page,
            view,
            screen,
            strips,
        })?;
        let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        let row = |r: &[u8]| r.iter().step_by(3).copied().collect();
        Ok(pixels.chunks_exact(frame.line_size).map(row).collect())
    }

    #[test]
    fn the_last_screenful_ends_with_the_page() {
        assert_eq!(starts(2364.0, 852.0), [0.0, 852.0, 1512.0]);
        assert_eq!(starts(852.0, 852.0), [0.0]);
        assert_eq!(starts(100.0, 852.0), [0.0]);
    }

    #[test]
    fn a_page_wider_and_taller_than_the_screen_is_whole_and_without_scrollbars() {
        // 9 is a scrollbar, beside and below the 2×2 a screenful shows.
        let strips = vec![
            ((0.0, 0.0), grid(&[&[1, 2, 9], &[4, 5, 9], &[9, 9, 9]])),
            ((1.0, 0.0), grid(&[&[2, 3, 9], &[5, 6, 9], &[9, 9, 9]])),
            ((0.0, 1.0), grid(&[&[4, 5, 9], &[7, 8, 9], &[9, 9, 9]])),
            ((1.0, 1.0), grid(&[&[5, 6, 9], &[8, 10, 9], &[9, 9, 9]])),
        ];
        let page = joined(strips, (3.0, 3.0), (2.0, 2.0), 3.0).unwrap();
        assert_eq!(page, [[1, 2, 3], [4, 5, 6], [7, 8, 10]]);
    }

    #[test]
    fn a_zoomed_page_is_joined_at_the_pictures_own_pixels() {
        let strips = vec![
            ((0.0, 0.0), grid(&[&[1, 1], &[2, 2], &[3, 3], &[4, 4]])),
            ((0.0, 1.0), grid(&[&[3, 3], &[4, 4], &[5, 5], &[6, 6]])),
        ];
        let page = joined(strips, (1.0, 3.0), (1.0, 2.0), 2.0).unwrap();
        assert_eq!(page, [[1, 1], [2, 2], [3, 3], [4, 4], [5, 5], [6, 6]]);
    }

    #[test]
    fn a_zoomed_out_page_has_no_lines_between_its_screenfuls() {
        // 1321 of the page's pixels are 885.25 of the picture's: starts and
        // lengths rounded apart would leave a row of nothing.
        let frame: Vec<&[u8]> = vec![&[7]; 900];
        let screen = 1343.0;
        let strips = starts(5000.0, 1321.0).into_iter().map(|y| ((0.0, y), grid(&frame)));
        let page = joined(strips.collect(), (1.0, 5000.0), (1.0, 1321.0), screen).unwrap();
        assert!(page.iter().all(|row| row[0] == 7));
    }

    #[test]
    fn a_page_shorter_than_the_screen_is_cut_to_itself() {
        let strips = vec![((0.0, 0.0), grid(&[&[1, 1], &[2, 2], &[3, 3]]))];
        assert_eq!(joined(strips, (2.0, 2.0), (2.0, 3.0), 3.0).unwrap(), [[1, 1], [2, 2]]);
    }

    #[test]
    fn a_screen_resized_midway_is_an_error() {
        let strips = vec![
            ((0.0, 0.0), grid(&[&[1, 1], &[2, 2]])),
            ((0.0, 2.0), grid(&[&[3, 3, 3], &[4, 4, 4]])),
        ];
        assert_eq!(
            joined(strips, (2.0, 4.0), (2.0, 2.0), 2.0),
            Err("the page changed size mid-capture".into())
        );
    }
}
