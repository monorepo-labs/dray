//! Onboarding's first screen: the Dray wordmark, a light passing over it, the
//! wordmark fading, then the welcome in its place (`Welcome.tsx`, `onboarding.css`).
//!
//! Every beat is worked out from the seconds since the page came up, so a frame
//! can be drawn at any of them.

use rune::{Color, Easing, El, Shape, TextStyle, canvas, col, el, row, text};

/// When each beat lands, in seconds. The wordmark sits a while before and after
/// its light, so it reads as a name and not a flash.
const SHINE_AT: f32 = 1.6;
/// The light leaves the wordmark white behind it, about when it is halfway across.
const LIT_AT: f32 = SHINE_AT + 0.5;
/// The shimmer peaks just after the light sets off.
pub const SHIMMER_AT: f32 = SHINE_AT + 0.3;
/// The song runs silent under the logo and is up at its level by this.
pub const MUSIC_UP_AT: f32 = 4.9;
const LOGO_AT: f32 = 0.1;
const LOGO_OUT_AT: f32 = 4.6;
const TEXT_AT: f32 = 5.2;
/// Each word of the welcome rises a beat after the one before it.
const WORD_STEP: f32 = 0.12;
/// When the flow moves on to setup by itself.
pub const NEXT_AT: f32 = 9.2;

const WORDS: [&str; 3] = ["Welcome", "to", "Dray"];

const EASE_IN: Easing = Easing::cubic(0.42, 0.0, 1.0, 1.0);
const EASE_OUT: Easing = Easing::cubic(0.0, 0.0, 0.58, 1.0);

/// How far one animation is at `t`, eased, held before it and after it as
/// `animation-fill-mode: both` holds one.
fn along(t: f32, delay: f32, lasts: f32, easing: Easing) -> f32 {
    easing.eval(((t - delay) / lasts).clamp(0.0, 1.0))
}

/// `ob-in`: something rising into place out of a blur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise(f32);

const RISE: f32 = 0.7;

impl Rise {
    /// One that sets off at `delay`, at `t`.
    pub fn at(t: f32, delay: f32) -> Rise {
        Rise(along(t, delay, RISE, Easing::cubic(0.23, 1.0, 0.32, 1.0)))
    }

    /// Draws `it` that far up.
    pub fn draw(self, it: El) -> El {
        let left = 1.0 - self.0;
        if left <= 0.0 {
            return it;
        }
        it.layer_opacity(self.0)
            .blur(6.0 * left)
            .offset(0.0, 12.0 * left)
            .offset_motion(rune::Anim::INSTANT)
    }
}

/// When the pages' things that rise have all landed: the last sets off at 80ms.
pub const RISEN: f32 = 0.08 + RISE;

#[derive(Clone, Debug, PartialEq)]
struct Pose {
    /// The wordmark's fade in, times its fade out.
    logo: f32,
    logo_blur: f32,
    /// How white the letters are.
    lit: f32,
    /// How far the light is across, from -1 to 1 of its travel.
    light: Option<f32>,
    words: [Rise; 3],
}

fn pose(t: f32) -> Pose {
    let out = along(t, LOGO_OUT_AT, 0.5, EASE_IN);
    let shine = along(t, SHINE_AT, 1.2, Easing::cubic(0.45, 0.0, 0.25, 1.0));
    Pose {
        logo: along(t, LOGO_AT, 0.6, EASE_OUT) * (1.0 - out),
        logo_blur: 4.0 * out,
        lit: 0.55 + 0.45 * along(t, LIT_AT, 0.9, EASE_OUT),
        light: (shine > 0.0 && shine < 1.0).then_some(shine * 2.0 - 1.0),
        words: std::array::from_fn(|i| Rise::at(t, TEXT_AT + WORD_STEP * i as f32)),
    }
}

/// With animations off React draws everything where its styles leave it, so the
/// wordmark never fades and the welcome is over it from the start.
fn still() -> Pose {
    Pose {
        logo: 1.0,
        logo_blur: 0.0,
        lit: 1.0,
        light: None,
        words: [Rise(1.0); 3],
    }
}

/// How long until something next moves, from `t`: nothing while it is moving.
pub fn moves_in(t: f32) -> Option<f32> {
    let spans = [
        (LOGO_AT, LOGO_AT + 0.6),
        (SHINE_AT, LIT_AT + 0.9),
        (LOGO_OUT_AT, LOGO_OUT_AT + 0.5),
        (TEXT_AT, TEXT_AT + 2.0 * WORD_STEP + RISE),
    ];
    // A frame past the end, or the last pose is never drawn.
    let next = spans.iter().find(|(_, end)| t <= end + 0.05)?;
    Some((next.0 - t).max(0.0))
}

