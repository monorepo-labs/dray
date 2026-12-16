//! Bots as the Mac island draws them (#917, #1069): a bot's chat shows its
//! face and name, and its "waiting on you" notice carries the tasks behind it.
//! The face is the desktop's `BotFace` (#2034) as the Mac island's native port
//! paints it: the shapes read by path from the app's `botShapes.ts`, the glossy
//! finish in the dark theme's colours, since the island is always black, and
//! the whole built as one SVG that GPUI draws.

use gpui::{App, ImageFormat, IntoElement, ParentElement, Styled, div, img, px};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// A bot, as `list_bots` answers it. Its chat is any session whose `cwd` is `path`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Absent for a bot made before there was a pick, which draws the face its id seeds.
    pub avatar: Option<Avatar>,
}

/// A bot's face: a shape name, hue degrees and, from #2034, a colour name,
/// which white, brown, yellow and grey need since their hues are shared.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Avatar {
    pub shape: String,
    pub hue: f64,
    pub colour: Option<String>,
}

/// One row of a bot's "Waiting on you" card, as the app hands it over with
/// the notice (`useStalledTasks`), the Mac island's `WaitingTask`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WaitingTask {
    pub id: String,
    pub title: String,
    pub project_path: String,
    pub modified: String,
    /// The line its bot wrote for the reader, where one was written since the task last moved.
    pub need: Option<String>,
    /// Its PR can land, so the card carries Merge.
    pub ready: bool,
    pub pr: Option<PrMark>,
}

/// One branch's pull request, as `pr_marks` answers it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PrMark {
    pub number: u64,
    pub head_ref_name: String,
    pub is_draft: bool,
    pub state: String,
    pub checks_state: String,
}

/// `botAvatar.ts`'s `SHAPES`, in picker order, which is what a seed indexes.
const SHAPES: [&str; 10] = ["round", "boxy", "capsule", "nub", "cloud", "hexagon", "triangle", "clover", "ghost", "brain"];

/// Shapes no longer drawn, and the one a bot saved with them now takes.
const RETIRED: [(&str, &str); 2] = [("organic", "round"), ("sun", "nub")];

/// `botAvatar.ts`'s `COLOURS`: name, the hue a pick writes beside it, and the fill.
const COLOURS: [(&str, f64, u32); 12] = [
    ("white", 250., 0xffffff),
    ("brown", 50., 0x996e42),
    ("red", 25., 0xe84447),
    ("orange", 50., 0xe87031),
    ("amber", 80., 0xe9993a),
    ("yellow", 80., 0xf8d648),
    ("green", 145., 0x5ac078),
    ("teal", 185., 0x55b5a4),
    ("blue", 250., 0x3e82f4),
    ("purple", 295., 0x895df3),
    ("pink", 340., 0xe74897),
    ("grey", 250., 0x777777),
];

/// The colours a hue alone stands for: the eight a face could be before colour names.
const BY_HUE: [&str; 8] = ["red", "orange", "amber", "green", "teal", "blue", "purple", "pink"];

impl Avatar {
    /// `seededAvatar`: a shape and colour for something with no pick of its own.
    pub fn seeded(seed: &str) -> Avatar {
        let mut hash: u32 = 0;
        // JS's `for…of` walks code points and `charCodeAt(0)` reads each one's first UTF-16 unit.
        for ch in seed.chars() {
            hash = hash.wrapping_mul(31).wrapping_add(ch.encode_utf16(&mut [0; 2])[0] as u32);
        }
        hash = (hash ^ (hash >> 16)).wrapping_mul(0x45d9f3b);
        hash ^= hash >> 16;
        let (name, hue, _) = COLOURS[(hash >> 8) as usize % COLOURS.len()];
        Avatar { shape: SHAPES[hash as usize % SHAPES.len()].into(), hue, colour: Some(name.into()) }
    }

