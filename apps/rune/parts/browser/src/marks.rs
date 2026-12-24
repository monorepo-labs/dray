//! The small marks: a page's icon, the orb and beam of a tab an agent drives, a
//! profile's face, and the notice over a page being recorded.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use rune::{
    Anim, Color, Curve, Easing, El, ElementShader, Icon as Glyph, LoopSpec, Pixels, ShaderSpec, Side, SurfaceFit,
    Transition, col, el, icon, row, text,
};
use ui_base::icons::{dray, lucide};
use ui_base::theme::Theme;
use ui_base::{App, faces, fade, type_};

use crate::calls::{self, web};
use crate::web::{Icon, OWN, Web};

/// The four blocks of Dray's mark, `public/assets/icon-square-frame.svg`.
static MARK: Glyph = Glyph::svg(
    "dray-square-frame",
    r##"<svg viewBox="0 0 200 200" fill="currentColor"><path d="M122.004 0C125.603 0 128.52 2.92624 128.52 6.53595V18.3007C128.52 36.3492 143.108 50.9804 161.102 50.9804H173.484C177.083 50.9804 180 53.9066 180 57.5163V142.484C180 146.093 177.083 149.02 173.484 149.02H161.102C143.108 149.02 128.52 163.651 128.52 181.699V193.464C128.52 197.074 125.603 200 122.004 200H21.3258C21.1459 200 21 199.854 21 199.673V134.967C21 134.787 21.1459 134.641 21.3258 134.641H82.2541C100.249 134.641 114.836 120.009 114.836 101.961V98.0392C114.836 79.9907 100.249 65.3595 82.2541 65.3595H21.3258C21.1459 65.3595 21 65.2132 21 65.0327V0.326797C21 0.146312 21.1459 0 21.3258 0H122.004Z"/></svg>"##,
);

/// Heroicons' solid camera with a hole punched in its body for the record light.
static CAMERA: Glyph = Glyph::svg(
    "dray-recording",
    r##"<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" d="M4.5 4.5a3 3 0 0 0-3 3v9a3 3 0 0 0 3 3h8.25a3 3 0 0 0 3-3v-9a3 3 0 0 0-3-3H4.5ZM19.94 18.75l-2.69-2.69V7.94l2.69-2.69c.944-.945 2.56-.276 2.56 1.06v11.38c0 1.336-1.616 2.005-2.56 1.06ZM8.625 8.25a3.75 3.75 0 1 0 0 7.5a3.75 3.75 0 1 0 0-7.5Z"/></svg>"##,
);

/// An icon is drawn at 14 points; three device pixels to each is plenty.
const ICON_PX: u32 = 64;
/// Past any real icon, and a page can name whatever it likes as one.
const ICON_BYTES: usize = 1 << 20;

/// `data:,` is how a page says it has no icon.
fn no_icon(url: &str) -> bool {
    let empty = |rest: &str| rest.find(',').is_some_and(|at| at + 1 == rest.len());
    url.is_empty() || url.strip_prefix("data:").is_some_and(empty)
}

/// The page's icon, or Dray's mark until one arrives or where the site has none.
pub fn favicon(app: &App, url: &str, failed: bool, ink: Color) -> El {
    let ready = match app.part::<Web>().and_then(|w| w.icons.get(url)) {
        Some(Icon::Ready(pixels)) if !failed && !no_icon(url) => Some(pixels),
        _ => None,
    };
    match ready {
        Some(pixels) => el().size(14.0, 14.0).radius(2.0).pixels(pixels),
        None => icon(&MARK, 14.0).color(ink).opacity(0.6),
    }
}

/// How long an icon that failed is left before it is tried again.
const ICON_AGAIN: i64 = 10_000;