/// The page under its titlebar, `t` seconds in.
pub fn page(t: f32, reduced: bool) -> El {
    let pose = if reduced { still() } else { pose(t) };
    let layer = || row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pb(96.0).center();
    el().w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(layer().child(logo(&pose)))
        .child(layer().child(welcome(&pose)))
}

const BOX: (f32, f32) = (126.0, 26.0);
const VIEW: (f32, f32) = (466.0, 96.0);

fn letters(ink: Color) -> El {
    let shape = WORDMARK.iter().fold(Shape::new(), |s, d| s.fill_svg(d, ink));
    // `mask-size: contain`, from the top left corner.
    let scale = (BOX.0 / VIEW.0).min(BOX.1 / VIEW.1);
    canvas(shape.view_box(VIEW.0, VIEW.1))
        .size(VIEW.0 * scale, VIEW.1 * scale)
        .absolute(0.0, 0.0)
}

fn logo(pose: &Pose) -> El {
    let mark = el().size(BOX.0, BOX.1).child(letters(Color::WHITE.alpha(pose.lit)));
    // The light only paints inside the letters.
    let light = pose.light.map(|at| {
        el().size(BOX.0, BOX.1)
            .absolute(0.0, 0.0)
            .child(letters(Color::WHITE))
            .mask_linear(ANGLE, band(at))
    });
    let mark = mark.children(light).layer_opacity(pose.logo);
    if pose.logo_blur > 0.0 {
        mark.blur(pose.logo_blur)
    } else {
        mark
    }
}

/// `linear-gradient(105deg, …)`.
const ANGLE: f32 = 105.0 * std::f32::consts::PI / 180.0;

/// The light as a mask over the wordmark's box. In React it is a gradient on a
/// band three boxes wide, white at half way and clear 12% either side, slid 34%
/// of itself each way; here the same gradient is laid along the box's own.
fn band(at: f32) -> Vec<(f32, f32)> {
    let (sin, cos) = (ANGLE.sin().abs(), ANGLE.cos().abs());
    let line = |w: f32, h: f32| w * sin + h * cos;
    let wide = 3.0 * BOX.0;
    let (own, box_) = (line(wide, BOX.1), line(BOX.0, BOX.1));
    let middle = 0.5 + at * 0.34 * wide * sin / box_;
    let half = 0.12 * own / box_;
    let alpha = |p: f32| (1.0 - (p - middle).abs() / half).max(0.0);
    let mut stops = vec![0.0, middle - half, middle, middle + half, 1.0];
    stops.retain(|p| (0.0..=1.0).contains(p));
    stops.sort_by(f32::total_cmp);
    stops.into_iter().map(|p| (p, alpha(p))).collect()
}

fn welcome(pose: &Pose) -> El {
    const FONT: TextStyle = TextStyle::new(44.0, 300.0).lh(52.0).tracking(-0.03 * 44.0);
    let words = WORDS.iter().zip(pose.words).map(|(word, rise)| {
        let word = text(*word).font(FONT).color(Color::WHITE).nowrap();
        rise.draw(col().child(word))
    });
    row()
        .role("heading")
        .label(WORDS.join(" "))
        .gap(0.25 * 44.0)
        .children(words)
}