    /// `shapeOf`: its own shape, its heir's if retired, or round for a name this build cannot draw.
    fn shape(&self) -> &'static str {
        let own = SHAPES.iter().find(|s| **s == self.shape);
        own.or_else(|| RETIRED.iter().find(|(old, _)| *old == self.shape).map(|(_, heir)| heir)).copied().unwrap_or("round")
    }

    /// `colourOf`: its colour by name, else the one its hue was picked as; none for a bare hue.
    fn colour(&self) -> Option<(&'static str, f64, u32)> {
        let named = self.colour.as_deref().and_then(|c| COLOURS.iter().find(|(name, ..)| *name == c));
        named.or_else(|| COLOURS.iter().find(|(name, hue, _)| BY_HUE.contains(name) && *hue == self.hue)).copied()
    }

    /// `bodyColour`: the palette's fill, or near its lightness for a bare hue.
    fn body(&self) -> Lab {
        match self.colour() {
            Some((.., fill)) => Lab::hex(fill),
            None => {
                let h = self.hue.to_radians();
                Lab { l: 0.68, a: 0.15 * h.cos(), b: 0.15 * h.sin() }
            }
        }
    }
}

/// A face's eyes, as `botShapes.ts`'s `EYES` gives them, in the 100-unit box.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Eye {
    width: f64,
    height: f64,
    gap: f64,
    centre: f64,
}

/// The app's own shapes file, generated by `scripts/bot-shapes.mjs`: read by
/// path, so a shape redrawn there is redrawn here with no copy to forget.
const SHAPES_TS: &str = include_str!("../../desktop/src/lib/botShapes.ts");

/// Every shape's body path and eyes, read out of `SHAPES_TS`.
static BODIES: LazyLock<HashMap<String, (String, Eye)>> = LazyLock::new(|| read_shapes(SHAPES_TS));

/// `SHAPE_PATHS` and `EYES` out of `botShapes.ts`, whose generator writes one
/// `name:` line then the quoted path, and one eye object per line.
fn read_shapes(ts: &str) -> HashMap<String, (String, Eye)> {
    let paths_at = ts.find("export const SHAPE_PATHS").unwrap_or(0);
    let eyes_at = ts.find("export const EYES").unwrap_or(ts.len());
    let mut paths = HashMap::new();
    let mut name = None;
    for line in ts[paths_at..eyes_at].lines().map(str::trim) {
        if let Some(key) = line.strip_suffix(':') {
            name = Some(key.to_string());
        } else if let (Some(key), Some(path)) = (name.take(), line.strip_prefix('"').and_then(|l| l.split('"').next())) {
            paths.insert(key, path.to_string());
        }
    }
    let mut shapes = HashMap::new();
    for line in ts[eyes_at..].lines().map(str::trim) {
        let Some((key, rest)) = line.split_once(": {") else { continue };
        let field = |f: &str| -> Option<f64> {
            let at = rest.find(&format!("{f}: "))? + f.len() + 2;
            rest[at..].split([',', ' ', '}']).next()?.parse().ok()
        };
        let (Some(width), Some(height), Some(gap), Some(centre)) = (field("width"), field("height"), field("gap"), field("centre")) else { continue };
        if let Some(path) = paths.remove(key) {
            shapes.insert(key.to_string(), (path, Eye { width, height, gap, centre }));
        }
    }
    shapes
}

/// Where the eyes look and how the whole face sits, in box units and degrees:
/// at rest for every face but the one listening in the orb's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub eye_x: f64,
    pub eye_y: f64,
    /// The eyes' height, 1 open.
    pub eye_h: f64,
    pub grow: f64,
    pub tilt: f64,
}

impl Look {
    pub const REST: Look = Look { eye_x: 0., eye_y: 0., eye_h: 1., grow: 1., tilt: 0. };

