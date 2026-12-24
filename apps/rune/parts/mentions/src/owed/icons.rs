//! For `icons` (`IssueStateIcon.tsx`, `issueColor.ts`, `PrStateIcon.tsx`,
//! `TrackerIcon.tsx`) and `file-icons`: the small marks a row opens with.

use dray_core::github::{PrChecksState, PrMark};
use dray_core::issues::{IssuePriority, IssueState, IssueStateKind as Kind};
use rune::{Color, El, Icon, LineCap, Path, Shape, canvas, icon, text};
use ui_base::icons::{dray, lucide};
use ui_base::theme::Theme;
use ui_base::{fade, type_};

use super::trackers::Integrations;

const DONE: &str = "M7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0ZM11.101 5.10104C11.433 4.76909 11.433 4.23091 11.101 3.89896C10.7691 3.56701 10.2309 3.56701 9.89896 3.89896L5.5 8.29792L4.10104 6.89896C3.7691 6.56701 3.2309 6.56701 2.89896 6.89896C2.56701 7.2309 2.56701 7.7691 2.89896 8.10104L4.89896 10.101C5.2309 10.433 5.7691 10.433 6.10104 10.101L11.101 5.10104Z";
const CANCELED: &str = "M7 14C10.866 14 14 10.866 14 7C14 3.13401 10.866 0 7 0C3.13401 0 0 3.13401 0 7C0 10.866 3.13401 14 7 14ZM5.03033 3.96967C4.73744 3.67678 4.26256 3.67678 3.96967 3.96967C3.67678 4.26256 3.67678 4.73744 3.96967 5.03033L5.93934 7L3.96967 8.96967C3.67678 9.26256 3.67678 9.73744 3.96967 10.0303C4.26256 10.3232 4.73744 10.3232 5.03033 10.0303L7 8.06066L8.96967 10.0303C9.26256 10.3232 9.73744 10.3232 10.0303 10.0303C10.3232 9.73744 10.3232 9.26256 10.0303 8.96967L8.06066 7L10.0303 5.03033C10.3232 4.73744 10.3232 4.26256 10.0303 3.96967C9.73744 3.67678 9.26256 3.67678 8.96967 3.96967L7 5.93934L5.03033 3.96967Z";
const BACKLOG: &str = "M13.9408 7.91426L11.9576 7.65557C11.9855 7.4419 12 7.22314 12 7C12 6.77686 11.9855 6.5581 11.9576 6.34443L13.9408 6.08573C13.9799 6.38496 14 6.69013 14 7C14 7.30987 13.9799 7.61504 13.9408 7.91426ZM13.4688 4.32049C13.2328 3.7514 12.9239 3.22019 12.5538 2.73851L10.968 3.95716C11.2328 4.30185 11.4533 4.68119 11.6214 5.08659L13.4688 4.32049ZM11.2615 1.4462L10.0428 3.03204C9.69815 2.76716 9.31881 2.54673 8.91341 2.37862L9.67951 0.531163C10.2486 0.767153 10.7798 1.07605 11.2615 1.4462ZM7.91426 0.0591659L7.65557 2.04237C7.4419 2.01449 7.22314 2 7 2C6.77686 2 6.5581 2.01449 6.34443 2.04237L6.08574 0.059166C6.38496 0.0201343 6.69013 0 7 0C7.30987 0 7.61504 0.0201343 7.91426 0.0591659ZM4.32049 0.531164L5.08659 2.37862C4.68119 2.54673 4.30185 2.76716 3.95716 3.03204L2.73851 1.4462C3.22019 1.07605 3.7514 0.767153 4.32049 0.531164ZM1.4462 2.73851L3.03204 3.95716C2.76716 4.30185 2.54673 4.68119 2.37862 5.08659L0.531164 4.32049C0.767153 3.7514 1.07605 3.22019 1.4462 2.73851ZM0.0591659 6.08574C0.0201343 6.38496 0 6.69013 0 7C0 7.30987 0.0201343 7.61504 0.059166 7.91426L2.04237 7.65557C2.01449 7.4419 2 7.22314 2 7C2 6.77686 2.01449 6.5581 2.04237 6.34443L0.0591659 6.08574ZM0.531164 9.67951L2.37862 8.91341C2.54673 9.31881 2.76716 9.69815 3.03204 10.0428L1.4462 11.2615C1.07605 10.7798 0.767153 10.2486 0.531164 9.67951ZM2.73851 12.5538L3.95716 10.968C4.30185 11.2328 4.68119 11.4533 5.08659 11.6214L4.32049 13.4688C3.7514 13.2328 3.22019 12.9239 2.73851 12.5538ZM6.08574 13.9408L6.34443 11.9576C6.5581 11.9855 6.77686 12 7 12C7.22314 12 7.4419 11.9855 7.65557 11.9576L7.91427 13.9408C7.61504 13.9799 7.30987 14 7 14C6.69013 14 6.38496 13.9799 6.08574 13.9408ZM9.67951 13.4688L8.91341 11.6214C9.31881 11.4533 9.69815 11.2328 10.0428 10.968L11.2615 12.5538C10.7798 12.9239 10.2486 13.2328 9.67951 13.4688ZM12.5538 11.2615L10.968 10.0428C11.2328 9.69815 11.4533 9.31881 11.6214 8.91341L13.4688 9.67951C13.2328 10.2486 12.924 10.7798 12.5538 11.2615Z";
const URGENT: &str = "M3 1C1.91067 1 1 1.91067 1 3V13C1 14.0893 1.91067 15 3 15H13C14.0893 15 15 14.0893 15 13V3C15 1.91067 14.0893 1 13 1H3ZM7 4L9 4L8.75391 8.99836H7.25L7 4ZM9 11C9 11.5523 8.55228 12 8 12C7.44772 12 7 11.5523 7 11C7 10.4477 7.44772 10 8 10C8.55228 10 9 10.4477 9 11Z";