/// Fetches the icons named that are not held or on their way.
pub fn want_icons<'a>(app: &mut App, urls: impl IntoIterator<Item = &'a str>) {
    for url in urls {
        let now = calls::now(app);
        let done = match web(app).icons.get(url) {
            None => false,
            Some(Icon::Broken(at)) => now - at < ICON_AGAIN,
            Some(_) => true,
        };
        if no_icon(url) || done {
            continue;
        }
        // Inline, so it is here already: no blink of the fallback before it.
        if let Some(data) = url.strip_prefix("data:") {
            let icon = data_url(data).map_or(Icon::Broken(now), |bytes| fetcher().block_on(decoded(bytes, now)));
            web(app).icons.insert(url.into(), icon);
            continue;
        }
        let Some(handle) = app.handle() else { continue };
        web(app).icons.insert(url.into(), Icon::Loading);
        let url = url.to_string();
        fetcher().spawn(async move {
            let icon = match fetch(&url).await {
                Some(bytes) => decoded(bytes, now).await,
                None => Icon::Broken(now),
            };
            handle.update(move |app, _| drop(web(app).icons.insert(url, icon)));
        });
    }
}

fn fetcher() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("favicons")
            .enable_all()
            .build()
            .expect("could not start the icons' runtime")
    })
}

async fn fetch(url: &str) -> Option<Vec<u8>> {
    let sent = ui_base::dray_core::http()
        .get(url)
        .timeout(Duration::from_secs(15))
        .send();
    let mut reply = sent.await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > ICON_BYTES {
            return None;
        }
    }
    Some(bytes)
}

/// What follows `data:`, base64 or percent-encoded.
fn data_url(data: &str) -> Option<Vec<u8>> {
    let (kind, body) = data.split_once(',')?;
    let plain = unescaped(body);
    if !kind.ends_with(";base64") {
        return Some(plain);
    }
    // As a browser reads it: escaped or not, padded or not.
    let lenient = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let packed: Vec<u8> = plain.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
    GeneralPurpose::new(&base64::alphabet::STANDARD, lenient)
        .decode(packed)
        .ok()
}

fn unescaped(body: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let mut rest = body.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let hex = tail.get(..2).filter(|_| byte == b'%');
        let coded = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(coded.unwrap_or(byte));
        rest = if coded.is_some() { &tail[2..] } else { tail };
    }
    out
}

async fn decoded(bytes: Vec<u8>, now: i64) -> Icon {
    let svg = std::str::from_utf8(&bytes).is_ok_and(|s| s.contains("<svg"));
    let drawn = if svg {
        drawn_svg(&bytes, ICON_PX)
    } else {
        let limits = rune::ImageLimits::default();
        rune::decode_rgba_scaled(bytes, ICON_PX, limits).await.ok()
    };
    match drawn {
        Some((w, h, rgba)) if w > 0 && h > 0 => Icon::Ready(Pixels::from_rgba(w, h, rgba)),
        _ => Icon::Broken(now),
    }
}

fn drawn_svg(bytes: &[u8], px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let options = rune::SvgRasterOptions::new(px);
    let drawn = rune::svg_rgba_with_options(bytes, &options);
    drawn.inspect_err(|e| log::debug!("an SVG would not draw: {e:?}")).ok()
}

/// The orb a tab's icon turns into while the agent drives it, so the reader
/// knows their clicks would land in the middle of its work. The sphere fills
/// only 80% of its box, so it is drawn at 18 and pulled back into the icon's 14.
pub fn orb(look: &Theme, key: &str, doing: &str) -> El {
    faces::orb(look, 18.0)
        .key(format!("{key}/orb"))
        .label("Agent is using this tab")
        .mx(-2.0)
        .my(-2.0)
        .help(doing)
        .help_side(Side::Bottom)
        .help_delay(0.7)
}

/// The glow along a tab's top edge while the agent drives it. Laid over the
/// tab, it takes no press.
pub fn beam(look: &Theme) -> El {
    thread_local! {
        static BEAM: ShaderSpec = ShaderSpec::new(include_str!("beam.wgsl"));
    }
    let shader = BEAM.with(|spec| {
        ElementShader::new(spec)
            .with_clock()
            .hide_while_compiling()
            .uniform_f32(look.dark as u8 as f32)
            .uniform_f32(1.0)
    });
    let ease = |secs| Anim::from(Curve::tween(secs, Easing::cubic(0.25, 0.1, 0.25, 1.0)));
    el().key("beam")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden()
        .shader(shader)
        .transition(Transition::opacity())
        .transition_opacity_motion(ease(0.6), ease(0.5))
}