    /// `ListeningPose`: the face opening up while the microphone is open,
    /// hearing the voice, looking about when it goes quiet, and pondering up
    /// and across while the words are worked out. Driven by the orb's own frame.
    pub fn listening(f: &crate::orb::Frame) -> Look {
        let (t, on, v, w) = (f.t as f64, f.rec as f64, f.level as f64, f.work as f64);
        let blink = 1. - on * (1. - blink(t));
        let quiet = on * (1. - f.energy as f64 * 3.).max(0.);
        // Eyes left, hold, right, hold, home.
        let p = (t / 4.).rem_euclid(1.);
        let around_x = track(p, &[(0., 0.), (0.1, -7.), (0.35, -7.), (0.45, 6.), (0.7, 6.), (0.8, 0.), (1., 0.)]);
        let around_y = track(p, &[(0., 0.), (0.45, 0.), (0.5, -3.), (0.7, -3.), (0.8, 0.), (1., 0.)]);
        // Right, centre, left, centre.
        let ponder = track((t / 3.6).rem_euclid(1.), &[(0., 0.), (0.1, 6.), (0.35, 6.), (0.45, 0.), (0.6, 0.), (0.7, -6.), (0.9, -6.), (1., 0.)]);
        Look {
            eye_x: quiet * around_x + w * ponder,
            eye_y: quiet * around_y - w * (10. + (t * 2.).sin()),
            eye_h: (1. - 0.25 * w) * blink,
            grow: 1. + on * (0.02 + 0.1 * v),
            tilt: w * ponder * 0.8,
        }
    }
}

/// A keyframe track at `p` (0–1), eased between frames.
fn track(p: f64, keys: &[(f64, f64)]) -> f64 {
    let Some(i) = keys.iter().position(|k| k.0 >= p).filter(|i| *i > 0) else { return keys[0].1 };
    let (a, b) = (keys[i - 1], keys[i]);
    let x = (p - a.0) / (b.0 - a.0);
    a.1 + (b.1 - a.1) * x * x * (3. - 2. * x)
}

/// Open at 1, shut at 0.12: a quick blink every 3.5 beats of the orb's clock.
fn blink(t: f64) -> f64 {
    let p = (t / 3.5).rem_euclid(1.);
    if p <= 0.9 { 1. } else { 0.12 + 0.88 * (p - 0.95).abs() / 0.05 }
}

/// The desktop's glossy face as an SVG `pixels` square, in its dark-theme
/// colours: a radial gradient lit top left, a soft glow inside the edge, and
/// dark eyes on every colour.
pub fn face_svg(face: &Avatar, pixels: u32, look: Look) -> String {
    face_svg_in(face, pixels, look, 0.)
}

/// `face_svg` with `margin` box units of room on every side, drawn `pixels`
/// across the whole, so a face that grows or tilts past its box is not cut.
fn face_svg_in(face: &Avatar, pixels: u32, look: Look, margin: f64) -> String {
    let shape = face.shape();
    let Some((path, eye)) = BODIES.get(shape) else { return String::new() };
    let white = face.colour().is_some_and(|(name, ..)| name == "white");
    let [light, mid, deep, rim] = if white {
        // `--bf-white-*` in the dark theme: next to black the pale tints read as plain white.
        [Lab::hex(0xffffff), Lab::hex(0xd4d7e7), Lab::hex(0x8589a8), Lab::hex(0xb295b2)]
    } else {
        let base = face.body();
        let light = base.mix(Lab::WHITE, 0.34);
        [light, base, base.mix(Lab::BLACK, 0.22), light.mix(Lab::WHITE, 0.3)]
    };
    let Look { eye_x, eye_y, eye_h, grow, tilt } = look;
    let eyes: String = [-1., 1.]
        .iter()
        .map(|side| {
            let (cx, cy) = (50. + side * (eye.gap + eye.width) / 2. + eye_x, eye.centre + eye_y);
            format!(
                r##"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="#1d2440" transform="translate({cx} {cy}) scale(1 {eye_h}) translate({} {})"/>"##,
                cx - eye.width / 2.,
                cy - eye.height / 2.,
                eye.width,
                eye.height,
                eye.width / 2.,
                -cx,
                -cy,
            )
        })
        .collect();
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{px}" height="{px}" viewBox="{lo} {lo} {span} {span}"><defs>"#,
            r#"<radialGradient id="b" cx="0.32" cy="0.22" r="0.95"><stop offset="0" stop-color="{light}"/><stop offset="0.55" stop-color="{mid}"/><stop offset="1" stop-color="{deep}"/></radialGradient>"#,
            r#"<clipPath id="c"><path d="{path}"/></clipPath>"#,
            r#"<filter id="g" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="3"/></filter></defs>"#,
            r#"<g transform="rotate({tilt} 50 50) translate(50 50) scale({grow}) translate(-50 -50)">"#,
            r#"<path d="{path}" fill="url(#b)"/>"#,
            r#"<path d="{path}" fill="none" stroke="{rim}" stroke-width="9" opacity="0.53" clip-path="url(#c)" filter="url(#g)"/>"#,
            "{eyes}</g></svg>"
        ),
        px = pixels,
        lo = -margin,
        span = 100. + 2. * margin,
        light = light.css(),
        mid = mid.css(),
        deep = deep.css(),
        rim = rim.css(),
        path = path,
        tilt = tilt,
        grow = grow,
        eyes = eyes,
    )
}

