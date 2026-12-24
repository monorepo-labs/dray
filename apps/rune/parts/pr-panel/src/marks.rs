//! Small marks this panel draws until the crates that own them do: `icons` for
//! a pull request's and a check's state, `issue-data` for a label.

use rune::{Color, El, Icon, LoopSpec, icon, row, text};
use ui_base::icons::lucide;
use ui_base::theme::Theme;
use ui_base::type_;

use ui_prs::{CheckState, PullRequest};

/// The state's glyph, its colour and its word, GitHub's own.
fn state(look: &Theme, pr: &PullRequest) -> (&'static Icon, Color, &'static str) {
    let c = &look.c;
    match pr.state.as_str() {
        "MERGED" => (&lucide::GIT_MERGE, c.accent_merged, "Merged"),
        "CLOSED" => (&lucide::GIT_PULL_REQUEST_CLOSED, c.destructive, "Closed"),
        _ if pr.is_draft => (&lucide::GIT_PULL_REQUEST_DRAFT, c.muted_foreground, "Draft"),
        _ => (&lucide::GIT_PULL_REQUEST, c.accent_add, "Open"),
    }
}

/// `PrStateIcon`, 14px.
pub fn state_icon(look: &Theme, pr: &PullRequest) -> El {
    let (glyph, ink, word) = state(look, pr);
    icon(glyph, 14.0).color(ink).role("img").label(word)
}

/// `PrStateWord`.
pub fn state_word(look: &Theme, pr: &PullRequest) -> El {
    let (_, ink, word) = state(look, pr);
    text(word).font(type_::medium(type_::UI)).color(ink)
}

/// A check's state. One still running turns, slowly: it is the row that is
/// going to change on its own.
pub fn check_icon(look: &Theme, state: CheckState) -> El {
    let c = &look.c;
    let (glyph, ink) = match state {
        CheckState::Success => (&lucide::CHECK, c.accent_add),
        CheckState::Failure => (&lucide::X, c.destructive),
        CheckState::Pending => (&lucide::CIRCLE_DASHED, c.accent_command),
        CheckState::Cancelled => (&lucide::CIRCLE_SLASH, c.muted_foreground),
        CheckState::Skipped | CheckState::Neutral | CheckState::Other => (&lucide::MINUS_CIRCLE, c.muted_foreground),
    };
    let mark = icon(glyph, 14.0).color(ink);
    match state {
        CheckState::Pending => mark.looping(LoopSpec::rotation(3.0)),
        _ => mark,
    }
}

/// `IssueLabelChip`: a label in the tracker's own colour, darkened on a light page until it reads.
pub fn label_chip(look: &Theme, name: &str, color: &str) -> El {
    let ink = readable(color, !look.dark);
    row()
        .px(6.0)
        .py(1.0)
        .radius(999.0)
        .border(1.0, ink.unwrap_or(look.c.border))
        .border_layout()
        .child(text(name).font(type_::UI).color(ink.unwrap_or(look.c.foreground)))
}

/// The most luminous a mark may be on a light page: 3:1 against white.
const MAX_LIGHT_LUMINANCE: f32 = 0.3;

/// `readableStateColor`: keeps the hue and spends the lightness. `None` for a
/// colour that is not `#rrggbb`.
fn readable(color: &str, light: bool) -> Option<Color> {
    let hex = color.trim().strip_prefix('#').filter(|h| h.len() == 6)?;
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    let rgb = [rgb >> 16, (rgb >> 8) & 255, rgb & 255].map(|n| n as f32);
    let (mut out, mut scale) = (rgb, 1.0);
    // It converges geometrically. The bound is for a colour that never would.
    for _ in 0..8 {
        let now = luminance(out);
        if !light || now <= MAX_LIGHT_LUMINANCE {
            break;
        }
        scale *= (MAX_LIGHT_LUMINANCE / now).powf(1.0 / 2.4);
        out = rgb.map(|n| (n * scale).round());
    }
    let [r, g, b] = out.map(|n| n as u32);
    Some(Color::srgb(r << 16 | g << 8 | b))
}

fn luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|n| {
        let n = n / 255.0;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pale_label_is_darkened_on_light_alone() {
        let hex = |color, light| readable(color, light).map(Color::hex);
        assert_eq!(hex("#f2c94c", false), Some(Color::srgb(0xf2c94c).hex()));
        for pale in ["#f2c94c", "#ffffff", "#ededed"] {
            let c = readable(pale, true).unwrap_or(Color::WHITE);
            let luminance = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            assert!(luminance <= 0.301, "{pale} is {luminance}");
        }
        assert_eq!(hex("#1a7f37", true), Some(Color::srgb(0x1a7f37).hex()));
        assert_eq!(hex("red", true), None);
        assert_eq!(hex("", true), None);
    }
}