/// A tracker's own colour is where its state came from, so it is drawn as sent.
fn kind_colour(kind: Kind) -> u32 {
    match kind {
        Kind::Triage => 0xe2a336,
        Kind::Backlog | Kind::Other => 0xbec2c8,
        Kind::Unstarted => 0xe2e2e2,
        Kind::Started => 0xf2c94c,
        Kind::Completed => 0x5e6ad2,
        Kind::Canceled => 0x95a2b3,
    }
}

fn parse_hex(colour: &str) -> Option<u32> {
    let digits = colour.trim().strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let nibble = |i: u32| (value >> (4 * i) & 15) * 17;
    match digits.len() {
        6 => Some(value),
        3 => Some(nibble(2) << 16 | nibble(1) << 8 | nibble(0)),
        _ => None,
    }
}

/// Past this a colour is lost on a white page.
const MAX_LIGHT_LUMINANCE: f32 = 0.3;

fn luminance(rgb: [u32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|c| rune::color::srgb_decode(c as f32 / 255.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `colour`, darkened on a light page until it can be read there.
fn readable(colour: u32, light: bool) -> u32 {
    let rgb = [colour >> 16 & 255, colour >> 8 & 255, colour & 255];
    if !light || luminance(rgb) <= MAX_LIGHT_LUMINANCE {
        return colour;
    }
    let mut scale = 1.0;
    let mut out = rgb;
    for _ in 0..8 {
        let l = luminance(out);
        if l <= MAX_LIGHT_LUMINANCE {
            break;
        }
        scale *= (MAX_LIGHT_LUMINANCE / l).powf(1.0 / 2.4);
        out = rgb.map(|c| (c as f32 * scale).round() as u32);
    }
    out[0] << 16 | out[1] << 8 | out[2]
}

/// A state as Linear draws one: a ring filled as far as the work has got.
pub fn issue_state(look: &Theme, state: &IssueState) -> El {
    let colour = parse_hex(&state.color).unwrap_or(kind_colour(state.kind));
    let ink = Color::srgb(readable(colour, !look.dark));
    let ring = || {
        let ring = Path::arc([7.0, 7.0], 6.0, 0.0, std::f32::consts::TAU);
        Shape::new().stroke_path(&ring, 1.5, LineCap::Butt, ink)
    };
    let wedge = |share: f32| {
        let turn = share * std::f32::consts::TAU;
        let (x, y) = (7.0 + 3.5 * turn.sin(), 7.0 - 3.5 * turn.cos());
        ring().fill_svg(&format!("M7,7 L7,3.5 A3.5,3.5 0 0,1 {x:.3},{y:.3} z"), ink)
    };
    let shape = match state.kind {
        Kind::Completed => Shape::new().fill_svg_with(DONE, rune::FillRule::EvenOdd, ink),
        Kind::Canceled => Shape::new().fill_svg_with(CANCELED, rune::FillRule::EvenOdd, ink),
        Kind::Backlog => Shape::new().fill_svg(BACKLOG, ink),
        Kind::Triage => wedge(0.25),
        Kind::Started => wedge(0.5),
        Kind::Unstarted | Kind::Other => ring(),
    };
    canvas(shape.view_box(14.0, 14.0))
        .size(14.0, 14.0)
        .role("img")
        .label(state.name.clone())
}

pub fn priority(look: &Theme, priority: IssuePriority) -> El {
    let quiet = look.c.muted_foreground;
    let bars = |lit: usize| {
        let bar = |shape: Shape, (i, y): (usize, f32)| {
            let ink = if i < lit { quiet } else { fade(quiet, 0.25) };
            shape.rounded_rect([1.5 + 5.0 * i as f32, y, 3.0, 14.0 - y], 1.0, ink)
        };
        [8.0, 5.0, 2.0].into_iter().enumerate().fold(Shape::new(), bar)
    };
    let (name, shape) = match priority {
        IssuePriority::Urgent => ("Urgent", Shape::new().fill_svg(URGENT, look.c.destructive)),
        IssuePriority::High => ("High priority", bars(3)),
        IssuePriority::Medium => ("Medium priority", bars(2)),
        IssuePriority::Low => ("Low priority", bars(1)),
        IssuePriority::None => {
            let dash = |shape: Shape, x| shape.rounded_rect([x, 7.25, 3.0, 1.5], 0.5, fade(quiet, 0.5));
            ("No priority", [1.5, 6.5, 11.5].into_iter().fold(Shape::new(), dash))
        }
    };
    canvas(shape.view_box(16.0, 16.0))
        .size(16.0, 16.0)
        .role("img")
        .label(name)
}

/// An open pull request's mark: red while its checks fail.
pub fn pull(look: &Theme, pr: &PrMark) -> El {
    let c = &look.c;
    let (glyph, ink, name) = match pr.is_draft {
        true => (&lucide::GIT_PULL_REQUEST_DRAFT, c.muted_foreground, "Draft"),
        false => (&lucide::GIT_PULL_REQUEST, c.accent_add, "Open"),
    };
    let failing = pr.checks_state == PrChecksState::Failing;
    let name = if failing {
        format!("{name}, checks failing")
    } else {
        name.into()
    };
    icon(glyph, 14.0)
        .color(if failing { c.destructive } else { ink })
        .role("img")
        .label(name)
}

/// A tracker's own mark, or its initial for a plugin.
pub fn tracker(trackers: &Integrations, id: &str) -> El {
    let glyph: &'static Icon = match id {
        "linear" => &dray::LINEAR,
        "github" => &dray::GIT_HUB,
        "gitlab" => &dray::GIT_LAB,
        _ => {
            let initial = trackers.name(id).chars().next().map(|c| c.to_uppercase().to_string());
            return text(initial.unwrap_or_default()).font(type_::medium(type_::XS));
        }
    };
    icon(glyph, 14.0)
}

/// A plain sheet for every file until the coloured set is here.
pub fn file(look: &Theme, _path: &str) -> El {
    icon(&lucide::FILE, 14.0).color(look.c.muted_foreground)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pale_state_is_darkened_on_a_light_page_alone() {
        assert_eq!(readable(0xe2e2e2, false), 0xe2e2e2);
        assert_eq!(readable(0x5e6ad2, true), 0x5e6ad2);
        let out = readable(0xe2e2e2, true);
        assert!(luminance([out >> 16 & 255, out >> 8 & 255, out & 255]) <= MAX_LIGHT_LUMINANCE + 0.01);
        assert_eq!(out >> 16 & 255, out & 255, "a grey stays grey");
    }

    #[test]
    fn a_colour_no_tracker_should_send_falls_back() {
        assert_eq!(parse_hex("#5E6AD2"), Some(0x5e6ad2));
        assert_eq!(parse_hex("#0f0"), Some(0x00ff00));
        assert_eq!(parse_hex("red"), None);
        assert_eq!(parse_hex(""), None);
    }
}