/// OKLab, which the desktop mixes its gradient stops in (`color-mix(in oklab, …)`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

impl Lab {
    const WHITE: Lab = Lab { l: 1., a: 0., b: 0. };
    const BLACK: Lab = Lab { l: 0., a: 0., b: 0. };

    fn hex(v: u32) -> Lab {
        let lin = |c: u32| {
            let v = (c & 0xff) as f64 / 255.;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(v >> 16), lin(v >> 8), lin(v));
        let l_ = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m_ = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s_ = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        Lab {
            l: 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
            a: 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
            b: 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
        }
    }

    /// `other` mixed in by `share`, 0–1.
    fn mix(self, other: Lab, share: f64) -> Lab {
        Lab { l: self.l + (other.l - self.l) * share, a: self.a + (other.a - self.a) * share, b: self.b + (other.b - self.b) * share }
    }

    /// As sRGB hex, clipped into gamut.
    fn css(self) -> String {
        let Lab { l, a, b } = self;
        let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
        let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
        let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powi(3);
        let encode = |v: f64| {
            let v = v.clamp(0., 1.);
            let v = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
            (v * 255.).round() as u8
        };
        let r = encode(4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_);
        let g = encode(-1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_);
        let b = encode(-0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_);
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

/// A face drawn: its seed, its pick and its size in pixels.
type FaceKey = (String, Option<(String, u64, Option<String>)>, u32);

thread_local! {
    /// Faces drawn: one SVG per bot is enough, and GPUI keys its own raster
    /// cache on the bytes.
    static FACES: RefCell<HashMap<FaceKey, Arc<gpui::Image>>> = RefCell::new(HashMap::new());
}

fn face_image(seed: &str, avatar: Option<&Avatar>, pixels: u32) -> Arc<gpui::Image> {
    let pick = avatar.map(|a| (a.shape.clone(), a.hue.to_bits(), a.colour.clone()));
    FACES.with(|faces| {
        faces
            .borrow_mut()
            .entry((seed.to_string(), pick, pixels))
            .or_insert_with(|| {
                let face = avatar.cloned().unwrap_or_else(|| Avatar::seeded(seed));
                Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, face_svg(&face, pixels, Look::REST).into_bytes()))
            })
            .clone()
    })
}

/// A face `size` points square, drawn for the screen's scale.
pub fn face(seed: &str, avatar: Option<&Avatar>, size: f32, cx: &App) -> gpui::AnyElement {
    let pixels = (size * crate::scale(cx)).ceil() as u32;
    div().flex_none().size(px(size)).child(img(face_image(seed, avatar, pixels)).size(px(size))).into_any_element()
}

/// A bot's own face.
pub fn bot_face(bot: &Bot, size: f32, cx: &App) -> gpui::AnyElement {
    face(&bot.id, bot.avatar.as_ref(), size, cx)
}

