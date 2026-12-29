//! What a face is painted with: its body, glossy or flat, and the ink of its eyes.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;

use rune::color::{srgb_decode, srgb_encode};
use rune::shape::Gradient;
use rune::{Color, El, Pixels, Shape as Drawing, SvgRasterOptions, canvas, svg_rgba_with_options};
use ui_theme::{Theme, css::mix_oklab, fade};

use crate::{Avatar, Colour};

/// How a face is painted: the glossy take, lighter top left and deeper at the foot,
/// which ships; or the palette's flat fill, kept for a dev build's switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Finish {
    #[default]
    Gradient,
    Flat,
}

thread_local! {
    static FINISH: Cell<Finish> = const { Cell::new(Finish::Gradient) };
    static BODIES: RefCell<HashMap<Body, Pixels>> = RefCell::default();
}

/// The finish every face in the app draws: gradient, bar a dev build's switch.
pub fn finish() -> Finish {
    FINISH.get()
}

/// Turns a dev build's switch. A release never leaves the gradient.
pub fn set_finish(finish: Finish) {
    if cfg!(debug_assertions) {
        FINISH.set(finish);
    }
}

/// The highlight's share of white, and the edge glow's opacity.
const HIGHLIGHT: f32 = 0.34;
const RIM: f32 = 0.53;

/// One dark ink for flat eyes, so they read on white and yellow alike.
const FLAT_INK: u32 = 0x202020;
/// The glossy one, on pale faces and everywhere in the dark theme.
const GLOSS_INK: u32 = 0x1d2440;

/// `share` of `other` mixed into `colour`, as `color-mix(in oklab, …)`.
fn mix(colour: Color, other: Color, share: f32) -> Color {
    mix_oklab(colour, 1.0 - share, other)
}

fn is(avatar: &Avatar, name: &str) -> bool {
    avatar.colour().is_some_and(|c| c.name == name)
}

fn blend_srgb(a: Color, b: Color, t: f32) -> Color {
    let at = |a, b| srgb_decode(srgb_encode(a) * (1.0 - t) + srgb_encode(b) * t);
    Color {
        r: at(a.r, b.r),
        g: at(a.g, b.g),
        b: at(a.b, b.b),
        a: 1.0,
    }
}

/// A glossy body's stops, top left first. White shades to a light grey, or it would
/// read as white on white, and deeper next to a dark sheet.
fn gloss(avatar: &Avatar, dark: bool) -> [Color; 3] {
    if is(avatar, "white") {
        return match dark {
            true => [0xffffff, 0xd4d7e7, 0x8589a8],
            false => [0xffffff, 0xe5e7f2, 0xacb0cc],
        }
        .map(Color::srgb);
    }
    let base = avatar.fill();
    [mix(base, Color::WHITE, HIGHLIGHT), base, mix(base, Color::BLACK, 0.22)]
}

fn rim(avatar: &Avatar, dark: bool) -> Color {
    match (is(avatar, "white"), dark) {
        (true, true) => Color::srgb(0xb295b2),
        (true, false) => Color::srgb(0xe5cde3),
        _ => mix(gloss(avatar, dark)[0], Color::WHITE, 0.30),
    }
}

/// What the eyes are filled with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ink {
    Flat(Color),
    /// White, thinning toward each eye's foot.
    Glow,
}

pub(crate) fn ink(avatar: &Avatar, dark: bool, finish: Finish) -> Ink {
    let yellow = is(avatar, "yellow");
    match finish {
        Finish::Gradient if dark || yellow || is(avatar, "white") => Ink::Flat(Color::srgb(GLOSS_INK)),
        Finish::Gradient => Ink::Glow,
        // White is drawn black in the light theme, so its eyes go light with the rest.
        Finish::Flat if dark || yellow => Ink::Flat(Color::srgb(FLAT_INK)),
        Finish::Flat => Ink::Flat(fade(Color::WHITE, 0.92)),
    }
}

/// A body's picture, by everything that changes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Body {
    shape: &'static str,
    fill: String,
    white: bool,
    dark: bool,
    finish: Finish,
    px: u32,
}