/// Five of the bot faces' colours, the ones that read on both light and dark.
const PALETTE: [&str; 5] = ["#3e82f4", "#895df3", "#55b5a4", "#e9993a", "#e74897"];

/// A browser profile's face: a marble seeded by its id, which outlives a
/// rename. A task's own profile has no face and draws the plain user icon.
pub fn profile(id: &str, size: f32, ink: Color) -> El {
    if id == OWN {
        return icon(&lucide::USER_ROUND, size).color(ink);
    }
    thread_local! {
        static DRAWN: RefCell<HashMap<String, Option<Pixels>>> = RefCell::default();
    }
    let drawn = DRAWN.with_borrow_mut(|held| {
        let draw = || drawn_svg(marble(id).as_bytes(), 96).map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba));
        held.entry(id.into()).or_insert_with(draw).clone()
    });
    let face = el().size(size, size).radius(size / 2.0);
    match drawn {
        Some(pixels) => face.pixels_fit(&pixels, SurfaceFit::Fill),
        None => face,
    }
}

/// boring-avatars 2.0.4's `marble` (MIT, © 2021 boringdesigners).
fn marble(seed: &str) -> String {
    let hash = seed
        .encode_utf16()
        .fold(0i32, |r, c| (r << 5).wrapping_sub(r).wrapping_add(c.into()));
    let hash = i64::from(hash).abs();
    let digit = |n: i64, place: u32| n / 10i64.pow(place) % 10;
    let unit = |n: i64, range: i64, place: Option<u32>| {
        let value = n % range;
        match place {
            Some(place) if digit(n, place) % 2 == 0 => -value,
            _ => value,
        }
    };
    let blob = |i: i64| {
        let n = hash * (i + 1);
        let at = [unit(n, 8, Some(1)), unit(n, 8, Some(2)), unit(n, 360, Some(1))];
        (PALETTE[((hash + i) % 5) as usize], at)
    };
    // Both shapes take the third's scale, as the package has it.
    let scale = 1.2 + unit(hash * 3, 4, None) as f64 / 10.0;
    let shape = |i: i64, d: &str, style: &str| {
        let (fill, [x, y, turn]) = blob(i);
        format!(
            r##"<path filter="url(#f)" {style} d="{d}" fill="{fill}" transform="translate({x} {y}) rotate({turn} 40 40) scale({scale})"/>"##
        )
    };
    format!(
        r##"<svg viewBox="0 0 80 80" width="80" height="80" fill="none" xmlns="http://www.w3.org/2000/svg"><defs><filter id="f" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB"><feGaussianBlur stdDeviation="7"/></filter></defs><rect width="80" height="80" fill="{}"/>{}{}</svg>"##,
        blob(0).0,
        shape(
            1,
            "M32.414 59.35L50.376 70.5H72.5v-71H33.728L26.5 13.381l19.057 27.08L32.414 59.35z",
            ""
        ),
        shape(
            2,
            "M22.216 24L0 46.75l14.108 38.129L78 86l-3.081-59.276-22.378 4.005 12.972 20.186-23.35 27.395L22.215 24z",
            r#"style="mix-blend-mode:overlay""#,
        ),
    )
}

/// Drawn over the page for as long as a recording runs: it is laid out at the
/// recording's size, not the pane's, and would read as a browser that froze.
pub fn recording(look: &Theme, secs: i64) -> El {
    let c = &look.c;
    // `rec-blink`: 1.2s each way.
    let light = el()
        .absolute(8.625 - 2.25, 12.0 - 2.25)
        .size(4.5, 4.5)
        .radius(2.25)
        .fill(c.destructive)
        .looping(LoopSpec::opacity(2.4, 0.0, 0.2, 1.0));
    let camera = el()
        .size(24.0, 24.0)
        .child(icon(&CAMERA, 24.0).color(c.muted_foreground))
        .child(light);
    let elapsed = text(format!("{}:{:02}", secs / 60, secs % 60))
        .font(type_::XS)
        .font_features([(*b"tnum", 1)])
        .color(c.muted_foreground);
    let title = rune::TextStyle {
        line_height: 20.0,
        ..rune::TextStyle::new(14.0, 500.0)
    };
    col()
        .key("recording")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .fill(fade(c.background, 0.8))
        .child(row().mb(4.0).items_center().gap(8.0).child(camera).child(elapsed))
        .child(text("Recording in progress").font(title).color(c.foreground))
        .child(
            text("Live view is paused until recording stops.")
                .font(type_::XS)
                .color(c.muted_foreground)
                .max_w(256.0)
                .align(rune::Align::Center),
        )
}