/// The Dray wordmark, mark and letters, as apps/web's `Wordmark` draws it.
const WORDMARK: [&str; 5] = [
    "M48.2787 0C49.9989 5.053e-08 51.3934 1.4046 51.3934 3.13726V8.78431C51.3934 17.4476 58.3661 24.4706 66.9672 24.4706H72.8852C74.6055 24.4706 76 25.8752 76 27.6078V68.3922C76 70.1248 74.6055 71.5294 72.8852 71.5294H66.9672C58.3661 71.5294 51.3934 78.5524 51.3934 87.2157V92.8627C51.3934 94.5954 49.9989 96 48.2787 96H0.155738C0.0697261 96 0 95.9298 0 95.8431V64.7843C0 64.6977 0.0697261 64.6275 0.155738 64.6275H29.2787C37.8798 64.6275 44.8525 57.6045 44.8525 48.9412V47.0588C44.8525 38.3955 37.8798 31.3726 29.2787 31.3726H0.155738C0.0697261 31.3726 0 31.3023 0 31.2157V0.156863C0 0.0702299 0.0697261 0 0.155738 0H48.2787Z",
    "M444.983 12H466L427.416 53.7405V84H407.477V53.8378L369 12H390.017L417.177 41.773L444.983 12Z",
    "M394 84H374.959L365.762 68.7243H315.238L306.041 84H287L330.384 12H350.616L394 84ZM340.554 26.7892L323.244 55.3946H357.756L340.554 26.7892Z",
    "M263.573 84L241.47 60.7459H212.898V84H195V12H251.39C258.075 12 263.969 13.0054 269.072 15.0162C274.248 17.027 278.237 19.8487 281.04 23.4811C283.915 27.0487 285.353 31.2 285.353 35.9351V36.3243C285.353 42.4865 283.34 47.5784 279.315 51.6C275.362 55.6216 269.863 58.3135 262.819 59.6757L286 84H263.573ZM267.024 36.7135C267.024 33.0162 266.233 30.3243 264.652 28.6378C263.142 26.9514 261.201 25.9135 258.829 25.5243C256.457 25.1351 253.115 24.9405 248.802 24.9405C246.861 24.9405 245.208 24.973 243.842 25.0378C234.139 25.2324 223.824 25.3297 212.898 25.3297V47.8054H248.586H248.802C253.115 47.8054 256.457 47.6432 258.829 47.3189C261.201 46.9297 263.142 45.9568 264.652 44.4C266.233 42.7784 267.024 40.2162 267.024 36.7135Z",
    "M185 48.0973C185 54.9081 183.13 61.0378 179.391 66.4865C175.723 71.9351 170.438 76.2162 163.534 79.3297C156.703 82.4432 148.756 84 139.695 84H100V12H139.588C148.72 12 156.703 13.5568 163.534 16.6703C170.438 19.7189 175.723 24 179.391 29.5135C183.13 34.9622 185 41.1568 185 48.0973ZM141.098 69.6973C148.72 69.6973 154.941 67.8486 159.759 64.1514C164.577 60.3892 166.986 55.0378 166.986 48.0973C166.986 44.2054 165.835 40.6054 163.534 37.2973C161.305 33.9243 158.213 31.2649 154.258 29.3189C150.302 27.373 145.916 26.4 141.098 26.4H118.23V69.6973H141.098Z",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wordmark_comes_up_dim_is_lit_and_leaves_before_the_welcome() {
        assert_eq!(pose(0.0).logo, 0.0);
        let up = pose(1.0);
        assert_eq!((up.logo, up.lit, up.light), (1.0, 0.55, None));
        assert!(pose(2.2).light.is_some());
        assert_eq!((pose(3.2).lit, pose(3.2).light), (1.0, None));
        assert_eq!(pose(TEXT_AT).logo, 0.0);
        assert_eq!(pose(TEXT_AT).words, [Rise(0.0); 3]);
    }

    #[test]
    fn each_word_rises_after_the_one_before_it() {
        let [first, second, third] = pose(TEXT_AT + 0.2).words;
        assert!(first.0 > second.0 && second.0 > 0.0 && third.0 == 0.0);
        assert_eq!(pose(NEXT_AT).words, [Rise(1.0); 3]);
    }

    #[test]
    fn the_light_is_off_the_letters_at_either_end_and_on_them_half_way() {
        let brightest = |at| band(at).iter().map(|s| s.1).fold(0.0, f32::max);
        assert_eq!((brightest(-1.0), brightest(1.0)), (0.0, 0.0));
        assert!(brightest(0.0) > 0.99);
        assert_eq!(
            band(0.0)[1..4],
            [(0.5 - 0.3475, 0.0), (0.5, 1.0), (0.5 + 0.3475, 0.0)].map(near(0.0))
        );
    }

    /// Stops to compare against, taken from the drawn ones where they agree to a thousandth.
    fn near(at: f32) -> impl Fn((f32, f32)) -> (f32, f32) {
        move |(p, a)| {
            let drawn = band(at);
            let same = drawn.iter().find(|s| (s.0 - p).abs() < 1e-3 && (s.1 - a).abs() < 1e-3);
            *same.unwrap_or(&(p, a))
        }
    }

    #[test]
    fn it_rests_between_beats_and_stops_once_the_welcome_is_up() {
        assert_eq!(moves_in(0.3), Some(0.0));
        assert!(moves_in(1.0).is_some_and(|wait| (wait - 0.6).abs() < 1e-4));
        assert_eq!(moves_in(2.0), Some(0.0));
        assert_eq!(moves_in(7.0), None);
    }
}