/// One frame of a face whose box is `pixels` square, as BGRA premultiplied,
/// as GPUI's images are, and the side of the square drawn: a tenth of the box
/// to spare on every side, since a listening face grows up to 1.12× and tilts.
/// It moves every frame, which would leave GPUI's SVG cache a raster per
/// frame, so it is rasterised here and dropped after.
pub fn face_pixels(face: &Avatar, pixels: u32, look: Look) -> Option<(Vec<u8>, u32)> {
    let spare = (pixels as f64 * 0.1).ceil() as u32;
    let side = pixels + 2 * spare;
    let margin = spare as f64 * 100. / pixels as f64;
    let tree = resvg::usvg::Tree::from_str(&face_svg_in(face, side, look, margin), &Default::default()).ok()?;
    let mut map = resvg::tiny_skia::Pixmap::new(side, side)?;
    resvg::render(&tree, Default::default(), &mut map.as_mut());
    let mut bytes = map.take();
    for px in bytes.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Some((bytes, side))
}

/// A branch's pull request glyph, the desktop's `PrStateIcon` as the iOS
/// app's `PrGlyph` draws it: lucide's shapes in GitHub's colours, red while
/// checks fail on an open one.
pub fn pr_glyph(pr: &PrMark, size: f32, cx: &App) -> gpui::AnyElement {
    let merged = pr.state == "MERGED";
    let failing = !merged && pr.checks_state == "FAILING";
    let tone = if failing {
        "#ff453a"
    } else if merged {
        "#bf5af2"
    } else if pr.is_draft {
        "#8e8e93"
    } else {
        "#30d158"
    };
    let lines = if merged {
        "M6 21V9a9 9 0 0 0 9 9"
    } else if pr.is_draft {
        "M6 9v12M18 6v-1M18 11v-1"
    } else {
        "M6 9v12M13 6h3a2 2 0 0 1 2 2v7"
    };
    let pixels = (size * crate::scale(cx)).ceil() as u32;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="{pixels}" height="{pixels}" fill="none" stroke="{tone}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="{lines}"/></svg>"#
    );
    let image = Arc::new(gpui::Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
    img(image).flex_none().size(px(size)).into_any_element()
}

/// Seconds since the epoch for an RFC3339 time, offset or `Z`, fraction or not.
pub fn parse_time(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> { s.get(from..from + len)?.parse().ok() };
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' && b[10] != b' ' {
        return None;
    }
    let (y, m, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hh, mm, ss) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    let mut rest = &s[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.as_bytes().first() {
        None | Some(b'Z' | b'z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let h: i64 = rest.get(1..3)?.parse().ok()?;
            let m: i64 = rest.get(4..6).or_else(|| rest.get(3..5))?.parse().ok()?;
            (h * 3600 + m * 60) * if *sign == b'+' { 1 } else { -1 }
        }
        _ => return None,
    };
    // Howard Hinnant's days-from-civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss - offset)
}

/// How long ago, as the sidebar says it: now, 4m, 1h, 3d.
pub fn short_age(modified: &str) -> Option<String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let s = (now - parse_time(modified)?).max(0);
    Some(match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    })
}

/// What the pill says for one finished or waiting session: its rows counted
/// while it has them, so a merge here moves the count.
pub fn headline_one(note: Option<&str>, rows: usize) -> String {
    if rows > 0 { format!("{rows} {} waiting on you", if rows == 1 { "task" } else { "tasks" }) } else { note.unwrap_or("Done").to_string() }
}