fn svg(avatar: &Avatar, dark: bool, finish: Finish) -> String {
    let path = avatar.shape().path;
    let mut out = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">"#);
    let _ = match finish {
        Finish::Flat if !is(avatar, "white") => write!(out, r#"<path d="{path}" fill="{}"/>"#, avatar.fill().hex()),
        Finish::Flat if !dark => write!(out, r##"<path d="{path}" fill="#1f1f1f"/>"##),
        // A hairline, or it melts into a light background.
        Finish::Flat => write!(
            out,
            r##"<path d="{path}" fill="none" stroke="#000" stroke-opacity="0.14" stroke-width="2"/><path d="{path}" fill="#fff"/>"##
        ),
        Finish::Gradient => {
            let [light, mid, deep] = gloss(avatar, dark).map(Color::hex);
            let rim = rim(avatar, dark).hex();
            write!(
                out,
                r##"<defs><radialGradient id="b" cx="0.32" cy="0.22" r="0.95"><stop offset="0" stop-color="{light}"/><stop offset="0.55" stop-color="{mid}"/><stop offset="1" stop-color="{deep}"/></radialGradient><clipPath id="c"><path d="{path}"/></clipPath><filter id="g" x="-20%" y="-20%" width="140%" height="140%" color-interpolation-filters="linearRGB"><feGaussianBlur stdDeviation="3"/></filter></defs><path d="{path}" fill="url(#b)"/><path d="{path}" fill="none" stroke="{rim}" stroke-width="9" opacity="{RIM}" clip-path="url(#c)" filter="url(#g)"/>"##
            )
        }
    };
    out + "</svg>"
}

/// A face's body, `px` device pixels square, painted once and kept.
pub(crate) fn body(avatar: &Avatar, dark: bool, finish: Finish, px: u32) -> Pixels {
    let white = is(avatar, "white");
    let key = Body {
        shape: avatar.shape().name,
        fill: avatar.fill().hex(),
        white,
        // Only white looks different by theme.
        dark: dark && white,
        finish,
        px,
    };
    BODIES.with_borrow_mut(|kept| {
        kept.entry(key)
            .or_insert_with(|| {
                let drawn = svg_rgba_with_options(svg(avatar, dark, finish).as_bytes(), &SvgRasterOptions::new(px));
                drawn.map_or_else(
                    |e| {
                        log::error!("a face did not draw: {e:?}");
                        Pixels::new()
                    },
                    |(w, h, rgba)| Pixels::from_rgba(w, h, rgba),
                )
            })
            .clone()
    })
}

/// A picker's swatch, in the finish the faces have: a disc `size` points across. White
/// is the light one in dark mode too, as it is in the React app.
pub fn swatch(look: &Theme, colour: &Colour, size: f32) -> El {
    let avatar = Avatar::default().with_colour(colour);
    let disc = [0.0, 0.0, size, size];
    let drawing = match finish() {
        Finish::Flat if colour.name == "white" && !look.dark => {
            Drawing::new().rounded_rect(disc, size / 2.0, Color::srgb(0x1f1f1f))
        }
        Finish::Flat => Drawing::new().rounded_rect(disc, size / 2.0, Color::srgb(colour.fill)),
        Finish::Gradient => {
            let [light, mid, deep] = gloss(&avatar, false);
            // CSS blends mixed colours in oklab and plain ones as they are written.
            let blend = |a: Color, b: Color, t: f32| match colour.name {
                "white" => blend_srgb(a, b, t),
                _ => mix(a, b, t),
            };
            // Rune blends stops in linear light, so close ones keep to the CSS curve.
            let stops: Vec<_> = (0..=20)
                .map(|i| {
                    let at = i as f32 / 20.0;
                    let ink = match at < 0.55 {
                        true => blend(light, mid, at / 0.55),
                        false => blend(mid, deep, (at - 0.55) / 0.45),
                    };
                    (at, ink)
                })
                .collect();
            // To the farthest corner, as a CSS circle runs.
            let reach = (0.68f32.hypot(0.76)) * size;
            let gradient = Gradient::radial([0.32 * size, 0.24 * size], reach, stops);
            Drawing::new().rounded_rect_gradient(disc, size / 2.0, gradient)
        }
    };
    canvas(drawing.view_box(size, size)).size(size, size)
}
