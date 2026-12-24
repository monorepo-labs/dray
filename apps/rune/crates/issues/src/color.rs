//! A tracker's own colours made readable on a light background
//! (`lib/issueColor.ts`). Linear picks its palette for a dark surface, and
//! GitHub's pale labels vanish on a white one.

use rune::Color;

/// The most luminous a mark may be in light mode: WCAG's 3:1 for a graphical
/// object, which against white is a relative luminance of `1.05/3 - 0.05`.
const MAX_LIGHT_LUMINANCE: f64 = 0.3;

/// Under this a colour is as good as black on the dark surfaces, and is lifted
/// to `MIN_DARK_LUMINANCE`, about 3:1 there. The gap keeps GitHub's own darkest
/// labels, `#5319e7` and `#b60205`, as they are.
const NEAR_BLACK: f64 = 0.07;
const MIN_DARK_LUMINANCE: f64 = 0.14;

/// It converges geometrically, so three passes is already past the rounding.
const MAX_PASSES: usize = 8;

fn linearize(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `#rrggbb`, or `None` for anything else, which is left alone rather than guessed at.
fn parse_hex(color: &str) -> Option<[u8; 3]> {
    let digits = color.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn luminance_of([r, g, b]: [u8; 3]) -> f64 {
    0.2126 * linearize(r) + 0.7152 * linearize(g) + 0.0722 * linearize(b)
}

/// The tracker's colour, readable on the mode's own background. Dark mode is
/// what the palettes were made for, so only a near-black moves there.
///
/// The hue is kept and the lightness spent. Repeated until it lands: sRGB's
/// curve has a toe, so one pass left Linear's `#f2c94c` still short of 3:1.
pub fn readable(color: &str, light: bool) -> String {
    let moved = parse_hex(color).and_then(|rgb| match luminance_of(rgb) {
        l if light && l > MAX_LIGHT_LUMINANCE => Some(darken(rgb)),
        l if !light && l < NEAR_BLACK => Some(lift(rgb)),
        _ => None,
    });
    moved.map_or(color.to_string(), |[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Mixed toward white until it reads. Not scaled as [`darken`] does: black
/// times anything is black.
fn lift(rgb: [u8; 3]) -> [u8; 3] {
    let mixed = |step: i32| {
        let mix = f64::from(step) * 0.05;
        rgb.map(|c| (f64::from(c) + (255.0 - f64::from(c)) * mix).round() as u8)
    };
    let reads = |rgb: &[u8; 3]| luminance_of(*rgb) >= MIN_DARK_LUMINANCE;
    (1..20).map(mixed).find(reads).unwrap_or(rgb)
}

fn darken(rgb: [u8; 3]) -> [u8; 3] {
    let mut scale = 1.0;
    let mut out = rgb;
    for _ in 0..MAX_PASSES {
        let l = luminance_of(out);
        if l <= MAX_LIGHT_LUMINANCE {
            break;
        }
        scale *= (MAX_LIGHT_LUMINANCE / l).powf(1.0 / 2.4);
        out = rgb.map(|c| (f64::from(c) * scale).round() as u8);
    }
    out
}

/// [`readable`] as a colour to draw. `None` where a browser would find no colour in it.
pub fn ink(color: &str, light: bool) -> Option<Color> {
    let shown = readable(color, light);
    let [r, g, b] = parse_hex(&shown).or_else(|| short_hex(&shown))?;
    Some(Color::srgb(u32::from_be_bytes([0, r, g, b])))
}

/// `#fff`, which GitLab allows. Drawn as it is, never darkened: React's rule reads six digits alone.
fn short_hex(color: &str) -> Option<[u8; 3]> {
    let digits: Vec<u8> = color
        .strip_prefix('#')?
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8 * 17))
        .collect::<Option<_>>()?;
    digits.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not among React's: a browser reads these by itself.
    #[test]
    fn a_short_colour_is_drawn_and_nonsense_is_not() {
        assert_eq!(ink("#f80", true), ink("#ff8800", false));
        assert!(ink("#f80", true).is_some());
        assert_eq!(ink("", false), None);
        assert_eq!(ink("#ff88", false), None);
        assert_eq!(ink("tomato", false), None);
    }

    /// Said again here on purpose: a test reading the constant passes whatever it drifts to.
    const FLOOR: f64 = 0.3;

    #[test]
    fn dark_mode_is_left_alone() {
        assert_eq!(readable("#f2c94c", false), "#f2c94c");
        assert_eq!(readable("#e2e2e2", false), "#e2e2e2");
    }

    #[test]
    fn lifts_only_a_near_black_in_dark_mode() {
        for dark in ["#000000", "#0a0a0a", "#1d1d3a"] {
            assert!(luminance_of(parse_hex(&readable(dark, false)).unwrap()) >= 0.14);
        }
        for reads in ["#5319e7", "#b60205"] {
            assert_eq!(readable(reads, false), reads);
        }
        let [r, _, b] = parse_hex(&readable("#00003a", false)).unwrap();
        assert!(b > r, "the hue comes through");
    }

    #[test]
    fn darkens_what_light_mode_cannot_show_and_only_that() {
        for pale in ["#f2c94c", "#e2e2e2", "#ffffff"] {
            let fixed = readable(pale, true);
            assert_ne!(fixed, pale);
            assert!(
                luminance_of(parse_hex(&fixed).unwrap()) <= FLOOR,
                "{pale} became {fixed}"
            );
        }
        // Returned as it came, not written out again.
        assert_eq!(readable("#5e6ad2", true), "#5e6ad2");
        assert_eq!(readable("#000000", true), "#000000");
    }

    #[test]
    fn keeps_the_hue_it_was_given() {
        let [r, g, b] = parse_hex(&readable("#4cf25e", true)).unwrap();
        assert!(g > r && g > b);
    }

    #[test]
    fn leaves_anything_it_cannot_parse() {
        for odd in ["", "red", "#fff", "rgb(1,2,3)"] {
            assert_eq!(readable(odd, true), odd);
        }
    }
}