/// The pill's own line: one item's, every bot's waiting tasks counted as one,
/// else how many updates. Each item is its note and how many rows it holds.
pub fn headline(items: &[(Option<&str>, usize)]) -> String {
    if let [(note, rows)] = items {
        return headline_one(*note, *rows);
    }
    if !items.is_empty() && items.iter().all(|(_, rows)| *rows > 0) {
        return format!("{} tasks waiting on you", items.iter().map(|(_, rows)| rows).sum::<usize>());
    }
    if items.iter().any(|(note, _)| note.is_some()) { format!("{} updates", items.len()) } else { format!("{} tasks done", items.len()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_pick_what_the_app_picks() {
        // Answers from the desktop's own `seededAvatar`.
        let seeded = |s: &str| {
            let a = Avatar::seeded(s);
            (a.shape, a.hue, a.colour.unwrap())
        };
        assert_eq!(seeded("bot-1"), ("hexagon".into(), 80., "yellow".into()));
        assert_eq!(seeded("task-1"), ("capsule".into(), 295., "purple".into()));
        assert_eq!(seeded("01a22107-15a2-75df-9ea5-4ad25d77f7c7"), ("nub".into(), 50., "orange".into()));
        assert_eq!(seeded("émoji 🎉"), ("capsule".into(), 250., "blue".into()));
    }

    #[test]
    fn every_shape_reads_out_of_the_apps_file() {
        for shape in SHAPES {
            let (path, eye) = BODIES.get(shape).unwrap_or_else(|| panic!("{shape} read"));
            assert!(path.starts_with('M') && path.ends_with('Z'), "{shape}: {path}");
            assert!(eye.width > 0. && eye.height > eye.width && eye.centre > 40., "{shape}: {eye:?}");
        }
        assert_eq!(BODIES.len(), SHAPES.len());
        assert_eq!(BODIES["round"].1, Eye { width: 12., height: 26.1, gap: 15.5, centre: 50.2 });
        assert_eq!(BODIES["ghost"].1, Eye { width: 10.8, height: 23.5, gap: 14., centre: 46. });
    }

    #[test]
    fn the_palette_is_the_apps() {
        let ts = include_str!("../../desktop/src/lib/botAvatar.ts");
        let names: Vec<String> = SHAPES.iter().map(|s| format!("\"{s}\"")).collect();
        assert!(ts.contains(&format!("export const SHAPES = [{}] as const;", names.join(", "))));
        assert!(ts.contains(r#"const RETIRED: Record<string, ShapeName> = { organic: "round", sun: "nub" };"#));
        for (name, hue, fill) in COLOURS {
            let row = format!(r##"name: "{name}", label: "##);
            let line = ts.lines().find(|l| l.contains(&row)).unwrap_or_else(|| panic!("{name} in botAvatar.ts"));
            assert!(line.contains(&format!("hue: {hue}, fill: \"#{fill:06x}\"")), "{name}: {line}");
        }
        assert_eq!(ts.matches("label: ").count(), COLOURS.len());
        let by_hue: Vec<String> = BY_HUE.iter().map(|s| format!("\"{s}\"")).collect();
        assert!(ts.contains(&format!("new Set([{}])", by_hue.join(", "))));
    }

    #[test]
    fn a_pick_keeps_its_shape_and_colour() {
        let pick = |shape: &str, hue: f64, colour: Option<&str>| Avatar { shape: shape.into(), hue, colour: colour.map(Into::into) };
        // White shares blue's hue; only its name tells them apart.
        assert_eq!(pick("round", 250., Some("white")).colour().map(|c| c.0), Some("white"));
        assert_eq!(pick("round", 250., None).colour().map(|c| c.0), Some("blue"));
        assert_eq!(pick("round", 50., Some("brown")).colour().map(|c| c.0), Some("brown"));
        // A hue given in degrees has no colour, and draws near the palette's lightness.
        assert_eq!(pick("round", 200., None).colour(), None);
        assert_eq!(pick("sun", 25., None).shape(), "nub");
        assert_eq!(pick("organic", 25., None).shape(), "round");
        assert_eq!(pick("blobby", 25., None).shape(), "round");
        // Read as the server writes it.
        let bot: Bot = serde_json::from_str(r#"{"id":"b","name":"N","path":"/p","avatar":{"shape":"ghost","hue":80,"colour":"yellow"}}"#).unwrap();
        assert_eq!(bot.avatar.unwrap().colour.as_deref(), Some("yellow"));
    }

    #[test]
    fn gradient_stops_mix_in_oklab() {
        assert_eq!(Lab::hex(0xe84447).css(), "#e84447");
        assert_eq!(Lab::hex(0x3e82f4).mix(Lab::BLACK, 0.).css(), "#3e82f4");
        assert_eq!(Lab::hex(0x777777).mix(Lab::WHITE, 1.).css(), "#ffffff");
    }

    #[test]
    fn every_face_draws() {
        for shape in SHAPES {
            for (colour, hue, _) in COLOURS {
                let face = Avatar { shape: shape.into(), hue, colour: Some(colour.into()) };
                let svg = face_svg(&face, 64, Look::REST);
                assert!(svg.contains(r#"width="64""#) && svg.contains(&BODIES[shape].0));
                resvg::usvg::Tree::from_str(&svg, &Default::default()).unwrap_or_else(|e| panic!("{shape} {colour}: {e}"));
            }
        }
        let (pixels, side) = face_pixels(&Avatar::seeded("x"), 30, Look::REST).expect("drawn");
        assert_eq!((side, pixels.len()), (36, 36 * 36 * 4));
        // The middle is body, opaque; the corner is clear.
        assert_eq!(pixels[(18 * 36 + 18) * 4 + 3], 255);
        assert_eq!(pixels[3], 0);
        // Grown as far as a voice takes it, a round face still clears its edges.
        let grown = Look { grow: 1.12, ..Look::REST };
        let round = Avatar { shape: "round".into(), hue: 25., colour: Some("red".into()) };
        let (pixels, side) = face_pixels(&round, 100, grown).expect("drawn");
        let alpha = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
        assert!((0..side).all(|i| alpha(i, 0) == 0 && alpha(0, i) == 0 && alpha(side - 1, i) == 0 && alpha(i, side - 1) == 0));
        assert_eq!(alpha(side / 2, 10), 255, "the grown top reaches past the resting box");
    }

    #[test]
    fn a_listening_face_rests_when_the_mic_is_shut() {
        let still = crate::orb::Frame::at_rest(24.);
        assert_eq!(Look::listening(&still), Look::REST);
        let busy = crate::orb::Frame { work: 1., t: 1., ..still };
        let look = Look::listening(&busy);
        assert!(look.eye_y < -8. && look.eye_h == 0.75);
    }

    #[test]
    fn times_read_with_offset_or_zulu() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("1970-01-01T01:00:00.123+01:00"), Some(0));
        assert_eq!(parse_time("2026-11-19T10:00:00Z"), parse_time("2026-11-19T17:00:00+07:00"));
        assert_eq!(parse_time("not a time"), None);
    }

    #[test]
    fn headlines_follow_the_macs() {
        assert_eq!(headline(&[(None, 0)]), "Done");
        assert_eq!(headline(&[(Some("2 tasks waiting on you"), 0)]), "2 tasks waiting on you");
        assert_eq!(headline(&[(Some("2 tasks waiting on you"), 1)]), "1 task waiting on you");
        assert_eq!(headline(&[(Some("a"), 2), (Some("b"), 1)]), "3 tasks waiting on you");
        assert_eq!(headline(&[(Some("a"), 2), (None, 0)]), "2 updates");
        assert_eq!(headline(&[(None, 0), (None, 0)]), "2 tasks done");
    }

    #[test]
    fn waiting_rows_read_as_the_app_writes_them() {
        let rows: Vec<WaitingTask> = serde_json::from_str(
            r#"[{"id":"t1","title":"Fix it","projectPath":"/p","modified":"2026-11-19T10:00:00Z","need":null,"ready":true,
                 "pr":{"number":7,"headRefName":"b","isDraft":false,"state":"OPEN","checksState":"CLEAR","url":"u"}}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].pr.as_ref().map(|p| p.number), Some(7));
        assert!(rows[0].ready && rows[0].need.is_none());
    }
}