/// The filled globe a blank tab wears.
pub fn globe(look: &Theme) -> El {
    icon(&dray::GLOBE_FILLED, 16.0).color(look.c.muted_foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_data_url_is_no_icon() {
        for none in ["", "data:,", "data:image/png,"] {
            assert!(no_icon(none), "{none}");
        }
        // Nothing at all after the colon is broken rather than none.
        assert!(!no_icon("data:"));
        for some in [
            "data:image/png;base64,AA==",
            "https://a.dev/i.png",
            "data:text/plain,a,",
        ] {
            assert!(!no_icon(some), "{some}");
        }
    }

    #[test]
    fn an_inline_icon_is_read_either_way() {
        assert_eq!(data_url("image/png;base64,aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(
            data_url("image/svg+xml,%3Csvg%20a%3E").as_deref(),
            Some(&b"<svg a>"[..])
        );
        assert_eq!(data_url("text/plain,50%").as_deref(), Some(&b"50%"[..]));
        assert_eq!(data_url("nothing"), None);
        // Escaped, broken across lines or unpadded, as browsers take it.
        for loose in ["aGk%3D", "aGk", "aG\nk="] {
            assert_eq!(
                data_url(&format!("image/png;base64,{loose}")).as_deref(),
                Some(&b"hi"[..])
            );
        }
    }

    /// boring-avatars run over the same seeds.
    #[test]
    fn a_profile_draws_the_marble_react_draws() {
        for (seed, parts) in MARBLES {
            let svg = marble(seed);
            for part in parts {
                assert!(svg.contains(part), "{seed}: {part} in {svg}");
            }
        }
    }

    const MARBLES: [(&str, [&str; 3]); 4] = [
        (
            "default",
            [
                r##"fill="#3e82f4""##,
                r##"fill="#895df3" transform="translate(2 -2) rotate(330 40 40) scale(1.5)"##,
                r##"fill="#55b5a4" transform="translate(3 3) rotate(315 40 40) scale(1.5)"##,
            ],
        ),
        (
            "work",
            [
                r##"fill="#895df3""##,
                r##"fill="#55b5a4" transform="translate(-2 -2) rotate(-2 40 40) scale(1.5)"##,
                r##"fill="#e9993a" transform="translate(-3 3) rotate(-3 40 40) scale(1.5)"##,
            ],
        ),
        (
            "p-1f2e3d",
            [
                r##"fill="#e9993a""##,
                r##"fill="#e74897" transform="translate(4 -4) rotate(36 40 40) scale(1.4)"##,
                r##"fill="#3e82f4" transform="translate(2 2) rotate(234 40 40) scale(1.4)"##,
            ],
        ),
        (
            "é😀",
            [
                r##"fill="#55b5a4""##,
                r##"fill="#e9993a" transform="translate(0 0) rotate(-144 40 40) scale(1.2)"##,
                r##"fill="#e74897" transform="translate(4 -4) rotate(36 40 40) scale(1.2)"##,
            ],
        ),
    ];

    #[test]
    fn a_marble_draws() {
        let (w, h, rgba) = drawn_svg(marble("default").as_bytes(), 96).expect("it draws");
        assert_eq!((w, h), (96, 96));
        let mut inks: Vec<_> = rgba.as_chunks::<4>().0.iter().collect();
        inks.sort();
        inks.dedup();
        assert!(inks.len() > 100, "blurred, not flat: {}", inks.len());
    }
}
